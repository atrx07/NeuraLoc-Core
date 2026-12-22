import { Boxes, Download, Play, X } from "lucide-react";
import { useEffect, useRef } from "react";
import { useAppStore } from "../../stores/app-store";
import type { ModelFitEstimate, ModelRecord } from "../../types/domain";
import { ModelCatalog } from "../models/ModelCatalog";
import { modelBlock } from "../models/model-format";
import { isModelFitBlocked } from "./model-selection";

export function ChatCatalog({ models, runtimeIssue, fits, busy, onClose, onSelect }: {
  models: ModelRecord[];
  runtimeIssue: string | null;
  fits: ReadonlyMap<string, ModelFitEstimate>;
  busy: boolean;
  onClose: () => void;
  onSelect: (id: string) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const setView = useAppStore((state) => state.setActiveView);
  useEffect(() => {
    const element = dialog.current!;
    element.showModal();
    return () => element.close();
  }, []);

  return <dialog ref={dialog} className="chat-catalog" aria-labelledby="chat-catalog-title" onCancel={onClose}>
    <header>
      <Download size={18} /><h2 id="chat-catalog-title">Model catalog</h2>
      <button type="button" className="icon-button" title="Close" aria-label="Close model catalog" onClick={onClose}>
        <X size={16} />
      </button>
    </header>
    <div className="chat-catalog-body">
      <ModelCatalog models={models} installedAction={(model) => {
        const estimate = fits.get(model.id);
        const issue = modelBlock(model) ?? runtimeIssue ?? (isModelFitBlocked(estimate) ? "Memory budget exceeded" : null);
        return <button type="button" className="primary-button" disabled={busy || !!issue}
          title={issue ?? "Load this model in Chat"} onClick={() => onSelect(model.id)}>
          <Play size={15} />{issue ?? "Use in Chat"}
        </button>;
      }} />
    </div>
    <footer>
      <button type="button" className="secondary-button" onClick={() => setView("models")}>
        <Boxes size={16} /> Model Manager
      </button>
    </footer>
  </dialog>;
}
