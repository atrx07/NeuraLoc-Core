import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Activity,
  AlertTriangle,
  Boxes,
  CheckCircle2,
  Cpu,
  Download,
  FileArchive,
  FilePlus2,
  FolderSearch,
  LoaderCircle,
  Play,
  RefreshCw,
  Search,
  ShieldCheck,
  Square,
  SquareTerminal,
  Trash2,
  X,
} from "lucide-react";
import { bridge } from "../../services/bridge";
import { useAppStore } from "../../stores/app-store";
import type {
  EnginePackageStatus,
  EngineRuntimeStatus,
  ModelRecord,
  ModelScanProgress,
  ModelScanSummary,
  ModelVerificationState,
} from "../../types/domain";
import { formatBytes } from "../../utils/format";
import { MemoryRetryButton } from "./MemoryRetryButton";
import { ModelCatalog } from "./ModelCatalog";
import { modelAdvisory, modelBlock, modelMetadataLabels, runtimeBlock } from "./model-format";

const stateLabels: Record<ModelVerificationState, string> = {
  metadata_pending: "Inspecting",
  ready: "Ready",
  invalid: "Invalid",
  missing: "Missing",
};

export function ModelManagerView() {
  const [catalogOpen, setCatalogOpen] = useState(false);
  const downloadsOpen = useAppStore((state) => state.activeView === "downloads");
  const setView = useAppStore((state) => state.setActiveView);
  const libraryRevision = useAppStore((state) => state.libraryRevision);
  function openLibrary(catalog: boolean) {
    setCatalogOpen(catalog);
    setView("models");
  }
  const [models, setModels] = useState<ModelRecord[]>([]);
  const [enginePackages, setEnginePackages] = useState<EnginePackageStatus[]>([]);
  const [runtimeStatus, setRuntimeStatus] = useState<EngineRuntimeStatus | null>(null);
  const [runtimeLogs, setRuntimeLogs] = useState<string[]>([]);
  const [showRuntimeLogs, setShowRuntimeLogs] = useState(false);
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(true);
  const [operation, setOperation] = useState<"import" | "scan" | null>(null);
  const [workingModelId, setWorkingModelId] = useState<string | null>(null);
  const [runtimeOperation, setRuntimeOperation] = useState<"download" | "import" | "verify" | "uninstall" | null>(null);
  const [engineOperation, setEngineOperation] = useState<"start" | "stop" | "health" | null>(null);
  const [progress, setProgress] = useState<ModelScanProgress | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const loadModels = useCallback(async (showLoading = true) => {
    if (showLoading) setLoading(true);
    try {
      setModels(await bridge.listModels());
    } catch (caught) {
      setError(errorMessage(caught, "The model library could not be loaded."));
    } finally {
      if (showLoading) setLoading(false);
    }
  }, []);

  const loadEnginePackages = useCallback(async () => {
    try {
      setEnginePackages(await bridge.listEnginePackages());
    } catch (caught) {
      setError(errorMessage(caught, "The engine package status could not be loaded."));
    }
  }, []);

  const loadEngineStatus = useCallback(async () => {
    try {
      setRuntimeStatus(await bridge.getEngineStatus());
    } catch (caught) {
      setError(errorMessage(caught, "The llama.cpp runtime status could not be loaded."));
    }
  }, []);

  useEffect(() => {
    void loadModels();
  }, [loadModels, libraryRevision]);

  useEffect(() => {
    void loadEnginePackages();
    void loadEngineStatus();
  }, [loadEnginePackages, loadEngineStatus]);

  useEffect(() => {
    let disposed = false;
    let unlistenState: () => void = () => {};
    let unlistenLogs: () => void = () => {};
    void bridge.onEngineStateChanged((status) => setRuntimeStatus(status)).then((unlisten) => {
      if (disposed) unlisten(); else unlistenState = unlisten;
    });
    void bridge.onEngineLogLines((batch) => {
      setRuntimeLogs((current) => [...current, ...batch.lines].slice(-200));
    }).then((unlisten) => {
      if (disposed) unlisten(); else unlistenLogs = unlisten;
    });
    return () => {
      disposed = true;
      unlistenState();
      unlistenLogs();
    };
  }, []);

  useEffect(() => {
    if (engineOperation !== "start") return;
    const timer = window.setInterval(() => void loadEngineStatus(), 500);
    return () => window.clearInterval(timer);
  }, [engineOperation, loadEngineStatus]);

  const filteredModels = useMemo(() => {
    const needle = query.trim().toLocaleLowerCase();
    if (!needle) return models;
    return models.filter((model) => [
      model.displayName,
      model.path,
      model.family ?? "",
      model.ggufMetadata?.quantization ?? "",
      model.verificationState,
    ].some((value) => value.toLocaleLowerCase().includes(needle)));
  }, [models, query]);

  const readyCount = models.filter((model) => !modelBlock(model)).length;
  const totalBytes = models.reduce((total, model) => total + model.sizeBytes, 0);

  async function importFile() {
    clearMessages();
    try {
      const path = await bridge.chooseModelFile();
      if (!path) return;
      setOperation("import");
      const outcome = await bridge.importModel(path);
      await loadModels(false);
      if (outcome.model.verificationState === "invalid") {
        setError(outcome.model.verificationError ?? "The selected GGUF file is invalid.");
      } else {
        setNotice(outcome.alreadyIndexed
          ? `${outcome.model.displayName} was already indexed and has been reverified.`
          : `${outcome.model.displayName} was added to the local library.`);
      }
    } catch (caught) {
      setError(errorMessage(caught, "The model could not be imported."));
    } finally {
      setOperation(null);
    }
  }

  async function scanFolder() {
    clearMessages();
    let unlisten: () => void = () => {};
    try {
      const path = await bridge.chooseModelFolder();
      if (!path) return;
      const scanId = crypto.randomUUID();
      setOperation("scan");
      setProgress(emptyProgress(scanId));
      unlisten = await bridge.onModelScanProgress(scanId, setProgress);
      const summary = await bridge.scanModelFolder(scanId, path);
      await loadModels(false);
      setNotice(scanSummary(summary));
      if (summary.issues.length > 0) {
        setError(`${summary.invalid} model file(s) failed verification. Invalid records remain visible for inspection.`);
      }
    } catch (caught) {
      setError(errorMessage(caught, "The model folder scan failed."));
    } finally {
      unlisten();
      setOperation(null);
      setProgress(null);
    }
  }

  async function cancelScan() {
    if (!progress) return;
    await bridge.cancelModelScan(progress.scanId);
  }

  async function reverify(model: ModelRecord) {
    clearMessages();
    setWorkingModelId(model.id);
    try {
      const updated = await bridge.reverifyModel(model.id);
      await loadModels(false);
      setNotice(`${updated.displayName} verification is ${stateLabels[updated.verificationState].toLocaleLowerCase()}.`);
    } catch (caught) {
      setError(errorMessage(caught, "The model could not be reverified."));
    } finally {
      setWorkingModelId(null);
    }
  }

  async function removeRecord(model: ModelRecord) {
    clearMessages();
    if (!await bridge.confirmRemoveModel(model.displayName)) return;
    setWorkingModelId(model.id);
    try {
      await bridge.removeModelRecord(model.id);
      await loadModels(false);
      setNotice(`${model.displayName} was removed from the library. Its GGUF file was not deleted.`);
    } catch (caught) {
      setError(errorMessage(caught, "The model record could not be removed."));
    } finally {
      setWorkingModelId(null);
    }
  }

  async function downloadRuntime(packageStatus: EnginePackageStatus) {
    clearMessages();
    setRuntimeOperation("download");
    try {
      const installed = await bridge.installEnginePackage(packageStatus.manifest.id);
      await loadEnginePackages();
      await loadEngineStatus();
      setNotice(`llama.cpp ${installed.version} CPU runtime installed and verified.`);
    } catch (caught) {
      setError(errorMessage(caught, "The llama.cpp runtime could not be installed."));
    } finally {
      setRuntimeOperation(null);
    }
  }

  async function importRuntime(packageStatus: EnginePackageStatus) {
    clearMessages();
    try {
      const path = await bridge.chooseEnginePackageArchive();
      if (!path) return;
      setRuntimeOperation("import");
      const installed = await bridge.importEnginePackage(packageStatus.manifest.id, path);
      await loadEnginePackages();
      await loadEngineStatus();
      setNotice(`Offline llama.cpp ${installed.version} CPU runtime installed and verified.`);
    } catch (caught) {
      setError(errorMessage(caught, "The offline llama.cpp package could not be installed."));
    } finally {
      setRuntimeOperation(null);
    }
  }

  async function verifyRuntime(packageStatus: EnginePackageStatus) {
    clearMessages();
    setRuntimeOperation("verify");
    try {
      const installed = await bridge.verifyEnginePackage(packageStatus.manifest.id);
      await loadEnginePackages();
      setNotice(`llama.cpp ${installed.version} runtime files passed verification.`);
    } catch (caught) {
      await loadEnginePackages();
      setError(errorMessage(caught, "The llama.cpp runtime failed verification."));
    } finally {
      await loadEngineStatus();
      setRuntimeOperation(null);
    }
  }

  async function uninstallRuntime(packageStatus: EnginePackageStatus) {
    clearMessages();
    if (!await bridge.confirmUninstallEnginePackage(packageStatus.manifest.version)) return;
    setRuntimeOperation("uninstall");
    try {
      await bridge.uninstallEnginePackage(packageStatus.manifest.id);
      await loadEnginePackages();
      await loadEngineStatus();
      setNotice(`llama.cpp ${packageStatus.manifest.version} runtime uninstalled. Model files were not changed.`);
    } catch (caught) {
      setError(errorMessage(caught, "The llama.cpp runtime could not be uninstalled."));
    } finally {
      setRuntimeOperation(null);
    }
  }

  async function startModel(model: ModelRecord, retrySessionId?: string) {
    clearMessages();
    setWorkingModelId(model.id);
    setEngineOperation("start");
    setRuntimeLogs([]);
    setShowRuntimeLogs(false);
    try {
      const status = await bridge.startEngine(model.id, retrySessionId);
      setRuntimeStatus(status);
      setNotice(`${model.displayName} is loaded in llama.cpp ${status.backendVersion ?? ""}.`.trim());
    } catch (caught) {
      try {
        const status = await bridge.getEngineStatus();
        setRuntimeStatus(status);
        const memoryFailure = caught && typeof caught === "object" && "code" in caught && caught.code === "engine_out_of_memory";
        if (status.lifecycle === "stopped" && !memoryFailure) {
          setNotice("Model loading was cancelled. Retained logs are still available.");
        } else {
          setError(errorMessage(caught, "The model could not be loaded into llama.cpp."));
        }
      } catch {
        setError(errorMessage(caught, "The model could not be loaded into llama.cpp."));
      }
    } finally {
      void loadModels(false);
      setWorkingModelId(null);
      setEngineOperation(null);
    }
  }

  async function stopRuntime() {
    if (!runtimeStatus?.sessionId) return;
    clearMessages();
    setEngineOperation("stop");
    try {
      const status = await bridge.stopEngine(runtimeStatus.sessionId);
      setRuntimeStatus(status);
      setNotice("The llama.cpp session stopped. Retained logs are still available.");
    } catch (caught) {
      setError(errorMessage(caught, "The llama.cpp session could not be stopped."));
    } finally {
      setEngineOperation(null);
    }
  }

  async function checkRuntimeHealth() {
    clearMessages();
    setEngineOperation("health");
    try {
      const health = await bridge.getEngineHealth();
      setNotice(health.detail);
    } catch (caught) {
      setError(errorMessage(caught, "The llama.cpp health check failed."));
    } finally {
      setEngineOperation(null);
    }
  }

  async function toggleRuntimeLogs() {
    const next = !showRuntimeLogs;
    setShowRuntimeLogs(next);
    if (next && runtimeStatus?.sessionId) {
      try {
        const snapshot = await bridge.getEngineLogs(runtimeStatus.sessionId);
        setRuntimeLogs(snapshot.lines.slice(-200));
      } catch (caught) {
        setError(errorMessage(caught, "The retained engine logs could not be loaded."));
      }
    }
  }

  function clearMessages() {
    setError(null);
    setNotice(null);
  }

  const retryModel = runtimeStatus?.memoryRetryContext && !runtimeBlock(runtimeStatus)
    ? models.find((model) => model.id === runtimeStatus.modelId && !modelBlock(model))
    : null;

  return (
    <div className="library-workspace model-library">
      <div className="section-toolbar">
        <div><h2>{downloadsOpen ? "Model downloads" : catalogOpen ? "Model catalog" : "Local model library"}</h2>
          <p>{downloadsOpen || catalogOpen ? "Bundled GGUF models for llama.cpp / Windows CPU" : "GGUF files are indexed in place and inspected before any engine can load them."}</p></div>
        <div className="toolbar-actions">
          <button className="secondary-button" disabled={operation !== null} onClick={() => void scanFolder()} type="button">
            <FolderSearch size={16} /> Scan folder
          </button>
          <button className="primary-button" disabled={operation !== null} onClick={() => void importFile()} type="button">
            {operation === "import" ? <LoaderCircle className="spin" size={16} /> : <FilePlus2 size={16} />} Import GGUF
          </button>
        </div>
      </div>

      <div className="tab-row">
        <button className={!catalogOpen && !downloadsOpen ? "active" : ""} type="button" aria-pressed={!catalogOpen && !downloadsOpen} onClick={() => openLibrary(false)}>Installed</button>
        <button className={catalogOpen && !downloadsOpen ? "active" : ""} type="button" aria-pressed={catalogOpen && !downloadsOpen} onClick={() => openLibrary(true)}>Catalog</button>
        <button className={downloadsOpen ? "active" : ""} type="button" aria-pressed={downloadsOpen} onClick={() => setView("downloads")}>Downloads</button>
      </div>

      {error && <div className="error-banner"><AlertTriangle size={17} /><span>{error}</span><button aria-label="Dismiss error" onClick={() => setError(null)} type="button"><X size={15} /></button></div>}
      {notice && <div className="notice-banner"><CheckCircle2 size={17} /><span>{notice}</span><button aria-label="Dismiss notice" onClick={() => setNotice(null)} type="button"><X size={15} /></button></div>}

      {progress && <ScanProgress progress={progress} onCancel={() => void cancelScan()} />}

      {catalogOpen || downloadsOpen ? <ModelCatalog models={models} downloadsOnly={downloadsOpen} browse={() => openLibrary(true)} /> : <>
      {enginePackages.map((packageStatus) => (
        <RuntimePackage
          key={packageStatus.manifest.id}
          operation={runtimeOperation}
          packageStatus={packageStatus}
          onDownload={() => void downloadRuntime(packageStatus)}
          onImport={() => void importRuntime(packageStatus)}
          onUninstall={() => void uninstallRuntime(packageStatus)}
          onVerify={() => void verifyRuntime(packageStatus)}
        />
      ))}

      {runtimeStatus && <RuntimeSession
        logs={runtimeLogs}
        operation={engineOperation}
        showLogs={showRuntimeLogs}
        status={runtimeStatus}
        onMemoryRetry={retryModel && !runtimeOperation && !workingModelId
          ? (id) => void startModel(retryModel, id) : null}
        onHealth={() => void checkRuntimeHealth()}
        onStop={() => void stopRuntime()}
        onToggleLogs={() => void toggleRuntimeLogs()}
      />}

      <div className="library-summary">
        <div><span>Indexed</span><strong>{models.length}</strong></div>
        <div><span>Ready</span><strong>{readyCount}</strong></div>
        <div><span>Library size</span><strong>{formatBytes(totalBytes)}</strong></div>
        <label className="model-search"><Search size={15} /><input aria-label="Search models" onChange={(event) => setQuery(event.target.value)} placeholder="Search name, family, quantization, or path" value={query} /></label>
      </div>

      {loading ? <div className="loading-state"><LoaderCircle className="spin" size={18} /> Loading model library...</div> : filteredModels.length > 0 ? (
        <div className="model-table-wrap">
          <table className="model-table">
            <thead><tr><th>Model</th><th>Metadata</th><th>Size</th><th>Verification</th><th><span className="sr-only">Actions</span></th></tr></thead>
            <tbody>{filteredModels.map((model) => {
              const metadata = modelMetadataLabels(model);
              const working = workingModelId === model.id;
              const engineActive = isEngineActive(runtimeStatus);
              const loadedHere = runtimeStatus?.modelId === model.id;
              const stop = loadedHere && engineActive;
              const block = modelBlock(model) ?? runtimeBlock(runtimeStatus);
              const note = model.verificationError ?? block ?? modelAdvisory(model);
              return <tr key={model.id}>
                <td><div className="model-primary"><strong>{model.displayName}</strong><span title={model.path}>{model.path}</span></div></td>
                <td><div className="model-metadata">{metadata.length > 0 ? metadata.map((label) => <span key={label}>{label}</span>) : <em>Metadata unavailable</em>}</div></td>
                <td className="model-size">{formatBytes(model.sizeBytes)}</td>
                <td><div className="verification-cell">
                  <span className={`model-state ${model.verificationState}`}>{model.verificationState === "ready" && modelBlock(model) ? "Component" : stateLabels[model.verificationState]}</span>
                  {note && <small className={model.verificationError ? undefined : "model-note"} title={note}>{note}</small>}
                </div></td>
                <td><div className="row-actions">
                  <button
                    className={`icon-button ${loadedHere && engineActive ? "danger-action" : ""}`}
                    disabled={stop ? engineOperation === "stop" : working || !!engineOperation || !!runtimeOperation || !!block || engineActive}
                    onClick={() => loadedHere && engineActive ? void stopRuntime() : void startModel(model)}
                    title={stop ? "Stop loaded model" : block ?? (engineActive ? "Another model is loaded" : "Load model")}
                    type="button"
                  >{working && engineOperation === "start" ? <LoaderCircle className="spin" size={16} /> : loadedHere && engineActive ? <Square size={15} /> : <Play size={16} />}</button>
                  <button className="icon-button" disabled={working} onClick={() => void reverify(model)} title="Reverify model" type="button">{working ? <LoaderCircle className="spin" size={16} /> : <RefreshCw size={16} />}</button>
                  <button className="icon-button danger-action" disabled={working} onClick={() => void removeRecord(model)} title="Remove library record" type="button"><Trash2 size={16} /></button>
                </div></td>
              </tr>;
            })}</tbody>
          </table>
        </div>
      ) : models.length === 0 ? (
        <div className="empty-state"><span><Boxes size={27} /></span><h2>No local models indexed</h2><p>Import one GGUF file or scan a folder. Files remain in their original location.</p><button className="primary-button" onClick={() => void importFile()} type="button"><FilePlus2 size={16} /> Import GGUF</button></div>
      ) : (
        <div className="empty-state"><span><Search size={27} /></span><h2>No matching models</h2><p>Try a different name, family, quantization, or path.</p><button className="secondary-button" onClick={() => setQuery("")} type="button"><X size={16} /> Clear search</button></div>
      )}
      </>}
    </div>
  );
}

