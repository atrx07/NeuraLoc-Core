import { expect, it } from "vitest";
import { entries } from "../../../catalog/models.json";
import { catalogMatch, filterCatalog } from "./catalog";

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
