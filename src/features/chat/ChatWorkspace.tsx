import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import {
  Activity,
  AlertTriangle,
  ArrowUp,
  Bot,
  Check,
  ChevronLeft,
  ChevronRight,
  Cpu,
  Download,
  FileText,
  Gauge,
  GitBranch,
  ImagePlus,
  Layers3,
  LoaderCircle,
  MemoryStick,
  PanelLeft,
  Pencil,
  Pin,
  PinOff,
  Plus,
  RotateCcw,
  Search,
  SlidersHorizontal,
  Sparkles,
  Square,
  Trash2,
  User,
  X,
} from "lucide-react";
import { bridge } from "../../services/bridge";
import { useAppStore } from "../../stores/app-store";
import type {
  ChatGenerationState,
  CompiledPrompt,
  ConversationDetail,
  ConversationSummary,
  EngineRuntimeStatus,
  ModelFitEstimate,
  ModelRecord,
  PromptSummary,
  PromptVersionIds,
} from "../../types/domain";
import { calculateChatMetrics } from "./chat-metrics";
import {
  conversationMaxOutputTokens,
  generationHistory,
  localMessagesFromConversation,
  readHistoryPage,
  restoreConversation,
  retryPlan,
  type LocalMessage,
  type LocalMessageState,
} from "./conversation-history";
import {
  chatModelLabel,
  clearLegacyModelPreference,
  fitLabel,
  groupChatModels,
  isEngineActive,
  isModelFitBlocked,
  isSelectedModelReady,
  memoryRetry,
  migrateModelPreference,
  modelFitTitle,
  rememberedChatModelId,
} from "./model-selection";
import { chatMessagesWithSystemPrompt, promptIds, promptLabel, rememberedPrompt, userPromptOnly } from "./prompt-selection";
import { PromptInspector } from "./PromptInspector";
import { ChatCatalog } from "./ChatCatalog";
import { formatBytes } from "../../utils/format";
import { MemoryRetryButton } from "../models/MemoryRetryButton";
import { lastLoadLabel, modelAdvisory, modelBlock, runtimeBlock } from "../models/model-format";

const LAST_PROMPT_KEY = "neuraloc.lastPromptVersionId";
const LAST_CONVERSATION_KEY = "neuraloc.lastConversationId";
const AUTO_SCROLL_THRESHOLD_PX = 48;

