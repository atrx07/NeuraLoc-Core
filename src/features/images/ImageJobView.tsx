import { useEffect, useState } from "react";
import { LoaderCircle, Square } from "lucide-react";
import { bridge } from "../../services/bridge";
import { imageRunning } from "../../stores/app-store";
import type { ImageJob } from "../../types/domain";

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
  const [preview, setPreview] = useState<string>();
  const [error, setError] = useState("");
  const [stopping, setStopping] = useState(false);
  useEffect(() => {
    if (job.phase !== "completed") return;
    let disposed = false;
    let url: string | undefined;
    void bridge.getImagePreview(job.id).then((bytes) => {
      if (disposed) return;
      url = URL.createObjectURL(new Blob([bytes], { type: "image/png" }));
      setPreview(url);
    }).catch(() => { if (!disposed) setError("Preview unavailable. The saved file is still on disk."); });
    return () => { disposed = true; if (url) URL.revokeObjectURL(url); };
  }, [job.id, job.phase]);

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
      {(job.phase === "preparing" || job.phase === "running") &&
        <button type="button" className="icon-button danger-action" disabled={stopping} title="Stop generation" aria-label="Stop generation" onClick={() => void stop()}>
          <Square size={15} />
        </button>}
    </div>
    {(job.error || error) && <p role="alert">{job.error || error}</p>}
    {preview && <img src={preview} alt="Generated image" />}
    {job.path && <p className="image-path">{job.path}</p>}
  </section>;
}
