import { useEffect, useRef, useState } from "react";
import { Images, LoaderCircle, Square } from "lucide-react";
import { bridge } from "../../services/bridge";
import { imageRunning, useAppStore } from "../../stores/app-store";
import type { ImageJob } from "../../types/domain";
import { formatMemory } from "../../utils/format";
import { ImagePreview } from "./ImagePreview";
import { VramHistory } from "./ImageVram";

const labels = {
  preparing: "Checking runtime and memory",
  running: "Generating on CPU",
  saving: "Checking and saving PNG",
  cancelling: "Stopping generation",
  completed: "Image saved",
  cancelled: "Generation cancelled",
  failed: "Generation failed",
};

function duration(seconds: number) {
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor(seconds / 60) % 60;
  if (hours) return `${hours}h ${minutes}m`;
  return minutes ? `${minutes}m ${seconds % 60}s` : `${seconds}s`;
}

function SamplingProgress({ completed, total, etaSeconds }: NonNullable<ImageJob["sampling"]>) {
  if (!Number.isInteger(completed) || !Number.isInteger(total) || completed < 1 || completed > total || total > 50) return null;
  const label = `${completed} of ${total} sampling steps`;
  const showEta = completed < total && etaSeconds != null && Number.isInteger(etaSeconds) && etaSeconds > 0;
  return <div className="image-sampling">
    <span>{label}</span>
    <progress value={completed} max={total} aria-label="Sampling progress" aria-valuetext={label} />
    {showEta && <span>About {duration(etaSeconds)} left in sampling</span>}
  </div>;
}

export function ImageJobView({ job, name }: { job: ImageJob; name?: string }) {
  const setView = useAppStore((state) => state.setActiveView);
  const panel = useRef<HTMLElement>(null);
  const active = imageRunning(job);
  const device = job.vulkanDevice;
  const [error, setError] = useState("");
  const [stopping, setStopping] = useState(false);

  useEffect(() => {
    if (active) panel.current?.scrollIntoView({ block: "nearest" });
  }, [active, job.id]);

  async function stop() {
    setStopping(true);
    setError("");
    try {
      await bridge.cancelImage(job.id);
    } catch {
      setStopping(false);
      setError("Could not stop generation. Try again.");
    }
  }

  return <section className="image-job" aria-label="Latest image job" ref={panel}>
    <div>
      {active && <LoaderCircle size={16} className="spin" />}
      <strong role="status">{job.phase === "running" && device ? "Generating on Vulkan" : labels[job.phase]}</strong>
      <span>{name && `${name} · `}{duration(job.elapsedSeconds)} · Seed {job.seed}</span>
      {job.phase === "completed" && <button type="button" className="secondary-button" onClick={() => setView("gallery")}>
        <Images size={15} /> Open Gallery
      </button>}
      {(job.phase === "preparing" || job.phase === "running") &&
        <button type="button" className="icon-button danger-action" disabled={stopping} title="Stop generation" aria-label="Stop generation" onClick={() => void stop()}>
          <Square size={15} />
        </button>}
    </div>
    {device && <p>Vulkan {device.index} · {device.name}</p>}
    {job.phase === "running" && job.sampling && <SamplingProgress {...job.sampling} />}
    {job.memory && <p>
      Estimated RAM {formatMemory(job.memory.estimatedRamBytes)}
      {" · "}Peak working set {job.memory.peakWorkingSetBytes === null ? "unavailable" : formatMemory(job.memory.peakWorkingSetBytes)}
    </p>}
    {device && job.memory && <VramHistory memory={job.memory} active={job.phase === "running"} />}
    {(job.error || error) && <p role="alert">{job.error || error}</p>}
    {job.phase === "completed" && <ImagePreview id={job.id} />}
    {job.path && <p className="image-path">{job.path}</p>}
  </section>;
}
