# Roadmap

## Phase 1: Foundation

Status: in progress.

- Tauri v2 shell and React/TypeScript application shell.
- Modular Rust services, typed errors, IPC capability file, and event envelope.
- SQLite WAL database with initial migration.
- Settings and theme persistence.
- Hardware snapshot and honest capability matrix.
- Owned-process manager and lifecycle types.
- Basic navigation, hardware view, settings, logs, and first-run state.
- Browser-safe demo bridge for frontend development.

Exit gate: frontend build/tests pass; Rust format, tests, and clippy pass on a Rust-equipped Windows host; no child process survives normal app exit.

## Phase 2: LLM Chat

Status: in progress. Local GGUF indexing, verified CPU runtime lifecycle with bounded crash recovery and memory-failure detection, bounded streaming/cancellation, authoritative model-tokenized rolling context admission, conservative live CPU fit estimates, Rust-backed model selection for new chats, last successful CPU load timing, and durable conversations with partial reply recovery are implemented. The searchable history rail pages through 50 summaries at a time, lazily restores exact messages/model/prompt bindings and context reports after restart and supports rename, pin, independent branches/retry, bounded Markdown export, and delete. Eligible CPU sessions support one opt-in smaller-context retry after a memory failure. Multi-backend/projector recommendations and model-template options remain pending.

- llama.cpp adapter, engine package installer, GGUF import/indexing.
- Streaming chat, cancellation, conversation branches, exports.
- Chat-template registry/options and exact rolling context budget strategies.
- Model/session controls, memory estimates, and bounded OOM fallback.

## Phase 3: Prompt Library

Status: in progress. Secure Markdown/text import, immutable versions, search, pinning, duplication, editor, export, adjacent Chat selection, explicit mid-chat change handling, durable backend prompt-version binding, and history restoration are implemented. The compiled prompt inspector supports optional user, project and memory versions. Activated tool policy, metadata precedence and additional mid-chat change options remain pending.

- Markdown/text import, drag/drop, YAML parsing, immutable versions.
- Search, tags, collections, favorites, editor, export.
- Adjacent model/prompt selectors and compiled prompt inspector.
- Conversation version binding and prompt-change flows.

## Phase 4: Model Catalog and Downloads

Status: in progress. The signed offline development catalog is browsable in Model Manager with CPU RAM estimates. Verified transfers and installation passed a live Qwen3 0.6B service test across database reopens. Chat now opens the catalog and supports explicit selection of verified installs. Native desktop acceptance and remote refresh remain pending.

- Signed catalog, hardware fit scoring, install-from-chat flow.
- Resumable verified downloads with pause, retry, and cleanup.
- Local import validation and recommendation explanations.

## Phase 5: Images

Status: in progress. The Images workspace imports, inspects, searches, rechecks and removes records for local single-file SD 1.x and SDXL base safetensors candidates. A signed, offline SD 1.5 entry previews RAM needs and supports confirmed downloads with pause, resume and checksum verification. The pinned Windows CPU and Vulkan packages pass CLI build, option and device checks. Users can detect GPUs and select one explicitly. Both routes check system RAM and file identity. If the estimate exceeds the budget, Images offers a smaller size to recheck or reports the RAM shortfall at the minimum size. Experimental single-image jobs include launch checks, cancellation, stage reporting, sampling progress with optional time estimates, validated output and preview. Gallery supports persistent image browsing, bounded thumbnails, PNG and JSON exports and settings reuse. Startup checks for abandoned temporary prompts. Image jobs report the RAM estimate and Windows peak working set. A uniquely matched NVIDIA GPU also reports device-wide free memory at launch and during generation. The catalog and local checks estimate Vulkan VRAM for stored and FP32 weights. Gallery compares the launch RAM budget with the estimate and the process peak. A separate memory report previews and exports those figures and any Vulkan readings as JSON. Real-checkpoint acceptance and peak RAM calibration remain open. Phase 4 desktop acceptance is deferred.

- Validate the optional full SD 1.5 download from the public host, test CPU and Vulkan generation with real checkpoints, calibrate memory estimates and add CUDA support.
- Generation controls, cancellation, metadata, gallery, reuse.
- Explicitly compatible OpenVINO pipeline support.

## Phase 6: Speech and TTS

- whisper.cpp recording/import/conversion and transcript history.
- Kokoro ONNX voices, playback, PCM WAV export, and history.
- Send transcript to Chat and read assistant response aloud.

## Phase 7: Hardware Optimization

- Per-model backend benchmarks and recommendation feedback.
- OpenVINO device packages and validated NPU/iGPU routes.
- Live telemetry, scheduler profiles, thermal/power policies.

## Phase 8: Optional Surfaces

- Vision GGUF and projector validation.
- Web search with untrusted-content isolation.
- Permission-based project tools.
- Optional authenticated OpenAI-compatible loopback API.

## Known uncertainties

- Intel NPU model/runtime coverage is experimental until local OpenVINO compile probes pass.
- Vendor telemetry availability varies by driver and laptop firmware.
- Some upstream engines require loopback HTTP internally; adapters must contain and authenticate that transport where possible.
- Signed catalog key rotation and offline revocation design must be completed before public distribution.
- Tauri updater and Windows code-signing strategy must be chosen before beta packaging.
