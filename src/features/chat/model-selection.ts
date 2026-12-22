import type { EngineRuntimeStatus, ModelFitEstimate, ModelRecord } from "../../types/domain";
import { formatBytes } from "../../utils/format";
import { lastLoadLabel, modelAdvisory, modelBlock } from "../models/model-format";

const activeLifecycles = new Set([
  "starting",
  "loadingModel",
  "ready",
  "busy",
  "stopping",
  "recovering",
]);

export function groupChatModels(models: ModelRecord[], estimates: ModelFitEstimate[]): {
  verified: ModelRecord[];
  recommended: ModelRecord[];
  tight: ModelRecord[];
  notRecommended: ModelRecord[];
  unavailable: ModelRecord[];
} {
  const sorted = [...models].sort((left, right) => left.displayName.localeCompare(right.displayName));
  const estimatesById = new Map(estimates.map((estimate) => [estimate.modelId, estimate]));
  const verified = sorted.filter((model) => !modelBlock(model));
  return {
    verified,
    recommended: verified.filter((model) => {
      const fit = estimatesById.get(model.id)?.fit;
      return fit === "excellent" || fit === "good";
    }),
    tight: verified.filter((model) => {
      const fit = estimatesById.get(model.id)?.fit;
      return fit === "tight" || fit === undefined;
    }),
    notRecommended: verified.filter(
      (model) => estimatesById.get(model.id)?.fit === "not_recommended",
    ),
    unavailable: sorted.filter((model) => !!modelBlock(model)),
  };
}

export function chatModelLabel(model: ModelRecord, estimate?: ModelFitEstimate): string {
  const details = [
    modelAdvisory(model),
    lastLoadLabel(model.lastCpuLoadMs),
    model.ggufMetadata?.quantization,
    formatBytes(model.sizeBytes),
    estimate && `${fitLabel(estimate.fit)} / ${formatBytes(estimate.estimatedRamBytes)} RAM`,
  ].filter(Boolean);
  return details.length > 0
    ? `${model.displayName} - ${details.join(" / ")}`
    : model.displayName;
}

export function fitLabel(fit: ModelFitEstimate["fit"]): string {
  return {
    excellent: "Excellent",
    good: "Good",
    tight: "Tight",
    not_recommended: "Not recommended",
  }[fit];
}

export function modelFitTitle(estimate: ModelFitEstimate): string {
  const smaller = estimate.smallerContext;
  const lines = [
    estimate.reason,
    `${formatBytes(estimate.weightBytes)} weights`,
    `${formatBytes(estimate.kvCacheBytes)} KV cache at ${estimate.contextSize.toLocaleString()} tokens`,
    `${formatBytes(estimate.runtimeOverheadBytes)} runtime overhead`,
    `${formatBytes(estimate.availableRamBytes)} currently available`,
    `${formatBytes(estimate.reservedRamBytes)} system reserve`,
    `${estimate.confidence} confidence`,
  ];
  if (smaller) {
    const saving = formatBytes(estimate.estimatedRamBytes - smaller.estimatedRamBytes);
    lines.push(`At ${smaller.contextSize.toLocaleString()} tokens: ${formatBytes(smaller.estimatedRamBytes)} RAM (${saving} less) | ${fitLabel(smaller.fit)}`);
  }
  return lines.join("\n");
}

export function isModelFitBlocked(estimate: ModelFitEstimate | null | undefined): boolean {
  return estimate?.fit === "not_recommended";
}

export function memoryRetry(selectedId: string | null, status: EngineRuntimeStatus | null) {
  if (!selectedId || status?.modelId !== selectedId || !status.sessionId
    || !status.memoryRetryContext || !status.contextSize
    || status.memoryRetryContext >= status.contextSize || isEngineActive(status)) return null;
  return { sessionId: status.sessionId, contextSize: status.memoryRetryContext };
}

export function rememberedChatModelId(
  models: ModelRecord[],
  activeModelId: string | null,
  storedModelId: string | null,
  conversationModelId: string | null = null,
): string | null {
  // Keep an unavailable historical binding visible until the user starts a new chat.
  if (conversationModelId) return conversationModelId;
  for (const id of [activeModelId, storedModelId]) {
    if (id && models.some((model) => model.id === id && !modelBlock(model))) return id;
  }
  return null;
}

const legacyKey = "neuraloc.lastModelId";

export function clearLegacyModelPreference() {
  try {
    window.localStorage.removeItem(legacyKey);
  } catch {
    // Renderer storage may be unavailable.
  }
}

export async function migrateModelPreference(
  models: ModelRecord[],
  storedId: string | null,
  save: (id: string) => Promise<unknown>,
): Promise<string | null> {
  let preferred = storedId;
  try {
    const legacy = window.localStorage.getItem(legacyKey);
    if (legacy === null) return preferred;
    if (preferred === null) {
      preferred = rememberedChatModelId(models, null, legacy);
      if (preferred) await save(preferred);
    }
    clearLegacyModelPreference();
  } catch {
    // A failed write leaves the old key available for a later migration.
  }
  return preferred;
}

export function isEngineActive(status: EngineRuntimeStatus | null): boolean {
  return status !== null && activeLifecycles.has(status.lifecycle);
}

export function isSelectedModelReady(
  selectedModelId: string | null,
  status: EngineRuntimeStatus | null,
): boolean {
  return selectedModelId !== null
    && status?.modelId === selectedModelId
    && status.lifecycle === "ready";
}
