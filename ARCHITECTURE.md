# Architecture

## System shape

NeuraLoc-Core is a Tauri v2 application with a React/TypeScript renderer and a Rust core. UI communication uses Tauri commands and events. Native engines may expose loopback HTTP internally because upstream binaries require it, but that transport is owned by the Rust engine adapter and is never the normal UI boundary.

```text
React features and stores
        |
        | typed Tauri commands / events
        v
Command layer -> domain services -> scheduler -> engine adapters
        |                |                |
        |                |                `-> centralized process manager
        |                `-> hardware capability matrix
        `-> repositories -> SQLite metadata + ordinary model/output files
```

## Repository structure

```text
NeuraLoc-Core/
|-- src/
|   |-- app/                    # shell, routes, layout, providers
|   |-- components/             # reusable UI primitives
|   |-- features/
|   |   |-- chat/
|   |   |-- images/
|   |   |-- models/
|   |   |-- prompts/
|   |   |-- speech/
|   |   |-- tts/
|   |   |-- gallery/
|   |   |-- downloads/
|   |   |-- hardware/
|   |   |-- logs/
|   |   `-- settings/
|   |-- hooks/
|   |-- services/               # typed IPC facade only
|   |-- stores/                 # small domain stores
|   |-- types/
|   `-- utils/
|-- src-tauri/
|   |-- capabilities/
|   |-- migrations/
|   |-- src/
|   |   |-- commands/
|   |   |-- engines/
|   |   |-- hardware/
|   |   |-- processes/
|   |   |-- scheduler/
|   |   |-- models/
|   |   |-- prompts/
|   |   |-- chat/
|   |   |-- storage/
|   |   |-- telemetry/
|   |   |-- api/
|   |   |-- security/
|   |   |-- app_state.rs
|   |   |-- errors.rs
|   |   |-- lib.rs
|   |   `-- main.rs
|   |-- Cargo.toml
|   `-- tauri.conf.json
|-- catalog/                    # versioned, signed catalog data
|-- fixtures/                   # small test models and fake engines
|-- docs/
|-- PROJECT.md
|-- ARCHITECTURE.md
|-- SECURITY.md
|-- HARDWARE_ACCELERATION.md
|-- PROMPT_SYSTEM.md
|-- MODEL_CATALOG.md
|-- DEVELOPMENT.md
`-- ROADMAP.md
```

## Rust core boundaries

### Commands

Commands deserialize and validate IPC input, call one domain service, and map domain errors to stable IPC errors. Commands do not spawn processes, query arbitrary files, or contain model-family rules.

### Engine adapters

All inference engines implement a shared lifecycle and expose workload-specific traits where needed.

```rust
#[async_trait]
pub trait InferenceEngine: Send + Sync {
    fn engine_id(&self) -> &'static str;
    fn capabilities(&self) -> EngineCapabilities;
    async fn prepare(&self, config: EngineConfig) -> EngineResult<()>;
    async fn start(&self, request: EngineStartRequest) -> EngineResult<EngineHandle>;
    async fn stop(&self) -> EngineResult<()>;
    async fn health(&self) -> EngineResult<EngineHealth>;
}

#[async_trait]
pub trait ChatEngine: InferenceEngine {
    async fn load_model(&self, request: ChatModelRequest) -> EngineResult<ModelSession>;
    async fn generate(&self, request: ChatRequest, sink: TokenSink) -> EngineResult<Usage>;
    async fn cancel(&self, job_id: JobId) -> EngineResult<()>;
}
```

`EngineHandle` contains an opaque owned-process ID, selected endpoint if required, backend version, and lifecycle state. It never exposes a raw mutable child handle to callers.

### Process manager

The process manager is the sole child-process entry point. It accepts executable paths and argument arrays, assigns an ownership token, captures bounded logs, tracks start time and PID, and performs graceful then forced shutdown only for its own live handles. It never kills by port number or executable name.

### Scheduler

Jobs enter a bounded queue with workload, compatible devices, estimated memory, priority, cancellation token, and persistence policy. The resource policy selects a device and decides whether another model must unload. The scheduler cannot override engine compatibility.