export function ChatWorkspace() {
  const activeView = useAppStore((state) => state.activeView);
  const libraryRevision = useAppStore((state) => state.libraryRevision);
  const setActiveView = useAppStore((state) => state.setActiveView);
  const [models, setModels] = useState<ModelRecord[]>([]);
  const [modelFits, setModelFits] = useState<ModelFitEstimate[]>([]);
  const [prompts, setPrompts] = useState<PromptSummary[]>([]);
  const [historyRequest, setHistoryRequest] = useState({ query: "", page: 0 });
  const [history, setHistory] = useState<Awaited<ReturnType<typeof readHistoryPage>> | null>(null);
  const conversationSearch = historyRequest.query;
  const conversations = history?.query === conversationSearch ? history.conversations : [];
  const historyList = useRef<HTMLDivElement | null>(null);
  const [openedSummary, setOpenedSummary] = useState<ConversationSummary | null>(null);
  const [runtimeStatus, setRuntimeStatus] = useState<EngineRuntimeStatus | null>(null);
  const [preferredModelId, setPreferredModelId] = useState<string | null>(null);
  const [conversationModelId, setConversationModelId] = useState<string | null>(null);
  const [selectedPrompt, setSelectedPrompt] = useState<CompiledPrompt | null>(null);
  const [inspectingPrompt, setInspectingPrompt] = useState(false);
  const [catalogOpen, setCatalogOpen] = useState(false);
  const userLayer = selectedPrompt?.layers.find((layer) => layer.kind === "user");
  const [modelOperation, setModelOperation] = useState<"load" | "stop" | null>(null);
  const [conversationId, setConversationId] = useState<string>(() => crypto.randomUUID());
  const [messages, setMessages] = useState<LocalMessage[]>([]);
  const [maxOutputTokens, setMaxOutputTokens] = useState(1024);
  const [activeBranchSourceId, setActiveBranchSourceId] = useState<string | null>(null);
  const [input, setInput] = useState("");
  const [activeJobId, setActiveJobId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [historyLoading, setHistoryLoading] = useState(true);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [renamingConversationId, setRenamingConversationId] = useState<string | null>(null);
  const [renameValue, setRenameValue] = useState("");
  const [exportingConversationId, setExportingConversationId] = useState<string | null>(null);
  const [messageOperation, setMessageOperation] = useState<{
    messageId: string;
    kind: "branch" | "retry";
  } | null>(null);
  const tokenSequences = useRef(new Map<string, number>());
  const stateSequences = useRef(new Map<string, number>());
  const usageSequences = useRef(new Map<string, number>());
  const contextSequences = useRef(new Map<string, number>());
  const messageViewport = useRef<HTMLDivElement | null>(null);
  const autoScrollToBottom = useRef(true);
  const previousView = useRef(activeView);

  const loadWorkspace = useCallback(async () => {
    setLoading(true);
    try {
      const [availableModels, fits, status, availablePrompts, settings] = await Promise.all([
        bridge.listModels(),
        bridge.listModelFitEstimates().catch(() => []),
        bridge.getEngineStatus(),
        bridge.listPrompts(),
        bridge.getSettings().catch(() => null),
      ]);
      if (settings) {
        const preferred = await migrateModelPreference(
          availableModels,
          settings.lastModelId,
          (lastModelId) => bridge.updateSettings({ lastModelId }),
        );
        setPreferredModelId(preferred);
      }
      setModels(availableModels);
      setModelFits(fits);
      setPrompts(availablePrompts);
      setRuntimeStatus(status);
      const detail = await restoreConversation(readLastConversationId(), bridge.getConversation);
      if (detail) {
        const restoredPrompt = await compileSelection(detail.conversation);
        setOpenedSummary(conversationSummaryFromDetail(detail));
        setConversationId(detail.conversation.id);
        setMessages(localMessagesFromConversation(detail.messages));
        setMaxOutputTokens(conversationMaxOutputTokens(detail.conversation.generationSettings));
        setActiveBranchSourceId(detail.conversation.sourceConversationId);
        setConversationModelId(detail.conversation.modelId);
        setSelectedPrompt(restoredPrompt);
        writeLastPromptId(restoredPrompt?.versionId ?? null);
        return;
      }
      writeLastConversationId(null);
      setActiveBranchSourceId(null);
      const prompt = rememberedPrompt(availablePrompts, readLastPromptId());
      if (prompt) setSelectedPrompt(await compileSelection({ ...promptIds(null), promptVersionId: prompt.latestVersionId }));
    } catch (caught) {
      setError(errorMessage(caught, "Chat could not load local models and prompts."));
    } finally {
      setLoading(false);
    }
  }, []);

  function refreshConversations() {
    setHistoryRequest((current) => ({ ...current }));
  }

  useEffect(() => {
    void loadWorkspace();
  }, [loadWorkspace]);

  useEffect(() => {
    const { query, page } = historyRequest;
    let cancelled = false;
    setHistoryLoading(true);
    const timer = window.setTimeout(async () => {
      try {
        const result = await readHistoryPage(query, page, bridge.listConversations);
        if (cancelled) return;
        if (page > 0 && result.conversations.length === 0) {
          // Deleting the last match on a page can remove that page entirely.
          setHistoryRequest({ query, page: page - 1 });
          return;
        }
        setHistory(result);
      } catch (caught) {
        if (!cancelled) setError(errorMessage(caught, "Conversation history could not be refreshed."));
      } finally {
        if (!cancelled) setHistoryLoading(false);
      }
    }, query && page === 0 ? 180 : 0);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [historyRequest]);

  useEffect(() => {
    if (historyList.current) historyList.current.scrollTop = 0;
    setRenamingConversationId(null);
  }, [history?.page, history?.query]);

  useEffect(() => {
    const previous = previousView.current;
    previousView.current = activeView;
    if (activeView !== "chat") {
      setCatalogOpen(false);
      return;
    }
    if (previous === "chat" && !libraryRevision) return;
    let cancelled = false;
    void Promise.all([bridge.listModels(), bridge.listModelFitEstimates().catch(() => [])])
      .then(([availableModels, fits]) => {
        if (cancelled) return;
        setModels(availableModels);
        setModelFits(fits);
      })
      .catch((caught) => {
        if (!cancelled) setError(errorMessage(caught, "The model library could not be refreshed."));
      });
    void bridge.getEngineStatus().then((status) => {
      if (!cancelled) setRuntimeStatus((current) => current === runtimeStatus ? status : current);
    }).catch(() => undefined);
    if (previous === "prompts") {
      void bridge.listPrompts()
        .then(setPrompts)
        .catch((caught) => setError(errorMessage(caught, "The prompt library could not be refreshed.")));
    }
    return () => { cancelled = true; };
  }, [activeView, libraryRevision]);

  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];
    const keep = (unlisten: () => void) => disposed ? unlisten() : unlisteners.push(unlisten);

    void bridge.onEngineStateChanged((status) => {
      setRuntimeStatus(status);
      if (status.lifecycle === "crashed" || status.lifecycle === "recovering") {
        // Preserve a Model Manager selection for manual reload without changing saved settings.
        setPreferredModelId((current) => status.modelId ?? current);
      }
      if (status.lifecycle === "crashed") setError(status.detail);
      if (status.lifecycle === "recovering") setError(null);
    }).then(keep);
    void bridge.onChatToken((batch, sequence) => {
      const previous = tokenSequences.current.get(batch.jobId) ?? 0;
      if (sequence <= previous) return;
      tokenSequences.current.set(batch.jobId, sequence);
      setMessages((current) => current.map((message) => message.id === batch.messageId
        ? {
            ...message,
            content: message.content + batch.text,
            state: ["complete", "cancelled", "error"].includes(message.state) ? message.state : "streaming",
          }
        : message));
    }).then(keep);
    void bridge.onChatStateChanged((event, sequence) => {
      const previous = stateSequences.current.get(event.jobId) ?? 0;
      if (sequence <= previous) return;
      stateSequences.current.set(event.jobId, sequence);
      setMessages((current) => current.map((message) => message.id === event.messageId
        ? { ...message, state: messageState(event.state) }
        : message));
      if (event.state === "failed" && event.error) setError(event.error);
    }).then(keep);
    void bridge.onChatUsage((event, sequence) => {
      const previous = usageSequences.current.get(event.jobId) ?? 0;
      if (sequence <= previous) return;
      usageSequences.current.set(event.jobId, sequence);
      setMessages((current) => current.map((message) => message.id === event.messageId
        ? { ...message, usage: event.usage }
        : message));
    }).then(keep);
    void bridge.onChatContext((event, sequence) => {
      const previous = contextSequences.current.get(event.jobId) ?? 0;
      if (sequence <= previous) return;
      contextSequences.current.set(event.jobId, sequence);
      setMessages((current) => current.map((message) => message.id === event.messageId
        ? { ...message, context: event.context }
        : message));
    }).then(keep);

    return () => {
      disposed = true;
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, []);

  useEffect(() => {
    if (modelOperation !== "load") return;
    const timer = window.setInterval(() => {
      void bridge.getEngineStatus().then(setRuntimeStatus).catch(() => undefined);
    }, 500);
    return () => window.clearInterval(timer);
  }, [modelOperation]);

  useEffect(() => {
    const viewport = messageViewport.current;
    if (viewport && autoScrollToBottom.current) viewport.scrollTop = viewport.scrollHeight;
  }, [messages]);

  const fitsByModelId = useMemo(
    () => new Map(modelFits.map((estimate) => [estimate.modelId, estimate])),
    [modelFits],
  );
  const groups = useMemo(() => groupChatModels(models, modelFits), [modelFits, models]);
  const runtimeActive = isEngineActive(runtimeStatus);
  const selectedModelId = rememberedChatModelId(
    models,
    runtimeActive && !modelOperation && runtimeStatus?.lifecycle !== "stopping" ? runtimeStatus?.modelId ?? null : null,
    preferredModelId,
    conversationModelId,
  );
  const selectedModel = models.find((model) => model.id === selectedModelId) ?? null;
  const selectedModelFit = selectedModelId ? fitsByModelId.get(selectedModelId) ?? null : null;
  const selectedModelBlocked = isModelFitBlocked(selectedModelFit);
  const retry = memoryRetry(selectedModelId, runtimeStatus);
  const activeFit = runtimeActive && runtimeStatus?.modelId === selectedModelId
    && selectedModelFit?.smallerContext?.contextSize === runtimeStatus?.contextSize
    ? selectedModelFit?.smallerContext : null;
  const listedConversation = conversations.find((conversation) => conversation.id === conversationId);
  const activeConversation = listedConversation ?? (openedSummary?.id === conversationId ? openedSummary : null);
  const runtimeIssue = runtimeBlock(runtimeStatus);
  const runtimeAvailable = !runtimeIssue;
  const modelReady = !loading && runtimeAvailable && !modelOperation && !!selectedModel && !modelBlock(selectedModel)
    && isSelectedModelReady(selectedModelId, runtimeStatus);
  const generating = activeJobId !== null;
  const chatMetrics = useMemo(
    () => calculateChatMetrics(
      messages,
      runtimeActive && runtimeStatus?.modelId === selectedModelId ? runtimeStatus?.contextSize ?? null : null,
      selectedPrompt?.estimatedTokens ?? 0,
    ),
    [messages, runtimeActive, runtimeStatus?.modelId, selectedModelId, runtimeStatus?.contextSize, selectedPrompt?.estimatedTokens],
  );
  const latestContext = useMemo(() => {
    const report = [...messages].reverse().find((message) => message.role === "assistant")?.context;
    return report?.contextCapacity === chatMetrics.contextCapacity ? report : null;
  }, [messages, chatMetrics.contextCapacity]);

  async function openConversation(summary: ConversationSummary) {
    if (activeJobId) return;
    if (summary.id === conversationId) {
      setHistoryOpen(false);
      return;
    }
    setLoading(true);
    setError(null);
    try {
      const detail = await bridge.getConversation(summary.id);
      const restoredPrompt = await compileSelection(detail.conversation);
      setOpenedSummary(conversationSummaryFromDetail(detail));
      setConversationId(detail.conversation.id);
      setMessages(localMessagesFromConversation(detail.messages));
      setMaxOutputTokens(conversationMaxOutputTokens(detail.conversation.generationSettings));
      setActiveBranchSourceId(detail.conversation.sourceConversationId);
      setConversationModelId(detail.conversation.modelId);
      setSelectedPrompt(restoredPrompt);
      setInput("");
      setRenamingConversationId(null);
      autoScrollToBottom.current = true;
      writeLastConversationId(detail.conversation.id);
      writeLastPromptId(restoredPrompt?.versionId ?? null);
      setHistoryOpen(false);
    } catch (caught) {
      setError(errorMessage(caught, `${summary.title} could not be opened.`));
    } finally {
      setLoading(false);
    }
  }

  function beginRenameConversation(summary: ConversationSummary) {
    setRenamingConversationId(summary.id);
    setRenameValue(summary.title);
  }

  async function saveConversationTitle(summary: ConversationSummary) {
    const title = renameValue.trim();
    if (!title || title === summary.title) {
      setRenamingConversationId(null);
      return;
    }
    setError(null);
    try {
      await bridge.renameConversation(summary.id, title);
      if (summary.id === conversationId) setOpenedSummary({ ...summary, title });
      setRenamingConversationId(null);
      refreshConversations();
    } catch (caught) {
      setError(errorMessage(caught, "The conversation title could not be updated."));
    }
  }

  async function toggleConversationPinned(summary: ConversationSummary) {
    setError(null);
    try {
      await bridge.setConversationPinned(summary.id, !summary.pinned);
      refreshConversations();
    } catch (caught) {
      setError(errorMessage(caught, "The conversation pin could not be updated."));
    }
  }

  async function deleteConversation(summary: ConversationSummary) {
    if (!(await bridge.confirmDeleteConversation(summary.title))) return;
    setError(null);
    try {
      await bridge.deleteConversation(summary.id);
      if (summary.id === conversationId) {
        setConversationModelId(null);
        setSelectedPrompt(userPromptOnly(selectedPrompt));
        setConversationId(crypto.randomUUID());
        setMessages([]);
        setMaxOutputTokens(1024);
        setActiveBranchSourceId(null);
        setInput("");
        writeLastConversationId(null);
      }
      setRenamingConversationId(null);
      refreshConversations();
    } catch (caught) {
      setError(errorMessage(caught, "The conversation could not be deleted."));
    }
  }

  async function exportConversation(summary: ConversationSummary) {
    setExportingConversationId(summary.id);
    setError(null);
    try {
      const exported = await bridge.exportConversation(summary.id);
      downloadText(exported.fileName, exported.content, exported.mediaType);
    } catch (caught) {
      setError(errorMessage(caught, "The conversation could not be exported."));
    } finally {
      setExportingConversationId(null);
    }
  }

  async function selectModel(value: string) {
    if (value === "catalog") {
      setCatalogOpen(true);
      return;
    }
    if (value === "manage") {
      setActiveView("models");
      return;
    }
    setError(null);
    if (value === "none") {
      if (conversationModelId) {
        if (!(await bridge.confirmModelConversationChange("no model selected"))) return;
        await newConversation();
      }
      setPreferredModelId(null);
      void persistLastModelId(null);
      if (runtimeStatus?.sessionId && isEngineActive(runtimeStatus)) await stopModel();
      return;
    }
    const model = models.find((candidate) => candidate.id === value && !modelBlock(candidate));
    if (!model) return;
    const estimate = fitsByModelId.get(model.id);
    if (isModelFitBlocked(estimate)) {
      setError(`${model.displayName} is currently over the conservative CPU memory budget. Free RAM or choose a smaller model.`);
      return;
    }
    if (conversationModelId && conversationModelId !== model.id) {
      const confirmed = await bridge.confirmModelConversationChange(model.displayName);
      if (!confirmed) return;
      await newConversation();
    }
    setPreferredModelId(model.id);
    void persistLastModelId(model.id);
    await loadModel(model);
  }

  async function selectPrompt(value: string) {
    if (value === "manage") {
      setActiveView("prompts");
      return;
    }
    const promptVersionId = value === "none" ? null : value;
    if ((selectedPrompt?.versionId ?? null) === promptVersionId) return;
    setLoading(true);
    setError(null);
    try {
      await applyPrompt(await compileSelection({ ...promptIds(selectedPrompt), promptVersionId }));
    } catch (caught) {
      setError(errorMessage(caught, "The selected prompt version could not be compiled."));
    } finally {
      setLoading(false);
    }
  }

  async function applyPrompt(binding: CompiledPrompt | null) {
    if (messages.length || conversationModelId) {
      if (!await bridge.confirmPromptConversationChange(binding ? promptLabel(binding) : "no custom prompt")) return;
      await newConversation();
    }
    setSelectedPrompt(binding);
    writeLastPromptId(binding?.versionId ?? null);
    setInspectingPrompt(false);
    setError(null);
  }

  async function loadModel(model: ModelRecord, retrySessionId?: string) {
    setError(null);
    const issue = modelBlock(model) ?? runtimeIssue;
    if (issue) {
      setError(issue);
      return;
    }
    if (!retrySessionId && isModelFitBlocked(fitsByModelId.get(model.id))) {
      setError(`${model.displayName} is currently over the conservative CPU memory budget. Free RAM or choose a smaller model.`);
      return;
    }
    setModelOperation("load");
    try {
      if (retrySessionId) {
        // Never stop a newer session or downgrade a stale retry to a normal load.
        setRuntimeStatus(await bridge.startEngine(model.id, retrySessionId));
        return;
      }
      let status = await bridge.getEngineStatus();
      setRuntimeStatus(status);
      if (status.lifecycle === "ready" && status.modelId === model.id) return;
      if (status.sessionId && isEngineActive(status)) {
        status = await bridge.stopEngine(status.sessionId);
        setRuntimeStatus(status);
      }
      status = await bridge.startEngine(model.id);
      setRuntimeStatus(status);
    } catch (caught) {
      try {
        setRuntimeStatus(await bridge.getEngineStatus());
      } catch {
        // Preserve the original loading error when status refresh also fails.
      }
      setError(errorMessage(caught, `${model.displayName} could not be loaded.`));
    } finally {
      void bridge.listModels().then(setModels).catch(() => undefined);
      setModelOperation(null);
    }
  }

  async function stopModel() {
    if (!runtimeStatus?.sessionId) return;
    setError(null);
    setModelOperation("stop");
    try {
      setRuntimeStatus(await bridge.stopEngine(runtimeStatus.sessionId));
    } catch (caught) {
      setError(errorMessage(caught, "The loaded model could not be stopped."));
    } finally {
      setModelOperation(null);
    }
  }

  async function generateMessage(
    content: string,
    targetConversationId: string,
    targetMessages: LocalMessage[],
    targetMaxOutputTokens: number,
  ) {
    if (!content || !modelReady || !runtimeStatus?.sessionId || activeJobId) return;
    setError(null);
    const jobId = crypto.randomUUID();
    const assistantMessageId = crypto.randomUUID();
    const userMessage: LocalMessage = {
      id: crypto.randomUUID(),
      role: "user",
      content,
      state: "complete",
      usage: null,
      context: null,
      terminalReason: null,
    };
    const assistantMessage: LocalMessage = {
      id: assistantMessageId,
      role: "assistant",
      content: "",
      state: "pending",
      usage: null,
      context: null,
      terminalReason: null,
    };
    const history = generationHistory(targetMessages);
    const requestMessages = chatMessagesWithSystemPrompt(selectedPrompt?.content ?? null, history, content);
    autoScrollToBottom.current = true;
    setConversationId(targetConversationId);
    setConversationModelId(selectedModelId);
    setMessages([...targetMessages, userMessage, assistantMessage]);
    setMaxOutputTokens(targetMaxOutputTokens);
    setInput("");
    setActiveJobId(jobId);
    writeLastConversationId(targetConversationId);
    tokenSequences.current.delete(jobId);
    stateSequences.current.delete(jobId);
    usageSequences.current.delete(jobId);
    contextSequences.current.delete(jobId);
    try {
      const result = await bridge.startChatGeneration({
        jobId,
        conversationId: targetConversationId,
        userMessageId: userMessage.id,
        messageId: assistantMessageId,
        sessionId: runtimeStatus.sessionId,
        ...promptIds(selectedPrompt),
        messages: requestMessages,
        maxOutputTokens: targetMaxOutputTokens,
      });
      setMessages((current) => current.map((message) => message.id === assistantMessageId
        ? {
            ...message,
            state: messageState(result.state),
            usage: result.usage ?? message.usage,
            context: result.context,
          }
        : message));
    } catch (caught) {
      setMessages((current) => current.map((message) => message.id === assistantMessageId
        ? { ...message, state: "error" }
        : message));
      setError(errorMessage(caught, "The local model could not generate a response."));
    } finally {
      setActiveJobId(null);
      void bridge.getEngineStatus().then(setRuntimeStatus).catch(() => undefined);
      refreshConversations();
    }
  }

  async function sendMessage() {
    const content = input.trim();
    if (!content || generating) return;
    await generateMessage(content, conversationId, messages, maxOutputTokens);
  }

  function activateBranchedConversation(detail: ConversationDetail): LocalMessage[] {
    const branchedMessages = localMessagesFromConversation(detail.messages);
    const branchMaxOutputTokens = conversationMaxOutputTokens(detail.conversation.generationSettings);
    setConversationId(detail.conversation.id);
    setMessages(branchedMessages);
    setMaxOutputTokens(branchMaxOutputTokens);
    setActiveBranchSourceId(detail.conversation.sourceConversationId);
    setConversationModelId(detail.conversation.modelId);
    setInput("");
    setRenamingConversationId(null);
    setHistoryOpen(false);
    autoScrollToBottom.current = true;
    writeLastConversationId(detail.conversation.id);
    writeLastPromptId(detail.conversation.promptVersionId);
    setOpenedSummary(conversationSummaryFromDetail(detail));
    return branchedMessages;
  }

  async function branchFromMessage(messageId: string) {
    if (generating || messageOperation) return;
    setMessageOperation({ messageId, kind: "branch" });
    setError(null);
    try {
      const detail = await bridge.branchConversation(conversationId, crypto.randomUUID(), messageId);
      activateBranchedConversation(detail);
      refreshConversations();
    } catch (caught) {
      setError(errorMessage(caught, "The conversation branch could not be created."));
    } finally {
      setMessageOperation(null);
    }
  }

  async function retryAssistantMessage(messageId: string) {
    if (generating || messageOperation || !modelReady) return;
    const plan = retryPlan(messages, messageId);
    if (!plan) {
      setError("The user turn for this response could not be found.");
      return;
    }
    setMessageOperation({ messageId, kind: "retry" });
    setError(null);
    try {
      const detail = await bridge.branchConversation(
        conversationId,
        crypto.randomUUID(),
        plan.branchThroughMessageId,
      );
      const branchedMessages = activateBranchedConversation(detail);
      await generateMessage(
        plan.content,
        detail.conversation.id,
        branchedMessages,
        conversationMaxOutputTokens(detail.conversation.generationSettings),
      );
    } catch (caught) {
      setError(errorMessage(caught, "The response could not be retried in a new branch."));
    } finally {
      setMessageOperation(null);
    }
  }

  async function cancelGeneration() {
    if (!activeJobId) return;
    try {
      await bridge.cancelChatGeneration(activeJobId);
    } catch (caught) {
      setError(errorMessage(caught, "Generation could not be stopped."));
    }
  }

  async function newConversation() {
    if (activeJobId) await cancelGeneration();
    setSelectedPrompt(userPromptOnly(selectedPrompt));
    setConversationModelId(null);
    setConversationId(crypto.randomUUID());
    autoScrollToBottom.current = true;
    setMessages([]);
    setMaxOutputTokens(1024);
    setActiveBranchSourceId(null);
    setInput("");
    setError(null);
    setRenamingConversationId(null);
    writeLastConversationId(null);
    setHistoryOpen(false);
  }

  function handleComposerKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      void sendMessage();
    }
  }

  function handleMessageScroll() {
    const viewport = messageViewport.current;
    if (!viewport) return;
    const distanceFromBottom = viewport.scrollHeight - viewport.scrollTop - viewport.clientHeight;
    autoScrollToBottom.current = distanceFromBottom <= AUTO_SCROLL_THRESHOLD_PX;
  }

  const selectionIssue = selectedModel ? modelBlock(selectedModel) : selectedModelId ? "File missing" : null;
  const recovering = runtimeStatus?.lifecycle === "recovering";
  const lastLoad = lastLoadLabel(selectedModel?.lastCpuLoadMs ?? null);
  const statusCopy = selectionIssue ?? runtimeIssue ?? chatStatus(runtimeStatus, selectedModel);
  const loadBlock = selectionIssue ?? runtimeIssue ?? (selectedModelBlocked ? "Memory budget exceeded" : null);
  const loadButton = selectedModel && !modelReady && !generating && (
    <div className="chat-load-actions">
      {retry && !selectionIssue && !runtimeIssue && <MemoryRetryButton
        contextSize={retry.contextSize}
        disabled={loading || modelOperation !== null}
        onClick={() => void loadModel(selectedModel, retry.sessionId)}
      />}
      <button
        className="primary-button"
        disabled={recovering || modelOperation !== null || !!loadBlock}
        onClick={() => void loadModel(selectedModel)}
        title={selectedModelBlocked ? selectedModelFit?.reason : loadBlock ?? lastLoad ?? "Load model"}
        type="button"
      >
        {recovering || modelOperation === "load" ? <LoaderCircle className="spin" size={16} /> : <Sparkles size={16} />}
        {recovering ? "Recovering" : loadBlock ?? "Load model"}
      </button>
    </div>
  );
  const composerPlaceholder = modelReady
    ? `Message ${selectedModel?.displayName ?? "local model"}`
    : recovering ? "Reloading after an unexpected exit. Messages will not be resent."
    : modelOperation === "load"
      ? `Loading ${selectedModel?.displayName ?? "model"}...`
      : "Select and load a model to begin";

  return <div className="chat-layout">
    {catalogOpen && activeView === "chat" && <ChatCatalog
      models={models}
      runtimeIssue={runtimeIssue}
      fits={fitsByModelId}
      busy={loading || modelOperation !== null || generating || recovering}
      onClose={() => setCatalogOpen(false)}
      onSelect={(id) => { setCatalogOpen(false); void selectModel(id); }}
    />}
    {inspectingPrompt && <PromptInspector selected={selectedPrompt} prompts={prompts}
      onClose={() => setInspectingPrompt(false)} onApply={applyPrompt} />}
    <aside className={`conversation-rail ${historyOpen ? "open" : ""}`}>
      <button className="new-chat-button" disabled={loading} onClick={() => void newConversation()} type="button"><Plus size={17} /> New conversation</button>
      <div className="rail-search"><Search size={15} /><input aria-label="Search conversations" maxLength={200} onChange={(event) => setHistoryRequest({ query: event.target.value, page: 0 })} placeholder="Search conversations" value={conversationSearch} /></div>
      <div className="conversation-list" ref={historyList} aria-busy={historyLoading}>
        {messages.length > 0 && !listedConversation && !conversationSearch && <div className="conversation-entry active transient">
          <button className="conversation-item active" onClick={() => setHistoryOpen(false)} type="button"><span>{activeConversation?.title ?? "Current conversation"}</span><small>{selectedModel?.displayName ?? activeConversation?.modelName ?? "Local chat"}{selectedPrompt ? ` / ${promptLabel(selectedPrompt)}` : ""}</small></button>
        </div>}
        {conversations.map((summary) => <div className={`conversation-entry ${summary.id === conversationId ? "active" : ""}`} key={summary.id}>
          {renamingConversationId === summary.id
            ? <div className="conversation-rename">
                <input
                  aria-label="Conversation title"
                  autoFocus
                  maxLength={120}
                  onChange={(event) => setRenameValue(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") void saveConversationTitle(summary);
                    if (event.key === "Escape") setRenamingConversationId(null);
                  }}
                  value={renameValue}
                />
                <button aria-label="Save title" className="conversation-action" disabled={!renameValue.trim()} onClick={() => void saveConversationTitle(summary)} title="Save title" type="button"><Check size={13} /></button>
                <button aria-label="Cancel rename" className="conversation-action" onClick={() => setRenamingConversationId(null)} title="Cancel rename" type="button"><X size={13} /></button>
              </div>
            : <>
                <button className={`conversation-item ${summary.id === conversationId ? "active" : ""}`} disabled={loading || generating} onClick={() => void openConversation(summary)} type="button">
                  <span>{summary.title}</span>
                  <small>{summary.sourceConversationId ? "Branch / " : ""}{summary.modelName} / {summary.messageCount.toLocaleString()} messages</small>
                </button>
                <div className="conversation-actions">
                  <button aria-label={summary.pinned ? "Unpin conversation" : "Pin conversation"} className="conversation-action" disabled={generating && summary.id === conversationId} onClick={() => void toggleConversationPinned(summary)} title={summary.pinned ? "Unpin conversation" : "Pin conversation"} type="button">{summary.pinned ? <PinOff size={13} /> : <Pin size={13} />}</button>
                  <button aria-label="Rename conversation" className="conversation-action" disabled={generating && summary.id === conversationId} onClick={() => beginRenameConversation(summary)} title="Rename conversation" type="button"><Pencil size={13} /></button>
                  <button aria-label="Export conversation" className="conversation-action" disabled={exportingConversationId !== null} onClick={() => void exportConversation(summary)} title="Export Markdown" type="button">{exportingConversationId === summary.id ? <LoaderCircle className="spin" size={13} /> : <Download size={13} />}</button>
                  <button aria-label="Delete conversation" className="conversation-action danger" disabled={generating && summary.id === conversationId} onClick={() => void deleteConversation(summary)} title="Delete conversation" type="button"><Trash2 size={13} /></button>
                </div>
              </>}
        </div>)}
        {historyLoading && conversations.length === 0
          ? <div className="conversation-empty"><LoaderCircle className="spin" size={15} /> Loading history</div>
          : !historyLoading && conversations.length === 0 && (conversationSearch || messages.length === 0)
            ? <div className="conversation-empty">{conversationSearch ? "No matching conversations" : "No conversations yet"}</div>
            : null}
      </div>
      {history?.query === conversationSearch && (history.page > 0 || history.hasNext) &&
        <nav className="history-pages" aria-label="Conversation pages">
          <button className="conversation-action" type="button" title="Previous page" aria-label="Previous page"
            disabled={historyLoading || history.page === 0}
            onClick={() => setHistoryRequest({ query: conversationSearch, page: history.page - 1 })}>
            <ChevronLeft size={16} />
          </button>
          <span aria-live="polite">Page {history.page + 1}</span>
          <button className="conversation-action" type="button" title="Next page" aria-label="Next page"
            disabled={historyLoading || !history.hasNext}
            onClick={() => setHistoryRequest({ query: conversationSearch, page: history.page + 1 })}>
            <ChevronRight size={16} />
          </button>
        </nav>}
    </aside>
    {historyOpen && <button aria-label="Close conversation history" className="conversation-backdrop" onClick={() => setHistoryOpen(false)} type="button" />}
    <div className="chat-workspace">
      <div className="chat-controls">
        <button aria-label="Conversation history" className="icon-button history-toggle" onClick={() => setHistoryOpen((current) => !current)} title="Conversation history" type="button"><PanelLeft size={17} /></button>
        <label>Model<select
          aria-label="Chat model"
          disabled={loading || modelOperation !== null || generating || recovering}
          onChange={(event) => void selectModel(event.target.value)}
          value={selectedModelId ?? "none"}
        >
          <option value="none">No model selected</option>
          {selectedModelId && !models.some((model) => model.id === selectedModelId)
            && <option disabled value={selectedModelId}>{activeConversation?.modelName ?? "Saved model"} - unavailable</option>}
          {runtimeIssue && groups.verified.length > 0 && <optgroup label={runtimeIssue}>
            {groups.verified.map((model) => <option disabled key={model.id} value={model.id}>{chatModelLabel(model, fitsByModelId.get(model.id))}</option>)}
          </optgroup>}
          {runtimeAvailable && groups.recommended.length > 0 && <optgroup label="Recommended">
            {groups.recommended.map((model) => <option key={model.id} value={model.id}>{chatModelLabel(model, fitsByModelId.get(model.id))}</option>)}
          </optgroup>}
          {runtimeAvailable && groups.tight.length > 0 && <optgroup label="Tight or unconfirmed">
            {groups.tight.map((model) => <option key={model.id} value={model.id}>{chatModelLabel(model, fitsByModelId.get(model.id))}</option>)}
          </optgroup>}
          {runtimeAvailable && groups.notRecommended.length > 0 && <optgroup label="Not recommended">
            {groups.notRecommended.map((model) => <option disabled key={model.id} value={model.id}>{chatModelLabel(model, fitsByModelId.get(model.id))}</option>)}
          </optgroup>}
          {groups.unavailable.length > 0 && <optgroup label="Unavailable">
            {groups.unavailable.map((model) => <option disabled key={model.id} value={model.id}>{model.displayName} - {modelBlock(model)}</option>)}
          </optgroup>}
          <option value="catalog">Browse model catalog...</option>
          <option value="manage">Manage models...</option>
        </select></label>
        <label>System prompt<select
          aria-label="System prompt"
          disabled={loading || generating || !!messageOperation}
          onChange={(event) => void selectPrompt(event.target.value)}
          value={selectedPrompt?.versionId ?? "none"}
        >
          <option value="none">{selectedPrompt && !userLayer ? "No base prompt" : "No custom prompt"}</option>
          {userLayer && !prompts.some((prompt) => prompt.latestVersionId === userLayer.versionId)
            && <option value={userLayer.versionId}>{userLayer.name} / v{userLayer.version} (bound)</option>}
          {prompts.map((prompt) => <option key={prompt.latestVersionId} value={prompt.latestVersionId}>{prompt.pinned ? "Pinned - " : ""}{prompt.stableName} / v{prompt.latestVersion}</option>)}
          <option value="manage">Manage prompt library...</option>
        </select></label>
        <button className="icon-button layer-toggle" type="button" aria-label="Compiled prompt"
          title="Inspect and edit prompt layers" disabled={loading || generating || !!messageOperation}
          onClick={() => setInspectingPrompt(true)}>
          <Layers3 size={16} />{selectedPrompt && <small>{selectedPrompt.layers.length}</small>}
        </button>
        {selectedModelFit && <div
          className={`chat-model-fit ${activeFit?.fit ?? selectedModelFit.fit}`}
          title={modelFitTitle(selectedModelFit)}
        >
          <MemoryStick size={14} />
          <span><strong>{activeFit ? `${activeFit.contextSize.toLocaleString()} tokens` : fitLabel(selectedModelFit.fit)}</strong><small>{formatBytes((activeFit ?? selectedModelFit).estimatedRamBytes)} RAM</small></span>
        </div>}
        <div className={`chat-runtime-state ${runtimeStatus?.lifecycle ?? "installed"}`} title={recovering || runtimeStatus?.lifecycle === "crashed" ? runtimeStatus.detail : lastLoad ?? statusCopy}>
          {recovering || modelOperation === "load" || loading ? <LoaderCircle className="spin" size={14} /> : <span />}
          <small>{modelOperation === "load" && lastLoad ? lastLoad : statusCopy}</small>
        </div>
        {activeJobId
          ? <button className="icon-button danger-action" onClick={() => void cancelGeneration()} title="Stop generation" type="button"><Square size={15} /></button>
          : runtimeStatus?.sessionId && isEngineActive(runtimeStatus)
            ? <button className="icon-button danger-action" disabled={modelOperation === "stop"} onClick={() => void stopModel()} title={recovering ? "Cancel recovery" : modelOperation === "load" ? "Cancel model loading" : "Unload model"} type="button">{modelOperation === "stop" ? <LoaderCircle className="spin" size={16} /> : <Square size={15} />}</button>
            : <button className="icon-button" title="Generation settings" type="button"><SlidersHorizontal size={18} /></button>}
      </div>

      <div className="chat-stage">
      {error && <div className="error-banner chat-error"><AlertTriangle size={17} /><span>{error}</span><button aria-label="Dismiss error" onClick={() => setError(null)} type="button"><X size={15} /></button></div>}

      {messages.length === 0 ? <div className="chat-empty">
        <div className="brand-orbit"><Sparkles size={26} /></div>
        <h2>{modelReady ? "Ready for local chat" : "Start a local conversation"}</h2>
        <p>{modelReady
          ? `${selectedModel?.displayName ?? "Your model"} is loaded and ready.`
          : selectionIssue
            ? `${selectionIssue}. Check the original model in Model Manager.`
          : runtimeIssue && models.length > 0
            ? `${runtimeIssue} in Model Manager.`
            : selectedModelBlocked
            ? selectedModelFit?.reason ?? "This model exceeds the current CPU memory budget."
            : selectedModel
              ? modelAdvisory(selectedModel) ?? `${selectedModel.displayName} is selected but not loaded.`
            : "Select an installed GGUF model and a system prompt. Messages stay on this device."}</p>
        {loadButton}
        {lastLoad && !loadBlock && <small className="chat-load-time">{lastLoad}</small>}
        {!selectedModel && <button className="secondary-button" onClick={() => setCatalogOpen(true)} type="button"><Download size={16} /> Find a model</button>}
      </div> : <div aria-live="polite" className={`message-viewport ${error ? "has-error" : ""}`} onScroll={handleMessageScroll} ref={messageViewport}>
        {messages.map((message) => <article className={`chat-message ${message.role}`} key={message.id}>
          <div className="message-avatar">{message.role === "user" ? <User size={15} /> : <Bot size={15} />}</div>
          <div className="message-body">
            <header><strong>{message.role === "user" ? "You" : selectedModel?.displayName ?? activeConversation?.modelName ?? "Assistant"}</strong></header>
            {message.content && <div className="message-content">{message.content}</div>}
            {!message.content && message.state === "complete" && <div className="message-terminal error">No response text was returned</div>}
            {!message.content && (message.state === "pending" || message.state === "streaming") &&
              <div className="message-pending"><LoaderCircle className="spin" size={14} /> Thinking locally</div>}
            {message.state === "cancelled" && <div className="message-terminal">Generation stopped</div>}
            {message.state === "error" && <div className="message-terminal error">Generation failed</div>}
            {message.state === "interrupted" && <div className="message-terminal error">
              {message.content ? "Generation interrupted. Partial reply recovered." : "Generation interrupted before any text was saved."}
            </div>}
            {message.state !== "pending" && message.state !== "streaming" && <footer className="message-footer">
              {(message.usage || message.context?.omittedHistoryMessages) && <div className="message-usage">
                {message.usage && <>
                  <span>{message.usage.outputTokens.toLocaleString()} output</span>
                  <span>{message.usage.promptTokens.toLocaleString()} prompt</span>
                  <span>{message.usage.tokensPerSecond > 0 ? `${message.usage.tokensPerSecond.toFixed(1)} tok/s` : "Speed unavailable"}</span>
                </>}
                {!!message.context?.omittedHistoryMessages && <span title="Older messages remain in history but were outside this inference window">
                  {message.context.omittedHistoryMessages.toLocaleString()} history omitted
                </span>}
              </div>}
              <div aria-label="Message actions" className="message-actions">
                <button
                  aria-label="Branch conversation from this message"
                  className="message-action"
                  disabled={generating || messageOperation !== null}
                  onClick={() => void branchFromMessage(message.id)}
                  title="Branch from here"
                  type="button"
                >{messageOperation?.messageId === message.id && messageOperation.kind === "branch" ? <LoaderCircle className="spin" size={13} /> : <GitBranch size={13} />}</button>
                {message.role === "assistant" && <button
                  aria-label="Retry response in a new branch"
                  className="message-action"
                  disabled={generating || messageOperation !== null || !modelReady}
                  onClick={() => void retryAssistantMessage(message.id)}
                  title={modelReady ? "Retry in new branch" : "Load this conversation's model to retry"}
                  type="button"
                >{messageOperation?.messageId === message.id && messageOperation.kind === "retry" ? <LoaderCircle className="spin" size={13} /> : <RotateCcw size={13} />}</button>}
              </div>
            </footer>}
          </div>
        </article>)}
      </div>}
      </div>

      <div aria-label="Live conversation metrics" className="chat-status-strip">
        <div className="context-status" title="Current conversation tokens and loaded context capacity">
          <Gauge size={13} />
          <span>Context</span>
          <strong>{tokenMetric(chatMetrics.contextTokens, chatMetrics.contextApproximate)} / {tokenMetric(chatMetrics.contextCapacity)}</strong>
          <progress
            aria-label="Context window usage"
            max={chatMetrics.contextCapacity ?? 1}
            value={Math.min(chatMetrics.contextTokens ?? 0, chatMetrics.contextCapacity ?? 1)}
          />
          <small>{chatMetrics.contextPercent === null ? "--" : `${chatMetrics.contextPercent}%`}</small>
        </div>
        <div className="context-window-route" title={latestContext
          ? `Exact model-tokenized rolling window: ${latestContext.retainedHistoryMessages} history messages retained, ${latestContext.omittedHistoryMessages} omitted, ${latestContext.reservedOutputTokens} output tokens reserved`
          : "Newest complete turns are retained when the loaded model context fills"}>
          <Layers3 size={13} />
          <span>Window</span>
          <strong>{latestContext
            ? `${latestContext.retainedHistoryMessages} kept / ${latestContext.omittedHistoryMessages} omitted`
            : "Rolling"}</strong>
        </div>
        <div title="Current generation state"><Activity size={13} /><span>{generating ? "Generating" : modelOperation === "load" ? "Loading" : modelReady ? "Ready" : "Idle"}</span></div>
        <div title="Tokens in the latest response"><span>Output</span><strong>{tokenMetric(chatMetrics.outputTokens, chatMetrics.outputApproximate)}</strong></div>
        {activeBranchSourceId && <div title="This conversation is an independent durable branch"><GitBranch size={13} /><span>Branch</span></div>}
        <div className="prompt-route" title={selectedPrompt?.layers.map((layer) => `${layer.kind}: ${layer.name} v${layer.version}`).join("\n") ?? "No system message"}><FileText size={13} /><span>Prompt</span><strong>{promptLabel(selectedPrompt)}</strong></div>
        <div className="speed-status" title="Latest measured generation speed"><span>Speed</span><strong>{chatMetrics.tokensPerSecond && chatMetrics.tokensPerSecond > 0 ? `${chatMetrics.tokensPerSecond.toFixed(1)} tok/s` : "--"}</strong></div>
        <div className="runtime-route" title="Active inference route and backend build"><Cpu size={13} /><span>{runtimeActive ? `CPU / ${runtimeStatus?.backendVersion ?? "llama.cpp"}` : "CPU / offline"}</span></div>
      </div>

      <div className="composer">
        <textarea
          aria-label="Message"
          disabled={!modelReady || generating}
          maxLength={256 * 1024}
          onChange={(event) => setInput(event.target.value)}
          onKeyDown={handleComposerKeyDown}
          placeholder={composerPlaceholder}
          value={input}
        />
        <div className="composer-actions">
          <button className="icon-button" disabled title="Attach image" type="button"><ImagePlus size={18} /></button>
          {messages.length > 0 && loadButton ? loadButton : generating
            ? <button className="send-button stop" onClick={() => void cancelGeneration()} title="Stop generation" type="button"><Square size={15} /></button>
            : <button className="send-button" disabled={!modelReady || !input.trim()} onClick={() => void sendMessage()} title="Send message" type="button"><ArrowUp size={18} /></button>}
        </div>
      </div>
    </div>
  </div>;
}

