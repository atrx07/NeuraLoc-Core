import { afterEach, describe, expect, it, vi } from "vitest";
import { bridge } from "../../services/bridge";

afterEach(() => vi.unstubAllGlobals());

describe("image runtimes", () => {
  it("keeps CPU and Vulkan packages separate without simulating hardware", async () => {
    vi.stubGlobal("window", {});
    const packages = (await bridge.listEnginePackages()).filter((p) => p.manifest.engineId === "stable-diffusion.cpp");
    expect(packages.map((p) => p.manifest.route)).toEqual(["cpu", "vulkan"]);
    expect(packages[0].manifest.id).not.toBe(packages[1].manifest.id);
    expect(packages[0].manifest.archiveSha256).not.toBe(packages[1].manifest.archiveSha256);
    expect(packages[1].manifest.expectedFiles).toContain("ggml-vulkan.dll");
    expect(packages.every((p) => p.installation === null)).toBe(true);
    expect(await bridge.listImageVulkanDevices()).toEqual([]);
  });

  it("requests a device probe with no renderer-supplied path or arguments", async () => {
    const devices = [{ index: 1, name: "GPU" }];
    const invoke = vi.fn().mockResolvedValue(devices);
    vi.stubGlobal("window", { __TAURI_INTERNALS__: { invoke } });
    expect(await bridge.listImageVulkanDevices()).toEqual(devices);
    expect(invoke.mock.calls[0][0]).toBe("list_image_vulkan_devices");
    expect(invoke.mock.calls[0][1]).toEqual({});
  });
});