function RuntimePackage({
  packageStatus,
  operation,
  onDownload,
  onImport,
  onVerify,
  onUninstall,
}: {
  packageStatus: EnginePackageStatus;
  operation: "download" | "import" | "verify" | "uninstall" | null;
  onDownload: () => void;
  onImport: () => void;
  onVerify: () => void;
  onUninstall: () => void;
}) {
  const { manifest, installation } = packageStatus;
  const state = installation?.state ?? "missing";
  const ready = state === "ready";
  const busy = operation !== null;
  const stateLabel = installation ? {
    installing: "Installing",
    ready: "Verified",
    invalid: "Invalid",
    missing: "Missing",
  }[installation.state] : "Not installed";
  return <section className="runtime-package">
    <span className="runtime-icon"><Cpu size={19} /></span>
    <div className="runtime-copy">
      <div><strong>llama.cpp CPU runtime</strong><span className={`model-state ${state}`}>{stateLabel}</span></div>
      <p>{manifest.version} · Windows x64 · {formatBytes(manifest.archiveSizeBytes)}</p>
      {installation?.error && <small title={installation.error}>{installation.error}</small>}
    </div>
    <div className="runtime-actions">
      {ready ? <>
        <button className="secondary-button" disabled={busy} onClick={onVerify} type="button">
          {operation === "verify" ? <LoaderCircle className="spin" size={16} /> : <ShieldCheck size={16} />} Verify
        </button>
        <button className="icon-button danger-action" disabled={busy} onClick={onUninstall} title="Uninstall runtime" type="button">
          {operation === "uninstall" ? <LoaderCircle className="spin" size={16} /> : <Trash2 size={16} />}
        </button>
      </> : <>
        <button className="secondary-button" disabled={busy} onClick={onImport} type="button">
          {operation === "import" ? <LoaderCircle className="spin" size={16} /> : <FileArchive size={16} />} Offline package
        </button>
        <button className="primary-button" disabled={busy} onClick={onDownload} type="button">
          {operation === "download" ? <LoaderCircle className="spin" size={16} /> : <Download size={16} />} Install
        </button>
      </>}
    </div>
  </section>;
}

