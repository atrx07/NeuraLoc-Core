import { useEffect, useState, type ReactNode } from "react";
import { AlertTriangle, ChevronDown, LoaderCircle, RefreshCw, Search, ShieldCheck, X } from "lucide-react";
import { bridge } from "../../services/bridge";
import { useAppStore } from "../../stores/app-store";
import { DownloadRow } from "./DownloadRow";
import { ImageCatalog } from "../images/ImageCatalog";
// Routing hint only. ImageCatalog independently verifies the signed entry and matches the job ID.
import { id as imageCatalogId } from "../../../catalog/image.json";
import type { CatalogSnapshot, ModelRecord } from "../../types/domain";
import { formatBytes, formatDownloadSize } from "../../utils/format";
import { fitLabel, modelFitTitle } from "../chat/model-selection";
import { catalogMatch, filterCatalog, installedCatalogModel } from "./catalog";

export function ModelCatalog({ models, downloadsOnly, browse, installedAction }: {
  models: ModelRecord[]; downloadsOnly?: boolean; browse?: () => void;
  installedAction?: (model: ModelRecord) => ReactNode;
}) {
  const downloads = useAppStore((state) => state.downloads);
  const downloadError = useAppStore((state) => state.downloadError);
  const [online, setOnline] = useState(false);
  const [snapshot, setSnapshot] = useState<CatalogSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [quant, setQuant] = useState("");
  const [refresh, setRefresh] = useState(0);
  const [expanded, setExpanded] = useState<string | null>(null);
  const needsChatCatalog = !downloadsOnly || downloads.some((job) => job.catalogId !== imageCatalogId);

  useEffect(() => {
    if (!needsChatCatalog) return;
    let current = true;
    setSnapshot(null);
    setError(null);
    void bridge.getSettings().then((settings) => {
      if (current) setOnline(settings.internetAccess);
    }).catch(() => { if (current) setOnline(false); });
    void bridge.getModelCatalog().then((data) => {
      if (current) setSnapshot(data);
    }).catch((reason) => {
      if (current) setError(reason?.message ?? "The model catalog could not be verified.");
    });
    return () => { current = false; };
  }, [refresh, needsChatCatalog]);

  const catalogStatus = error ? <div role="alert" className="error-banner"><AlertTriangle size={16} />
    <span>{error}</span><button title="Retry verification" aria-label="Retry verification" type="button"
      onClick={() => setRefresh(refresh + 1)}><RefreshCw size={15} /></button></div>
    : <div className="loading-state"><LoaderCircle className="spin" size={16} /> Verifying catalog...</div>;

  const warning = downloadError && <div className="error-banner" role="alert">{downloadError}</div>;
  if (downloadsOnly) return <section aria-label="Download history">
    {warning}
    {needsChatCatalog && !snapshot && catalogStatus}
    {downloads.length ? downloads.map((job) => {
      if (job.catalogId === imageCatalogId) return <ImageCatalog key={job.catalogId} historyJob={job} />;
      if (!snapshot) return null;
      const entry = snapshot.catalog.entries.find((item) => item.id === job.catalogId);
      return entry ? <DownloadRow key={entry.id} entry={entry} job={job} online={online}
        installed={catalogMatch(entry, models) === "Installed"} /> :
        <div className="warning-banner" key={job.catalogId}>{job.catalogId} is no longer in the signed catalog.</div>;
    }) : <div className="empty-state"><h2>No model downloads</h2>
      <button className="secondary-button" type="button" onClick={browse}><Search size={15} /> Browse catalog</button>
    </div>}
  </section>;
  if (!snapshot) return catalogStatus;
  const { catalog, estimates } = snapshot;
  const matches = filterCatalog(catalog.entries, query, quant);
  const quants = [...new Set(catalog.entries.map((entry) => entry.quantization))];
  return <section aria-label="Model catalog">
    {warning}
    <div className="catalog-filters">
      <span>{!snapshot.demo && <ShieldCheck size={16} />}
        {snapshot.demo ? "Demo" : "Signed catalog"} v{catalog.catalogVersion}</span>
      <label className="model-search"><Search size={15} />
        <input aria-label="Search catalog" type="search" placeholder="Search models, tags or license"
          value={query} onChange={(event) => setQuery(event.target.value)} />
      </label>
      <select aria-label="Quantization" value={quant} onChange={(event) => setQuant(event.target.value)}>
        <option value="">All quantizations</option>
        {quants.map((q) => <option key={q}>{q}</option>)}
      </select>
      <button className="icon-button" type="button" title="Recheck catalog and available RAM"
        aria-label="Recheck catalog and available RAM" onClick={() => setRefresh(refresh + 1)}><RefreshCw size={15} /></button>
    </div>
    {!matches.length ? <div className="empty-state"><Search size={24} /><h2>No matching models</h2>
      <button type="button" className="secondary-button" onClick={() => { setQuery(""); setQuant(""); }}>
        <X size={15} /> Clear filters</button></div> :
      <div className="catalog-list">
        <div className="catalog-row catalog-head"><span>Model</span><span>File size</span><span>CPU RAM estimate</span><span>License</span></div>
        {matches.map((entry) => {
          const fit = estimates.find((item) => item.modelId === entry.id);
          const match = catalogMatch(entry, models);
          const open = expanded === entry.id;
          const job = downloads.find((item) => item.catalogId === entry.id);
          const installed = installedAction && match === "Installed" && installedCatalogModel(entry, models);
          return <div key={entry.id}>
            <button className="catalog-row" type="button" aria-expanded={open} aria-controls={entry.id}
              onClick={() => setExpanded(open ? null : entry.id)}>
              <span className="model-primary"><strong>{entry.name}</strong>
                <span>{entry.format.toUpperCase()} / {entry.quantization}</span>
                {match && <small className={match === "Installed" ? "installed" : ""}>{match}</small>}
              </span>
              <span>{formatDownloadSize(entry.sizeBytes)}</span>
              <span className="catalog-fit" title={fit && modelFitTitle(fit)}>
                {fit ? <><strong>{formatBytes(fit.estimatedRamBytes)}</strong>
                  <small className={fit.fit}>{fitLabel(fit.fit)}</small></> : "Unconfirmed"}
              </span>
              <span>{entry.license}</span>
              <ChevronDown size={16} />
            </button>
            {!snapshot.demo && (open || (job && job.state !== "completed")) &&
              <DownloadRow entry={entry} job={job} online={online} installed={match === "Installed"}>
                {installed && installedAction?.(installed)}
              </DownloadRow>}
            <dl className="catalog-detail" id={entry.id} hidden={!open}>
              <dt>Asset</dt><dd>{entry.fileName} ({entry.sizeBytes.toLocaleString()} bytes)</dd>
              <dt>Source</dt><dd>{entry.url}</dd>
              <dt>SHA-256</dt><dd><code>{entry.sha256}</code></dd>
              <dt>Runtime</dt><dd>{entry.packageId}</dd>
              <dt>Model context</dt><dd>{entry.contextLength.toLocaleString()} tokens</dd>
              {fit && <><dt>CPU estimate</dt><dd>{modelFitTitle(fit)}</dd></>}
            </dl>
          </div>;
        })}
      </div>}
  </section>;
}
