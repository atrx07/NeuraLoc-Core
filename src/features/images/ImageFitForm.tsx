import { useState, type FormEvent } from "react";
import { ImagePlus, LoaderCircle, MemoryStick } from "lucide-react";
import { imageRunning, useAppStore } from "../../stores/app-store";
import { bridge } from "../../services/bridge";
import type { ImageCheckpoint, ImageParameters, ImagePreflight } from "../../types/domain";
import { formatMemory } from "../../utils/format";
import type { ImageTarget } from "./ImageDevicePicker";
import { VramEstimate } from "./VramEstimate";
import { ImageRamAdvice } from "./ImageRamAdvice";

const fitLabels = {
  excellent: "Excellent RAM headroom",
  good: "Good RAM headroom",
  tight: "Tight RAM headroom",
  not_recommended: "Insufficient RAM",
};

export function ImageFitForm({ model, preset, target }: {
  model: ImageCheckpoint;
  preset: ImageParameters | null;
  target: ImageTarget;
}) {
  // A selection or refresh creates a new target, invalidating even an in-flight check.
  const [result, setResult] = useState<{ target: ImageTarget; report?: ImagePreflight; error?: string } | null>(null);
  const { report, error } = result?.target === target ? result : {};
  const [checking, setChecking] = useState(false);
  const running = useAppStore((state) => imageRunning(state.imageJob));
  const side = model.family === "SDXL base" ? 1024 : 512;
  const [size, setSize] = useState({ width: String(preset?.width ?? side), height: String(preset?.height ?? side) });
  const [original, setOriginal] = useState<typeof size | null>(null);

  function resetReport() {
    setResult(null);
  }

  function editSize(next: typeof size) {
    setOriginal(null);
    setSize(next);
    resetReport();
  }

  async function check(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (checking || !target.ready) return;
    const data = new FormData(event.currentTarget);
    const action = (event.nativeEvent as SubmitEvent).submitter?.getAttribute("value");
    const generate = action === "generate";
    if (generate && (!report || report.fit === "not_recommended" || running)) return;
    let dimensions = size;
    if (action === "smaller") {
      const option = report?.smallerSize;
      if (!option || report.fit !== "not_recommended" || option.estimatedRamBytes > report.usableRamBytes) return;
      dimensions = { width: String(option.width), height: String(option.height) };
      setOriginal(original ?? size);
      setSize(dimensions);
    }
    resetReport();
    setChecking(true);
    try {
      const request = {
        modelId: model.id,
        vulkanDevice: target.device,
        prompt: String(data.get("prompt")),
        negativePrompt: String(data.get("negativePrompt")),
        width: Number(dimensions.width),
        height: Number(dimensions.height),
        steps: Number(data.get("steps")),
        cfgScale: Number(data.get("cfgScale")),
        seed: data.get("seed") === "" ? null : Number(data.get("seed")),
      };
      if (generate) {
        const imageJob = await bridge.startImage(request);
        useAppStore.setState({ imageJob });
      } else {
        setResult({ target, report: await bridge.preflightImage(request) });
      }
    } catch (reason) {
      const error = (reason as { message?: string })?.message ?? (generate ? "Could not start generation." : "Could not check system RAM.");
      setResult({ target, error });
    } finally {
      setChecking(false);
    }
  }

  return <form className="image-fit" aria-label="System memory check" onSubmit={check} onChange={resetReport}>
    <fieldset disabled={checking}>
      <legend>Text to image / {target.device ? `Vulkan ${target.device.index} · ${target.device.name}` : "CPU"}</legend>
      <div className="image-prompts">
        <label>Prompt<textarea name="prompt" rows={2} maxLength={4096} required autoFocus={!!preset} /></label>
        <label>Negative prompt<textarea name="negativePrompt" rows={2} maxLength={4096} placeholder="Optional" /></label>
      </div>
      <div className="image-parameters">
        <label>Width (px)<input name="width" type="number" min={256} max={1024} step={64} value={size.width}
          onChange={(event) => editSize({ ...size, width: event.target.value })} required /></label>
        <label>Height (px)<input name="height" type="number" min={256} max={1024} step={64} value={size.height}
          onChange={(event) => editSize({ ...size, height: event.target.value })} required /></label>
        <label>Steps<input name="steps" type="number" min={1} max={50} defaultValue={preset?.steps ?? 20} required /></label>
        <label>CFG scale<input name="cfgScale" type="number" min={1} max={20} step={0.1} defaultValue={preset?.cfgScale ?? 7} required /></label>
        <label>Seed<input name="seed" type="number" min={0} max={2147483647} defaultValue={preset?.seed} placeholder="Random" /></label>
        <button type="submit" className="secondary-button" disabled={!target.ready}>
          {checking ? <LoaderCircle className="spin" size={16} /> : <MemoryStick size={16} />} Check RAM
        </button>
      </div>
      {original && <button type="button" className="image-size-restore" onClick={() => editSize(original)}>
        Restore {original.width} × {original.height}
      </button>}
    </fieldset>
    {error && <small role="alert">{error}</small>}
    {report && <div className="image-fit-result" role="status">
      <strong className={report.fit}>{fitLabels[report.fit]}</strong>
      <span>{formatMemory(report.estimatedRamBytes)} estimated / {formatMemory(report.usableRamBytes)} usable</span>
      <span>Low confidence · 1 image</span>
      <button className="primary-button" type="submit" value="generate" disabled={running || checking || report.fit === "not_recommended"}>
        <ImagePlus size={16} /> Generate image
      </button>
      <ImageRamAdvice report={report} width={Number(size.width)} height={Number(size.height)} allowRecheck />
      <dl>
        <div><dt>Weights + copy</dt><dd>{formatMemory(report.weightBytes)}</dd></div>
        <div><dt>Activations</dt><dd>{formatMemory(report.activationBytes)}</dd></div>
        <div><dt>Workspace</dt><dd>{formatMemory(report.workspaceBytes)}</dd></div>
        <div><dt>Available RAM</dt><dd>{formatMemory(report.availableRamBytes)}</dd></div>
        <div><dt>System reserve</dt><dd>{formatMemory(report.reservedRamBytes)}</dd></div>
      </dl>
      {target.device && report.vramEstimate &&
        <VramEstimate estimate={report.vramEstimate} freeBytes={target.reading?.freeBytes} at="detection" />}
    </div>}
  </form>;
}
