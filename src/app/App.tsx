import { useEffect, useState } from "react";
import { Activity, HardDrive, ShieldCheck } from "lucide-react";
import { Sidebar } from "../components/Sidebar";
import { ChatWorkspace } from "../features/chat/ChatWorkspace";
import { HardwareView } from "../features/hardware/HardwareView";
import { transferring } from "../features/models/catalog";
import { SettingsView } from "../features/settings/SettingsView";
import { PromptLibraryView } from "../features/prompts/PromptLibraryView";
import { WorkspaceView } from "../features/workspaces/WorkspaceView";
import { bridge } from "../services/bridge";
import { imageRunning, useAppStore } from "../stores/app-store";
import type { AppSnapshot } from "../types/domain";

const viewTitles = {
  chat: "Chat",
  images: "Image Studio",
  speech: "Speech to Text",
  tts: "Text to Speech",
  models: "Model Manager",
  prompts: "Prompt Library",
  gallery: "Gallery",
  hardware: "Hardware",
  downloads: "Downloads",
  settings: "Settings",
  logs: "Logs",
} as const;

export function App() {
  const activeView = useAppStore((state) => state.activeView);
  const theme = useAppStore((state) => state.theme);
  const setTheme = useAppStore((state) => state.setTheme);
  const [snapshot, setSnapshot] = useState<AppSnapshot | null>(null);
  const activeDownload = useAppStore((state) => state.downloads.some(transferring));
  const imageJob = useAppStore((state) => state.imageJob);
  const jobCount = (snapshot?.activeJobs ?? 0) + Number(activeDownload) + Number(imageRunning(imageJob));

  useEffect(() => {
    if (imageJob && !imageRunning(imageJob)) return;
    let disposed = false;
    let timer: number;
    async function refresh() {
      try {
        const status = await bridge.getImageJob();
        if (!disposed && useAppStore.getState().imageJob === imageJob && status !== imageJob) {
          useAppStore.setState({ imageJob: status });
        }
      } catch {
        if (!disposed) timer = window.setTimeout(refresh, 2000);
      }
    }
    timer = window.setTimeout(refresh, imageJob ? 700 : 0);
    return () => { disposed = true; window.clearTimeout(timer); };
  }, [imageJob]);

  useEffect(() => {
    let disposed = false;
    let unlisten = () => {};
    async function subscribe() {
      const stop = await bridge.onModelDownload((job) => {
        if (!disposed) useAppStore.getState().updateDownload(job);
      });
      if (disposed) return stop();
      unlisten = stop;
      const before = useAppStore.getState().downloads;
      const rows = await bridge.listModelDownloads();
      if (disposed) return;
      // Keep newer events that arrived during the initial SQLite read.
      useAppStore.setState(({ downloads }) => {
        const changed = downloads.filter((row) => !before.includes(row));
        return { downloads: [...changed, ...rows.filter((row) => !changed.some((item) => item.catalogId === row.catalogId))] };
      });
    }
    void subscribe().catch((reason) => {
      if (!disposed) useAppStore.setState({ downloadError: reason?.message ?? "Download status unavailable." });
    });
    return () => { disposed = true; unlisten(); };
  }, []);

  useEffect(() => {
    void Promise.all([bridge.getAppSnapshot(), bridge.getSettings()]).then(([app, settings]) => {
      setSnapshot(app);
      setTheme(settings.theme);
    });
  }, [setTheme]);

  useEffect(() => {
    let disposed = false;
    let unlisten: () => void = () => {};
    void bridge.onChatStateChanged((event) => {
      setSnapshot((current) => current ? {
        ...current,
        activeJobs: event.state === "started" ? 1 : 0,
      } : current);
    }).then((cleanup) => {
      if (disposed) cleanup();
      else unlisten = cleanup;
    });
    return () => {
      disposed = true;
      unlisten();
    };
  }, []);

  useEffect(() => {
    const resolved = theme === "system"
      ? (matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark")
      : theme;
    document.documentElement.dataset.theme = resolved;
  }, [theme]);

  return (
    <div className="app-shell">
      <Sidebar />
      <main className="main-shell">
        <header className="topbar">
          <div>
            <p className="eyebrow">Local workspace</p>
            <h1>{viewTitles[activeView]}</h1>
          </div>
          <div className="topbar-status">
            <div title={`Active inference and download jobs: ${jobCount}`}><Activity size={15} /><span>{jobCount} {jobCount === 1 ? "job" : "jobs"}</span></div>
            <div title="Metadata database"><HardDrive size={15} /><span>{snapshot?.databaseReady ? "Database ready" : "Starting"}</span></div>
            <div className="private" title="Normal desktop IPC does not expose a network port"><ShieldCheck size={15} /><span>Private</span></div>
          </div>
        </header>
        <section className={`view-container ${activeView === "chat" ? "chat-view" : ""}`}>
          <div className="chat-view-host" hidden={activeView !== "chat"}><ChatWorkspace /></div>
          {activeView !== "chat" && (activeView === "hardware" ? <HardwareView /> : activeView === "settings" ? <SettingsView /> : activeView === "prompts" ? <PromptLibraryView /> : <WorkspaceView view={activeView} />)}
        </section>
      </main>
    </div>
  );
}
