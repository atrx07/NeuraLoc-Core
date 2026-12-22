import { afterEach, describe, expect, it, vi } from "vitest";
import type { EngineRuntimeStatus, ModelFitEstimate, ModelRecord } from "../../types/domain";
import { modelAdvisory, modelBlock, runtimeBlock } from "../models/model-format";
import {
  chatModelLabel,
  fitLabel,
  groupChatModels,
  isModelFitBlocked,
  isSelectedModelReady,
  memoryRetry,
  migrateModelPreference,
  modelFitTitle,
  rememberedChatModelId,
} from "./model-selection";

function model(id: string, state: ModelRecord["verificationState"]): ModelRecord {
  return {
    chatRole: "unconfirmed",
    lastCpuLoadMs: null,
    id,
    kind: "llm",
    displayName: id === "ready" ? "Qwen3 4B" : "Missing model",
    family: "qwen3",
    format: "gguf",
    path: `C:\\models\\${id}.gguf`,
    sizeBytes: 2.3 * 1024 ** 3,
    sha256: null,
    verificationState: state,
    verificationError: null,
    ggufMetadata: {
      version: 3,
      tensorCount: 1,
      metadataCount: 1,
      architecture: "qwen3",
      name: "Qwen3 4B",
      fileType: 15,
      quantization: "Q4_K_M",
      parameterCount: null,
      contextLength: 40_960,
      embeddingLength: null,
      layerCount: 36,
      hasChatTemplate: true,
      metadataBytes: 100,
      metadataPreview: {},
    },
    modifiedAtUnixMs: 1,
    importedAt: "2026-07-14T00:00:00Z",
    lastVerifiedAt: "2026-07-14T00:00:00Z",
  };
}

function estimate(modelId: string, fit: ModelFitEstimate["fit"]): ModelFitEstimate {
  return {
    modelId,
    route: "cpu",
    fit,
    confidence: "medium",
    contextSize: 4096,
    estimatedRamBytes: 4.2 * 1024 ** 3,
    availableRamBytes: 12 * 1024 ** 3,
    reservedRamBytes: 3.2 * 1024 ** 3,
    weightBytes: 2.3 * 1024 ** 3,
    kvCacheBytes: 1.4 * 1024 ** 3,
    smallerContext: null,
    runtimeOverheadBytes: 0.5 * 1024 ** 3,
    headroomBytes: 4.6 * 1024 ** 3,
    reason: "Fits the CPU route.",
  };
}

it("groups runnable models and formats selector details", () => {
  const groups = groupChatModels(
    [model("missing", "missing"), model("ready", "ready")],
    [estimate("ready", "good")],
  );
  expect(groups.recommended.map((entry) => entry.id)).toEqual(["ready"]);
  expect(groups.unavailable.map((entry) => entry.id)).toEqual(["missing"]);
  expect(chatModelLabel(groups.recommended[0], estimate("ready", "good"))).toContain("Q4_K_M");
  expect(chatModelLabel(groups.recommended[0], estimate("ready", "good"))).toContain("4.2 GB RAM");
});

it("compares smaller contexts without changing the default load decision", () => {
  const base = estimate("ready", "not_recommended");
  expect(modelFitTitle(base)).not.toContain("less");
  base.smallerContext = {
    contextSize: 2048, estimatedRamBytes: base.estimatedRamBytes - 288 * 1024 ** 2, fit: "tight",
  };
  expect(modelFitTitle(base)).toContain("288 MB less");
  expect(modelFitTitle(base)).toContain("Tight");
  expect(isModelFitBlocked(base)).toBe(true);
});

it("only shows a load time after a matching measurement", () => {
  const base = model("ready", "ready");
  expect(chatModelLabel(base)).not.toContain("Last CPU load");
  expect(chatModelLabel({ ...base, lastCpuLoadMs: 820 })).toContain("Last CPU load 820 ms");
  expect(chatModelLabel({ ...base, lastCpuLoadMs: 2340 })).toContain("Last CPU load 2.3 s");
});

it("separates tight and over-budget models", () => {
  const tight = model("tight", "ready");
  const oversized = model("oversized", "ready");
  const groups = groupChatModels(
    [oversized, tight],
    [estimate("tight", "tight"), estimate("oversized", "not_recommended")],
  );

  expect(groups.tight.map((entry) => entry.id)).toEqual(["tight"]);
  expect(groups.notRecommended.map((entry) => entry.id)).toEqual(["oversized"]);
  expect(fitLabel("not_recommended")).toBe("Not recommended");
  expect(isModelFitBlocked(estimate("oversized", "not_recommended"))).toBe(true);
  expect(isModelFitBlocked(estimate("tight", "tight"))).toBe(false);
});

