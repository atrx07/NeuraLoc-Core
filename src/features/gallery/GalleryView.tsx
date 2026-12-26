import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { AlertTriangle, ArrowLeft, ChartBar, ChevronLeft, ChevronRight, Download, FileJson, ImageOff, ImagePlus, Images, LoaderCircle, RefreshCw, SlidersHorizontal, X } from "lucide-react";
import { bridge } from "../../services/bridge";
import { useAppStore } from "../../stores/app-store";
import type { ImageOutput, ImagePage } from "../../types/domain";
import { formatMemory } from "../../utils/format";
import { ImagePreview } from "../images/ImagePreview";
import { VramHistory } from "../images/ImageVram";
import { imageExport, memoryExport } from "./export";
import { MemoryReport } from "./MemoryReport";

const dateFormat = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", year: "numeric", hour: "numeric", minute: "2-digit" });

function savedAt(value: string) {
  const time = Date.parse(value);
  return Number.isNaN(time) ? "Unknown date" : dateFormat.format(time);
}

function Preview({ item, thumbnail, onReady }: { item: ImageOutput; thumbnail?: boolean; onReady?: (url: string) => void }) {
  if (!item.parameters) return <span className="image-preview-message"><ImageOff size={21} aria-hidden />Invalid record</span>;
  return <ImagePreview key={item.id} id={item.id} thumbnail={thumbnail} onReady={onReady} />;
}

function ImageDetails({ items, initial, onClose }: { items: ImageOutput[]; initial: number; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const title = useRef<HTMLHeadingElement>(null);
  const reuse = useAppStore((state) => state.reuseImageSettings);
  const [index, setIndex] = useState(initial);
  const [png, setPng] = useState<string>();
  const [reviewing, setReviewing] = useState(false);
  const item = items[index];
  const p = item.parameters;
  const files = p && imageExport(p);
  const report = reviewing && p ? memoryExport(p) : null;
  useEffect(() => {
    const element = dialog.current!;
    element.showModal();
    return () => element.close();
  }, []);

  useLayoutEffect(() => {
    // Moving between images can remove the focused link or disable a navigation
    // button. Keep arrow keys working inside the open dialog.
    const focused = document.activeElement;
    if (dialog.current?.open && (!dialog.current.contains(focused) || focused?.matches(":disabled, a:not([href])"))) {
      title.current?.focus({ preventScroll: true });
    }
  }, [index]);

  function move(delta: number) {
    const next = index + delta;
    if (next < 0 || next >= items.length) return;
    // The full preview owns its URL. Drop the link as soon as that image changes.
    setPng(undefined);
    setReviewing(false);
    setIndex(next);
  }

  return <dialog ref={dialog} className="gallery-dialog" aria-labelledby="image-detail-title" onCancel={onClose}
    onKeyDown={(event) => {
      if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
        event.preventDefault();
        move(event.key === "ArrowRight" ? 1 : -1);
      }
    }}>
    <header>
      <h2 id="image-detail-title" ref={title} tabIndex={-1}>{report ? "Memory report" : "Image details"}</h2>
      {files && <div className="gallery-exports">
        {p?.memory && <button className="secondary-button" type="button" aria-expanded={!!report}
          onClick={() => setReviewing(!reviewing)}>
          {report ? <><ArrowLeft size={15} aria-hidden /> Back to image</> : <><ChartBar size={15} aria-hidden /> Memory report</>}
        </button>}
        {report ? <a className="secondary-button" download={report.name} href={report.url}>
          <Download size={15} aria-hidden /> Save memory JSON
        </a> : <>
          <a className="secondary-button" download={files.pngName} href={png} aria-disabled={!png}
            title={png ? "Download the full-size image without embedded metadata" : "A full-size preview is required"}>
            <Download size={15} aria-hidden /> Save PNG
          </a>
          <a className="secondary-button" download={files.settingsName} href={files.settingsUrl}
            title="Download the model name, runtime and generation settings without prompts or file paths">
            <FileJson size={15} aria-hidden /> Settings JSON
          </a>
        </>}
      </div>}
      <span aria-live="polite">{index + 1} of {items.length}</span>
      <button className="icon-button" type="button" aria-label="Previous image" title="Previous image (←)" disabled={index === 0} onClick={() => move(-1)}><ChevronLeft size={16} /></button>
      <button className="icon-button" type="button" aria-label="Next image" title="Next image (→)" disabled={index === items.length - 1} onClick={() => move(1)}><ChevronRight size={16} /></button>
      <button className="icon-button" type="button" aria-label="Close image details" title="Close (Esc)" onClick={onClose}><X size={16} /></button>
    </header>
    {report && p && <MemoryReport parameters={p} json={report.text} />}
    <div className="gallery-viewer" hidden={!!report}><Preview item={item} onReady={setPng} /></div>
    <section key={item.id} className="gallery-info" hidden={!!report}>
      <time dateTime={item.createdAt}>{savedAt(item.createdAt)}</time>
      {p ? <>
        <h3>{p.modelName}</h3>
        <dl>
          <div><dt>Dimensions</dt><dd>{p.width} × {p.height} px</dd></div>
          <div><dt>Seed</dt><dd>{p.seed}</dd></div>
          <div><dt>Steps</dt><dd>{p.steps}</dd></div>
          <div><dt>CFG scale</dt><dd>{p.cfgScale}</dd></div>
          <div><dt>Sampler</dt><dd>{p.sampler}</dd></div>
          <div><dt>Backend</dt><dd>{p.backend === "vulkan" ? "Vulkan" : "CPU"}</dd></div>
          {p.memory && <>
            <div><dt>Estimated RAM</dt><dd>{formatMemory(p.memory.estimatedRamBytes)}</dd></div>
            <div><dt>Peak working set</dt><dd>{p.memory.peakWorkingSetBytes === null ? "Not reported" : formatMemory(p.memory.peakWorkingSetBytes)}</dd></div>
          </>}
          {p.vulkanDevice && <div className="gallery-device"><dt>Device</dt><dd>Vulkan {p.vulkanDevice.index} · {p.vulkanDevice.name}</dd></div>}
          <div><dt>Runtime</dt><dd>{p.packageId}</dd></div>
        </dl>
        {p.vulkanDevice && p.memory && <VramHistory memory={p.memory} />}
      </> : <p>The saved settings could not be verified.</p>}
      {item.path && <div className="gallery-path"><span>Saved PNG</span><p>{item.path}</p></div>}
      {p && <div className="gallery-reuse">
        <button type="button" className="secondary-button" onClick={() => reuse(p)}>
          <SlidersHorizontal size={15} /> Reuse settings
        </button>
        <p>Enter a new prompt in Image Studio. {p.vulkanDevice && "Choose your GPU again to use Vulkan. "}Prompts are never saved in Gallery.</p>
      </div>}
    </section>
  </dialog>;
}

