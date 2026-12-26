import { useEffect, useRef, useState } from "react";
import { AlertTriangle, CheckCircle2, FilePlus2, LoaderCircle, MemoryStick, RefreshCw, Search, Trash2, X } from "lucide-react";
import { ImageCatalog } from "./ImageCatalog";
import { ImageFitForm } from "./ImageFitForm";
import { ImageDevicePicker, type ImageTarget } from "./ImageDevicePicker";
import { ImageJobView } from "./ImageJobView";
import { imageRunning, useAppStore } from "../../stores/app-store";
import { bridge } from "../../services/bridge";
import type { ImageCheckpoint } from "../../types/domain";
import { formatDownloadSize } from "../../utils/format";

const labels = { ready: "Header checked", missing: "Missing", invalid: "Invalid", metadata_pending: "Unchecked" };

export function ImageLibrary() {
  const job = useAppStore((state) => state.imageJob);
  const preset = useAppStore((state) => state.imagePreset);
  const revision = useAppStore((state) => state.libraryRevision);
  const appliedPreset = useRef<typeof preset>(null);
  const [models, setModels] = useState<ImageCheckpoint[]>([]);
  const [target, setTarget] = useState<ImageTarget>({ device: null, ready: true });
  const [query, setQuery] = useState("");
  const [expanded, setExpanded] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>("loading");
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    void bridge.listImageCheckpoints().then((rows) => {
      if (!current) return;
      setModels(rows);
      if (preset && preset !== appliedPreset.current) {
        appliedPreset.current = preset;
        if (rows.some((row) => row.id === preset.modelId && row.verificationState === "ready")) {
          setExpanded(preset.modelId);
          setNotice(preset.backend === "vulkan"
            ? "Gallery settings loaded. Select a GPU again to use Vulkan, then enter a prompt and check RAM."
            : "Gallery settings loaded. Enter a new prompt and check RAM.");
        } else {
          setError(`Cannot reuse these settings. The original checkpoint is unavailable. Import or recheck ${preset.modelName}.`);
        }
      }
    }).catch((reason) => {
      if (current) setError(reason?.message ?? "Could not read image checkpoints.");
    }).finally(() => { if (current) setBusy((value) => value === "loading" ? null : value); });
    return () => { current = false; };
  }, [preset, revision]);

  async function change(action: "import" | "recheck" | "remove" | "refresh", model?: ImageCheckpoint) {
    if (busy) return;
    setBusy(model?.id ?? action);
    setExpanded(null);
    setNotice(null);
    setError(null);
    try {
      let id = model?.id;
      if (action === "import") {
        const imported = await bridge.importImageCheckpoint();
        if (!imported) return;
        id = imported;
        setQuery("");
      } else if (model && action === "recheck") {
        await bridge.recheckImageCheckpoint(model.id);
      } else if (model && action === "remove") {
        if (!await bridge.removeImageCheckpoint(model)) return;
      }
      const rows = await bridge.listImageCheckpoints();
      setModels(rows);
      const checked = rows.find((item) => item.id === id);
      if (checked?.verificationState === "ready") setNotice(`Header checked: ${checked.displayName}`);
      if (action === "remove") setNotice("Record removed. The checkpoint is still on disk.");
    } catch (reason) {
      if (action === "import") await bridge.listImageCheckpoints().then(setModels).catch(() => undefined);
      setError((reason as { message?: string })?.message ?? "The image library could not be updated.");
    } finally {
      setBusy(null);
    }
  }

  const term = query.trim().toLowerCase();
  const matches = models.filter((item) => [item.displayName, item.family, item.path]
    .some((text) => text.toLowerCase().includes(term)));
  return <section className="library-workspace image-library" aria-label="Image checkpoints">
    <div className="section-toolbar">
      <div><h2>Image checkpoints</h2><p>SD 1.x and SDXL base / Single-file .safetensors</p></div>
      <button className="primary-button" disabled={!!busy} onClick={() => void change("import")} type="button">
        {busy === "import" ? <LoaderCircle size={16} className="spin" /> : <FilePlus2 size={16} />} Import checkpoint
      </button>
    </div>
    <ImageDevicePicker target={target} onChange={setTarget} running={imageRunning(job)} />
    {job && <ImageJobView key={job.id} job={job} name={models.find((m) => m.id === job.modelId)?.displayName} />}
    {error && <div className="error-banner" role="alert"><AlertTriangle size={16} /><span>{error}</span>
      <button type="button" title="Refresh library" aria-label="Refresh library" onClick={() => void change("refresh")}><RefreshCw size={15} /></button>
      <button type="button" aria-label="Dismiss error" onClick={() => setError(null)}><X size={15} /></button>
    </div>}
    {notice && <div className="notice-banner" role="status"><CheckCircle2 size={16} /><span>{notice}</span>
      <button type="button" aria-label="Dismiss notice" onClick={() => setNotice(null)}><X size={15} /></button>
    </div>}
    {busy === "loading" ? <div className="loading-state"><LoaderCircle size={16} className="spin" /> Reading library...</div>
      : <ImageCatalog models={models} target={target} />}
    {busy !== "loading" && (!models.length ? <p className="image-library-hint">
      You can also import a trusted local checkpoint in place. Install the CPU or Vulkan runtime in Model Manager to generate images.
    </p> : <>
        <div className="catalog-filters">
          <span>{models.length} indexed / {formatDownloadSize(models.reduce((sum, model) => sum + model.sizeBytes, 0))}</span>
          <label className="model-search"><Search size={15} />
            <input type="search" aria-label="Search checkpoints" placeholder="Search name, family or path" value={query} onChange={(event) => setQuery(event.target.value)} />
          </label>
        </div>
        <ul className="checkpoint-list">
          {matches.map((model) => <li key={model.id}>
            <div className="model-primary"><strong title={model.displayName}>{model.displayName}</strong>
              <span title={model.path}>{model.path}</span></div>
            <div className="checkpoint-facts"><strong>{model.family}</strong>
              <span>{formatDownloadSize(model.sizeBytes)} / {model.tensorCount.toLocaleString()} tensors</span></div>
            <span className={`model-state ${model.verificationState}`}>{model.verificationState === "ready" && model.sha256 ? "SHA-256 verified" : labels[model.verificationState]}</span>
            <div className="row-actions">
              <button type="button" className="icon-button" disabled={!!busy || model.verificationState !== "ready"}
                title="Check RAM" aria-label={`Check RAM for ${model.displayName}`} aria-expanded={expanded === model.id}
                onClick={() => setExpanded(expanded === model.id ? null : model.id)}>
                <MemoryStick size={16} />
              </button>
              <button type="button" className="icon-button" disabled={!!busy} title="Recheck header" aria-label={`Recheck ${model.displayName}`} onClick={() => void change("recheck", model)}>
                {busy === model.id ? <LoaderCircle size={15} className="spin" /> : <RefreshCw size={15} />}
              </button>
              <button type="button" className="icon-button danger-action" disabled={!!busy || (imageRunning(job) && job?.modelId === model.id)} title="Remove library record" aria-label={`Remove ${model.displayName}`} onClick={() => void change("remove", model)}>
                <Trash2 size={15} />
              </button>
            </div>
            {model.verificationError && <small role="alert">{model.verificationError}</small>}
            {expanded === model.id && <ImageFitForm model={model} target={target} preset={preset?.modelId === model.id ? preset : null} />}
          </li>)}
        </ul>
        {!matches.length && <div className="empty-state"><h2>No matching checkpoints</h2>
          <button type="button" className="secondary-button" onClick={() => setQuery("")}>Clear search</button></div>}
      </>)}
  </section>;
}
