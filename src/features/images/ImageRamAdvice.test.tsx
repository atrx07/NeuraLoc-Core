import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import type { ImagePreflight } from "../../types/domain";
import { ImageRamAdvice } from "./ImageRamAdvice";

const gib = 2 ** 30;
const report: ImagePreflight = {
  family: "SD 1.x",
  fit: "not_recommended", confidence: "low",
  weightBytes: 6 * gib, activationBytes: 2 * gib, workspaceBytes: gib,
  estimatedRamBytes: 9 * gib, reservedRamBytes: 2 * gib, availableRamBytes: 10 * gib, usableRamBytes: 8 * gib,
  smallerSize: { width: 640, height: 320, estimatedRamBytes: 7.78125 * gib },
};

function render(overrides: Partial<ImagePreflight> = {}, width = 1024, height = 512) {
  return renderToStaticMarkup(<ImageRamAdvice report={{ ...report, ...overrides }} width={width} height={height} allowRecheck />);
}

it("offers a separate check, and flags a change of aspect ratio only when needed", () => {
  const html = render();
  expect(html).toContain("1.00 GiB more free RAM");
  expect(html).toContain("7.78 GiB");
  expect(html).toContain("Try 640 × 320 and recheck");
  expect(html).toContain('type="submit" value="smaller"');
  expect(html).not.toContain("aspect ratio");
  expect(render({}, 960, 512)).toContain("changes the aspect ratio");
});

it("only offers a smaller check if the projection fits down to the last byte", () => {
  const smallerSize = { width: 256, height: 256, estimatedRamBytes: 8 * gib };
  expect(render({ smallerSize })).toContain("Try 256 × 256");
  const over = render({ smallerSize: { ...smallerSize, estimatedRamBytes: 8 * gib + 1 } });
  expect(over).toContain("&lt;1 MiB more free RAM");
  expect(over).not.toContain("<button");
  expect(render({ fit: "tight" })).toBe("");
  expect(render({ fit: "good" })).toBe("");
});

it("includes the full reserve in both shortfalls and avoids offering impossible sizes", () => {
  const html = render({ availableRamBytes: gib, usableRamBytes: 0,
    smallerSize: { width: 256, height: 256, estimatedRamBytes: 7.25 * gib } });
  expect(html).toContain("10.00 GiB more free RAM");
  expect(html).toContain("8.25 GiB more free RAM");
  expect(html).not.toContain("<button");
  expect(render({ smallerSize: undefined }, 256, 256)).toContain("smallest supported size");
  expect(render({ smallerSize: undefined })).not.toContain("<button");
});
