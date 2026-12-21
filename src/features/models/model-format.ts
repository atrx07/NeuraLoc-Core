import type { EngineRuntimeStatus, ModelRecord } from "../../types/domain";

export function runtimeBlock(status: EngineRuntimeStatus | null): string | null {
  if (!status) return "Checking CPU runtime";
  switch (status.packageState) {
    case "ready": return null;
    case "invalid": return "Reverify the CPU runtime";
    case "installing": return "CPU runtime installing";
    case "missing": return "Reinstall the CPU runtime";
    case null: return "Install the CPU runtime";
  }
}

export function modelBlock(model: ModelRecord): string | null {
  if (model.verificationState !== "ready") {
    return { missing: "File missing", invalid: "Invalid GGUF", metadata_pending: "Inspecting" }[model.verificationState];
  }
  if (model.chatRole === "projector") return "Projector only";
  if (model.chatRole === "adapter") return "Adapter only";
  return null;
}

export function modelAdvisory(model: ModelRecord): string | null {
  if (modelBlock(model)) return null;
  if (model.chatRole === "vision") return "Text only. No vision projector is paired.";
  if (!model.ggufMetadata?.hasChatTemplate) return "No embedded chat template. Runtime validation required.";
  return null;
}

export function formatParameterCount(value: number | null | undefined): string | null {
  if (!value) return null;
  if (value >= 1_000_000_000) return `${trimDecimal(value / 1_000_000_000)}B params`;
  if (value >= 1_000_000) return `${trimDecimal(value / 1_000_000)}M params`;
  return `${value.toLocaleString()} params`;
}

export function lastLoadLabel(ms: number | null): string | null {
  if (ms === null || !Number.isFinite(ms) || ms <= 0) return null;
  return `Last CPU load ${ms < 1000 ? `${ms} ms` : `${trimDecimal(ms / 1000)} s`}`;
}

export function formatContextLength(value: number | null | undefined): string | null {
  if (!value) return null;
  if (value >= 1024) return `${trimDecimal(value / 1024)}K context`;
  return `${value.toLocaleString()} context`;
}

export function modelMetadataLabels(model: ModelRecord): string[] {
  const metadata = model.ggufMetadata;
  return [
    model.family?.toUpperCase() ?? null,
    metadata?.quantization ?? null,
    formatParameterCount(metadata?.parameterCount),
    formatContextLength(metadata?.contextLength),
    metadata?.layerCount ? `${metadata.layerCount} layers` : null,
    lastLoadLabel(model.lastCpuLoadMs),
  ].filter((value): value is string => Boolean(value));
}

function trimDecimal(value: number): string {
  return value.toFixed(value >= 10 ? 0 : 1).replace(/\.0$/, "");
}
