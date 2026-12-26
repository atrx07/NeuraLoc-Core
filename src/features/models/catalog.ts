import type { CatalogAsset, CatalogEntry, ModelDownload, ModelRecord } from "../../types/domain";

export function transferring(job: ModelDownload) {
  return job.state === "queued" || job.state === "downloading" || job.state === "verifying";
}

export function downloadAction(job: ModelDownload | undefined, installed: boolean) {
  if (job?.state === "verifying") return null;
  if (job && transferring(job)) return "Pause";
  if (installed) return null;
  if (job?.state === "paused") return "Resume";
  if (job?.state === "failed") return "Retry";
  return job?.state === "completed" ? "Reinstall" : "Download";
}

export function filterCatalog(entries: CatalogEntry[], query: string, quantization: string) {
  const terms = query.toLowerCase().trim().split(/\s+/);
  return entries.filter((entry) => {
    if (quantization && entry.quantization !== quantization) return false;
    const text = [entry.name, entry.family, entry.quantization, entry.fileName,
      entry.license, entry.format, entry.task, ...entry.tags].join(" ").toLowerCase();
    return terms.every((term) => text.includes(term));
  });
}

type CatalogCandidate = Pick<ModelRecord, "path" | "verificationState" | "sha256" | "sizeBytes">;

export function installedCatalogModel<T extends CatalogCandidate>(entry: CatalogAsset, models: T[]) {
  return models.find((model) => model.verificationState === "ready" && entry.sizeBytes === model.sizeBytes
    && model.sha256?.toLowerCase() === entry.sha256);
}

export function catalogMatch(entry: CatalogAsset, models: CatalogCandidate[]) {
  if (installedCatalogModel(entry, models)) return "Installed";
  const possible = models.some((model) => model.verificationState === "ready" && entry.sizeBytes === model.sizeBytes
    && !model.sha256 && model.path.split(/[\\/]/).pop()?.toLowerCase() === entry.fileName.toLowerCase());
  return possible ? "Unverified match" : null;
}
