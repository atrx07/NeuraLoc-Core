import { useEffect, useState } from "react";
import { AlertTriangle, ChevronDown, LoaderCircle, RefreshCw, ShieldCheck } from "lucide-react";
import { bridge } from "../../services/bridge";
import { useAppStore } from "../../stores/app-store";
import type { ImageCatalogSnapshot, ImageCheckpoint, ModelDownload } from "../../types/domain";
import { formatDownloadSize, formatMemory } from "../../utils/format";
import { catalogMatch } from "../models/catalog";
import { DownloadRow } from "../models/DownloadRow";
import type { ImageTarget } from "./ImageDevicePicker";
import { VramEstimate } from "./VramEstimate";

type CatalogSource = { models: ImageCheckpoint[]; target: ImageTarget; historyJob?: never }
  | { historyJob: ModelDownload; models?: never; target?: never };

export function ImageCatalog({ models, historyJob, target }: CatalogSource) {
  const [refresh, setRefresh] = useState(0);
  const [error, setError] = useState("");
  const [data, setData] = useState<{
    snapshot: ImageCatalogSnapshot; online: boolean; library: ImageCheckpoint[];
  } | null>(null);
  const job = useAppStore((state) => historyJob ?? state.downloads.find((row) => row.catalogId === data?.snapshot.entry.id));
  const requestError = useAppStore((state) => state.downloadError);
  const history = !!historyJob;
  const completed = historyJob?.state === "completed";
  const retry = () => setRefresh((n) => n + 1);

  useEffect(() => {
    let current = true;
    setError("");
    void Promise.all([
      bridge.getImageCatalog(),
      bridge.getSettings().then((settings) => settings.internetAccess).catch(() => false),
      history ? bridge.listImageCheckpoints() : [],
    ]).then(([snapshot, online, library]) => {
      if (current) setData({ snapshot, online, library });
    }).catch((reason) => {
      if (!current) return;
      setData(null);
      setError(reason?.message ?? "Could not load the signed image catalog.");
    });
    return () => { current = false; };
  }, [refresh, history, completed]);

  if (error) return <div role="alert" className="error-banner"><AlertTriangle size={16} /><span>{error}</span>
    <button type="button" aria-label="Retry image catalog" onClick={retry}><RefreshCw size={15} /></button></div>;
  if (!data) return <div className="loading-state"><LoaderCircle size={16} className="spin" /> Checking image catalog…</div>;
  if (historyJob && data.snapshot.entry.id !== historyJob.catalogId) {
    return <div className="warning-banner">{historyJob.catalogId} is no longer in the signed catalog.</div>;
  }

  return <>
    {!history && requestError && <div className="error-banner" role="alert">{requestError}</div>}
    <ImageOffer snapshot={data.snapshot} models={models ?? data.library} job={job}
      history={history} target={target} online={data.online} onRefresh={retry} />
  </>;
}

export function ImageOffer({ snapshot, models, job, history, target, online, onRefresh }: {
  snapshot: ImageCatalogSnapshot; models: ImageCheckpoint[]; job?: ModelDownload;
  history: boolean; target?: ImageTarget; online: boolean; onRefresh: () => void;
}) {
  const { entry, estimate, side, demo } = snapshot;
  const match = catalogMatch(entry, models);
  const installed = match === "Installed";
  const [expanded, setExpanded] = useState(false);
  const setView = useAppStore((state) => state.setActiveView);
  const compact = !history && models.length > 0 && (!job || job.state === "completed");
  const open = !compact || expanded;

  return <section className="image-offer" aria-label="Image catalog">
    {compact && <button type="button" className="image-offer-toggle" aria-expanded={open} onClick={() => setExpanded(!expanded)}>
      <span>{installed ? "Installed" : "Get a checkpoint"}</span>
      {entry.name} · {entry.precision} · {formatDownloadSize(entry.sizeBytes)} <ChevronDown size={15} />
    </button>}
    {open && <>
      <div className="image-offer-body">
        <div className="image-offer-title">
          <h3>{entry.name}</h3>
          <span>{entry.precision} · {formatDownloadSize(entry.sizeBytes)}</span>
          <span>{demo ? "Browser demo" : <><ShieldCheck size={15} /> Signed catalog</>}</span>
        </div>
        <p>Comfy-Org on Hugging Face · {entry.license}</p>
        {!history && <div className="image-offer-ram">
          <div role="status">
            {estimate ? <>
              <span>{side} × {side} · {formatMemory(estimate.estimatedRamBytes)} RAM estimated · {formatMemory(estimate.usableRamBytes)} usable</span>
              {estimate.fit === "not_recommended" && <strong>Generation needs about {formatMemory(
                estimate.estimatedRamBytes + estimate.reservedRamBytes - estimate.availableRamBytes
              )} more free RAM.</strong>}
              {estimate.fit === "tight" && <strong>Little RAM would remain after generation starts.</strong>}
            </> : <span>RAM estimate unavailable. Check RAM before generating.</span>}
          </div>
          {!demo && <button type="button" className="icon-button" aria-label="Recheck catalog RAM" title="Recheck catalog RAM" onClick={onRefresh}>
            <RefreshCw size={15} />
          </button>}
        </div>}
        {!history && target?.device && target.ready && estimate?.vramEstimate &&
          <VramEstimate estimate={estimate.vramEstimate} freeBytes={target.reading?.freeBytes} at="detection" />}
        <details>
          <summary>Source, license and checksum</summary>
          <dl className="catalog-detail">
            <dt>License</dt><dd>{entry.licenseUrl}</dd>
            <dt>Source</dt><dd>{entry.url}</dd>
            <dt>SHA-256</dt><dd><code>{entry.sha256}</code></dd>
            <dt>File</dt><dd>{entry.fileName} · {entry.sizeBytes.toLocaleString()} bytes · {entry.tensorCount.toLocaleString()} tensors</dd>
            <dt>Disk space</dt><dd>Remaining download plus 512 MiB</dd>
            {estimate && <><dt>RAM estimate</dt><dd>Low confidence · One image · {formatMemory(estimate.reservedRamBytes)} system reserve. This estimate excludes GPU memory.</dd></>}
          </dl>
        </details>
        {match === "Unverified match" && <p className="image-offer-warning">A local file matches the name and size. Its checksum is unverified.</p>}
      </div>
      {!demo && <DownloadRow entry={entry} job={job} online={online} installed={installed}>
        {history && <button type="button" className="secondary-button" onClick={() => setView("images")}>Open Images</button>}
      </DownloadRow>}
    </>}
  </section>;
}
