import { create } from "zustand";
import type { ImageJob, ImageParameters, ModelDownload, NavigationId, Theme } from "../types/domain";

export function imageRunning(job: ImageJob | null) {
  return !!job && ["preparing", "running", "cancelling", "saving"].includes(job.phase);
}

interface AppStore {
  imageJob: ImageJob | null;
  imagePreset: Omit<ImageParameters, "memory" | "vulkanDevice"> | null;
  reuseImageSettings: (parameters: ImageParameters) => void;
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
  imagePreset: null,
  reuseImageSettings: ({ memory: _memory, vulkanDevice: _device, ...imagePreset }) => set({ activeView: "images", imagePreset }),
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
  setActiveView: (activeView) => set({ activeView, imagePreset: null }),
  toggleSidebar: () => set((state) => ({ sidebarCollapsed: !state.sidebarCollapsed })),
  setTheme: (theme) => set({ theme }),
}));
