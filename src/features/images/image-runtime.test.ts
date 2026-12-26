import { afterEach, describe, expect, it, vi } from "vitest";
import { bridge } from "../../services/bridge";
import { refreshedTarget } from "./ImageDevicePicker";

afterEach(() => vi.unstubAllGlobals());

describe("image runtimes", () => {
  it("keeps detected memory out of the device sent for preflight and launch", () => {
    const gpu = { index: 1, name: "GPU", vram: { totalBytes: 4096, freeBytes: 2048 } };
    expect(refreshedTarget(gpu, [gpu])).toEqual({
      device: { index: 1, name: "GPU" }, ready: true, reading: gpu.vram,
    });
  });

  it("replaces the VRAM reading only from the matching device and drops stale values", () => {
    const device = { index: 2, name: "A", vram: { totalBytes: 8192, freeBytes: 4096 } };
    const current = { ...device, vram: { totalBytes: 8192, freeBytes: 0 } };
    expect(refreshedTarget(device, [current]).reading).toEqual(current.vram);
    expect(refreshedTarget(device, [{ index: 2, name: "A" }]).reading).toBeUndefined();
    expect(refreshedTarget(device, [{ ...device, name: "B" }]).reading).toBeUndefined();
    expect(refreshedTarget(null, [current]).reading).toBeUndefined();
  });

  it("keeps CPU until the user chooses a GPU, including when detection fails", () => {
    const cpu = { device: null, ready: true };
    expect(refreshedTarget(null, [{ index: 0, name: "GPU" }])).toEqual(cpu);
    expect(refreshedTarget(null, [])).toEqual(cpu);
  });

  it("requires a new choice after a GPU disappears, changes name or moves to a different index", () => {
    const device = { index: 2, name: "GPU" };
    const original = refreshedTarget(device, [{ ...device }]);
    expect(original).toEqual({ device, ready: true });
    const refreshed = refreshedTarget(device, [{ index: 0, name: "Other" }, { ...device }]);
    expect(refreshed).toEqual(original);
    expect(refreshed).not.toBe(original);
    expect(refreshedTarget(device, [])).toEqual({ device, ready: false });
    expect(refreshedTarget(device, [{ ...device, index: 1 }, { ...device, name: "Other" }])).toEqual({ device, ready: false });
  });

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
