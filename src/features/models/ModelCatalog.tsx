import { useEffect, useState } from "react";
import { AlertTriangle, ChevronDown, LoaderCircle, RefreshCw, Search, ShieldCheck, X } from "lucide-react";
import { bridge } from "../../services/bridge";
import type { CatalogSnapshot, ModelRecord } from "../../types/domain";
import { formatBytes } from "../../utils/format";
import { fitLabel, modelFitTitle } from "../chat/model-selection";
import { catalogMatch, filterCatalog } from "./catalog";

export function ModelCatalog({ models }: { models: ModelRecord[] }) {
  const [snapshot, setSnapshot] = useState<CatalogSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [quant, setQuant] = useState("");
  const [refresh, setRefresh] = useState(0);
  const [expanded, setExpanded] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    setSnapshot(null);
    setError(null);
    void bridge.getModelCatalog().then((data) => {
      if (current) setSnapshot(data);
    }).catch((reason) => {
      if (current) setError(reason?.message ?? "The model catalog could not be verified.");
    });
    return () => { current = false; };
  }, [refresh]);

  if (error) return <div role="alert" className="error-banner"><AlertTriangle size={16} />
    <span>{error}</span><button title="Retry verification" aria-label="Retry verification" type="button"
      onClick={() => setRefresh(refresh + 1)}><RefreshCw size={15} /></button></div>;
  if (!snapshot) return <div className="loading-state"><LoaderCircle className="spin" size={16} /> Verifying catalog...</div>;

  const { catalog, estimates } = snapshot;
  const matches = filterCatalog(catalog.entries, query, quant);
  const quants = [...new Set(catalog.entries.map((entry) => entry.quantization))];
  return <section aria-label="Model catalog">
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
          return <div key={entry.id}>
            <button className="catalog-row" type="button" aria-expanded={open} aria-controls={entry.id}
              onClick={() => setExpanded(open ? null : entry.id)}>
              <span className="model-primary"><strong>{entry.name}</strong>
                <span>{entry.format.toUpperCase()} / {entry.quantization}</span>
                {match && <small className={match === "Installed" ? "installed" : ""}>{match}</small>}
              </span>
              <span>{formatBytes(entry.sizeBytes)}</span>
              <span className="catalog-fit" title={fit && modelFitTitle(fit)}>
                {fit ? <><strong>{formatBytes(fit.estimatedRamBytes)}</strong>
                  <small className={fit.fit}>{fitLabel(fit.fit)}</small></> : "Unconfirmed"}
              </span>
              <span>{entry.license}</span>
              <ChevronDown size={16} />
            </button>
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
