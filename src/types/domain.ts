export type NavigationId =
  | "chat"
  | "images"
  | "speech"
  | "tts"
  | "models"
  | "prompts"
  | "gallery"
  | "hardware"
  | "downloads"
  | "settings"
  | "logs";

export type CapabilityStatus = "available" | "unavailable" | "unknown" | "experimental";

export interface Capability {
  id: string;
  label: string;
  status: CapabilityStatus;
  evidence: string;
}

export interface DeviceInfo {
  id: string;
  kind: "cpu" | "gpu" | "igpu" | "npu";
  name: string;
  vendor: string;
  memoryTotalBytes: number | null;
  memoryAvailableBytes: number | null;
  utilizationPercent: number | null;
  temperatureCelsius: number | null;
}

export interface HardwareSnapshot {
  capturedAt: string;
  source: "native" | "demo";
  cpu: {
    name: string;
    physicalCores: number | null;
    logicalCores: number;
    utilizationPercent: number | null;
  };
  memory: { totalBytes: number; availableBytes: number };
  devices: DeviceInfo[];
  capabilities: Capability[];
  warnings: string[];
}

export type Theme = "dark" | "light" | "system";
export type PerformanceProfile = "maximum" | "balanced" | "low_power" | "quiet" | "manual";

export interface AppSettings {
  theme: Theme;
  performanceProfile: PerformanceProfile;
  keepModelsLoaded: boolean;
  idleUnloadMinutes: number;
  internetAccess: boolean;
  webSearch: boolean;
  apiEnabled: boolean;
  apiPort: number;
  lanAccess: boolean;
  lastModelId: string | null;
}

export interface AppSnapshot {
  version: string;
  databaseReady: boolean;
  firstRunComplete: boolean;
  runningEngines: number;
  activeJobs: number;
}

export interface IpcError {
  code: string;
  message: string;
  suggestion?: string;
}

export type ModelVerificationState = "metadata_pending" | "ready" | "invalid" | "missing";

export interface ImageCheckpoint {
  id: string;
  displayName: string;
  path: string;
  sizeBytes: number;
  sha256: string | null;
  family: string;
  tensorCount: number;
  verificationState: ModelVerificationState;
  verificationError: string | null;
}

export interface VulkanDevice {
  index: number;
  name: string;
}

export interface DetectedVulkanDevice extends VulkanDevice {
  vram?: { totalBytes: number; freeBytes: number };
}

export interface ImageVram {
  totalBytes: number;
  freeAtLaunchBytes: number;
  lowestFreeBytes: number | null;
  samples: number;
}

export interface ImageVramEstimate {
  storedTotalBytes: number;
  fp32TotalBytes: number;
  reserveBytes: number;
}

export interface ImageRamPlan {
  family: "SD 1.x" | "SDXL base";
  weightBytes: number;
  activationBytes: number;
  workspaceBytes: number;
  reservedRamBytes: number;
  availableRamBytes: number;
  usableRamBytes: number;
}

export interface ImageMemory {
  estimatedRamBytes: number;
  peakWorkingSetBytes: number | null;
  ramAtLaunch?: ImageRamPlan;
  vramEstimate?: ImageVramEstimate;
  vram?: ImageVram;
}

export interface ImageJob {
  id: string;
  modelId: string;
  vulkanDevice: VulkanDevice | null;
  phase: "preparing" | "running" | "cancelling" | "saving" | "completed" | "cancelled" | "failed";
  elapsedSeconds: number;
  sampling: { completed: number; total: number; etaSeconds: number | null } | null;
  memory: ImageMemory | null;
  seed: number;
  path: string | null;
  error: string | null;
}

export interface ImageRequest {
  modelId: string;
  vulkanDevice: VulkanDevice | null;
  prompt: string;
  negativePrompt: string;
  width: number;
  height: number;
  steps: number;
  cfgScale: number;
  seed: number | null;
}

export interface ImageParameters extends Omit<ImageRequest, "prompt" | "negativePrompt" | "seed" | "vulkanDevice"> {
  vulkanDevice?: VulkanDevice;
  memory?: ImageMemory;
  modelName: string;
  packageId: string;
  sampler: string;
  backend: "cpu" | "vulkan";
  seed: number;
}

export interface ImageOutput {
  id: string;
  createdAt: string;
  path: string | null;
  parameters: ImageParameters | null;
}

export interface ImagePage {
  items: ImageOutput[];
  total: number;
  page: number;
  pageCount: number;
}

export interface ImagePreflight extends ImageRamPlan {
  fit: ModelFitLabel;
  confidence: "low";
  vramEstimate?: ImageVramEstimate;
  smallerSize?: { width: number; height: number; estimatedRamBytes: number };
  estimatedRamBytes: number;
}

export interface GgufMetadata {
  version: number;
  tensorCount: number;
  metadataCount: number;
  architecture: string | null;
  name: string | null;
  fileType: number | null;
  quantization: string | null;
  parameterCount: number | null;
  contextLength: number | null;
  embeddingLength: number | null;
  layerCount: number | null;
  hasChatTemplate: boolean;
  metadataBytes: number;
  metadataPreview: Record<string, unknown>;
}

