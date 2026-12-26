import { useEffect, useState } from "react";
import { ImageOff, LoaderCircle } from "lucide-react";
import { bridge } from "../../services/bridge";

interface ImagePreviewProps {
  id: string;
  thumbnail?: boolean;
  onReady?: (url: string) => void;
}

export function ImagePreview({ id, thumbnail = false, onReady }: ImagePreviewProps) {
  const [url, setUrl] = useState("");
  const [error, setError] = useState("");

  useEffect(() => {
    let disposed = false;
    let source: string | undefined;
    setUrl("");
    setError("");
    void bridge.getImagePreview(id, thumbnail).then((bytes) => {
      if (disposed) return;
      source = URL.createObjectURL(new Blob([bytes], { type: "image/png" }));
      setUrl(source);
    }).catch((reason) => {
      if (!disposed) setError(reason?.code === "image_missing" ? "File missing" : "Preview unavailable");
    });
    return () => {
      disposed = true;
      if (source) URL.revokeObjectURL(source);
    };
  }, [id, thumbnail]);

  if (error) return <span className="image-preview-message">
    <ImageOff size={21} aria-hidden />{error}
    {!thumbnail && <small>Restore the original PNG at the saved path, then refresh Gallery.</small>}
  </span>;
  if (!url) return <span className="image-preview-message"><LoaderCircle size={18} className="spin" aria-label="Loading image" /></span>;
  return <img src={url} alt={thumbnail ? "" : "Generated image"} onLoad={() => onReady?.(url)} onError={() => setError("Preview unavailable")} />;
}