it("prefers an active ready model before the persisted global preference", () => {
  const models = [model("active", "ready"), model("stored", "ready"), model("missing", "missing")];

  expect(rememberedChatModelId(models, "active", "stored")).toBe("active");
  expect(rememberedChatModelId(models, null, "stored")).toBe("stored");
  expect(rememberedChatModelId(models, null, "missing")).toBeNull();
  expect(rememberedChatModelId(models, "removed", "stored")).toBe("stored");
  expect(rememberedChatModelId(models, null, "removed")).toBeNull();
  expect(rememberedChatModelId(models, null, null)).toBeNull();
});

it("keeps a conversation bound even when its model is unavailable or another is loaded", () => {
  const models = [model("active", "ready"), model("stored", "ready")];
  expect(rememberedChatModelId(models, "active", "stored", "removed")).toBe("removed");
  expect(rememberedChatModelId(models, "active", "stored", "stored")).toBe("stored");
});

describe("legacy chat preference", () => {
  const models = [model("old", "ready"), model("missing", "missing")];
  afterEach(() => vi.unstubAllGlobals());

  function legacyStorage(value: string) {
    const localStorage = { getItem: () => value, removeItem: vi.fn() };
    vi.stubGlobal("window", { localStorage });
    return localStorage;
  }

  it("moves a ready selection to settings and removes the old key after success", async () => {
    const storage = legacyStorage("old");
    const save = vi.fn().mockResolvedValue(undefined);
    expect(await migrateModelPreference(models, null, save)).toBe("old");
    expect(save).toHaveBeenCalledWith("old");
    expect(storage.removeItem).toHaveBeenCalledWith("neuraloc.lastModelId");
  });

  it("never replaces an existing setting or imports unavailable models", async () => {
    const save = vi.fn();
    legacyStorage("old");
    expect(await migrateModelPreference(models, "new", save)).toBe("new");
    legacyStorage("missing");
    expect(await migrateModelPreference(models, null, save)).toBeNull();
    expect(save).not.toHaveBeenCalled();
  });

  it("keeps the selection usable and retries later if the write fails", async () => {
    const storage = legacyStorage("old");
    const save = vi.fn().mockRejectedValue(new Error("unavailable"));
    expect(await migrateModelPreference(models, null, save)).toBe("old");
    expect(storage.removeItem).not.toHaveBeenCalled();
  });
});

it("excludes standalone components even with a good fit, but retains text chat for vision models", () => {
  const base = model("ready", "ready");
  const projector = { ...base, chatRole: "projector" as const };
  const vision = { ...base, id: "vision", chatRole: "vision" as const };
  const groups = groupChatModels([projector, vision], [estimate("ready", "good")]);
  expect(groups.unavailable).toEqual([projector]);
  expect(groups.verified).toEqual([vision]);
  expect(rememberedChatModelId([projector], "ready", "ready")).toBeNull();
  expect(modelBlock({ ...base, chatRole: "adapter" })).toBe("Adapter only");
  expect(chatModelLabel(vision)).toContain("No vision projector");
  expect(modelAdvisory({ ...base, ggufMetadata: null })).toContain("template");
});

describe("selected model readiness", () => {
  const status: EngineRuntimeStatus = {
    packageState: "ready",
    engineId: "llama.cpp",
    packageId: "cpu",
    lifecycle: "ready",
    sessionId: "session",
    processId: "process",
    pid: 42,
    modelId: "ready",
    modelName: "Qwen3 4B",
    backendVersion: "b9986",
    contextSize: 4096,
    memoryRetryContext: null,
    startedAt: "2026-07-14T00:00:00Z",
    endedAt: null,
    exitCode: null,
    detail: "Ready",
  };

  it("only offers a smaller window for the matching failed session", () => {
    const failed = { ...status, lifecycle: "crashed" as const, memoryRetryContext: 2048 };
    expect(memoryRetry("ready", failed)).toEqual({ sessionId: "session", contextSize: 2048 });
    expect(memoryRetry("other", failed)).toBeNull();
    expect(memoryRetry("ready", { ...failed, lifecycle: "ready" })).toBeNull();
    expect(memoryRetry("ready", { ...failed, contextSize: 2048 })).toBeNull();
    expect(memoryRetry("ready", { ...failed, memoryRetryContext: null })).toBeNull();
    expect(memoryRetry("ready", { ...failed, sessionId: null })).toBeNull();
  });

  it("explains package failures independently of the last session", () => {
    expect(runtimeBlock(status)).toBeNull();
    expect(runtimeBlock({ ...status, lifecycle: "stopped", packageState: null })).toContain("Install");
    expect(runtimeBlock({ ...status, packageState: "invalid" })).toContain("Reverify");
    expect(runtimeBlock({ ...status, packageState: "missing" })).toContain("Reinstall");
  });

  it("requires both ready lifecycle and matching identity", () => {
    expect(isSelectedModelReady("ready", status)).toBe(true);
    expect(isSelectedModelReady("other", status)).toBe(false);
    expect(isSelectedModelReady("ready", { ...status, lifecycle: "busy" })).toBe(false);
  });
});