### Storage

Repositories own SQL and return domain records. Migrations are ordered, transactional, and recorded in `schema_migrations`. Files are committed with write-to-temporary, flush, checksum where relevant, and atomic rename.

## State ownership

`AppState` contains thread-safe handles to services, not mutable business records:

- `Database`
- `ConversationService`
- `HardwareService`
- `ProcessManager`
- `Scheduler`
- `SettingsService`
- `PromptService`
- engine registry
- cancellation registry

React state is split into UI session state, persisted user settings, and server-derived snapshots. Zustand stores own only their feature state. TanStack Query may be introduced for cached IPC reads once request volume warrants it.

Rust stores the last explicit Chat selection as `lastModelId` in the existing SQLite settings JSON. A missing patch field preserves the value and an explicit `null` clears it. The settings write lock covers validation, persistence, and in-memory replacement. On upgrade, Chat can import a ready model from the legacy renderer key when no preference exists. New chats prefer an active verified model, then a verified saved choice. History and branches keep their own model ID even when unavailable. Restoring a selection never starts an engine.

The mounted Chat workspace holds the active renderer view, while Rust owns the durable conversation record. `start_chat_generation` transactionally creates the conversation plus user message and assistant draft before inference, accumulates the exact streamed assistant text, and finalizes content, usage, and terminal state before emitting completion. A single background writer per stream checkpoints the first accepted text, then changed drafts after one second or 8 KiB of new output. SQLite accepts only growing snapshots for the matching message and job while still in draft state. Write failures are logged without stopping generation. Startup marks remaining drafts as interrupted and retains their last successful snapshot without resuming inference. The selected model and immutable prompt version are conversation bindings; the history UI loads their records lazily instead of placing all message content in global state. The rail requests 50 summaries plus one lookahead row, ordered by pin, update time, then ID (all descending). Search resets pagination and discards stale responses. Startup opens the saved conversation ID directly, independent of the visible page. Conversation export is also Rust-owned: it reads the durable record, emits a bounded Markdown transcript, and embeds structured model, prompt, context, and generation-setting provenance. Branching transactionally copies a selected prefix into a new conversation, assigns new message IDs, remaps parent links, clears historical job IDs, and records source provenance. The renderer opens that independent copy immediately; Retry derives the preceding user turn, branches before it, restores the currently supported copied output-token setting, and regenerates only in the new branch. Source deletion nulls provenance links but cannot cascade into the independent branch.

Context admission is also Rust-owned. For each generation, the llama.cpp adapter posts the same model, messages, and bounded chat-template kwargs to the authenticated `/v1/chat/completions/input_tokens` endpoint. The rolling policy reserves requested output plus a fixed safety margin, always keeps the optional system message and current user message, then admits the newest complete historical turns that fit. It never deletes or rewrites durable transcript messages. The exact capacity/input/retained/omitted decision is stored in the assistant message's `context_json`, returned by `start_chat_generation`, and emitted early through the sequenced `chat://context` stream.

Model-fit calculation is likewise a Rust policy decision, not renderer arithmetic. `list_model_fit_estimates` refreshes the hardware snapshot and evaluates each ready GGUF against the currently verified CPU route using file size, metadata-derived KV cache at the bounded runtime context, conservative runtime overhead, current available RAM, and an explicit system reserve. The result includes fit label, confidence, assumptions, components, headroom and an optional smallerContext comparison. Explicit GGUF KV dimensions allow a 2,048-token comparison without changing the loaded window. See HARDWARE_ACCELERATION.md for assumptions. Chat treats probe failure as an unknown advisory state so hardware telemetry cannot block workspace startup, while a successful known over-budget estimate disables that choice. CUDA/Vulkan/projector estimates remain unavailable until their engine packages and compatibility probes are concrete.

The GGUF reader retains `general.type` alongside architecture. Rust derives `chatRole` on inspection and database reads and checks the role again after re-verification at engine start. Projector and adapter files stay indexed but cannot start a chat session. Runtime status exposes `packageState` separately from process lifecycle so a retained terminal session cannot hide a package removal.