function conversationSummaryFromDetail(detail: ConversationDetail): ConversationSummary {
  const conversation = detail.conversation;
  return {
    id: conversation.id,
    title: conversation.title,
    modelId: conversation.modelId,
    modelName: conversation.modelName,
    promptVersionId: conversation.promptVersionId,
    promptName: conversation.promptName,
    promptVersion: conversation.promptVersion,
    contextStrategy: conversation.contextStrategy,
    pinned: conversation.pinned,
    messageCount: detail.messages.length,
    sourceConversationId: conversation.sourceConversationId,
    branchMessageId: conversation.branchMessageId,
    createdAt: conversation.createdAt,
    updatedAt: conversation.updatedAt,
  };
}

function chatStatus(status: EngineRuntimeStatus | null, model: ModelRecord | null): string {
  if (!status) return "Reading runtime";
  if (!model) return status.lifecycle === "notInstalled" ? "Runtime unavailable" : "Select a model";
  if (status.modelId !== model.id || ["installed", "stopped"].includes(status.lifecycle)) return "Selected, not loaded";
  return {
    notInstalled: "Runtime unavailable",
    installed: "Selected, not loaded",
    starting: "Starting runtime",
    loadingModel: "Loading model",
    ready: "Ready on CPU",
    busy: "Generating locally",
    stopping: "Stopping runtime",
    stopped: "Selected, not loaded",
    crashed: "Runtime crashed",
    recovering: "Recovering runtime",
    error: "Runtime error",
  }[status.lifecycle];
}

