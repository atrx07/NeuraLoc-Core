import { useState } from "react";
import { CircuitBoard, LoaderCircle, RefreshCw } from "lucide-react";
import { bridge } from "../../services/bridge";
import { useAppStore } from "../../stores/app-store";
import type { DetectedVulkanDevice, VulkanDevice } from "../../types/domain";
import { VramSnapshot } from "./ImageVram";

export interface ImageTarget {
  device: VulkanDevice | null;
  ready: boolean;
  reading?: DetectedVulkanDevice["vram"];
}

export function refreshedTarget(device: VulkanDevice | null, devices: DetectedVulkanDevice[]): ImageTarget {
  if (!device) return { device: null, ready: true };
  const current = devices.find((d) => d.index === device.index && d.name === device.name);
  // Discovery can include telemetry. Only the selected identity belongs in a request.
  return { device: { index: device.index, name: device.name }, ready: !!current, reading: current?.vram };
}

export function ImageDevicePicker({ target, onChange, running }: {
  target: ImageTarget;
  onChange: (target: ImageTarget) => void;
  running: boolean;
}) {
  const [devices, setDevices] = useState<DetectedVulkanDevice[]>([]);
  const [probing, setProbing] = useState(false);
  const [error, setError] = useState("");
  const setView = useAppStore((s) => s.setActiveView);
  const { device, ready } = target;

  async function detect() {
    setProbing(true);
    setError("");
    onChange({ device, ready: false });
    try {
      const packages = await bridge.listEnginePackages();
      const runtime = packages.find(({ manifest }) => manifest.engineId === "stable-diffusion.cpp" && manifest.route === "vulkan");
      if (!runtime?.installation || runtime.installation.state === "missing") {
        throw new Error("Install the stable-diffusion.cpp Vulkan runtime in Model Manager to detect GPUs.");
      }
      const found = await bridge.listImageVulkanDevices();
      if (!found.length) throw new Error("No Vulkan devices detected. Check the graphics driver and runtime.");
      setDevices(found);
      onChange(refreshedTarget(device, found));
    } catch (reason) {
      setDevices([]);
      setError((reason as { message?: string })?.message ?? "Could not verify the Vulkan runtime.");
      onChange(refreshedTarget(device, []));
    } finally {
      setProbing(false);
    }
  }

  function choose(value: string) {
    const selected = value === "cpu" ? null : devices.find((d) => String(d.index) === value);
    if (selected === undefined) return;
    setError("");
    onChange(refreshedTarget(selected, devices));
  }

  if (running) return null;
  const unavailable = device && !ready;
  const vram = device && ready && target.reading;
  const warning = error || (unavailable && !probing ? "The selected GPU changed. Choose a device to continue." : "");
  let hint = "CPU is the default. Detect GPUs with the experimental Vulkan runtime.";
  if (probing) hint = "Verifying the Vulkan runtime…";
  else if (device) hint = vram
    ? "Experimental Vulkan · Refresh devices for a new VRAM reading. GPU estimates are advisory."
    : "Experimental Vulkan · Free VRAM unavailable. Check RAM still estimates GPU memory needs.";
  else if (devices.length) hint = `${devices.length} Vulkan ${devices.length === 1 ? "device" : "devices"} detected. Select a GPU to use experimental Vulkan.`;
  return <div className="image-device">
    <label htmlFor="image-device">Compute device</label>
    <select id="image-device" title={device?.name} disabled={probing || (!devices.length && !device)}
      value={unavailable ? "missing" : device?.index ?? "cpu"} onChange={(e) => choose(e.target.value)}>
      <option value="cpu">CPU</option>
      {unavailable && <option disabled value="missing">{probing ? "Checking" : "Unavailable"} · {device.name}</option>}
      {devices.map((d) => <option key={d.index} value={d.index}>Vulkan {d.index} · {d.name}</option>)}
    </select>
    <button className="secondary-button" type="button" disabled={probing} onClick={() => void detect()}>
      {probing ? <LoaderCircle className="spin" size={16} /> : devices.length ? <RefreshCw size={16} /> : <CircuitBoard size={16} />}
      {probing ? "Detecting…" : devices.length ? "Refresh devices" : "Detect Vulkan"}
    </button>
    {vram && <VramSnapshot reading={vram} />}
    {warning ? <p role="alert">{warning} {error && <button type="button" onClick={() => setView("models")}>Open Model Manager</button>}</p>
      : <p role="status">{hint}</p>}
  </div>;
}
