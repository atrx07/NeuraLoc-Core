import type { ImageParameters } from "../../types/domain";
import { formatMemory } from "../../utils/format";
import { VramHistory } from "../images/ImageVram";

function Reading({ label, bytes, scale }: { label: string; bytes: number | null; scale: number }) {
  return <div>
    <dt>{label}</dt>
    <dd>
      <svg aria-hidden="true" width="100%" height="6">
        {bytes !== null && <rect width={`${100 * bytes / scale}%`} height="6" rx="3" />}
      </svg>
      {bytes === null ? "Not reported" : formatMemory(bytes)}
    </dd>
  </div>;
}

export function MemoryReport({ parameters, json }: { parameters: ImageParameters; json: string }) {
  const { memory, backend, width, height, steps } = parameters;
  if (!memory) return null;
  const { estimatedRamBytes, peakWorkingSetBytes, ramAtLaunch: plan } = memory;
  const scale = Math.max(plan?.usableRamBytes ?? 0, estimatedRamBytes, peakWorkingSetBytes ?? 0);

  return <section className="memory-report" aria-label="Image memory report">
    <div className="memory-summary" tabIndex={0} aria-label="Memory comparison">
      <h3>{plan && `${plan.family} · `}{backend === "vulkan" ? "Vulkan" : "CPU"}</h3>
      <p>{width} × {height} px · {steps} {steps === 1 ? "step" : "steps"}</p>
      <dl className="memory-readings">
        {plan && <Reading label="Usable at launch" bytes={plan.usableRamBytes} scale={scale} />}
        <Reading label="Estimated RAM" bytes={estimatedRamBytes} scale={scale} />
        <Reading label="Peak working set" bytes={peakWorkingSetBytes} scale={scale} />
      </dl>
      <p>{plan
        ? `${formatMemory(plan.availableRamBytes)} available at launch, with ${formatMemory(plan.reservedRamBytes)} reserved for the system.`
        : "This image predates the saved launch budget."} The peak covers only the image runtime’s resident memory.</p>
      {plan && <div className="memory-costs">
        <h4>RAM estimate <span>Low confidence</span></h4>
        <dl>
          <div><dt>Weights</dt><dd>{formatMemory(plan.weightBytes)}</dd></div>
          <div><dt>Activations</dt><dd>{formatMemory(plan.activationBytes)}</dd></div>
          <div><dt>Workspace</dt><dd>{formatMemory(plan.workspaceBytes)}</dd></div>
        </dl>
      </div>}
      {backend === "vulkan" && <>
        <VramHistory memory={memory} />
        {!memory.vram && <p>GPU memory readings were unavailable for this run.</p>}
      </>}
    </div>
    <div className="memory-file">
      <h3>JSON preview</h3>
      <p>The file contains the data below. It omits prompts, filenames, seeds and device identifiers.</p>
      <pre tabIndex={0} aria-label="Memory report JSON">{json}</pre>
    </div>
  </section>;
}
