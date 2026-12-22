use std::{sync::Arc, time::Duration};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use tokio::sync::mpsc;

use crate::{
    app_state::AppState,
    context::{
        ChatMessage, ChatRole, ContextWindowReport, RollingContextWindow, CONTEXT_SAFETY_TOKENS,
        MAX_MESSAGE_BYTES, ROLLING_WINDOW_STRATEGY,
    },
    conversations::{
        BeginTurnInput, ConversationMessageState, ConversationService, MAX_ASSISTANT_BYTES,
    },
    engines::traits::{ChatRequest, TokenChunk, Usage},
    errors::{AppError, AppResult, IpcError},
    events::EventEmitter,
    processes::EngineLifecycle,
    prompts::CompilePromptRequest,
};

const MAX_MESSAGES: usize = 128;
const MAX_TOTAL_MESSAGE_BYTES: usize = 768 * 1024;
const TOKEN_BATCH_INTERVAL: Duration = Duration::from_millis(16);
const TOKEN_BATCH_BYTES: usize = 256;
const DRAFT_INTERVAL: Duration = Duration::from_secs(1);
const DRAFT_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartChatGenerationRequest {
    job_id: String,
    conversation_id: String,
    user_message_id: String,
    message_id: String,
    session_id: String,
    prompt_version_id: Option<String>,
    project_version_id: Option<String>,
    memory_version_id: Option<String>,
    messages: Vec<ChatMessage>,
    max_output_tokens: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CancelChatGenerationRequest {
    job_id: String,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChatGenerationState {
    Started,
    Completed,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatStateEvent {
    job_id: String,
    conversation_id: String,
    message_id: String,
    state: ChatGenerationState,
    error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTokenBatch {
    job_id: String,
    conversation_id: String,
    message_id: String,
    text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatUsageEvent {
    job_id: String,
    conversation_id: String,
    message_id: String,
    usage: Usage,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatContextEvent {
    job_id: String,
    conversation_id: String,
    message_id: String,
    context: ContextWindowReport,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatGenerationResult {
    state: ChatGenerationState,
    usage: Option<Usage>,
    context: ContextWindowReport,
}

struct ContextWindowPlan {
    messages: Vec<ChatMessage>,
    report: ContextWindowReport,
}

#[tauri::command]
pub async fn start_chat_generation(
    app: AppHandle,
    state: State<'_, AppState>,
    request: StartChatGenerationRequest,
) -> Result<ChatGenerationResult, IpcError> {
    validate_request(&request)?;
    let compiled = state.prompts.compile(&CompilePromptRequest {
        version_id: request.prompt_version_id.clone(),
        project_version_id: request.project_version_id.clone(),
        memory_version_id: request.memory_version_id.clone(),
    })?;
    check_system_content(&request.messages, &compiled.content)?;
    let runtime = state.engines.status().await?;
    if runtime.lifecycle != EngineLifecycle::Ready
        || runtime.session_id.as_deref() != Some(&request.session_id)
    {
        return Err(
            AppError::Engine("the selected model session is no longer ready".into()).into(),
        );
    }

    let model_id = runtime
        .model_id
        .as_deref()
        .ok_or_else(|| AppError::Engine("the ready model session has no model identity".into()))?;
    let context_capacity = runtime.context_size.ok_or_else(|| {
        AppError::Engine("the ready model session has no context capacity".into())
    })?;
    let context_plan = enforce_context_window(
        &state,
        &request.messages,
        context_capacity,
        request.max_output_tokens,
    )
    .await?;
    let user_content = request
        .messages
        .last()
        .map(|message| message.content.as_str())
        .ok_or_else(|| AppError::Operation("the chat request has no user message".into()))?;
    state.conversations.begin_turn(BeginTurnInput {
        conversation_id: &request.conversation_id,
        user_message_id: &request.user_message_id,
        assistant_message_id: &request.message_id,
        job_id: &request.job_id,
        model_id,
        prompt_version_id: request.prompt_version_id.as_deref(),
        project_version_id: request.project_version_id.as_deref(),
        memory_version_id: request.memory_version_id.as_deref(),
        user_content,
        max_output_tokens: request.max_output_tokens,
        context_strategy: ROLLING_WINDOW_STRATEGY,
        context: &context_plan.report,
    })?;

    if let Err(error) =
        emit_context(&app, &state.events, &request, &context_plan.report).and_then(|_| {
            emit_state(
                &app,
                &state.events,
                &request,
                ChatGenerationState::Started,
                None,
            )
        })
    {
        let detail = error.to_string();
        let _ = state.conversations.finalize_assistant(
            &request.message_id,
            &request.job_id,
            "",
            ConversationMessageState::Failed,
            None,
            Some(&detail),
        );
        return Err(error.into());
    }
    let messages_json = serde_json::to_string(&context_plan.messages).map_err(|error| {
        AppError::Operation(format!("chat messages could not be encoded: {error}"))
    })?;
    let (sink, receiver) = mpsc::channel(32);
    let mut generated_text = String::new();
    let delivery = emit_token_batches(
        &state.conversations,
        &request,
        receiver,
        &mut generated_text,
        |pending| emit_token_batch(&app, &state.events, &request, pending),
    );
    let generation = state.engines.generate(
        ChatRequest {
            session_id: request.session_id.clone(),
            job_id: request.job_id.clone(),
            messages_json,
            max_output_tokens: request.max_output_tokens,
        },
        sink,
    );
    // Keep the accepted prefix even if token delivery closes the engine's receiver.
    let (result, delivered) = tokio::join!(generation, delivery);

    match delivered.and(result) {
        Ok(usage) => {
            state.conversations.finalize_assistant(
                &request.message_id,
                &request.job_id,
                &generated_text,
                ConversationMessageState::Complete,
                Some(&usage),
                Some("completed"),
            )?;
            state.events.emit(
                &app,
                "chat://usage",
                &request.job_id,
                ChatUsageEvent {
                    job_id: request.job_id.clone(),
                    conversation_id: request.conversation_id.clone(),
                    message_id: request.message_id.clone(),
                    usage: usage.clone(),
                },
            )?;
            emit_state(
                &app,
                &state.events,
                &request,
                ChatGenerationState::Completed,
                None,
            )?;
            clear_event_streams(&state.events, &request.job_id);
            Ok(ChatGenerationResult {
                state: ChatGenerationState::Completed,
                usage: Some(usage),
                context: context_plan.report,
            })
        }
        Err(AppError::Cancelled(detail)) => {
            state.conversations.finalize_assistant(
                &request.message_id,
                &request.job_id,
                &generated_text,
                ConversationMessageState::Cancelled,
                None,
                Some("cancelled_by_user"),
            )?;
            emit_state(
                &app,
                &state.events,
                &request,
                ChatGenerationState::Cancelled,
                None,
            )?;
            clear_event_streams(&state.events, &request.job_id);
            tracing::debug!(job_id = %request.job_id, %detail, "chat generation cancelled");
            Ok(ChatGenerationResult {
                state: ChatGenerationState::Cancelled,
                usage: None,
                context: context_plan.report,
            })
        }
        Err(error) => {
            let detail = error.to_string();
            if let Err(persistence_error) = state.conversations.finalize_assistant(
                &request.message_id,
                &request.job_id,
                &generated_text,
                ConversationMessageState::Failed,
                None,
                Some(&detail),
            ) {
                tracing::error!(
                    job_id = %request.job_id,
                    %persistence_error,
                    "failed to finalize an errored assistant draft"
                );
            }
            emit_state(
                &app,
                &state.events,
                &request,
                ChatGenerationState::Failed,
                Some(detail),
            )?;
            clear_event_streams(&state.events, &request.job_id);
            Err(error.into())
        }
    }
}

async fn enforce_context_window(
    state: &AppState,
    messages: &[ChatMessage],
    context_capacity: u32,
    max_output_tokens: u32,
) -> AppResult<ContextWindowPlan> {
    let input_token_budget = context_capacity
        .checked_sub(max_output_tokens)
        .and_then(|value| value.checked_sub(CONTEXT_SAFETY_TOKENS))
        .ok_or_else(|| {
            AppError::Operation(format!(
                "the {max_output_tokens}-token response reserve leaves no room in the {context_capacity}-token context window; lower the response limit"
            ))
        })?;
    let window = RollingContextWindow::from_messages(messages)?;
    let total_turns = window.history_turn_count();
    let total_history_messages = window.history_message_count();
    let full_messages = window.messages_with_newest_turns(total_turns);
    let full_tokens = count_context_tokens(state, &full_messages).await?;

    let (messages, input_tokens, retained_turns) = if full_tokens <= u64::from(input_token_budget) {
        (full_messages, full_tokens, total_turns)
    } else {
        let mandatory_messages = window.messages_with_newest_turns(0);
        let mandatory_tokens = count_context_tokens(state, &mandatory_messages).await?;
        if mandatory_tokens > u64::from(input_token_budget) {
            return Err(AppError::Operation(format!(
                "the system prompt and current message need {mandatory_tokens} input tokens, but only {input_token_budget} remain after reserving {max_output_tokens} output tokens; lower the response limit or shorten the prompt/message"
            )));
        }

        let mut selected_messages = mandatory_messages;
        let mut selected_tokens = mandatory_tokens;
        let mut retained_turns = 0;
        for candidate_turns in 1..=total_turns {
            let candidate = window.messages_with_newest_turns(candidate_turns);
            let candidate_tokens = count_context_tokens(state, &candidate).await?;
            if candidate_tokens > u64::from(input_token_budget) {
                break;
            }
            selected_messages = candidate;
            selected_tokens = candidate_tokens;
            retained_turns = candidate_turns;
        }
        (selected_messages, selected_tokens, retained_turns)
    };

    let retained_history_messages = window.retained_history_message_count(retained_turns);
    Ok(ContextWindowPlan {
        messages,
        report: ContextWindowReport {
            strategy: ROLLING_WINDOW_STRATEGY.into(),
            context_capacity,
            input_token_budget,
            input_tokens,
            reserved_output_tokens: max_output_tokens,
            safety_tokens: CONTEXT_SAFETY_TOKENS,
            retained_history_messages: retained_history_messages as u32,
            omitted_history_messages: (total_history_messages - retained_history_messages) as u32,
            approximate: false,
        },
    })
}

async fn count_context_tokens(state: &AppState, messages: &[ChatMessage]) -> AppResult<u64> {
    let messages_json = serde_json::to_string(messages).map_err(|error| {
        AppError::Operation(format!(
            "chat messages could not be encoded for token counting: {error}"
        ))
    })?;
    state.engines.count_chat_tokens(&messages_json).await
}

#[tauri::command]
pub async fn cancel_chat_generation(
    state: State<'_, AppState>,
    request: CancelChatGenerationRequest,
) -> Result<bool, IpcError> {
    validate_id(&request.job_id, "chat job")?;
    state.engines.cancel_generation(&request.job_id).await?;
    Ok(true)
}

#[derive(Default)]
struct DraftProgress {
    last_bytes: usize,
    last_write: Option<tokio::time::Instant>,
    write: Option<tokio::task::JoinHandle<()>>,
}

impl DraftProgress {
    fn due(&self, bytes: usize, now: tokio::time::Instant) -> bool {
        bytes > self.last_bytes
            && self.write.as_ref().is_none_or(|task| task.is_finished())
            && (bytes - self.last_bytes >= DRAFT_BYTES
                || self
                    .last_write
                    .is_none_or(|last| now.duration_since(last) >= DRAFT_INTERVAL))
    }

    fn save_if_due(
        &mut self,
        conversations: &Arc<ConversationService>,
        request: &StartChatGenerationRequest,
        text: &str,
    ) {
        let now = tokio::time::Instant::now();
        if !self.due(text.len(), now) {
            return;
        }
        self.last_bytes = text.len();
        self.last_write = Some(now);
        let service = Arc::clone(conversations);
        let message_id = request.message_id.clone();
        let job_id = request.job_id.clone();
        let snapshot = text.to_owned();
        self.write = Some(tokio::task::spawn_blocking(move || {
            if let Err(error) = service.checkpoint_assistant(&message_id, &job_id, &snapshot) {
                tracing::warn!(%error, "assistant draft checkpoint failed");
            }
        }));
    }
}

async fn emit_token_batches(
    conversations: &Arc<ConversationService>,
    request: &StartChatGenerationRequest,
    mut receiver: mpsc::Receiver<TokenChunk>,
    complete: &mut String,
    mut flush: impl FnMut(&mut String) -> AppResult<()>,
) -> AppResult<()> {
    let mut interval = tokio::time::interval(TOKEN_BATCH_INTERVAL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut pending = String::new();
    let mut progress = DraftProgress::default();
    let mut last_sequence = 0_u64;
    loop {
        tokio::select! {
            chunk = receiver.recv() => match chunk {
                Some(chunk) => {
                    if chunk.job_id != request.job_id || chunk.sequence <= last_sequence {
                        continue;
                    }
                    last_sequence = chunk.sequence;
                    if chunk.text.contains('\0') || complete.len().saturating_add(chunk.text.len()) > MAX_ASSISTANT_BYTES {
                        flush(&mut pending)?;
                        return Err(AppError::Operation("the response exceeded 1 MiB or contained a null byte".into()));
                    }
                    complete.push_str(&chunk.text);
                    pending.push_str(&chunk.text);
                    if pending.len() >= TOKEN_BATCH_BYTES {
                        flush(&mut pending)?;
                    }
                }
                None => {
                    flush(&mut pending)?;
                    if let Some(write) = progress.write {
                        if let Err(error) = write.await {
                            tracing::warn!(%error, "assistant draft worker stopped");
                        }
                    }
                    return Ok(());
                }
            },
            _ = interval.tick() => {
                flush(&mut pending)?;
            }
        }
        progress.save_if_due(conversations, request, complete);
    }
}

fn emit_token_batch(
    app: &AppHandle,
    events: &EventEmitter,
    request: &StartChatGenerationRequest,
    pending: &mut String,
) -> AppResult<()> {
    if pending.is_empty() {
        return Ok(());
    }
    let text = std::mem::take(pending);
    events.emit(
        app,
        "chat://token",
        &request.job_id,
        ChatTokenBatch {
            job_id: request.job_id.clone(),
            conversation_id: request.conversation_id.clone(),
            message_id: request.message_id.clone(),
            text,
        },
    )
}

fn emit_state(
    app: &AppHandle,
    events: &EventEmitter,
    request: &StartChatGenerationRequest,
    generation_state: ChatGenerationState,
    error: Option<String>,
) -> AppResult<()> {
    events.emit(
        app,
        "chat://state-changed",
        &request.job_id,
        ChatStateEvent {
            job_id: request.job_id.clone(),
            conversation_id: request.conversation_id.clone(),
            message_id: request.message_id.clone(),
            state: generation_state,
            error,
        },
    )
}

fn emit_context(
    app: &AppHandle,
    events: &EventEmitter,
    request: &StartChatGenerationRequest,
    context: &ContextWindowReport,
) -> AppResult<()> {
    events.emit(
        app,
        "chat://context",
        &request.job_id,
        ChatContextEvent {
            job_id: request.job_id.clone(),
            conversation_id: request.conversation_id.clone(),
            message_id: request.message_id.clone(),
            context: context.clone(),
        },
    )
}

fn clear_event_streams(events: &EventEmitter, job_id: &str) {
    for event_name in [
        "chat://token",
        "chat://usage",
        "chat://state-changed",
        "chat://context",
    ] {
        events.clear_stream(event_name, job_id);
    }
}

fn check_system_content(messages: &[ChatMessage], expected: &str) -> AppResult<()> {
    let submitted = messages
        .first()
        .filter(|m| m.role == ChatRole::System)
        .map(|m| m.content.as_str())
        .unwrap_or_default();
    if submitted != expected {
        return Err(AppError::Conflict(
            "The system message does not match its prompt versions.".into(),
        ));
    }
    Ok(())
}

fn validate_request(request: &StartChatGenerationRequest) -> AppResult<()> {
    validate_id(&request.job_id, "chat job")?;
    validate_id(&request.conversation_id, "conversation")?;
    validate_id(&request.user_message_id, "user message")?;
    validate_id(&request.message_id, "message")?;
    validate_id(&request.session_id, "engine session")?;
    if request.messages.is_empty() || request.messages.len() > MAX_MESSAGES {
        return Err(AppError::Operation(format!(
            "chat requires between 1 and {MAX_MESSAGES} messages"
        )));
    }
    if !matches!(
        request.messages.last().map(|message| &message.role),
        Some(ChatRole::User)
    ) {
        return Err(AppError::Operation(
            "the final chat message must have the user role".into(),
        ));
    }
    let mut total = 0_usize;
    for message in &request.messages {
        if message.content.trim().is_empty() || message.content.len() > MAX_MESSAGE_BYTES {
            return Err(AppError::Operation(
                "chat messages must be non-empty and no larger than 256 KiB".into(),
            ));
        }
        total = total.saturating_add(message.content.len());
    }
    if total > MAX_TOTAL_MESSAGE_BYTES {
        return Err(AppError::Operation(
            "the combined chat history exceeds 768 KiB".into(),
        ));
    }
    if !(1..=4_096).contains(&request.max_output_tokens) {
        return Err(AppError::Operation(
            "maximum output tokens must be between 1 and 4096".into(),
        ));
    }
    Ok(())
}

fn validate_id(value: &str, label: &str) -> AppResult<()> {
    if value.trim().is_empty() || value.len() > 128 || value.contains(['\r', '\n', '\0']) {
        return Err(AppError::Operation(format!("the {label} ID is invalid")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_request() -> StartChatGenerationRequest {
        StartChatGenerationRequest {
            job_id: "job-1".into(),
            conversation_id: "conversation-1".into(),
            user_message_id: "user-message-1".into(),
            message_id: "message-1".into(),
            session_id: "session-1".into(),
            prompt_version_id: None,
            project_version_id: None,
            memory_version_id: None,
            messages: vec![ChatMessage {
                role: ChatRole::User,
                content: "Hello".into(),
            }],
            max_output_tokens: 512,
        }
    }

    #[test]
    fn system_role_must_match_the_compiled_versions_exactly() {
        let mut messages = valid_request().messages;
        assert!(check_system_content(&messages, "").is_ok());
        assert!(check_system_content(&messages, "bound").is_err());
        messages.insert(
            0,
            ChatMessage {
                role: ChatRole::System,
                content: "bound\r\n".into(),
            },
        );
        assert!(check_system_content(&messages, "").is_err());
        assert!(check_system_content(&messages, "bound\n").is_err());
        assert!(check_system_content(&messages, "bound\r\n").is_ok());
    }

    #[test]
    fn checkpoints_first_text_then_only_changed_drafts_by_time_or_size() {
        let now = tokio::time::Instant::now();
        let mut progress = DraftProgress::default();
        assert!(!progress.due(0, now));
        assert!(progress.due(1, now));
        progress.last_write = Some(now);
        progress.last_bytes = 1;
        assert!(!progress.due(2, now));
        assert!(!progress.due(1, now + DRAFT_INTERVAL));
        assert!(progress.due(2, now + DRAFT_INTERVAL));
        assert!(progress.due(1 + DRAFT_BYTES, now));
    }

    #[test]
    fn streams_only_ordered_job_text_and_saves_before_the_channel_closes() {
        use crate::conversations::test_support::{begin, service};

        let (service, database, directory) = service();
        let service = Arc::new(service);
        begin(&service, "conversation-1", "job-1");
        let mut request = valid_request();
        request.message_id = "job-1-assistant".into();
        let mut complete = String::new();
        let mut delivered = String::new();
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                let (sink, receiver) = mpsc::channel(4);
                let stream =
                    emit_token_batches(&service, &request, receiver, &mut complete, |pending| {
                        delivered.push_str(&std::mem::take(pending));
                        Ok(())
                    });
                let producer = async {
                    for (job, sequence, text) in [
                        ("other", 1, "wrong"),
                        ("job-1", 1, "first"),
                        ("job-1", 1, "duplicate"),
                    ] {
                        sink.send(TokenChunk {
                            job_id: job.into(),
                            sequence,
                            text: text.into(),
                        })
                        .await
                        .unwrap();
                    }
                    tokio::time::timeout(Duration::from_secs(5), async {
                        loop {
                            let detail = service.get("conversation-1").unwrap();
                            if detail.messages[1].content == "first" {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(10)).await;
                        }
                    })
                    .await
                    .unwrap();
                    sink.send(TokenChunk {
                        job_id: "job-1".into(),
                        sequence: 2,
                        text: " tail".into(),
                    })
                    .await
                    .unwrap();
                    drop(sink);
                };
                tokio::join!(stream, producer).0.unwrap();
            });
        assert_eq!(complete, "first tail");
        assert_eq!(delivered, complete);
        drop(service);
        drop(database);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn validates_bounded_chat_requests() {
        assert!(validate_request(&valid_request()).is_ok());
        let mut request = valid_request();
        request.messages.insert(
            0,
            ChatMessage {
                role: ChatRole::System,
                content: "Review precisely.".into(),
            },
        );
        assert!(validate_request(&request).is_ok());
        let mut request = valid_request();
        request.messages[0].role = ChatRole::Assistant;
        assert!(validate_request(&request).is_err());
        let mut request = valid_request();
        request.messages[0].content = "x".repeat(MAX_MESSAGE_BYTES + 1);
        assert!(validate_request(&request).is_err());
        let mut request = valid_request();
        request.max_output_tokens = 0;
        assert!(validate_request(&request).is_err());
    }
}