function RuntimeSession({
  status,
  logs,
  operation,
  showLogs,
  onMemoryRetry,
  onHealth,
  onStop,
  onToggleLogs,
}: {
  status: EngineRuntimeStatus;
  logs: string[];
  operation: "start" | "stop" | "health" | null;
  showLogs: boolean;
  onMemoryRetry: ((id: string) => void) | null;
  onHealth: () => void;
  onStop: () => void;
  onToggleLogs: () => void;
}) {
  const active = isEngineActive(status);
  const sessionId = status.sessionId;
  const tone = status.lifecycle === "ready"
    ? "ready"
    : ["crashed", "error"].includes(status.lifecycle)
      ? "invalid"
      : status.lifecycle === "notInstalled" ? "missing" : "installing";
  const label = {
    notInstalled: "Unavailable",
    installed: "Idle",
    starting: "Starting",
    loadingModel: "Loading",
    ready: "Ready",
    busy: "Busy",
    stopping: "Stopping",
    stopped: "Stopped",
    crashed: "Crashed",
    recovering: "Recovering",
    error: "Error",
  }[status.lifecycle];
  return <>
    <section className="runtime-session">
      <span className="runtime-icon"><Activity size={19} /></span>
      <div className="runtime-copy">
        <div><strong>{status.modelName ?? "llama.cpp engine"}</strong><span className={`model-state ${tone}`}>{label}</span></div>
        <p>{status.backendVersion && !["recovering", "crashed"].includes(status.lifecycle)
          ? `${status.backendVersion} - CPU${active && status.contextSize ? ` / ${status.contextSize.toLocaleString()} tokens` : ""}`
          : status.detail}</p>
      </div>
      <div className="runtime-actions">
        {sessionId && status.memoryRetryContext && !active && onMemoryRetry && <MemoryRetryButton
          contextSize={status.memoryRetryContext}
          disabled={operation !== null}
          onClick={() => onMemoryRetry(sessionId)}
        />}
        {status.sessionId && <button className={`icon-button ${showLogs ? "active-control" : ""}`} onClick={onToggleLogs} title="Retained engine logs" type="button"><SquareTerminal size={17} /></button>}
        {status.lifecycle === "ready" && <button className="icon-button" disabled={operation !== null} onClick={onHealth} title="Check engine health" type="button">{operation === "health" ? <LoaderCircle className="spin" size={16} /> : <ShieldCheck size={17} />}</button>}
        {active && <button className="icon-button danger-action" disabled={operation === "stop"} onClick={onStop} title="Stop engine" type="button">{operation === "stop" ? <LoaderCircle className="spin" size={16} /> : <Square size={15} />}</button>}
      </div>
    </section>
    {showLogs && status.sessionId && <div className="runtime-log-view"><div><SquareTerminal size={15} /><strong>Engine log</strong><span>{logs.length} retained line{logs.length === 1 ? "" : "s"}</span></div><pre>{logs.length > 0 ? logs.join("\n") : "No engine output captured."}</pre></div>}
  </>;
}

