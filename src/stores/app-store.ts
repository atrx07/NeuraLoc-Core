import { create } from "zustand";
import type { ImageJob, ModelDownload, NavigationId, Theme } from "../types/domain";

export function imageRunning(job: ImageJob | null) {
  return !!job && ["preparing", "running", "cancelling", "saving"].includes(job.phase);
}

interface AppStore {
  imageJob: ImageJob | null;
  activeView: NavigationId;
  sidebarCollapsed: boolean;
  theme: Theme;
  downloads: ModelDownload[];
  downloadError: string | null;
  libraryRevision: number;
  updateDownload: (job: ModelDownload) => void;
  setActiveView: (view: NavigationId) => void;
  toggleSidebar: () => void;
  setTheme: (theme: Theme) => void;
}

export const useAppStore = create<AppStore>((set) => ({
  imageJob: null,
  activeView: "chat",
  sidebarCollapsed: false,
  theme: "dark",
  downloads: [],
  downloadError: null,
  libraryRevision: 0,
  updateDownload: (job) => set((state) => ({
    downloads: [job, ...state.downloads.filter((row) => row.catalogId !== job.catalogId)],
    libraryRevision: state.libraryRevision + Number(job.state === "completed"),
  })),
  setActiveView: (activeView) => set({ activeView }),
  toggleSidebar: () => set((state) => ({ sidebarCollapsed: !state.sidebarCollapsed })),
  setTheme: (theme) => set({ theme }),
}));
