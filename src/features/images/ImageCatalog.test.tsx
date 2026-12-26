import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import entry from "../../../catalog/image.json";
import { bridge } from "../../services/bridge";
import type { ImageCatalogSnapshot, ImageCheckpoint, ImagePreflight } from "../../types/domain";
import { ImageOffer } from "./ImageCatalog";

afterEach(() => vi.unstubAllGlobals());

const gib = 2 ** 30;
const estimate: ImagePreflight = {
  family: "SD 1.x",
  fit: "not_recommended", confidence: "low", weightBytes: 6 * gib,
  vramEstimate: { storedTotalBytes: 4 * gib, fp32TotalBytes: 6 * gib, reserveBytes: gib },
  activationBytes: gib, workspaceBytes: gib, estimatedRamBytes: 8 * gib,
  reservedRamBytes: 2 * gib, availableRamBytes: 7 * gib, usableRamBytes: 5 * gib,
};
const snapshot: ImageCatalogSnapshot = { entry, side: 512, estimate };
const checkpoint: ImageCheckpoint = {
  id: "local", path: "C:\\models\\" + entry.fileName, displayName: entry.fileName,
  family: entry.family, sizeBytes: entry.sizeBytes, tensorCount: entry.tensorCount,
  sha256: null, verificationState: "ready", verificationError: null,
};
const job = { catalogId: entry.id, totalBytes: entry.sizeBytes, receivedBytes: entry.sizeBytes, error: null };

function render(props: Partial<Parameters<typeof ImageOffer>[0]> = {}) {
  return renderToStaticMarkup(<ImageOffer snapshot={snapshot} history={false} models={[]}
    online={false} onRefresh={() => {}} {...props} />);
}

describe("image checkpoint catalog", () => {
  it("only compares GPU budgets for a currently selected Vulkan device in Images", () => {
    const target = { ready: true, device: { index: 1, name: "GPU" }, reading: { totalBytes: 8 * gib, freeBytes: 6 * gib } };
    const html = render({ target });
    expect(html).toContain("Budget at detection");
    expect(html).toContain("5.00 GiB");
    expect(html).toContain("The FP32 estimate exceeds the budget.");
    expect(render({ target: { ...target, ready: false } })).not.toContain("Vulkan VRAM estimates");
    expect(render({ target: { ready: true, device: null } })).not.toContain("Vulkan VRAM estimates");
    expect(render({ target, history: true })).not.toContain("Vulkan VRAM estimates");
  });

  it("shows signed metadata and the RAM shortfall offline without offering a transfer", () => {
    const html = render();
    for (const detail of [entry.name, "Signed catalog", entry.license, entry.licenseUrl, entry.sha256,
      "2.13 GB", "512 × 512", "3.00 GiB more free RAM", "Internet access is off", "Settings"]) {
      expect(html).toContain(detail);
    }
    expect(html).not.toContain(">Download<");
  });

  it("includes the full system reserve even when available RAM is below the reserve", () => {
    const low = { ...estimate, availableRamBytes: gib, usableRamBytes: 0 };
    expect(render({ snapshot: { ...snapshot, estimate: low } })).toContain("9.00 GiB more free RAM");
    const unknown = render({ snapshot: { ...snapshot, estimate: null }, online: true });
    expect(unknown).toContain("RAM estimate unavailable");
    expect(unknown).toContain(">Download<");
  });

  it("previews smaller sizes offline without changing the signed entry or starting a check", () => {
    const smallerSize = { width: 448, height: 448, estimatedRamBytes: 7.765625 * gib };
    const tight = { ...estimate, availableRamBytes: 9.8 * gib, usableRamBytes: 7.8 * gib, smallerSize };
    const html = render({ snapshot: { ...snapshot, estimate: tight } });
    expect(html).toContain("512 × 512");
    expect(html).toContain("448 × 448 would use about 7.77 GiB");
    expect(html).not.toContain('value="smaller"');
    expect(html).not.toContain(">Download<");
    const low = { ...estimate, smallerSize: { width: 256, height: 256, estimatedRamBytes: 7.25 * gib } };
    expect(render({ snapshot: { ...snapshot, estimate: low } })).toContain("2.25 GiB more free RAM");
  });

  it("keeps unverified imports distinct from completed, SHA-256-verified downloads", () => {
    const props = { history: true, online: true, job: { ...job, state: "completed" as const } };
    const manual = render({ ...props, models: [checkpoint] });
    expect(manual).toContain("checksum is unverified");
    expect(manual).toContain("Reinstall");
    expect(manual).not.toContain("Open Images");
    const installed = render({ ...props, models: [{ ...checkpoint, sha256: entry.sha256 }] });
    expect(installed).toContain("Open Images");
    expect(installed).not.toContain("Reinstall");
  });

  it("offers pause across views and verifies the right file format without a second start", () => {
    expect(render({ job: { ...job, state: "downloading" } })).toContain("Pause");
    const verifying = render({ history: true, online: true, job: { ...job, state: "verifying" } });
    expect(verifying).toContain("Verifying SHA-256 and safetensors");
    expect(verifying).not.toContain("GGUF");
    expect(verifying).not.toContain(">Download<");
  });

  it("keeps the browser demo read-only even with internet enabled", async () => {
    vi.stubGlobal("window", {});
    const demo = await bridge.getImageCatalog();
    const html = render({ online: true, snapshot: demo });
    expect(html).toContain("Browser demo");
    expect(html).not.toContain("Signed catalog");
    expect(html).not.toContain(">Download<");
    expect(await bridge.confirmImageDownload(entry)).toBe(false);
    await expect(bridge.startModelDownload(entry.id, false)).rejects.toThrow("desktop app");
  });

  it("reads the signed catalog separately and sends only its ID and restart flag on opt-in", async () => {
    const invoke = vi.fn().mockResolvedValueOnce(snapshot).mockResolvedValueOnce({ ...job, state: "completed" });
    vi.stubGlobal("window", { __TAURI_INTERNALS__: { invoke } });
    const { entry: asset } = await bridge.getImageCatalog();
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke.mock.calls[0].slice(0, 2)).toEqual(["get_image_catalog", {}]);
    await bridge.startModelDownload(asset.id, false);
    expect(invoke.mock.calls[1].slice(0, 2)).toEqual(["start_model_download", { catalogId: entry.id, restart: false }]);
  });
});
