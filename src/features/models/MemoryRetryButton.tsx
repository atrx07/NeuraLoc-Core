import { MemoryStick } from "lucide-react";

export function MemoryRetryButton({ contextSize, disabled, onClick }: {
  contextSize: number;
  disabled: boolean;
  onClick: () => void;
}) {
  return <button
    className="secondary-button"
    disabled={disabled}
    onClick={onClick}
    title="Check RAM and load once with a smaller context. No messages will be resent."
    type="button"
  >
    <MemoryStick size={16} /> Load at {contextSize.toLocaleString()} tokens
  </button>;
}