export interface ModelRecord {
  lastCpuLoadMs: number | null;
  chatRole: "unconfirmed" | "projector" | "adapter" | "vision";
  id: string;
  kind: string;
  displayName: string;
  family: string | null;
  format: string;
  path: string;
  sizeBytes: number;
  sha256: string | null;
  verificationState: ModelVerificationState;
  verificationError: string | null;
  ggufMetadata: GgufMetadata | null;
  modifiedAtUnixMs: number;
  importedAt: string;
  lastVerifiedAt: string | null;
}

export type ModelFitLabel = "excellent" | "good" | "tight" | "not_recommended";
export type ModelFitConfidence = "medium" | "low";

export interface ModelFitEstimate {
  modelId: string;
  route: "cpu";
  fit: ModelFitLabel;
  confidence: ModelFitConfidence;
  contextSize: number;
  estimatedRamBytes: number;
  availableRamBytes: number;
  reservedRamBytes: number;
  weightBytes: number;
  kvCacheBytes: number;
  smallerContext: {
    contextSize: number;
    estimatedRamBytes: number;
    fit: ModelFitLabel;
  } | null;
  runtimeOverheadBytes: number;
  headroomBytes: number;
  reason: string;
}

export interface ModelDownload {
  catalogId: string;
  totalBytes: number;
  receivedBytes: number;
  state: "queued" | "downloading" | "verifying" | "paused" | "failed" | "completed";
  error: string | null;
}

export interface CatalogAsset {
  id: string;
  name: string;
  family: string;
  task: string;
  format: string;
  sizeBytes: number;
  sha256: string;
  license: string;
  fileName: string;
  url: string;
}

export interface ImageCatalogEntry extends CatalogAsset {
  precision: string;
  licenseUrl: string;
  tensorCount: number;
  expandedBytes: number;
}

export interface ImageCatalogSnapshot {
  entry: ImageCatalogEntry;
  side: number;
  estimate: ImagePreflight | null;
  demo?: boolean;
}

export interface CatalogEntry extends CatalogAsset {
  quantization: string;
  parameterCount: number;
  contextLength: number;
  tags: string[];
  projectorRequired: boolean;
  packageId: string;
  kvBytesPerToken: number;
}

export interface CatalogSnapshot {
  catalog: {
    schemaVersion: number;
    catalogVersion: number;
    createdAt: string;
    keyId: string;
    entries: CatalogEntry[];
  };
  estimates: ModelFitEstimate[];
  demo?: boolean;
}

export interface ImportModelOutcome {
  model: ModelRecord;
  alreadyIndexed: boolean;
}

export type ModelScanPhase = "discovering" | "importing" | "complete";

export interface ModelScanProgress {
  scanId: string;
  phase: ModelScanPhase;
  currentPath: string | null;
  discovered: number;
  processed: number;
  imported: number;
  duplicates: number;
  invalid: number;
}

export interface ModelScanIssue {
  path: string;
  message: string;
}

export interface ModelScanSummary {
  scanId: string;
  discovered: number;
  processed: number;
  imported: number;
  duplicates: number;
  invalid: number;
  cancelled: boolean;
  issues: ModelScanIssue[];
}

export interface EventEnvelope<T> {
  eventVersion: number;
  sequence: number;
  emittedAt: string;
  payload: T;
}

export type EnginePackageState = "installing" | "ready" | "invalid" | "missing";

export interface EnginePackageManifest {
  manifestVersion: number;
  id: string;
  engineId: string;
  version: string;
  platform: string;
  architecture: string;
  route: string;
  sourceUrl: string;
  archiveFileName: string;
  archiveSizeBytes: number;
  archiveSha256: string;
  expectedFiles: string[];
}

export interface InstalledPackageFile {
  path: string;
  sizeBytes: number;
  sha256: string;
}

export interface EnginePackageRecord {
  id: string;
  engineId: string;
  version: string;
  platform: string;
  architecture: string;
  route: string;
  installPath: string;
  archiveSha256: string;
  files: InstalledPackageFile[];
  state: EnginePackageState;
  sourceUrl: string | null;
  error: string | null;
  installedAt: string | null;
  verifiedAt: string | null;
}

export interface EnginePackageStatus {
  manifest: EnginePackageManifest;
  installation: EnginePackageRecord | null;
}

export type EngineLifecycle =
  | "notInstalled"
  | "installed"
  | "starting"
  | "loadingModel"
  | "ready"
  | "busy"
  | "stopping"
  | "stopped"
  | "crashed"
  | "recovering"
  | "error";

