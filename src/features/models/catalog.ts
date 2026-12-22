import type { CatalogEntry, ModelRecord } from "../../types/domain";

export function filterCatalog(entries: CatalogEntry[], query: string, quantization: string) {
  const terms = query.toLowerCase().trim().split(/\s+/);
  return entries.filter((entry) => {
    if (quantization && entry.quantization !== quantization) return false;
    const text = [entry.name, entry.family, entry.quantization, entry.fileName,
      entry.license, entry.format, entry.task, ...entry.tags].join(" ").toLowerCase();
    return terms.every((term) => text.includes(term));
  });
}

export function catalogMatch(entry: CatalogEntry, models: Pick<ModelRecord, "path" | "verificationState" | "sha256" | "sizeBytes">[]) {
  let possible = false;
  for (const model of models) {
    if (model.verificationState !== "ready" || entry.sizeBytes !== model.sizeBytes) continue;
    if (model.sha256?.toLowerCase() === entry.sha256) return "Installed";
    if (!model.sha256 && model.path.split(/[\\/]/).pop()?.toLowerCase() === entry.fileName.toLowerCase()) {
      possible = true;
    }
  }
  return possible ? "Unverified match" : null;
}
