import { renderToStaticMarkup } from "react-dom/server";
import { expect, it, vi } from "vitest";
import { id as imageId } from "../../../catalog/image.json";
import { entries } from "../../../catalog/models.json";
import type { ModelDownload } from "../../types/domain";
import { ModelCatalog } from "./ModelCatalog";

const downloads: ModelDownload[] = [];
vi.mock("../../stores/app-store", () => ({
  useAppStore: (select: (state: { downloads: ModelDownload[]; downloadError: null }) => unknown) =>
    select({ downloads, downloadError: null }),
}));

function history(...ids: string[]) {
  downloads.length = 0;
  for (const catalogId of ids) {
    downloads.push({ catalogId, state: "paused", receivedBytes: 1, totalBytes: 2, error: null });
  }
  return renderToStaticMarkup(<ModelCatalog models={[]} downloadsOnly />);
}

it("loads image history without waiting for Chat catalog verification", () => {
  expect(history(imageId)).toContain("Checking image catalog");
  expect(history(imageId)).not.toContain("Verifying catalog");
  const mixed = history(entries[0].id, imageId);
  expect(mixed).toContain("Verifying catalog");
  expect(mixed).toContain("Checking image catalog");
});

it("keeps unknown jobs out of the image catalog and skips verification for empty history", () => {
  expect(history("retired-id")).not.toContain("Checking image catalog");
  expect(history()).toContain("No model downloads");
  expect(history()).not.toContain("Verifying catalog");
});
