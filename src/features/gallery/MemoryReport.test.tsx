import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import type { ImageMemory, ImageParameters } from "../../types/domain";
import { MemoryReport } from "./MemoryReport";
import { memoryExport } from "./export";

const gib = 2 ** 30;
const cpu: ImageParameters = {
  modelId: "private", modelName: "private", packageId: "private", backend: "cpu",
  width: 512, height: 512, steps: 1, sampler: "euler", seed: 42, cfgScale: 7,
};
const memory: ImageMemory = {
  estimatedRamBytes: 8 * gib, peakWorkingSetBytes: 10 * gib,
  ramAtLaunch: { family: "SD 1.x", weightBytes: 6 * gib, activationBytes: gib, workspaceBytes: gib,
    reservedRamBytes: 2 * gib, availableRamBytes: 11 * gib, usableRamBytes: 9 * gib },
};

function render(parameters: ImageParameters) {
  return renderToStaticMarkup(<MemoryReport parameters={parameters} json={memoryExport(parameters)?.text ?? ""} />);
}

it("scales all bars to the largest reading even if the runtime exceeds the estimate", () => {
  const html = render({ ...cpu, memory });
  expect(html).toContain("512 × 512 px · 1 step");
  expect(html).toContain("11.00 GiB available at launch, with 2.00 GiB reserved");
  expect(html).toMatch(/Usable at launch.*width="90%".*9\.00 GiB/);
  expect(html).toMatch(/Estimated RAM.*width="80%".*8\.00 GiB/);
  expect(html).toMatch(/Peak working set.*width="100%".*10\.00 GiB/);
  expect(html).not.toMatch(/private|Vulkan VRAM estimates/);
});

it("preserves saved estimates when device-wide readings are missing", () => {
  const html = render({
    ...cpu, backend: "vulkan", vulkanDevice: { name: "Private device", index: 2 },
    memory: { ...memory, vramEstimate: { storedTotalBytes: 4 * gib, fp32TotalBytes: 6 * gib, reserveBytes: gib } },
  });
  expect(html).toContain("Vulkan VRAM estimates");
  expect(html).toContain("GPU memory readings were unavailable");
  expect(html).not.toMatch(/private|across all apps/i);
});

it("does not invent budgets or peaks for older rows", () => {
  expect(render(cpu)).toBe("");
  const html = render({ ...cpu, memory: { estimatedRamBytes: 8 * gib, peakWorkingSetBytes: null } });
  expect(html).toContain("Not reported");
  expect(html).toContain("predates the saved launch budget");
  expect(html).not.toContain("Usable at launch");
  expect(html.match(/<rect /g)).toHaveLength(1);
});
