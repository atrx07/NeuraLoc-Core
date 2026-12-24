import { useState } from "react";
import { Images, LoaderCircle, Square } from "lucide-react";
import { bridge } from "../../services/bridge";
import { imageRunning, useAppStore } from "../../stores/app-store";
import type { ImageJob } from "../../types/domain";
import { ImagePreview } from "./ImagePreview";

const labels = {
  preparing: "Checking runtime and memory",
  running: "Generating on CPU",
  saving: "Checking and saving PNG",
  cancelling: "Stopping generation",
  completed: "Image saved",
  cancelled: "Generation cancelled",
  failed: "Generation failed",
};

export function ImageJobView({ job, name }: { job: ImageJob; name?: string }) {
  const setView = useAppStore((state) => state.setActiveView);
  const [error, setError] = useState("");
  const [stopping, setStopping] = useState(false);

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

  return <section className="image-job" aria-label="Latest image job">
    <div>
      {imageRunning(job) && <LoaderCircle size={16} className="spin" />}
      <strong role="status">{labels[job.phase]}</strong>
      <span>{name ?? "CPU"} · {job.elapsedSeconds}s · Seed {job.seed}</span>
      {job.phase === "completed" && <button type="button" className="secondary-button" onClick={() => setView("gallery")}>
        <Images size={15} /> Open Gallery
      </button>}
      {(job.phase === "preparing" || job.phase === "running") &&
        <button type="button" className="icon-button danger-action" disabled={stopping} title="Stop generation" aria-label="Stop generation" onClick={() => void stop()}>
          <Square size={15} />
        </button>}
    </div>
    {(job.error || error) && <p role="alert">{job.error || error}</p>}
    {job.phase === "completed" && <ImagePreview id={job.id} />}
    {job.path && <p className="image-path">{job.path}</p>}
  </section>;
}
