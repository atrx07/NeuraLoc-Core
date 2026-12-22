import {
  AudioLines,
  Boxes,
  FileText,
  ImagePlus,
  Mic,
  Plus,
} from "lucide-react";
import { useAppStore } from "../../stores/app-store";
import type { NavigationId } from "../../types/domain";
import { ModelManagerView } from "../models/ModelManagerView";
import { ImageLibrary } from "../images/ImageLibrary";

function EmptyState({ icon: Icon, title, detail, action, onAction }: { icon: typeof Boxes; title: string; detail: string; action: string; onAction?: () => void }) {
  return <div className="empty-state"><span><Icon size={27} /></span><h2>{title}</h2><p>{detail}</p><button className="primary-button" onClick={onAction} type="button"><Plus size={16} />{action}</button></div>;
}

const emptyByView: Partial<Record<NavigationId, { icon: typeof Boxes; title: string; detail: string; action: string }>> = {
  speech: { icon: Mic, title: "Ready for a speech model", detail: "Install Whisper and select a local model to record or import audio.", action: "Set up speech" },
  tts: { icon: AudioLines, title: "No voice runtime installed", detail: "Install a verified Kokoro package to synthesize speech locally.", action: "Set up voices" },
  gallery: { icon: ImagePlus, title: "No generated outputs", detail: "Images, transcripts, and speech files will appear here.", action: "Open Image Studio" },
  logs: { icon: FileText, title: "No engine logs", detail: "Owned process output and diagnostic events will appear after an engine starts.", action: "Open Hardware" },
};

export function WorkspaceView({ view }: { view: NavigationId }) {
  const setActiveView = useAppStore((state) => state.setActiveView);
  if (view === "chat") return null;
  if (view === "images") return <ImageLibrary />;
  if (view === "models" || view === "downloads") return <ModelManagerView />;
  const state = emptyByView[view];
  if (!state) return null;
  const destinations: Partial<Record<NavigationId, NavigationId>> = { speech: "models", tts: "models", gallery: "images", logs: "hardware" };
  return <div className="single-workspace"><EmptyState {...state} onAction={() => setActiveView(destinations[view] ?? "chat")} /></div>;
}
