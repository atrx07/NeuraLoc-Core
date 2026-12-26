import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { VramEstimate } from "./VramEstimate";

const gib = 2 ** 30;
const plan = { storedTotalBytes: 4 * gib, fp32TotalBytes: 6 * gib, reserveBytes: gib };

function preview(freeBytes?: number, estimate = plan) {
  return renderToStaticMarkup(<VramEstimate estimate={estimate} freeBytes={freeBytes} at="detection" />);
}

it("shows alternative totals and subtracts the runtime reserve only once", () => {
  const html = preview(7 * gib);
  expect(html).toContain("Low confidence");
  expect(html).toContain("4.00 GiB");
  expect(html).toContain("6.00 GiB");
  expect(html).toContain("7.00 GiB free at detection minus the 1.00 GiB reserve");
  expect(html).not.toContain("exceed");
  expect(preview(7 * gib - 1)).toContain("The FP32 estimate exceeds the budget.");
  expect(preview(5 * gib)).toContain("The FP32 estimate exceeds the budget.");
});

it("distinguishes unknown VRAM, zero free and less free than the reserve", () => {
  expect(preview()).toContain("Free VRAM was unavailable at detection");
  expect(preview()).not.toContain("exceed");
  for (const free of [0, gib / 2, gib]) {
    const html = preview(free);
    expect(html).toContain("0 MiB");
    expect(html).toContain("Both estimates exceed the budget.");
    expect(html).not.toContain("Unavailable");
  }
});

it("handles an FP32 copy smaller than stored weights", () => {
  const html = preview(6 * gib, { ...plan, storedTotalBytes: 7 * gib, fp32TotalBytes: 3 * gib });
  expect(html).toContain("The stored weight estimate exceeds the budget.");
});