The runtime uses a monotonic timer from model re-verification through verified readiness. For default CPU threads and context, a successful matching session writes a single `cpuLoad` sample into the model's `compatibility_json`. The update checks file identity, size and modification time against the indexed row. Re-verification invalidates changed or unavailable files. Reads filter by pinned CPU package ID and context. Timing failures do not fail an otherwise successful load. The separate benchmark table remains unused.

## SQLite schema

SQLite runs in WAL mode with foreign keys enabled and a busy timeout. Large files stay outside the database.

```sql
CREATE TABLE schema_migrations (
  version INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  applied_at TEXT NOT NULL
);

CREATE TABLE settings (
  key TEXT PRIMARY KEY,
  value_json TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE prompt_profiles (
  id TEXT PRIMARY KEY,
  stable_name TEXT NOT NULL,
  collection TEXT,
  pinned INTEGER NOT NULL DEFAULT 0,
  deleted_at TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE prompt_versions (
  id TEXT PRIMARY KEY,
  profile_id TEXT NOT NULL REFERENCES prompt_profiles(id),
  version INTEGER NOT NULL,
  source_path TEXT,
  source_hash TEXT NOT NULL,
  front_matter_json TEXT NOT NULL,
  content TEXT NOT NULL,
  raw_document TEXT NOT NULL,
  source_profile_id TEXT REFERENCES prompt_profiles(id),
  source_version_id TEXT REFERENCES prompt_versions(id),
  created_at TEXT NOT NULL,
  UNIQUE(profile_id, version),
  UNIQUE(profile_id, source_hash)
);

CREATE TABLE models (
  id TEXT PRIMARY KEY,
  kind TEXT NOT NULL,
  display_name TEXT NOT NULL,
  family TEXT,
  format TEXT NOT NULL,
  path TEXT NOT NULL UNIQUE,
  size_bytes INTEGER NOT NULL,
  sha256 TEXT,
  compatibility_json TEXT NOT NULL,
  imported_at TEXT NOT NULL,
  last_verified_at TEXT,
  verification_state TEXT NOT NULL DEFAULT 'metadata_pending',
  verification_error TEXT,
  gguf_metadata_json TEXT NOT NULL DEFAULT 'null',
  modified_at_unix_ms INTEGER NOT NULL DEFAULT 0,
  file_identity TEXT
);

CREATE TABLE conversations (
  id TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  model_id TEXT REFERENCES models(id),
  prompt_version_id TEXT REFERENCES prompt_versions(id),
  project_version_id TEXT REFERENCES prompt_versions(id),
  memory_version_id TEXT REFERENCES prompt_versions(id),
  generation_settings_json TEXT NOT NULL,
  context_strategy TEXT NOT NULL,
  pinned INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  source_conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
  branch_message_id TEXT REFERENCES messages(id) ON DELETE SET NULL
);

CREATE TABLE messages (
  id TEXT PRIMARY KEY,
  conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
  parent_id TEXT REFERENCES messages(id),
  role TEXT NOT NULL,
  content_json TEXT NOT NULL,
  token_count INTEGER,
  pinned INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  state TEXT NOT NULL DEFAULT 'complete',
  job_id TEXT,
  usage_json TEXT,
  terminal_reason TEXT,
  position INTEGER,
  updated_at TEXT,
  source_message_id TEXT REFERENCES messages(id) ON DELETE SET NULL,
  context_json TEXT
);

CREATE TABLE downloads (
  id TEXT PRIMARY KEY,
  catalog_entry_id TEXT,
  url TEXT NOT NULL,
  destination TEXT NOT NULL,
  partial_path TEXT NOT NULL,
  expected_sha256 TEXT NOT NULL,
  total_bytes INTEGER,
  received_bytes INTEGER NOT NULL DEFAULT 0,
  etag TEXT,
  state TEXT NOT NULL,
  error_json TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE benchmarks (
  id TEXT PRIMARY KEY,
  hardware_fingerprint TEXT NOT NULL,
  engine_id TEXT NOT NULL,
  engine_version TEXT NOT NULL,
  model_hash TEXT NOT NULL,
  settings_json TEXT NOT NULL,
  metrics_json TEXT NOT NULL,
  stable INTEGER NOT NULL,
  created_at TEXT NOT NULL
);

CREATE TABLE outputs (
  id TEXT PRIMARY KEY,
  kind TEXT NOT NULL,
  file_path TEXT NOT NULL UNIQUE,
  thumbnail_path TEXT,
  source_job_id TEXT,
  metadata_json TEXT NOT NULL,
  created_at TEXT NOT NULL
);

CREATE TABLE jobs (
  id TEXT PRIMARY KEY,
  kind TEXT NOT NULL,
  state TEXT NOT NULL,
  engine_id TEXT,
  device_id TEXT,
  request_json TEXT NOT NULL,
  result_json TEXT,
  error_json TEXT,
  created_at TEXT NOT NULL,
  started_at TEXT,
  finished_at TEXT
);
```

