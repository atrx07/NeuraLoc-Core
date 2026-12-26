import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { ImageJob } from "../../types/domain";
import { ImageJobView } from "./ImageJobView";

const job: ImageJob = {
  id: "test-job", modelId: "test-model", phase: "running", elapsedSeconds: 92,
  vulkanDevice: null,
  sampling: { completed: 3, total: 8, etaSeconds: 125 },
  seed: 42, path: null, error: null, memory: null,
};

function render(changes: Partial<ImageJob> = {}) {
  return renderToStaticMarkup(<ImageJobView job={{ ...job, ...changes }} name="Test" />);
}

describe("Image job progress", () => {
  it("shows the selected GPU throughout the job", () => {
    const vulkanDevice = { index: 1, name: "Test GPU" };
    expect(render({ vulkanDevice })).toContain("Generating on Vulkan");
    for (const phase of ["preparing", "running", "completed", "cancelled", "failed"] as const) {
      const html = render({ phase, vulkanDevice });
      expect(html).toContain("Vulkan 1 · Test GPU");
      expect(html).not.toContain("Generating on CPU");
    }
  });

  it("shows the launch estimate and the observed process peak during and after a job", () => {
    const memory = { estimatedRamBytes: 8 * 2 ** 30, peakWorkingSetBytes: 5 * 2 ** 30 };
    for (const phase of ["running", "completed", "cancelled", "failed"] as const) {
      expect(render({ phase, memory })).toContain("Estimated RAM 8.0 GB · Peak working set 5.0 GB");
    }
  });

  it("distinguishes an unavailable reading from a job that has not launched", () => {
    expect(render({ phase: "preparing" })).not.toContain("Estimated RAM");
    const memory = { estimatedRamBytes: 8 * 2 ** 30, peakWorkingSetBytes: null };
    expect(render({ memory })).toContain("Estimated RAM 8.0 GB · Peak working set unavailable");
  });

  it("shows the runtime sampling count, estimate and elapsed time", () => {
    const html = render();
    expect(html).toContain("1m 32s · Seed 42");
    expect(html).toContain('aria-valuetext="3 of 8 sampling steps"');
    expect(html).toContain('value="3" max="8"');
    expect(html).toContain("About 2m 5s left in sampling");
    expect(html).toContain("Stop generation");
  });

  it("uses the phase alone before a trustworthy counter arrives", () => {
    for (const sampling of [null, { completed: 9, total: 8, etaSeconds: 10 }]) {
      const html = render({ sampling });
      expect(html).toContain("Generating on CPU");
      expect(html).not.toContain("<progress");
      expect(html).not.toContain("left in sampling");
    }
  });

  it("does not claim that the image is saved on the final sampling step", () => {
    const html = render({ sampling: { completed: 8, total: 8, etaSeconds: 1 } });
    expect(html).toContain("8 of 8 sampling steps");
    expect(html).not.toContain("left in sampling");
    expect(html).not.toContain("Image saved");
    expect(html).toContain("Stop generation");
  });

  it("keeps progress only while sampling and handles an omitted estimate", () => {
    expect(render({ sampling: { completed: 4, total: 8, etaSeconds: null } })).not.toContain("left in sampling");
    for (const phase of ["preparing", "saving", "cancelling", "cancelled", "failed", "completed"] as const) {
      expect(render({ phase })).not.toContain("<progress");
    }
  });
});
