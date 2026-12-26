import type { DetectedVulkanDevice, ImageMemory, ImageVram } from "../../types/domain";
import { formatMemory as amount } from "../../utils/format";
import { VramEstimate } from "./VramEstimate";

export function VramSnapshot({ reading }: { reading: NonNullable<DetectedVulkanDevice["vram"]> }) {
  const { freeBytes, totalBytes } = reading;
  const label = `${amount(freeBytes)} free of ${amount(totalBytes)}`;
  return <div className="vram-snapshot">
    <strong>VRAM</strong>
    <meter min={0} max={totalBytes} value={freeBytes} aria-label="Free VRAM at detection" aria-valuetext={label} />
    <span>{label}</span>
    <span>All apps · At detection</span>
  </div>;
}

export function VramHistory({ memory, active = false }: { memory: ImageMemory; active?: boolean }) {
  const { vram, vramEstimate } = memory;
  return <>
    {vramEstimate && <VramEstimate estimate={vramEstimate} freeBytes={vram?.freeAtLaunchBytes} at="launch" />}
    {vram && <VramSamples report={vram} active={active} />}
  </>;
}

function VramSamples({ report, active }: { report: ImageVram; active: boolean }) {
  const { totalBytes, freeAtLaunchBytes, lowestFreeBytes, samples } = report;
  return <div className="vram-history">
    <strong>VRAM across all apps</strong>
    <span>{amount(freeAtLaunchBytes)} free of {amount(totalBytes)} at launch</span>
    {lowestFreeBytes === null
      ? <span>{active ? "Waiting for a sample…" : "No samples during generation"}</span>
      : <span>Lowest free {amount(lowestFreeBytes)} · {samples} {samples === 1 ? "sample" : "samples"}</span>}
  </div>;
}
