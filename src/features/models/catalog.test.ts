import { expect, it } from "vitest";
import { entries } from "../../../catalog/models.json";
import { catalogMatch, downloadAction, filterCatalog, installedCatalogModel, transferring } from "./catalog";

it("binds a catalog action only to the exact verified library record", () => {
  const entry = entries[0];
  const model = { id: "actual-library-id", path: "/renamed.gguf", verificationState: "ready" as const,
    sizeBytes: entry.sizeBytes, sha256: entry.sha256 };
  const sameName = { ...model, id: "manual", path: "/" + entry.fileName, sha256: null };
  const missing = { ...model, id: "gone", verificationState: "missing" as const };
  expect(installedCatalogModel(entry, [sameName, missing])).toBeUndefined();
  expect(installedCatalogModel(entry, [sameName, missing, model])?.id).toBe(model.id);
});

const transfer = { catalogId: entries[0].id, totalBytes: 200, receivedBytes: 120, error: null };

it("only offers pause during a live network transfer", () => {
  for (const state of ["queued", "downloading", "verifying"] as const) {
    expect(transferring({ ...transfer, state })).toBe(true);
    expect(downloadAction({ ...transfer, state }, false)).toBe(state === "verifying" ? null : "Pause");
  }
});

it("distinguishes paused and failed downloads from an installed or removed model", () => {
  expect(downloadAction(undefined, false)).toBe("Download");
  expect(downloadAction({ ...transfer, state: "paused" }, false)).toBe("Resume");
  expect(downloadAction({ ...transfer, state: "failed" }, false)).toBe("Retry");
  expect(downloadAction({ ...transfer, state: "completed" }, true)).toBeNull();
  expect(downloadAction({ ...transfer, state: "completed" }, false)).toBe("Reinstall");
});

it("combines catalog search terms with the quantization filter", () => {
  expect(filterCatalog(entries, " QWEN3   Apache ", "Q8_0")).toHaveLength(2);
  expect(filterCatalog(entries, "4B", "Q8_0")).toEqual([]);
  expect(filterCatalog(entries, "chat q4_k_m", "")).toEqual([entries[2]]);
  expect(filterCatalog(entries, "", "")).toEqual(entries);
});

it("never treats filename or size alone as proof of installation", () => {
  const entry = entries[2];
  const candidate = { path: "C:\\models\\" + entry.fileName, sizeBytes: entry.sizeBytes,
    verificationState: "ready" as const, sha256: null };
  expect(catalogMatch(entry, [candidate])).toBe("Unverified match");
  expect(catalogMatch(entry, [{ ...candidate, sha256: entries[0].sha256 }])).toBeNull();
  const verified = { ...candidate, path: "/renamed.gguf", sha256: entry.sha256 };
  expect(catalogMatch(entry, [candidate, verified])).toBe("Installed");
  expect(catalogMatch(entry, [{ ...verified, verificationState: "missing" }])).toBeNull();
  expect(catalogMatch(entry, [{ ...verified, sizeBytes: 1 }])).toBeNull();
});