Indexes cover conversation update time, message conversation/time, download state, output kind/time, model kind, and benchmark lookup dimensions.

## IPC contract

Commands are versioned at the Rust type level. Breaking payload changes create a new command name during migration.

| Command | Request | Response |
| --- | --- | --- |
| `get_app_snapshot` | none | settings summary, running engines, active jobs |
| `get_hardware_snapshot` | none | devices, memory, disks, capabilities, warnings |
| `refresh_hardware` | none | fresh hardware snapshot |
| `get_settings` | none | complete non-secret settings |
| `update_settings` | typed patch | validated settings |
| `list_models` | none | language model summaries only |
| `get_image_catalog` | none | independently signed SD 1.5 entry, preview side length and optional RAM estimate |
| `list_image_checkpoints` | none | image checkpoint summaries with optional verified SHA-256 |
| `list_image_vulkan_devices` | none | indexed Vulkan devices with optional GPU-wide free and total bytes |
| `preflight_image` | `ImageRequest` with an indexed model ID | System RAM estimate and optional Vulkan weight scenarios |
| `start_image_generation` | `ImageRequest` | initial image job status with generated UUID and resolved seed |
| `get_image_job` | none | latest status with stage, elapsed seconds, optional sampling progress and memory readings, or null |
| `cancel_image_generation` | job UUID | whether cancellation was accepted |
| `get_image_preview` | last successful current job UUID | validated PNG bytes |
| `import_image_checkpoint` | dialog-granted safetensors path | indexed record ID |
| `recheck_image_checkpoint` | image record ID | updates header status or marks invalid/missing |
| `remove_image_checkpoint` | image record ID | metadata removal only |
| `get_model_catalog` | none | signed bundled entries and CPU estimates |
| `list_model_downloads` | none | persisted progress snapshots |
| `start_model_download` | catalog ID, restart flag | terminal transfer snapshot; progress via `download://progress` |
| `pause_model_download` | catalog ID | pause request accepted |
| `import_model` | dialog-granted GGUF path | indexed model and duplicate state |
| `scan_model_folder` | scan ID and dialog-granted folder | scan summary |
| `cancel_model_scan` | scan ID | accepted/current state |
| `reverify_model` | model ID | updated model summary |
| `remove_model_record` | model ID | metadata removal result |
| `get_engine_status` | none | package/session lifecycle, identities, backend version, and loaded context capacity |
| `get_engine_health` | none | owned loopback readiness/identity result |
| `start_engine` | model ID, optional context/threads | ready engine status |
| `stop_engine` | engine session ID | final engine status |
| `get_engine_logs` | engine session ID | bounded redacted log snapshot |
| `start_chat_generation` | job/conversation/user/assistant/session IDs, user/project/memory version IDs, bounded messages, output limit | durable draft/final state plus exact rolling context report, non-thinking streamed text, and usage |
| `cancel_chat_generation` | job ID | cancellation accepted |
| `submit_job` | typed job request | job ID |
| `cancel_job` | job ID | accepted/current state |
| `list_prompts` | search/filter | prompt summaries |
| `import_prompt` | granted path | profile and immutable version |
| `create_prompt` | stable name and document | profile and immutable version 1 |
| `save_prompt` | profile ID/base version/content | new immutable version |
| `get_prompt_version` | immutable version ID | exact source, content, metadata, and provenance |
| `duplicate_prompt` | source version and optional name | new profile/version with provenance |
| `set_prompt_pinned` | profile ID and pin state | updated prompt summary |
| `delete_prompt` | profile ID | soft-delete result |
| `export_prompt` | version ID and original/normalized mode | file name and document content |
| `compile_prompt` | immutable version ID | exact selected-prompt content and approximate token estimate |
| `list_conversations` | search/page | conversation summaries |
| `get_conversation` | conversation ID | binding/settings plus ordered messages |
| `rename_conversation` | conversation ID and title | mutation result without message bodies |
| `set_conversation_pinned` | conversation ID and pin state | mutation result without message bodies |
| `delete_conversation` | conversation ID | cascade deletion result |
| `export_conversation` | conversation ID | bounded Markdown file name, media type, transcript, and provenance |
| `branch_conversation` | source/new conversation IDs and optional branch message | independent copied branch with remapped message parentage and source provenance |
| `get_diagnostics` | redaction level | diagnostics bundle preview |