function isEngineActive(status: EngineRuntimeStatus | null): boolean {
  return status !== null && ["starting", "loadingModel", "ready", "busy", "stopping", "recovering"].includes(status.lifecycle);
}

function ScanProgress({ progress, onCancel }: { progress: ModelScanProgress; onCancel: () => void }) {
  const discovering = progress.phase === "discovering";
  const title = discovering ? `Discovering GGUF files (${progress.discovered})` : `Indexing ${progress.processed} of ${progress.discovered}`;
  const detail = progress.currentPath?.split(/[\\/]/).pop() ?? "Preparing scan";
  return <div className="scan-progress"><LoaderCircle className="spin" size={18} /><div><strong>{title}</strong><span title={progress.currentPath ?? undefined}>{detail}</span><progress max={Math.max(progress.discovered, 1)} value={discovering ? 0 : progress.processed} /></div><button className="secondary-button" onClick={onCancel} type="button"><X size={15} /> Cancel</button></div>;
}

function emptyProgress(scanId: string): ModelScanProgress {
  return { scanId, phase: "discovering", currentPath: null, discovered: 0, processed: 0, imported: 0, duplicates: 0, invalid: 0 };
}

function scanSummary(summary: ModelScanSummary): string {
  if (summary.cancelled) return `Scan cancelled after ${summary.processed} of ${summary.discovered} discovered model(s).`;
  return `Scan complete: ${summary.imported} added, ${summary.duplicates} already indexed, ${summary.invalid} invalid.`;
}

function errorMessage(caught: unknown, fallback: string): string {
  if (typeof caught === "string") return caught;
  if (caught && typeof caught === "object" && "message" in caught && typeof caught.message === "string") return caught.message;
  return fallback;
}
