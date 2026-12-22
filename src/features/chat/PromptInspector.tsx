import { useEffect, useRef, useState } from "react";
import { Check, Layers3, LoaderCircle, X } from "lucide-react";
import { bridge } from "../../services/bridge";
import type { CompiledPrompt, PromptSummary } from "../../types/domain";
import { promptIds } from "./prompt-selection";

const fields = [
  ["user", "promptVersionId", "User prompt"],
  ["project", "projectVersionId", "Project instructions"],
  ["memory", "memoryVersionId", "Memory / context"],
] as const;

export function PromptInspector({ selected, prompts, onClose, onApply }: {
  selected: CompiledPrompt | null;
  prompts: PromptSummary[];
  onClose: () => void;
  onApply: (value: CompiledPrompt | null) => Promise<void>;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [ids, setIds] = useState(() => promptIds(selected));
  const [preview, setPreview] = useState<CompiledPrompt | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const original = promptIds(selected);
  const changed = fields.some(([, field]) => original[field] !== ids[field]);

  useEffect(() => {
    const element = dialog.current!;
    element.showModal();
    return () => element.close();
  }, []);

  useEffect(() => {
    let stale = false;
    void bridge.compilePrompt(ids).then((result) => {
      if (!stale) setPreview(result);
    }).catch((reason) => {
      if (!stale) setError(reason?.message ?? "Could not compile the selected layers.");
    });
    return () => { stale = true; };
  }, [ids]);

  async function apply() {
    if (!preview || saving) return;
    setSaving(true);
    try {
      await onApply(preview.layers.length ? preview : null);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : "Could not apply prompt layers.");
    } finally {
      setSaving(false);
    }
  }

  return <dialog ref={dialog} className="prompt-inspector" aria-labelledby="inspector-title"
    onCancel={(event) => { event.preventDefault(); if (!saving) onClose(); }}>
    <header>
      <Layers3 size={18} /><h2 id="inspector-title">Compiled prompt</h2>
      <button className="icon-button" disabled={saving} type="button" aria-label="Close compiled prompt"
        title="Close" onClick={onClose}><X size={16} /></button>
    </header>
    <section>
      {fields.map(([kind, field, label]) => {
        const bound = selected?.layers.find((item) => item.kind === kind);
        const layer = preview?.layers.find((item) => item.kind === kind);
        return <div className="prompt-layer" key={kind}>
          <label>{label}
            <select aria-label={label} disabled={saving} value={ids[field] ?? ""}
              onChange={(event) => {
                setPreview(null);
                setError(null);
                setIds({ ...ids, [field]: event.target.value || null });
              }}>
              <option value="">Off</option>
              {bound && !prompts.some((p) => p.latestVersionId === bound.versionId)
                && <option value={bound.versionId}>{bound.name} / v{bound.version} (bound)</option>}
              {prompts.map((p) => <option key={p.latestVersionId} value={p.latestVersionId}>
                {p.stableName} / v{p.latestVersion}
              </option>)}
            </select>
          </label>
          {layer && <details>
            <summary>~{layer.estimatedTokens.toLocaleString()} tokens</summary>
            <code>{layer.versionId}</code>
            <pre>{layer.content}</pre>
          </details>}
        </div>;
      })}
      {error && <p role="alert">{error}</p>}
      {preview ? <>
        <h3>System message <small>~{preview.estimatedTokens.toLocaleString()} tokens</small></h3>
        {preview.content ? <pre className="compiled-content">{preview.content}</pre> : <p>No system message</p>}
      </> : !error && <LoaderCircle className="spin" size={16} aria-label="Compiling prompt" />}
    </section>
    <footer>
      <button type="button" className="secondary-button" disabled={saving} onClick={onClose}>Cancel</button>
      <button type="button" className="primary-button" disabled={!changed || !preview || saving}
        onClick={() => void apply()}><Check size={15} /> Apply layers</button>
    </footer>
  </dialog>;
}
