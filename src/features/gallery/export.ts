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

// Keep the calibration file independent of the settings export. Pick fields
// at every level, including the GPU readings, to avoid carrying identifiers.
export function memoryExport({ memory, backend, width, height, steps }: ImageParameters) {
  if (!memory) return null;
  const { estimatedRamBytes, peakWorkingSetBytes, ramAtLaunch, vramEstimate, vram } = memory;
  const report = {
    kind: "image-memory",
    schemaVersion: 1,
    backend, width, height, steps,
    estimatedRamBytes,
    cliPeakWorkingSetBytes: peakWorkingSetBytes,
    ramAtLaunch: ramAtLaunch ? {
      family: ramAtLaunch.family,
      weightBytes: ramAtLaunch.weightBytes,
      activationBytes: ramAtLaunch.activationBytes,
      workspaceBytes: ramAtLaunch.workspaceBytes,
      availableRamBytes: ramAtLaunch.availableRamBytes,
      reservedRamBytes: ramAtLaunch.reservedRamBytes,
      usableRamBytes: ramAtLaunch.usableRamBytes,
    } : null,
    vramEstimate: vramEstimate ? {
      storedTotalBytes: vramEstimate.storedTotalBytes,
      fp32TotalBytes: vramEstimate.fp32TotalBytes,
      reserveBytes: vramEstimate.reserveBytes,
    } : null,
    deviceWideVram: vram ? {
      totalBytes: vram.totalBytes,
      freeAtLaunchBytes: vram.freeAtLaunchBytes,
      lowestFreeBytes: vram.lowestFreeBytes,
      samples: vram.samples,
    } : null,
  };
  const text = JSON.stringify(report, null, 2) + "\n";
  return {
    text,
    name: `neuraloc-memory-${backend}-${width}x${height}.json`,
    url: "data:application/json;charset=utf-8," + encodeURIComponent(text),
  };
}
