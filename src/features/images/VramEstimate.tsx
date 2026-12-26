import type { ImageVramEstimate } from "../../types/domain";
import { formatMemory } from "../../utils/format";

export function VramEstimate({ estimate, freeBytes, at }: {
  estimate: ImageVramEstimate;
  freeBytes?: number;
  at: "detection" | "launch";
}) {
  const { storedTotalBytes, fp32TotalBytes, reserveBytes } = estimate;
  const budget = freeBytes === undefined ? null : Math.max(0, freeBytes - reserveBytes);
  const storedOver = budget !== null && storedTotalBytes > budget;
  const fp32Over = budget !== null && fp32TotalBytes > budget;
  const warning = storedOver && fp32Over ? "Both estimates exceed the budget."
    : storedOver ? "The stored weight estimate exceeds the budget."
    : fp32Over ? "The FP32 estimate exceeds the budget." : null;

  return <section className="vram-estimate" aria-label="Vulkan VRAM estimates">
    <div className="vram-estimate-title">Vulkan VRAM estimates <span>Low confidence</span></div>
    <div className="vram-estimate-values">
      <div>With stored weights<b>{formatMemory(storedTotalBytes)}</b></div>
      <div>With FP32 weights<b>{formatMemory(fp32TotalBytes)}</b></div>
      <div>Budget at {at}<b>{budget === null ? "Unavailable" : formatMemory(budget)}</b></div>
    </div>
    {warning && <div className="vram-estimate-warning">{warning}</div>}
    <details>
      <summary>How these estimates work</summary>
      <div>Each assumes all weights on the GPU, using file size or four bytes per element,
        plus allowances for activations and workspace. Actual use can vary.</div>
      <div>{freeBytes === undefined
        ? `Free VRAM was unavailable at ${at}. The runtime requests a ${formatMemory(reserveBytes)} reserve.`
        : `The budget uses ${formatMemory(freeBytes)} free at ${at} minus the ${formatMemory(reserveBytes)} reserve.`}</div>
    </details>
  </section>;
}
