use std::{
    collections::{BTreeMap, VecDeque},
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tokio::sync::{watch, Mutex};

use crate::{
    engine_packages::{EnginePackageService, EnginePackageState, LLAMA_CPP_CPU_PACKAGE_ID},
    errors::{AppError, AppResult, MEMORY_ERROR},
    hardware::HardwareService,
    models::{retry_context, smaller_context, ModelRecord, ModelService, VerificationState},
    processes::{EngineLifecycle, ProcessManager},
};

use super::{
    llama_cpp::LlamaCppEngine,
    traits::{
        ChatEngine, ChatRequest, EngineConfig, EngineHealth, EngineStartRequest, InferenceEngine,
        TokenSink, Usage,
    },
};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartEngineRequest {
    pub model_id: String,
    pub context_size: Option<u32>,
    pub threads: Option<u16>,
    pub retry_session_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EngineSessionRequest {
    pub session_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineRuntimeStatus {
    pub engine_id: String,
    pub package_id: String,
    pub package_state: Option<EnginePackageState>,
    pub lifecycle: EngineLifecycle,
    pub session_id: Option<String>,
    pub process_id: Option<String>,
    pub pid: Option<u32>,
    pub model_id: Option<String>,
    pub model_name: Option<String>,
    pub backend_version: Option<String>,
    pub context_size: Option<u32>,
    pub memory_retry_context: Option<u32>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub exit_code: Option<i32>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineLogSnapshot {
    pub session_id: String,
    pub process_id: String,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineLogBatch {
    pub session_id: String,
    pub process_id: String,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone)]
struct CurrentModel {
    record: ModelRecord,
    threads: Option<u16>,
}

#[derive(Default)]
struct Recovery {
    attempts: VecDeque<Instant>,
    pending: Option<(EngineRuntimeStatus, watch::Sender<bool>)>,
    stopped_session: Option<String>,
    retried_session: Option<String>,
    failure: Option<(String, &'static str)>,
}

impl Recovery {
    fn admit(&mut self, now: Instant) -> bool {
        self.attempts
            .retain(|at| now.duration_since(*at) < Duration::from_secs(600));
        if self.attempts.len() >= 2 {
            return false;
        }
        self.attempts.push_back(now);
        true
    }
}

pub struct EngineRuntimeService {
    packages: Arc<EnginePackageService>,
    models: Arc<ModelService>,
    adapter: Arc<LlamaCppEngine>,
    operation: Mutex<()>,
    current_model: Mutex<Option<CurrentModel>>,
    recovery: Mutex<Recovery>,
}

impl EngineRuntimeService {
    pub fn new(
        packages: Arc<EnginePackageService>,
        models: Arc<ModelService>,
        processes: Arc<ProcessManager>,
    ) -> AppResult<Self> {
        Ok(Self {
            packages,
            models,
            adapter: Arc::new(LlamaCppEngine::new(processes)?),
            operation: Mutex::new(()),
            current_model: Mutex::new(None),
            recovery: Mutex::new(Recovery::default()),
        })
    }

    pub async fn reserve_image(&self) -> AppResult<tokio::sync::MutexGuard<'_, ()>> {
        let guard = self
            .operation
            .try_lock()
            .map_err(|_| AppError::Engine("Another runtime operation is in progress.".into()))?;
        if self.has_active_session().await {
            return Err(AppError::Engine(
                "Stop the loaded chat model before generating an image.".into(),
            ));
        }
        Ok(guard)
    }

    pub async fn start(&self, request: StartEngineRequest) -> AppResult<EngineRuntimeStatus> {
        let _operation = self
            .operation
            .try_lock()
            .map_err(|_| AppError::Engine("The CPU runtime is busy.".into()))?;
        if let Some(id) = &request.retry_session_id {
            let status = self.status().await?;
            if status.session_id.as_ref() != Some(id)
                || status.model_id.as_ref() != Some(&request.model_id)
                || status.memory_retry_context.is_none()
                || request.context_size.is_some()
                || request.threads.is_some()
            {
                return Err(AppError::Engine(
                    "This memory retry is no longer available.".into(),
                ));
            }
        }
        self.start_verified(request, None).await
    }

    async fn start_verified(
        &self,
        mut request: StartEngineRequest,
        cancel_recovery: Option<watch::Receiver<bool>>,
    ) -> AppResult<EngineRuntimeStatus> {
        if self.has_active_session().await {
            return Err(AppError::Engine(
                "stop the active llama.cpp session before loading another model".into(),
            ));
        }
        if request.model_id.trim().is_empty() || request.model_id.len() > 128 {
            return Err(AppError::Engine("the model ID is invalid".into()));
        }

        let started = Instant::now();
        let models = Arc::clone(&self.models);
        let model_id = request.model_id.clone();
        let model = tokio::task::spawn_blocking(move || models.reverify(&model_id))
            .await
            .map_err(|error| AppError::Engine(format!("model verification stopped: {error}")))??;
        if model.verification_state != VerificationState::Ready {
            return Err(AppError::Engine(
                model
                    .verification_error
                    .clone()
                    .unwrap_or_else(|| "the selected GGUF model is not ready".into()),
            ));
        }

        if let Some(reason) = model.chat_role.load_block() {
            return Err(AppError::Engine(reason.into()));
        }
        let package = self.packages.verify(LLAMA_CPP_CPU_PACKAGE_ID).await?;
        if package.state != EnginePackageState::Ready
            || package.engine_id != "llama.cpp"
            || package.route != "cpu"
        {
            return Err(AppError::Engine(
                "the verified llama.cpp CPU package is not ready".into(),
            ));
        }
        let executable = Path::new(&package.install_path).join("llama-server.exe");
        self.adapter
            .prepare(EngineConfig {
                executable,
                expected_version: package.version.clone(),
                environment: BTreeMap::new(),
            })
            .await?;

        let context_size = if let Some(id) = request.retry_session_id {
            request.threads = self
                .current_model
                .lock()
                .await
                .as_ref()
                .filter(|old| {
                    old.record.id == model.id
                        && old.record.path == model.path
                        && old.record.file_identity == model.file_identity
                        && old.record.size_bytes == model.size_bytes
                        && old.record.modified_at_unix_ms == model.modified_at_unix_ms
                })
                .ok_or_else(|| AppError::Engine("The model changed. Load it manually.".into()))?
                .threads;
            let reduced = retry_context(&model, &HardwareService::live_memory()).ok_or_else(|| {
                AppError::Engine("The smaller context could not be confirmed to fit. Free RAM or select a smaller model.".into())
            })?;
            // A declined preflight never launches a process. Consume only at launch.
            self.recovery.lock().await.retried_session = Some(id);
            reduced
        } else {
            request
                .context_size
                .unwrap_or_else(|| model.cpu_context_size())
        };
        let mut options = BTreeMap::from([("context_size".into(), context_size.to_string())]);
        if let Some(threads) = request.threads {
            options.insert("threads".into(), threads.to_string());
        }
        *self.current_model.lock().await = Some(CurrentModel {
            record: model.clone(),
            threads: request.threads,
        });
        let handle = self
            .adapter
            .start(EngineStartRequest {
                cancel_recovery,
                model_path: model.path.clone().into(),
                device_id: "cpu".into(),
                options,
            })
            .await?;
        let status = self.raw_status().await?;
        if status.lifecycle == EngineLifecycle::Ready
            && status.session_id.as_ref() == Some(&handle.session_id)
            && status.model_id.as_ref() == Some(&model.id)
            && status.context_size == Some(model.cpu_context_size())
            && request.threads.is_none()
        {
            let elapsed_ms = started.elapsed().as_millis().max(1) as u64;
            if let Err(error) = self.models.record_cpu_load(&model, elapsed_ms) {
                tracing::warn!(%error, "could not save model load timing");
            }
        }
        Ok(status)
    }

    // The monitor only supplies a request that previously reached Ready. Never replay chat.
    pub async fn recover(
        &self,
        session_id: &str,
        request: &StartEngineRequest,
        notify: impl FnOnce(&EngineRuntimeStatus),
    ) -> AppResult<Option<EngineRuntimeStatus>> {
        let _operation = self.operation.lock().await;
        let mut crashed = self.raw_status().await?;
        if crashed.session_id.as_deref() != Some(session_id)
            || crashed.lifecycle != EngineLifecycle::Crashed
            || crashed.model_id.as_ref() != Some(&request.model_id)
        {
            return Ok(None);
        }
        let memory_failure = self.adapter.memory_failure(session_id).await;
        let (cancel, receiver) = watch::channel(false);
        {
            let mut recovery = self.recovery.lock().await;
            if recovery.stopped_session.as_deref() == Some(session_id)
                || recovery
                    .failure
                    .as_ref()
                    .is_some_and(|(id, _)| id == session_id)
            {
                return Ok(None);
            }
            if memory_failure || !recovery.admit(Instant::now()) {
                let reason = if memory_failure {
                    MEMORY_ERROR
                } else {
                    "Automatic reload paused after two attempts in ten minutes. Load the model manually."
                };
                recovery.failure = Some((session_id.into(), reason));
                drop(recovery);
                return self.status().await.map(Some);
            }
            crashed.lifecycle = EngineLifecycle::Recovering;
            crashed.detail = "llama.cpp exited unexpectedly. Reloading the verified model.".into();
            recovery.pending = Some((crashed.clone(), cancel));
        }
        notify(&crashed);
        let mut reload = request.clone();
        reload.context_size = crashed.context_size;
        reload.retry_session_id = None;
        reload.threads = self
            .current_model
            .lock()
            .await
            .as_ref()
            .and_then(|m| m.threads);
        let result = self.start_verified(reload, Some(receiver)).await;
        let mut recovery = self.recovery.lock().await;
        let (_, cancellation) = recovery.pending.take().expect("serialized recovery");
        if *cancellation.borrow() {
            self.adapter.stop().await?;
            let mut status = self.raw_status().await?;
            recovery.stopped_session = status.session_id.clone();
            status.lifecycle = EngineLifecycle::Stopped;
            status.detail = "Automatic reload cancelled.".into();
            return Ok(Some(status));
        }
        match result {
            Ok(status) if status.lifecycle == EngineLifecycle::Ready => Ok(Some(status)),
            result => {
                let memory_failure = matches!(result, Err(AppError::EngineOutOfMemory));
                if let Err(error) = result {
                    tracing::warn!(%error, "automatic llama.cpp reload failed");
                }
                let mut status = self.raw_status().await?;
                let reason = if memory_failure {
                    MEMORY_ERROR
                } else {
                    "Automatic reload failed. Check the runtime and model in Model Manager."
                };
                recovery.failure = status.session_id.clone().map(|id| (id, reason));
                status.lifecycle = EngineLifecycle::Crashed;
                status.detail = reason.into();
                Ok(Some(status))
            }
        }
    }

    pub async fn stop(&self, session_id: &str) -> AppResult<EngineRuntimeStatus> {
        let mut recovery = self.recovery.lock().await;
        if let Some((status, cancel)) = &recovery.pending {
            if status.session_id.as_deref() == Some(session_id) {
                cancel.send_replace(true);
                drop(recovery);
                let _operation = self.operation.lock().await;
                return self.status().await;
            }
        }
        let snapshot = self
            .adapter
            .snapshot()
            .await
            .ok_or_else(|| AppError::Engine("there is no llama.cpp session to stop".into()))?;
        if snapshot.session_id != session_id {
            return Err(AppError::Engine(format!(
                "llama.cpp session {session_id} is not active"
            )));
        }
        recovery.stopped_session = Some(session_id.into());
        self.adapter.stop().await?;
        drop(recovery);
        self.status().await
    }

    pub async fn health(&self) -> AppResult<EngineHealth> {
        self.adapter.health().await
    }

    pub async fn generate(&self, request: ChatRequest, sink: TokenSink) -> AppResult<Usage> {
        self.adapter.generate(request, sink).await
    }

    pub async fn count_chat_tokens(&self, messages_json: &str) -> AppResult<u64> {
        self.adapter.count_tokens(messages_json).await
    }

    pub async fn cancel_generation(&self, job_id: &str) -> AppResult<()> {
        self.adapter.cancel(job_id).await
    }

    pub async fn active_generation_count(&self) -> usize {
        self.adapter.active_job_count().await
    }

    pub async fn status(&self) -> AppResult<EngineRuntimeStatus> {
        let recovery = self.recovery.lock().await;
        if let Some((status, _)) = &recovery.pending {
            return Ok(status.clone());
        }
        let mut status = self.raw_status().await?;
        if let Some(id) = status.session_id.as_deref() {
            if recovery.retried_session.as_deref() == Some(id) {
                status.memory_retry_context = None;
            }
            if recovery.stopped_session.as_deref() == Some(id) && status.lifecycle.is_terminal() {
                status.lifecycle = EngineLifecycle::Stopped;
                status.detail = lifecycle_detail(status.lifecycle);
            } else if let Some((failed, reason)) = &recovery.failure {
                if failed == id {
                    status.lifecycle = EngineLifecycle::Crashed;
                    status.detail = (*reason).into();
                }
            }
        }
        Ok(status)
    }

    async fn raw_status(&self) -> AppResult<EngineRuntimeStatus> {
        if let Some(snapshot) = self.adapter.snapshot().await {
            let current = self.current_model.lock().await;
            let model = current
                .as_ref()
                .map(|m| &m.record)
                .filter(|model| paths_equal(&model.path, &snapshot.model_path));
            let memory_retry_context =
                if snapshot.memory_failure && snapshot.process.state.is_terminal() {
                    model.and_then(|model| smaller_context(model, snapshot.context_size))
                } else {
                    None
                };
            return Ok(EngineRuntimeStatus {
                engine_id: "llama.cpp".into(),
                package_id: LLAMA_CPP_CPU_PACKAGE_ID.into(),
                package_state: if snapshot.process.state.is_terminal() {
                    self.package_state()?
                } else {
                    Some(EnginePackageState::Ready)
                },
                lifecycle: snapshot.process.state,
                session_id: Some(snapshot.session_id),
                process_id: Some(snapshot.process_id),
                pid: snapshot.process.pid,
                model_id: model.map(|value| value.id.clone()),
                model_name: model.map(|value| value.display_name.clone()),
                memory_retry_context,
                backend_version: Some(snapshot.backend_version),
                context_size: Some(snapshot.context_size),
                started_at: Some(snapshot.process.started_at),
                ended_at: snapshot.process.ended_at,
                exit_code: snapshot.process.exit_code,
                detail: lifecycle_detail(snapshot.process.state),
            });
        }

        let package_state = self.package_state()?;
        let package_ready = package_state == Some(EnginePackageState::Ready);
        Ok(EngineRuntimeStatus {
            engine_id: "llama.cpp".into(),
            package_id: LLAMA_CPP_CPU_PACKAGE_ID.into(),
            package_state,
            lifecycle: if package_ready {
                EngineLifecycle::Installed
            } else {
                EngineLifecycle::NotInstalled
            },
            session_id: None,
            process_id: None,
            pid: None,
            model_id: None,
            model_name: None,
            backend_version: None,
            context_size: None,
            memory_retry_context: None,
            started_at: None,
            ended_at: None,
            exit_code: None,
            detail: if package_ready {
                "The verified llama.cpp CPU runtime is available.".into()
            } else {
                "Install and verify the llama.cpp CPU runtime to load a model.".into()
            },
        })
    }

    fn package_state(&self) -> AppResult<Option<EnginePackageState>> {
        Ok(self
            .packages
            .statuses()?
            .into_iter()
            .find(|status| status.manifest.id == LLAMA_CPP_CPU_PACKAGE_ID)
            .and_then(|status| status.installation)
            .map(|record| record.state))
    }

    pub async fn logs(&self, session_id: &str) -> AppResult<EngineLogSnapshot> {
        let (process_id, lines) = self.adapter.logs(session_id).await?;
        Ok(EngineLogSnapshot {
            session_id: session_id.into(),
            process_id,
            lines,
        })
    }

    pub async fn is_active(&self) -> bool {
        if self.operation.try_lock().is_err() {
            return true;
        }
        self.has_active_session().await
    }

    async fn has_active_session(&self) -> bool {
        self.adapter
            .snapshot()
            .await
            .is_some_and(|snapshot| !snapshot.process.state.is_terminal())
    }
}

fn lifecycle_detail(lifecycle: EngineLifecycle) -> String {
    match lifecycle {
        EngineLifecycle::Starting => "Starting the owned llama.cpp process.".into(),
        EngineLifecycle::LoadingModel => {
            "llama.cpp is loading and validating the GGUF model.".into()
        }
        EngineLifecycle::Ready => {
            "The GGUF model is loaded and the loopback identity is verified.".into()
        }
        EngineLifecycle::Busy => "llama.cpp is processing a request.".into(),
        EngineLifecycle::Stopping => "Stopping the owned llama.cpp process.".into(),
        EngineLifecycle::Stopped => {
            "The llama.cpp session is stopped; retained logs remain available.".into()
        }
        EngineLifecycle::Crashed => {
            "llama.cpp exited unexpectedly; inspect the retained logs.".into()
        }
        EngineLifecycle::Error => "The llama.cpp process entered an error state.".into(),
        EngineLifecycle::Recovering => "llama.cpp recovery is in progress.".into(),
        EngineLifecycle::Installed => "The verified llama.cpp runtime is available.".into(),
        EngineLifecycle::NotInstalled => "The llama.cpp runtime is not installed.".into(),
    }
}

fn paths_equal(left: &str, right: &Path) -> bool {
    let left = std::fs::canonicalize(left).unwrap_or_else(|_| left.into());
    let right = std::fs::canonicalize(right).unwrap_or_else(|_| right.to_path_buf());
    #[cfg(windows)]
    {
        left.to_string_lossy()
            .trim_start_matches(r"\\?\")
            .eq_ignore_ascii_case(right.to_string_lossy().trim_start_matches(r"\\?\"))
    }
    #[cfg(not(windows))]
    {
        left == right
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_state::AppState;

    #[test]
    fn two_automatic_reloads_per_rolling_ten_minutes() {
        let mut recovery = Recovery::default();
        let start = Instant::now();
        assert!(recovery.admit(start));
        assert!(recovery.admit(start + Duration::from_secs(20)));
        assert!(!recovery.admit(start + Duration::from_secs(599)));
        assert!(recovery.admit(start + Duration::from_secs(600)));
        assert!(!recovery.admit(start + Duration::from_secs(601)));
        assert!(recovery.admit(start + Duration::from_secs(620)));
    }

    #[tokio::test]
    #[ignore = "requires NEURALOC_TEST_LLAMA_SERVER and NEURALOC_TEST_GGUF"]
    async fn recovers_real_crashes_without_replaying_chat() {
        let executable = std::env::var("NEURALOC_TEST_LLAMA_SERVER").unwrap();
        let model = std::env::var("NEURALOC_TEST_GGUF").unwrap();
        let directory =
            std::env::temp_dir().join(format!("neuraloc-recovery-{}", uuid::Uuid::new_v4()));
        let state = AppState::new(&directory).unwrap();
        let processes = Arc::clone(&state.processes);
        processes
            .run_test_with_cleanup(exercise_recovery(
                state,
                executable,
                model,
                directory.clone(),
            ))
            .await;
        std::fs::remove_dir_all(directory).unwrap();
    }

    async fn exercise_recovery(
        state: AppState,
        executable: String,
        model: String,
        directory: std::path::PathBuf,
    ) {
        state
            .engine_packages
            .stage_test_runtime(Path::new(&executable))
            .unwrap();
        let imported = state.models.import_model(&model).unwrap().model;
        let candidate = smaller_context(&imported, imported.cpu_context_size());
        let mut request = StartEngineRequest {
            model_id: imported.id,
            context_size: None,
            threads: Some(4),
            retry_session_id: None,
        };
        let engine = &state.engines;
        // Simulate the diagnostic, not real system memory exhaustion.
        let exhausted = engine.start(request.clone()).await.unwrap();
        let process_id = exhausted.process_id.as_ref().unwrap();
        state.processes.simulate_crash(process_id).await;
        state
            .processes
            .inject_test_stderr(
                process_id,
                b"0.02.002.065 E ggml: failed to allocate CPU buffer",
            )
            .await;
        let blocked = engine
            .recover(exhausted.session_id.as_ref().unwrap(), &request, |_| {
                panic!("must not reload after OOM")
            })
            .await
            .unwrap()
            .unwrap();
        assert_eq!(blocked.lifecycle, EngineLifecycle::Crashed);
        assert_eq!(engine.status().await.unwrap().detail, MEMORY_ERROR);
        assert!(engine.recovery.lock().await.attempts.is_empty());
        assert_eq!(state.processes.active_count().await, 0);

        assert_eq!(blocked.memory_retry_context, candidate);
        let mut retry = StartEngineRequest {
            retry_session_id: Some("unrelated".into()),
            threads: None,
            ..request.clone()
        };
        assert!(engine.start(retry.clone()).await.is_err());
        retry.retry_session_id = blocked.session_id;
        if let Some(context) = candidate {
            let reduced = engine.start(retry.clone()).await.unwrap();
            assert_eq!(reduced.context_size, Some(context));
            assert_eq!(reduced.lifecycle, EngineLifecycle::Ready);
            assert_eq!(engine.active_generation_count().await, 0);
            assert_eq!(
                engine.current_model.lock().await.as_ref().unwrap().threads,
                Some(4)
            );
            let process = reduced.process_id.as_ref().unwrap();
            state.processes.simulate_crash(process).await;
            state
                .processes
                .inject_test_stderr(process, b"ggml: failed to allocate CPU buffer")
                .await;
            let second_oom = engine
                .recover(reduced.session_id.as_ref().unwrap(), &retry, |_| panic!())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(second_oom.detail, MEMORY_ERROR);
            assert_eq!(second_oom.memory_retry_context, None);
            assert!(engine.start(retry.clone()).await.is_err());
            retry.retry_session_id = second_oom.session_id;
        }
        assert!(engine.start(retry).await.is_err());
        assert!(engine.recovery.lock().await.attempts.is_empty());
        assert_eq!(state.processes.active_count().await, 0);

        request.context_size = Some(1024);
        let first = engine.start(request.clone()).await.unwrap();
        let id = first.session_id.unwrap();
        let chat = ChatRequest {
            session_id: id.clone(),
            job_id: "crash-test".into(),
            messages_json:
                r#"[{"role":"user","content":"Write a long numbered list of one thousand items."}]"#
                    .into(),
            max_output_tokens: 512,
        };
        let (sink, mut tokens) = tokio::sync::mpsc::channel(32);
        let interrupt = async {
            assert!(tokens.recv().await.is_some());
            state
                .processes
                .simulate_crash(first.process_id.as_ref().unwrap())
                .await;
            while tokens.recv().await.is_some() {}
        };
        let (result, ()) = tokio::join!(engine.generate(chat.clone(), sink), interrupt);
        assert!(result.is_err());
        let second = engine
            .recover(&id, &request, |s| {
                assert_eq!(s.lifecycle, EngineLifecycle::Recovering)
            })
            .await
            .unwrap()
            .unwrap();
        assert_eq!(second.lifecycle, EngineLifecycle::Ready);
        assert_eq!(second.context_size, Some(1024));
        assert_ne!(second.session_id.as_ref(), Some(&id));
        assert_eq!(engine.active_generation_count().await, 0);
        let (sink, _tokens) = tokio::sync::mpsc::channel(32);
        assert!(engine.generate(chat, sink).await.is_err());
        assert!(engine
            .recover(&id, &request, |_| panic!())
            .await
            .unwrap()
            .is_none());

        state
            .processes
            .simulate_crash(second.process_id.as_ref().unwrap())
            .await;
        let third = engine
            .recover(second.session_id.as_ref().unwrap(), &request, |_| {})
            .await
            .unwrap()
            .unwrap();
        assert_eq!(third.lifecycle, EngineLifecycle::Ready);
        assert!(engine.health().await.unwrap().ready);
        state
            .processes
            .simulate_crash(third.process_id.as_ref().unwrap())
            .await;
        let blocked = engine
            .recover(third.session_id.as_ref().unwrap(), &request, |_| panic!())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(blocked.lifecycle, EngineLifecycle::Crashed);
        assert!(engine
            .status()
            .await
            .unwrap()
            .detail
            .contains("two attempts"));
        assert_eq!(state.processes.active_count().await, 0);

        // Manual loading stays available. Exercise cancellation in a fresh window.
        let manual = engine.start(request.clone()).await.unwrap();
        engine.recovery.lock().await.attempts.clear();
        state
            .processes
            .simulate_crash(manual.process_id.as_ref().unwrap())
            .await;
        let manual_id = manual.session_id.unwrap();
        let cancel = async {
            tokio::time::timeout(Duration::from_secs(20), async {
                while engine.raw_status().await.unwrap().lifecycle != EngineLifecycle::LoadingModel
                {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
            assert_eq!(
                engine.status().await.unwrap().lifecycle,
                EngineLifecycle::Recovering
            );
            engine.stop(&manual_id).await.unwrap()
        };
        let (result, stopped) = tokio::join!(engine.recover(&manual_id, &request, |_| {}), cancel);
        assert_eq!(stopped.lifecycle, EngineLifecycle::Stopped);
        assert_eq!(result.unwrap().unwrap().lifecycle, EngineLifecycle::Stopped);
        assert_eq!(state.processes.active_count().await, 0);

        let last = engine.start(request.clone()).await.unwrap();
        state
            .processes
            .simulate_crash(last.process_id.as_ref().unwrap())
            .await;
        // Point only the isolated test index at a nonexistent file.
        state
            .database
            .connection()
            .execute(
                "UPDATE models SET path = ?1",
                [directory.join("missing.gguf").to_string_lossy().as_ref()],
            )
            .unwrap();
        let failed = engine
            .recover(last.session_id.as_ref().unwrap(), &request, |_| {})
            .await
            .unwrap()
            .unwrap();
        assert_eq!(failed.lifecycle, EngineLifecycle::Crashed);
        assert!(failed.detail.contains("reload failed"));
        assert_eq!(state.processes.active_count().await, 0);
    }
}
