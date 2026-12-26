import { Download, Pause, Play, RefreshCw, RotateCcw, Settings2 } from "lucide-react";
import { useState, type ReactNode } from "react";
import { bridge } from "../../services/bridge";
import { useAppStore } from "../../stores/app-store";
import type { CatalogEntry, ImageCatalogEntry, ModelDownload } from "../../types/domain";
import { formatDownloadSize } from "../../utils/format";
import { downloadAction, transferring } from "./catalog";

const labels: Record<ModelDownload["state"], string> = {
  queued: "Connecting", downloading: "Downloading", paused: "Paused",
  failed: "Failed", verifying: "Verifying SHA-256", completed: "Completed",
};

export function DownloadRow({ entry, job, online, installed, children }: {
  entry: CatalogEntry | ImageCatalogEntry; job?: ModelDownload; online: boolean; installed: boolean;
  children?: ReactNode;
}) {
  const busy = useAppStore((state) => state.downloads.some(transferring));
  const setView = useAppStore((state) => state.setActiveView);
  const [pending, setPending] = useState(false);
  const action = downloadAction(job, installed);
  const Icon = action === "Pause" ? Pause : action === "Resume" ? Play : action === "Retry" ? RefreshCw : Download;
  const canRestart = job && job.receivedBytes > 0 && (job.state === "failed" || job.state === "paused");
  const received = Math.min(entry.sizeBytes, job?.receivedBytes ?? 0);
  const percent = Math.floor(100 * received / entry.sizeBytes);

  async function run(restart = false) {
    if (pending && action !== "Pause") return;
    try {
      useAppStore.setState({ downloadError: null });
      if (action === "Pause") {
        await bridge.pauseModelDownload(entry.id);
        return;
      }
      setPending(true);
      const fresh = action === "Download" || action === "Reinstall" || !received;
      if (restart) {
        if (!await bridge.confirmRestartDownload(entry.fileName)) return;
      } else if (fresh && "licenseUrl" in entry && !await bridge.confirmImageDownload(entry)) return;
      const result = await bridge.startModelDownload(entry.id, restart);
      // The command also returns the terminal state if event delivery was interrupted.
      const store = useAppStore.getState();
      const last = store.downloads.find((row) => row.catalogId === entry.id);
      if (!last || transferring(last) || last.state !== result.state) store.updateDownload(result);
    } catch (reason) {
      const message = (reason as { message?: string })?.message ?? "Download request failed.";
      useAppStore.setState({ downloadError: message });
    } finally {
      setPending(false);
    }
  }

  return <div className="download-row">
    <div className="download-info">
      <strong>{entry.fileName}</strong>
      <span>{installed ? "Installed" : job ? labels[job.state] : "Hugging Face"}
        {job?.state === "verifying" && !installed && ` and ${entry.format === "gguf" ? "GGUF" : entry.format}`}
        {" / "}{job && !installed && job.state !== "completed" && `${percent}% / ${formatDownloadSize(received)} of `}{formatDownloadSize(entry.sizeBytes)}
      </span>
      {job && job.state !== "completed" && !installed &&
        <progress aria-label={`Download progress for ${entry.name}`} max={entry.sizeBytes} value={received} />}
      {job?.error && !installed && <span className="download-error" role="alert">{job.error}</span>}
      {!online && action && action !== "Pause" && <span>Internet access is off</span>}
    </div>
    {installed && !action && children}
    {action && <div className="download-actions">
      {online || action === "Pause" ? <>
        {canRestart && <button type="button" className="icon-button" disabled={busy || pending}
          title="Discard partial and restart" aria-label="Discard partial and restart" onClick={() => void run(true)}><RotateCcw size={15} /></button>}
        <button type="button" className={action === "Pause" ? "secondary-button" : "primary-button"}
          disabled={(pending || busy) && action !== "Pause"} onClick={() => void run()}>
          <Icon size={15} />{action}
        </button>
      </> : <button className="secondary-button" type="button" onClick={() => setView("settings")}>
        <Settings2 size={15} />Settings</button>}
    </div>}
  </div>;
}