export interface EngineRuntimeStatus {
  packageState: EnginePackageState | null;
  engineId: string;
  packageId: string;
  lifecycle: EngineLifecycle;
  sessionId: string | null;
  processId: string | null;
  pid: number | null;
  modelId: string | null;
  modelName: string | null;
  backendVersion: string | null;
  contextSize: number | null;
  memoryRetryContext: number | null;
  startedAt: string | null;
  endedAt: string | null;
  exitCode: number | null;
  detail: string;
}

export interface EngineHealth {
  ready: boolean;
  detail: string;
}

export interface EngineLogSnapshot {
  sessionId: string;
  processId: string;
  lines: string[];
}

export interface EngineLogBatch extends EngineLogSnapshot {}

export type ChatRole = "system" | "user" | "assistant";

export interface ChatMessageInput {
  role: ChatRole;
  content: string;
}

export type ChatGenerationState = "started" | "completed" | "cancelled" | "failed";

export interface PromptVersionIds {
  promptVersionId: string | null;
  projectVersionId: string | null;
  memoryVersionId: string | null;
}

export interface StartChatGenerationRequest extends PromptVersionIds {
  jobId: string;
  conversationId: string;
  userMessageId: string;
  messageId: string;
  sessionId: string;
  messages: ChatMessageInput[];
  maxOutputTokens: number;
}

export interface ChatUsage {
  promptTokens: number;
  outputTokens: number;
  tokensPerSecond: number;
}

export interface ContextWindowReport {
  strategy: "rolling_window";
  contextCapacity: number;
  inputTokenBudget: number;
  inputTokens: number;
  reservedOutputTokens: number;
  safetyTokens: number;
  retainedHistoryMessages: number;
  omittedHistoryMessages: number;
  approximate: boolean;
}

export interface ChatGenerationResult {
  state: ChatGenerationState;
  usage: ChatUsage | null;
  context: ContextWindowReport;
}

export interface ChatTokenBatch {
  jobId: string;
  conversationId: string;
  messageId: string;
  text: string;
}

export interface ChatStateEvent {
  jobId: string;
  conversationId: string;
  messageId: string;
  state: ChatGenerationState;
  error: string | null;
}

export interface ChatUsageEvent {
  jobId: string;
  conversationId: string;
  messageId: string;
  usage: ChatUsage;
}

export interface ChatContextEvent {
  jobId: string;
  conversationId: string;
  messageId: string;
  context: ContextWindowReport;
}

export interface ConversationSummary {
  id: string;
  title: string;
  modelId: string;
  modelName: string;
  promptVersionId: string | null;
  promptName: string | null;
  promptVersion: number | null;
  contextStrategy: string;
  pinned: boolean;
  messageCount: number;
  sourceConversationId: string | null;
  branchMessageId: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface ConversationRecord extends Omit<ConversationSummary, "messageCount">, PromptVersionIds {
  generationSettings: Record<string, unknown>;
}

export type ConversationMessageRole = "user" | "assistant";
export type ConversationMessageState = "complete" | "draft" | "cancelled" | "failed" | "interrupted";

export interface ConversationMessage {
  id: string;
  conversationId: string;
  parentId: string | null;
  sourceMessageId: string | null;
  role: ConversationMessageRole;
  content: string;
  state: ConversationMessageState;
  jobId: string | null;
  tokenCount: number | null;
  usage: ChatUsage | null;
  context: ContextWindowReport | null;
  terminalReason: string | null;
  position: number;
  createdAt: string;
  updatedAt: string;
}

export interface ConversationDetail {
  conversation: ConversationRecord;
  messages: ConversationMessage[];
}

export interface ConversationExport {
  fileName: string;
  mediaType: string;
  content: string;
}

export interface PromptMetadata {
  name: string | null;
  declaredVersion: string | null;
  description: string | null;
  tags: string[];
  recommendedModels: string[];
  temperature: number | null;
  topP: number | null;
  topK: number | null;
  contextReserve: number | null;
  collection: string | null;
  extra: Record<string, unknown>;
}

export interface PromptSummary {
  profileId: string;
  stableName: string;
  collection: string | null;
  pinned: boolean;
  latestVersionId: string;
  latestVersion: number;
  description: string | null;
  tags: string[];
  sourcePath: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface PromptVersionRecord {
  id: string;
  profileId: string;
  version: number;
  sourcePath: string | null;
  sourceHash: string;
  metadata: PromptMetadata;
  content: string;
  rawDocument: string;
  sourceProfileId: string | null;
  sourceVersionId: string | null;
  createdAt: string;
}

export interface PromptMutationOutcome {
  prompt: PromptSummary;
  version: PromptVersionRecord;
  alreadyExists: boolean;
}

export type PromptExportMode = "original" | "normalized";

export interface PromptExport {
  fileName: string;
  content: string;
}

export interface CompiledLayer {
  kind: "user" | "project" | "memory";
  versionId: string;
  name: string;
  version: number;
  content: string;
  estimatedTokens: number;
}

export interface CompiledPrompt {
  versionId: string | null;
  layers: CompiledLayer[];
  content: string;
  estimatedTokens: number;
  approximate: boolean;
}
