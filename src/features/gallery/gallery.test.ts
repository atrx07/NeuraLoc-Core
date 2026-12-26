import { afterEach, describe, expect, it, vi } from "vitest";
import { bridge } from "../../services/bridge";
import { useAppStore } from "../../stores/app-store";
import type { ImageParameters } from "../../types/domain";
import { imageExport } from "./export";

afterEach(() => {
  vi.unstubAllGlobals();
  useAppStore.setState(useAppStore.getInitialState(), true);
});

describe("Gallery", () => {
  it("exports only portable settings and preserves zero, precision and Unicode", () => {
    const settings = {
      modelName: "水彩 #1 & 2", packageId: "sd-vulkan", sampler: "euler", backend: "vulkan" as const,
      width: 512, height: 768, steps: 9, cfgScale: 6.5, seed: 0,
    };
    const record = {
      ...settings, modelId: "private-local-id", path: "C:/private/file.png",
      vulkanDevice: { index: 0, name: "Private GPU" },
      memory: { estimatedRamBytes: 1, peakWorkingSetBytes: null,
        vramEstimate: { storedTotalBytes: 512, fp32TotalBytes: 768, reserveBytes: 256 },
        vram: { totalBytes: 4096, freeAtLaunchBytes: 2048, lowestFreeBytes: 512, samples: 3 } },
      prompt: "private prompt", negativePrompt: "private negative prompt", extra: "future field",
    };
    const files = imageExport(record);
    expect(files.pngName).toBe("neuraloc-512x768-seed-0.png");
    expect(files.settingsName).toBe("neuraloc-512x768-seed-0.json");
    const [header, encoded] = files.settingsUrl.split(",");
    expect(header).toBe("data:application/json;charset=utf-8");
    expect(JSON.parse(decodeURIComponent(encoded))).toEqual({ schemaVersion: 1, ...settings });
  });

  it("does not derive filenames from model labels or package identifiers", () => {
    const files = imageExport({
      modelName: "../outside", packageId: "unsafe/name", modelId: "local-id",
      sampler: "euler", backend: "cpu", width: 1024, height: 256, steps: 50, cfgScale: 20, seed: 2147483647,
    });
    expect(files.pngName).toBe("neuraloc-1024x256-seed-2147483647.png");
    expect(files.settingsName).toBe("neuraloc-1024x256-seed-2147483647.json");
  });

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

  it("reuses the model and zero seed once without carrying over memory or device details", () => {
    const preset: ImageParameters = {
      modelId: "original", modelName: "SD 1.5", width: 512, height: 768, steps: 8,
      seed: 0, cfgScale: 6.5, packageId: "test", sampler: "euler", backend: "vulkan",
    };
    const memory = { estimatedRamBytes: 8 * 2 ** 30, peakWorkingSetBytes: 5 * 2 ** 30,
      vramEstimate: { storedTotalBytes: 512, fp32TotalBytes: 768, reserveBytes: 256 },
      vram: { totalBytes: 4096, freeAtLaunchBytes: 2048, lowestFreeBytes: 512, samples: 3 } };
    useAppStore.getState().reuseImageSettings({ ...preset, memory, vulkanDevice: { index: 1, name: "GPU" } });
    expect(useAppStore.getState()).toMatchObject({ activeView: "images", imagePreset: preset, imageJob: null });
    expect(useAppStore.getState().imagePreset).not.toHaveProperty("memory");
    expect(useAppStore.getState().imagePreset).not.toHaveProperty("vulkanDevice");
    useAppStore.getState().setActiveView("gallery");
    useAppStore.getState().setActiveView("images");
    expect(useAppStore.getState().imagePreset).toBeNull();
  });
});