Events use `{ eventVersion, sequence, emittedAt, payload }` envelopes. Model scan progress plus engine state/log events are implemented; the remaining names are contracts for later phases:

- `hardware://updated`
- `engine://state-changed`
- `engine://log-line`
- `job://state-changed`
- `job://progress`
- `model://scan-progress`
- `chat://context`
- `chat://token`
- `chat://usage`
- `chat://state-changed`
- `download://progress`
- `download://state-changed`
- `telemetry://sample`
- `settings://changed`

Streaming events include a job ID and monotonically increasing sequence. The UI ignores duplicate or stale sequences. High-frequency telemetry is throttled in Rust; tokens may be batched for renderer efficiency.

## Image runtime verification

The package service shares the application ProcessManager. Image installation and explicit verification rehash the installed files, compare the sorted inventory to a compiled fingerprint and run only `sd-cli.exe --help` and `--list-devices` with 15-second timeouts. The help banner supplies the exact commit. The CLI must declare the required flags, including `--prompt-file` and `--negative-prompt-file`. The CPU package must report a CPU device. The Vulkan package must report at least one Vulkan device and the reported indices must be unique. Image package operations exclude each other. This check does not load a model, start a server or enable generation. Chat selects its runtime independently by package ID.

## Image request preflight

The model service validates a single-image request, resolves its ID in the image library, rereads the bounded header and compares the file identity, canonical path, size, timestamp, family and tensor count to the ready record. It does not update the record or read weight data. Rust samples live RAM after inspection and applies the shared CPU reserve and resource policy. The UI clears its report on edits and device changes. Preflight works without an installed runtime. Each launch independently rechecks the runtime, selected device, file and memory before spawning.

Over-budget local and catalog reports may include `smallerSize` with width, height and estimated RAM bytes. When no size fits, the report gives the cost at 256 × 256 and omits the field if the request was already that small. The catalog displays guidance only. For a local checkpoint the form offers a recheck when the smaller estimate fits the sampled budget. It sends the new dimensions in an ordinary preflight request. Restoring the original dimensions clears the report.

For Vulkan requests and the offline image catalog, `vramEstimate` carries `storedTotalBytes`, `fp32TotalBytes` and `reserveBytes`. The renderer compares the alternate totals against the detected device's free VRAM after the reserve. Refreshing the device invalidates the previous preflight. Neither the estimate nor any measured byte count is accepted in the request. CPU jobs omit the estimate.

The worker repeats preflight at launch. It stores the resulting `memory.vramEstimate` separately from `memory.vram`, so an unavailable reading leaves the estimate usable. Job status and Gallery compare against the launch reading only. Older rows without estimates remain readable. Gallery settings export and reuse exclude memory data.

### Managed image execution

ImageJobs owns one in-memory job. Rust reserves the runtime while Chat is unloaded, holds the image package lock through verification and execution, and starts only the pinned CLI through ProcessManager. Each route uses Euler, one image, at most eight threads and a 30-minute runtime limit. The application polls snapshots while active, including across workspace changes. Cancellation targets the exact ID through preparation and running. Saving is the commit boundary.