function messageState(state: ChatGenerationState): LocalMessageState {
  const states: Record<ChatGenerationState, LocalMessageState> = {
    started: "streaming",
    completed: "complete",
    cancelled: "cancelled",
    failed: "error",
  };
  return states[state];
}

function tokenMetric(value: number | null, approximate = false): string {
  if (value === null) return "--";
  return `${approximate ? "~" : ""}${value.toLocaleString()}`;
}

async function persistLastModelId(modelId: string | null): Promise<void> {
  try {
    await bridge.updateSettings({ lastModelId: modelId });
    clearLegacyModelPreference();
  } catch {
    // Preference persistence must not block local inference.
  }
}

async function compileSelection(ids: PromptVersionIds): Promise<CompiledPrompt | null> {
  if (!ids.promptVersionId && !ids.projectVersionId && !ids.memoryVersionId) return null;
  return bridge.compilePrompt(ids);
}

function readLastConversationId(): string | null {
  try {
    return window.localStorage.getItem(LAST_CONVERSATION_KEY);
  } catch {
    return null;
  }
}

function writeLastConversationId(conversationId: string | null) {
  try {
    if (conversationId) window.localStorage.setItem(LAST_CONVERSATION_KEY, conversationId);
    else window.localStorage.removeItem(LAST_CONVERSATION_KEY);
  } catch {
    // A blocked renderer storage preference must not affect durable conversation storage.
  }
}

function readLastPromptId(): string | null {
  try {
    return window.localStorage.getItem(LAST_PROMPT_KEY);
  } catch {
    return null;
  }
}

function writeLastPromptId(versionId: string | null) {
  try {
    if (versionId) window.localStorage.setItem(LAST_PROMPT_KEY, versionId);
    else window.localStorage.removeItem(LAST_PROMPT_KEY);
  } catch {
    // A blocked renderer storage preference must not change conversation behavior.
  }
}

function downloadText(fileName: string, content: string, mediaType: string) {
  const url = URL.createObjectURL(new Blob([content], { type: mediaType }));
  const link = window.document.createElement("a");
  link.href = url;
  link.download = fileName;
  link.click();
  window.setTimeout(() => URL.revokeObjectURL(url), 0);
}

function errorMessage(caught: unknown, fallback: string): string {
  if (typeof caught === "string") return caught;
  if (caught && typeof caught === "object" && "message" in caught && typeof caught.message === "string") return caught.message;
  return fallback;
}