export function GalleryView() {
  const setView = useAppStore((state) => state.setActiveView);
  const completed = useAppStore((state) => state.imageJob?.phase === "completed" ? state.imageJob.id : null);
  const [request, setRequest] = useState({ page: 0 });
  const [result, setResult] = useState<ImagePage | null>(null);
  const [error, setError] = useState("");
  const [selection, setSelection] = useState<{ items: ImageOutput[]; initial: number } | null>(null);

  useEffect(() => {
    let disposed = false;
    setResult(null);
    setError("");
    void bridge.listImageOutputs(request.page).then((page) => {
      if (!disposed) setResult(page);
    }).catch((reason) => {
      if (!disposed) setError(reason?.message || "Could not read saved images.");
    });
    return () => { disposed = true; };
  }, [request, completed]);

  const loading = !result && !error;
  function load(page: number) {
    // Unmount the old thumbnails even when refreshing the same page after a file was restored.
    setResult(null);
    setRequest({ page });
  }
  const openStudio = <button className="primary-button" type="button" onClick={() => setView("images")}>
    <ImagePlus size={16} /> Open Image Studio
  </button>;

  return <section className="gallery" aria-label="Saved images">
    <header className="section-toolbar">
      <div>
        <h2>Saved images</h2>
        <p>{result?.total ? `${result.total.toLocaleString()} ${result.total === 1 ? "image" : "images"} · Newest first` : "Local PNG files"}</p>
      </div>
      <div className="toolbar-actions">
        {result && result.pageCount > 1 && <nav aria-label="Gallery pages">
          <button type="button" className="icon-button" aria-label="Previous page" disabled={!result.page} onClick={() => load(result.page - 1)}><ChevronLeft size={16} /></button>
          <span>Page {result.page + 1} of {result.pageCount}</span>
          <button type="button" className="icon-button" aria-label="Next page" disabled={result.page + 1 >= result.pageCount} onClick={() => load(result.page + 1)}><ChevronRight size={16} /></button>
        </nav>}
        <button type="button" className="icon-button" title="Refresh Gallery" aria-label="Refresh Gallery" disabled={loading}
          onClick={() => load(result?.page ?? request.page)}><RefreshCw size={15} /></button>
        {!!result?.total && openStudio}
      </div>
    </header>
    {loading && <div className="loading-state" role="status"><LoaderCircle size={16} className="spin" /> Reading saved images…</div>}
    {error && <div className="error-banner" role="alert"><AlertTriangle size={15} /><span>{error}</span>
      <button type="button" aria-label="Retry" title="Retry" onClick={() => load(request.page)}><RefreshCw size={15} /></button>
    </div>}
    {result && (result.total === 0 ? <div className="empty-state">
      <span><Images size={26} /></span><h2>No saved images yet</h2>
      <p>Generate an image in Image Studio to see it here with its settings.</p>
      {openStudio}
    </div> : <ul className="gallery-grid">
      {result.items.map((item, initial) => <li key={item.id}>
        <button type="button" className="gallery-tile" onClick={() => setSelection({ items: result.items, initial })}>
          <span className="gallery-thumb"><Preview item={item} thumbnail /></span>
          <span className="gallery-caption">
            <strong title={item.parameters?.modelName}>{item.parameters?.modelName ?? "Unavailable image"}</strong>
            <time dateTime={item.createdAt}>{savedAt(item.createdAt)}</time>
          </span>
        </button>
      </li>)}
    </ul>)}
    {selection && <ImageDetails {...selection} onClose={() => setSelection(null)} />}
  </section>;
}