The progress decoder reads the [pinned CLI's console format](https://github.com/leejet/stable-diffusion.cpp/blob/master-1283-9c4cbc6/src/core/console_output.cpp). It accepts only increasing sampling counts for the running job and the requested total. `sampling` stays null until a complete frame arrives. It then carries `completed`, `total` and optional `etaSeconds` for sampling only. The last step leaves decoding, validation and PNG publication outstanding. Only successful publication marks a job complete.

The worker stores the admission check in `memory.ramAtLaunch`. It captures the checkpoint family, weights, activations, workspace, available RAM, system reserve and usable RAM from the same sample as `estimatedRamBytes`. Gallery checks that the components sum to the estimate, the reserve leaves the reported budget, the job fits that budget and any Vulkan totals agree with the saved buffer costs. It uses the stored amounts so later changes to planning coefficients leave old reports intact. Older rows may omit the launch breakdown.

The process measurement is independent of that estimate. On Windows the job duplicates the owned child handle before handing the child to its supervisor. It reads the operating system's [peak working set](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters) while polling the process and once more on normal exit. The job keeps the highest successful read. If no reading succeeds, `peakWorkingSetBytes` stays null. The handle is released with the job and never enters process history.

When `vulkanDevice` is absent or null the worker uses the CPU package. Otherwise the worker verifies the Vulkan package and checks the requested index and name against its fresh probe before opening the checkpoint. A mismatch fails the job. Only the numeric index enters the fixed backend argument. See HARDWARE_ACCELERATION.md for the memory policy.

Discovery can return `vram` with the free and total memory of a uniquely matched NVIDIA GPU. Only the name and index go back in a request. During launch the worker obtains a fresh reading. Optional `memory.vram` stores total bytes, free bytes at launch, the lowest free bytes sampled while running and the count of successful in-job samples. A job with no subsequent samples keeps a null minimum. Sampling runs alongside the job check so cancellation stays responsive. PCI addresses never reach IPC or SQLite.

The worker re-encodes decoded pixels and publishes a unique file without overwriting prior results. The image repository inserts the job ID, generation parameters, model name/ID, memory report and package ID into `outputs`. It excludes both prompts. A failed insert removes the published file. Older rows without a memory report still open.

Each job stages prompts and CLI output beside the Gallery in `outputs/.pending-image-<uuid>`. The worker holds an exclusive file lock on a UUID marker until cleanup. At startup the app reclaims interrupted stages with the same cleanup routine, skipping live locks and unrelated files. Recovery never restarts inference or publishes a partial image.

### Gallery

`list_image_outputs` reads image records in pages of 12 ordered by descending creation time and ID. It returns typed metadata and leaves PNG reads to `get_image_preview`. Both the latest job and Gallery resolve previews from SQLite by UUID, independently of the active job and model library. Missing or unreadable files retain their records.

Two background workers at most decode previews concurrently. They check the saved dimensions and re-encode the pixels for binary IPC. Thumbnail requests average 2 × 2 or 4 × 4 blocks in place, preserving aspect ratio and limiting the longer side to 256 pixels. No thumbnail files are written. The renderer releases blob URLs on navigation. Settings reuse opens an editable form for the original ready model and requires a new prompt and CPU preflight.

The Gallery PNG download reuses the full preview's blob URL after the image loads. Navigation immediately disables the link until the next image is ready. The separate version 1 JSON export uses the typed settings from the selected record and remains available if its PNG cannot be loaded. Both filenames use dimensions and seed.

The memory report replaces the visible preview and details while keeping the loaded PNG available on return. It projects the selected row into a separate version 1 `image-memory` document using an explicit field list at every level. The preview and download use the same JSON string. Missing readings serialize as `null`. The filename uses the backend and dimensions. Navigating drops the report and returns to image details.

## Image checkpoint indexing

The offline image catalog has an independent signature and uses the same RAM policy as image preflight. Images and Downloads share a single native transfer service with Chat. Rust resolves the signed catalog ID to a fixed filename, URL, size, checksum and asset type. The type selects the destination directory and inspection routine. A successful safetensors transfer indexes only the image library and refreshes the renderer without selecting a checkpoint or starting an engine.

Image records share the models table with language models but have kind `image`, format `safetensors` and a tensor count in `compatibility_json`. The language-model repository scopes reads and writes to `llm`. Image inspections run one at a time on blocking workers and check path identity, size and modification time before and after reading. No tensor data is needed for header inspection. The Rust safetensors library validates ordered offsets and tensor sizes; selected UNet, VAE and text-encoder shapes identify SD 1.x or SDXL base candidates. This is not engine approval. An adapter must revalidate the file and check actual backend capabilities before loading it.

## Lifecycle model

Valid engine transitions are explicit:

```text
NotInstalled -> Installed -> Starting -> LoadingModel -> Ready -> Busy
Busy -> Ready
Ready|Busy -> Stopping -> Stopped
Starting|LoadingModel|Ready|Busy -> Crashed -> Recovering -> Starting
Any active state -> Error
```

An unexpected exit from Ready or Busy counts as a crash even when the exit code is zero. A stop request takes precedence over a late Ready transition. Final shutdown closes process admission before collecting owned children.

The Rust monitor follows a previously ready CPU session across replacement session IDs. On unexpected exit it allows one reload per crash and at most two automatic attempts per rolling ten minutes per running app. It rechecks the model and package, keeps context size and thread settings, and repeats the authenticated startup checks. Status reports Recovering until the replacement is ready or cancelled. A failed reload or exhausted budget requires manual loading. Chat requests are session-bound and never replayed. Initial load failures do not trigger automatic recovery. Recognized memory exhaustion from recent backend stderr or session-specific HTTP/stream errors blocks same-settings recovery without spending a retry. The supervisor gives pipe readers up to 150 ms to capture trailing diagnostics on natural exit. The adapter emits `engine_out_of_memory` for recognized errors and does not interpret generated text as a diagnostic. Unrecognized exits still use ordinary crash policy.

A terminal session with a recognized memory failure at its default context can expose `memoryRetryContext` when explicit GGUF dimensions show a smaller KV allocation. Chat and Model Manager may send `retrySessionId` to `start_engine` without context/thread overrides. Under the engine operation lock, Rust checks the retained session, model and file identity, reverifies the package and model, and requires the reduced estimate to fit a fresh RAM reading after reserve. A declined check does not consume the one launch. The retry inherits CPU threads, uses 2,048 tokens only for this session and its ordinary crash replacements, and cannot chain another reduction. It does not replace default load timing or replay a turn.

## Internal transport and ports

Adapters reserve a loopback port by binding port `0`, retaining the listener until immediately before spawn where backend behavior permits. The llama.cpp adapter binds only `127.0.0.1`, passes a random API key through the cleared child environment, waits on `/health`, challenges `/props` with a wrong key, then requires the correct key to report the canonical selected model and pinned build. Port conflicts retry without killing the occupant; the renderer never receives the endpoint or token.

## Testing architecture

Unit tests cover pure policy and parsing, including newest-complete-turn context selection and persisted exact admission reports. Integration tests launch copied deterministic executables for bounded logs, probes, natural exit, crash, and forced stop. One ignored network test downloads the official pinned package and verifies its real build output and file lifecycle. A second ignored environment-selected test loads a real tensor-bearing GGUF, checks health, requires an exact chat-template-aware token count and known visible answer with model thinking disabled, streams usage, cancels a second active request, stops the server, and asserts that no owned child remains; it passed locally with Qwen3 4B Q4_K_M on 2026-07-15. An ignored catalog test downloads the signed Qwen3 0.6B asset in a temporary library, exercises pause and range resume across database reopens and checks verified automatic indexing and cleanup. Hardware probes support injected fixtures so CI does not require a GPU or NPU. Database tests use temporary files and run every migration from an empty and previous-version database. A small redistributable tensor-bearing GGUF is still needed before real-model coverage can run in normal CI.
