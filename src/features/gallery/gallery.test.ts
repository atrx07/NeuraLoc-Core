import { afterEach, describe, expect, it, vi } from "vitest";
import { bridge } from "../../services/bridge";
import { useAppStore } from "../../stores/app-store";
import type { ImageParameters } from "../../types/domain";

afterEach(() => {
  vi.unstubAllGlobals();
  useAppStore.setState(useAppStore.getInitialState(), true);
});

describe("Gallery", () => {
  it("keeps the browser demo independent of local outputs", async () => {
    vi.stubGlobal("window", {});
    expect(await bridge.listImageOutputs(100)).toEqual({ items: [], total: 0, page: 0, pageCount: 1 });
  });

  it("requests a page and resolves both PNG sizes by the same job ID", async () => {
    const invoke = vi.fn().mockResolvedValue(new ArrayBuffer(8));
    vi.stubGlobal("window", { __TAURI_INTERNALS__: { invoke } });
    const jobId = "d0632b0c-ecf5-4921-82bb-d500c8ecd62a";
    await bridge.listImageOutputs(1);
    await bridge.getImagePreview(jobId, true);
    await bridge.getImagePreview(jobId);
    expect(invoke.mock.calls.map(([name, args]) => [name, args])).toEqual([
      ["list_image_outputs", { page: 1 }],
      ["get_image_preview", { jobId, thumbnail: true }],
      ["get_image_preview", { jobId, thumbnail: false }],
    ]);
  });

  it("passes the original model and zero seed to Image Studio once without starting a job", () => {
    const preset: ImageParameters = {
      modelId: "original", modelName: "SD 1.5", width: 512, height: 768, steps: 8,
      seed: 0, cfgScale: 6.5, packageId: "test", sampler: "euler", backend: "cpu",
    };
    useAppStore.getState().reuseImageSettings(preset);
    expect(useAppStore.getState()).toMatchObject({ activeView: "images", imagePreset: preset, imageJob: null });
    useAppStore.getState().setActiveView("gallery");
    useAppStore.getState().setActiveView("images");
    expect(useAppStore.getState().imagePreset).toBeNull();
  });
});
