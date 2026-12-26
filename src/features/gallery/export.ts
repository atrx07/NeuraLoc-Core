import type { ImageParameters } from "../../types/domain";

// The file travels independently of the local library. Keep the fields explicit
// so a future addition to the saved record cannot silently enter an export.
export function imageExport(parameters: ImageParameters) {
  const { modelName, packageId, backend, sampler, width, height, steps, cfgScale, seed } = parameters;
  const settings = { schemaVersion: 1, modelName, packageId, backend, sampler, width, height, steps, cfgScale, seed };
  const stem = `neuraloc-${width}x${height}-seed-${seed}`;
  return {
    pngName: stem + ".png",
    settingsName: stem + ".json",
    settingsUrl: "data:application/json;charset=utf-8," + encodeURIComponent(JSON.stringify(settings, null, 2) + "\n"),
  };
}
