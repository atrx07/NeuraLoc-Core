# NeuraLoc-Core Status

Status date: 2026-12-26

Project root: `C:\Users\atrx07\atrx\NeuraLoc-Core`

Canonical repository: `https://github.com/atrx07/NeuraLoc-Core`

Current version: `0.1.0`

## Summary

NeuraLoc-Core is an executable local-chat prototype built with Tauri 2, React, TypeScript, and Rust. It starts, creates its application data directories and SQLite database, exposes typed commands for app state, hardware, settings, local models, engine packages, llama.cpp runtime control, bounded chat generation, and immutable system prompts, and renders a polished desktop shell with functional Chat, Prompt Library, Hardware, Settings, and Model Manager views. The pinned Windows x64 CPU llama.cpp package can be installed and verified, and a ready indexed GGUF can be selected from Chat, launched, health-checked, streamed, cancelled, stopped, and inspected without exposing the internal server or session token to the renderer.

This checkpoint has durable local chat with independent branches, exact rolling context admission, optional immutable user, project and memory prompt versions, and conservative live model-fit guidance for the verified CPU route, but it is not yet a complete local inference product. Native turns are stored before inference and finalized with exact streamed text, usage, and terminal state; startup recovers the last saved partial reply from abandoned drafts. Before inference, the authenticated llama.cpp tokenizer counts the exact templated request and Rust keeps the system prompt, current user message, and newest complete turns that fit beside the output reserve. The full transcript remains durable, while each assistant draft stores the applied context report. Ready GGUF models are classified against current free RAM with an explicit reserve, confidence, context, weights, KV-cache, and runtime-overhead breakdown; known over-budget choices are disabled in Chat. A local opt-in Qwen3 4B count/stream/cancel/stop integration passed on 2026-07-15, and user desktop acceptance that day confirmed branch, retry, restart persistence, and prompt import. Image Studio offers an optional signed SD 1.5 checkpoint download, CPU generation and an experimental Vulkan route. Gallery supports saved image browsing, full-size PNG downloads, JSON settings export and settings reuse. Multi-backend recommendations, native download UI acceptance, real-checkpoint image validation, speech, TTS and the dedicated Logs workspace remain unfinished.

## Implemented Functionality

### Desktop and frontend

- Tauri v2 desktop application with one resizable window, 1280 x 820 default size and 900 x 620 minimum size.
- React 18 renderer, strict TypeScript, Vite 6 build, Zustand UI state, and Lucide icons.
- Gallery lists local image records in pages of 12. Thumbnails and full previews resolve by job ID across restarts. The details dialog shows generation settings, the saved PNG path and any memory readings from that run. The viewer offers a metadata-free PNG, a settings JSON file and a separate memory report with an exact JSON preview. Reuse opens the original ready checkpoint with blank prompts, CPU selected and a fresh RAM check required. Saved Vulkan device details stay in the local record. Missing and unreadable files keep their records.
- Images shows a signed offline Stable Diffusion 1.5 entry with the source, license, size, checksum and an estimate for 512 × 512. The catalog and local preflight compare two Vulkan weight scenarios against the last detected VRAM budget. Image jobs and Gallery use the separate launch budget. The user must enable Internet access and confirm a fresh download. Images and Downloads share progress, pause, resume, retry and confirmed restart controls. A verified download appears in Images only. Chat catalog errors leave image transfer controls available.
- Images indexes local single-file SD 1.x and SDXL base safetensors candidates. Search, header recheck, missing/invalid status and record-only removal are available. Preflight validates settings and checkpoint identity and estimates system RAM without loading weights. Experimental CPU and Vulkan generation includes exclusive launch, cancellation, stages, reported sampling steps and optional time estimates, validated PNG output, SQLite indexing and preview.
- Responsive application shell with collapsible navigation for Chat, Images, Speech, Text to Speech, Models, Prompts, Gallery, Downloads, Hardware, Logs, and Settings.
- Dark, light, and system theme handling. The chosen theme is persisted by the Rust settings service when running in Tauri.
- Functional Hardware view with refresh, CPU/RAM summary, detected accelerators, capability evidence, telemetry fields, and warnings.
- Functional Settings view for theme, performance profile, model retention, idle timeout, internet access, web search, and local API state.
- Functional Model Manager with native GGUF file import, recursive folder scanning, cancellation/progress, search, metadata/status rows, reverify, metadata-only removal, llama.cpp package controls, per-model load/stop controls, runtime health, lifecycle state, and retained-log inspection.
- Functional Prompt Library with native Markdown/text import, search, pinned-first summaries, exact source inspection, local creation, immutable version editing, duplicate provenance, pin/unpin, original/normalized export, and soft deletion.
- Chat has a Compiled prompt inspector for optional user, project and memory versions with exact previews, per-layer source IDs, approximate token estimates and explicit new-chat confirmation. New conversation clears project and memory; restoring or branching preserves them.
- After a successful default CPU load, Chat and Model Manager show the previous load duration from SQLite. First loads have no estimate. The last measured time can vary with disk caching and system load.
- Chat and Model Manager distinguish missing, invalid, installing and ready CPU packages. Rust excludes standalone projectors and adapters from chat loading and fit estimates. Qwen2-VL and Qwen3-VL metadata triggers a text-only warning. Other architectures still require runtime validation.
- Functional Chat model selector backed by the persisted model library, grouped recommended/tight/not-recommended/unavailable choices, conservative live CPU RAM estimates, explicit confidence/component explanations, a Rust-backed last selection for new chats, runtime reuse/load/switch/unload controls, visible lifecycle state, and a composer gate tied to the selected ready session. Fit probing is advisory and cannot prevent Chat from opening; a known over-budget estimate disables that model choice.
- Chat messages with Rust-owned streaming token batches, stop generation, terminal/error states, exact context telemetry, and usage footers. Native generation transactionally persists the user message, assistant draft, and rolling-window report before inference, then finalizes the exact streamed response, usage, token count, and terminal reason. The compact status strip reports admitted input/capacity and live kept/omitted history totals; per-message footers retain the omission decision. The history rail searches all summary metadata in pages of 50, loads one conversation body on demand, restores model/prompt bindings and the last opened conversation, exposes inline rename/pin/export/delete actions, identifies branches, and becomes an overlay drawer at the 900px breakpoint. Message footers branch through a selected turn or retry an assistant response in a fresh branch while preserving the original. Interrupted drafts show any saved text and an interruption label. Failed and cancelled replies also retain their status alongside partial text. Export reads SQLite through Rust and returns at most 16 MiB of Markdown with structured model, prompt, context, and generation-setting provenance. The 900 x 620 minimum window keeps the composer visible while the independent navigation and message regions scroll.
- A signed offline development snapshot of three Qwen3 GGUF assets is verified in Rust. Model Manager > Catalog supports offline search, quantization filtering, pinned source and checksum inspection, CPU fit estimates and manual RAM recheck. Installed requires an indexed ready model with matching size and SHA-256. Same-name, same-size ready imports without a digest show Unverified match. The resumable transfer backend is available through typed IPC. Chat opens the same catalog from Find a model or the model selector. Use in Chat requires a matching Ready record by size and SHA-256 and follows normal model-selection checks. Catalog and Downloads share live progress, pause/resume, retry and confirmed restart controls. Completion refreshes library and Chat choices. The live CDN service test passed; native download UI acceptance and remote refresh remain pending.
- Browser-only demo bridge for UI development when Tauri IPC is unavailable. Demo settings persist only for the current page session, hardware values are representative, read-only sample prompt/conversation records exercise library/history/restoration layouts, and native mutations are unavailable.
- Typed frontend domain interfaces for app snapshots, settings, hardware, local models, GGUF metadata, engine packages, runtime lifecycle/health/logs, chat requests/results/usage/events, scan/engine events, navigation, and IPC errors.
- Shared adaptive binary-byte and model-metadata formatters with frontend unit tests.

### Rust application core

- Tauri startup creates workload-specific `models/{llm,image,speech,tts}` and `outputs/{images,transcripts,speech}` directories plus `prompts`, `downloads`, `cache`, and `logs`.
- SQLite database creation using bundled SQLite, WAL journal mode, foreign keys, and a five-second busy timeout.
- Ordered transactional migration runner with a migration ledger, idempotency coverage, and an explicit version-1 upgrade test.
- Additive migration 2 extends model records with verification state/error, bounded GGUF metadata JSON, modification time, and stable file identity.
- Additive migration 3 adds engine-package identity, route, install path, archive checksum, installed-file inventory, state, source, errors, and install/verification timestamps.
- Additive migration 4 adds prompt profile timestamps, exact raw source documents, duplicate provenance, and prompt-library indexes without modifying the foundation migration.
- Additive migration 5 adds assistant draft state, job/usage/terminal metadata, deterministic message positions, recovery timestamps, and conversation/message indexes.
- Additive migration 6 adds nullable source-conversation, branch-point, and source-message provenance plus lookup indexes. Branches retain copied content when their source is deleted.
- Additive migration 7 adds the exact per-assistant-message context admission report without rewriting prior migrations.
- Migration 8 adds nullable project and memory prompt-version references to conversations. Branches and Markdown provenance retain the IDs.
- Thread-safe `AppState` containing `Database`, `ConversationService`, `EnginePackageService`, `EngineRuntimeService`, `EventEmitter`, `HardwareService`, `ModelService`, `ProcessManager`, `PromptService`, and `SettingsService` handles.
- Stable application and IPC error types with machine-readable error codes and user-facing suggestions.
- Model repository/service and typed commands for list, import, recursive scan, cancellation, reverify, and record removal.
- Prompt repository/service and typed commands for search/list, native-dialog import, create, immutable version save, historical version read, duplicate, pin, soft delete, original/normalized export, and exact-content compile.
- Conversation repository/service and typed commands for deterministic list/page/search, lazy open, rename, pin, and cascade delete. Turn creation stores the conversation binding, linear parentage, user message, and assistant draft in one transaction; finalization stores exact text, usage, token count, and terminal reason, while startup marks abandoned drafts interrupted.
- Prompt parsing accepts bounded UTF-8 `.md`/`.txt` documents with an optional BOM and leading YAML 1.2 front matter, preserves source content and line endings, rejects aliases/anchors/custom tags/excessive nesting, validates known metadata, preserves unknown fields as inert JSON, and hashes canonical metadata plus exact content for no-op duplicate detection.
- Engine-package repository/service and typed commands for status, online install, offline import, reverify, and uninstall.
- Bundled manifest 1 pins llama.cpp `b9986` Windows x64 CPU to its official HTTPS asset, exact 18,245,837-byte size, SHA-256, route, architecture, and expected runtime files.
- Model Manager also installs, imports, verifies and uninstalls the pinned stable-diffusion.cpp `9c4cbc6` Windows x64 CPU and Vulkan packages. Each runtime has a separate archive pin and installed inventory fingerprint. Verification includes fixed CLI help and device probes.
- Online package installation is gated by `internetAccess`, limits redirects to approved GitHub HTTPS hosts, streams to `.partial`, enforces exact size/SHA-256, and removes the partial after success or failure.
- ZIP installation rejects traversal, links/reparse points, Windows device/alternate-stream names, duplicate paths, excessive entries/files/sizes, missing expected files, and untracked installed files; promotion uses an internal staging directory and atomic rename.
- Installation records a SHA-256 inventory for every extracted file. Reverify rejects missing, changed, linked, or added files, and startup reconciles interrupted or missing installations.
- Concrete llama.cpp CPU adapter and runtime service that reverify the selected model and complete package inventory, run a terminating `--version --help` build probe, allow only bounded context/thread options, and launch only the canonical packaged executable.
- The adapter reserves loopback port `0`, binds only `127.0.0.1`, passes a random API key through the cleared child environment, polls `/health`, and requires authenticated `/props` to report the expected canonical model path and `b9986` build before declaring ready.
- Runtime commands expose status including the loaded context capacity, explicit health, start, stop, and bounded retained logs. Package uninstall is rejected while startup or a live session owns the runtime.
- Model-load cancellation can stop the owned process while readiness polling is in flight. Stop uses a short adapter grace interval before the process manager force-stops only its tracked child.
- `ChatEngine` uses the Rust-internal authenticated `/v1/chat/completions/input_tokens` endpoint for authoritative chat-template-aware input counts, then posts the admitted bounded payload to `/v1/chat/completions`. Both requests use the same model and non-thinking chat-template kwargs. Streaming parses bounded UTF-8 SSE data lines, batches token events every 16 ms or 256 bytes, records usage, rejects truncated or visible-text-empty streams, and supports one active cancellable generation.
- Typed `start_chat_generation` and `cancel_chat_generation` commands validate job/session/message identity, role/content/count/output limits, require the matching ready model session, reserve requested output plus a safety margin, preserve the system/current-user messages, admit newest complete history turns, persist the exact decision, and emit sequenced context, token, usage, and terminal-state events.
- Central model path validation requires absolute canonical regular files/folders, rejects device/traversal/symlink/reparse paths, limits imports to `.gguf`, and never deletes a model file.
- Cheap verification checks GGUF magic/version, bounded counts and metadata sizes, modification time, path identity, and hard-link duplicates without loading tensors or complete model files into memory.
- Bounded GGUF inspection extracts architecture, model name, file type/quantization, parameter count, context length, embedding length, layer count, and chat-template presence while retaining a small diagnostic metadata preview.
- Conservative CPU-route fit estimation combines exact GGUF file size, a metadata-derived KV-cache estimate at the runtime's bounded context, runtime overhead, current available RAM, and a max(2 GiB, 10% installed RAM) system reserve. Missing shape metadata uses a bounded fallback and is labeled low confidence; known metadata is medium confidence until engine-native allocation data exists.
- Recursive scans skip links, enforce depth/file limits, accept cancellation, and emit per-scan monotonically sequenced progress envelopes consumed by the frontend.
- Settings service with defaults, persisted JSON storage, patch semantics, and validation:
  - idle unload timeout must be 1 through 240 minutes;
  - API port must be 1024 or higher;
  - disabling internet also disables web search;
  - disabling the API also disables LAN access.
- Native hardware snapshot through `sysinfo` for CPU identity/core counts/utilization and total/available RAM.
- NVIDIA probe through `nvidia-smi.exe` for GPU name, VRAM, utilization, and temperature.
- Windows compute-accelerator probe through `pnputil.exe` for an Intel NPU or AI Boost device.
- Evidence-based capability states for CPU fallback, CUDA LLM/image routes, Vulkan LLM route, and OpenVINO NPU route.
- Hardware snapshot caching plus an explicit refresh operation.
- Central owned-process manager that:
  - requires canonical absolute executable paths, starts without a shell, and bounds argument/environment input;
  - clears the inherited environment, restores a minimal platform baseline, and applies only adapter-provided entries;
  - nulls stdin and captures stdout/stderr with 16 KiB line and 2,000-line per-process bounds;
  - redacts common token, API-key, and authorization markers before retaining logs;
  - assigns UUID ownership IDs and records PID/start time;
  - supervises natural exits, records exit code/end time, and treats unexpected ready/busy exits as crashes even with exit code zero, and rejects new spawns during final shutdown;
  - provides lifecycle updates, summaries, active counts, and retained logs internally;
  - runs terminating native build/capability probes through the same owned-process boundary;
  - allows an adapter grace period before force-stopping only the owned child;
  - limits native probes to four seconds;
  - stops all registered processes on normal application exit.
- Engine lifecycle enum and shared `InferenceEngine`/`ChatEngine` traits with concrete llama.cpp lifecycle, streaming generation, usage, and cancellation implementations.
- Scheduler domain types for job kinds/states and a resource policy that labels memory fit as excellent, good, tight, or not recommended.
- Full generated desktop icon bundle, including Windows ICO/PNG, macOS ICNS, iOS, and Android assets.
- Tauri capability file grants `core:default` plus only native dialog open/confirm permissions; no general filesystem, shell, or network plugin is exposed to the renderer.

## Current Directory Structure

Generated dependency/build directories (`node_modules`, `dist`, and `src-tauri/target`) are omitted.

```text
NeuraLoc-Core/
|-- .gitignore
|-- README.md
|-- STATUS.md
|-- NEXT_STEPS.md
|-- project.md
|-- ARCHITECTURE.md
|-- DEVELOPMENT.md
|-- HARDWARE_ACCELERATION.md
|-- MODEL_CATALOG.md
|-- PROMPT_SYSTEM.md
|-- ROADMAP.md
|-- SECURITY.md
|-- package.json
|-- package-lock.json
|-- vite.config.ts
|-- tsconfig.json
|-- tsconfig.app.json
|-- tsconfig.node.json
|-- index.html
|-- src/
|   |-- main.tsx
|   |-- app/
|   |   |-- App.tsx
|   |   `-- styles.css
|   |-- components/
|   |   `-- Sidebar.tsx
|   |-- features/
|   |   |-- chat/
|   |   |   |-- ChatWorkspace.tsx
|   |   |   |-- chat-metrics.test.ts
|   |   |   |-- chat-metrics.ts
|   |   |   |-- conversation-history.test.ts
|   |   |   |-- conversation-history.ts
|   |   |   |-- model-selection.ts
|   |   |   |-- model-selection.test.ts
|   |   |   |-- prompt-selection.ts
|   |   |   `-- prompt-selection.test.ts
|   |   |-- hardware/HardwareView.tsx
|   |   |-- models/
|   |   |   |-- ModelManagerView.tsx
|   |   |   |-- model-format.ts
|   |   |   `-- model-format.test.ts
|   |   |-- prompts/PromptLibraryView.tsx
|   |   |-- settings/SettingsView.tsx
|   |   `-- workspaces/WorkspaceView.tsx
|   |-- services/bridge.ts
|   |-- stores/app-store.ts
|   |-- types/domain.ts
|   `-- utils/
|       |-- format.ts
|       `-- format.test.ts
`-- src-tauri/
    |-- Cargo.toml
    |-- Cargo.lock
    |-- build.rs
    |-- tauri.conf.json
    |-- capabilities/default.json
    |-- manifests/llama-cpp-b9986-windows-x86_64-cpu.json
    |-- manifests/sd-cpp-9c4cbc6-windows-x86_64-cpu.json
    |-- migrations/
    |   |-- 0001_foundation.sql
    |   |-- 0002_model_library.sql
    |   |-- 0003_engine_packages.sql
    |   |-- 0004_prompt_library.sql
    |   |-- 0005_conversation_persistence.sql
    |   |-- 0006_conversation_branches.sql
    |   |-- 0007_context_windows.sql
    |   `-- 0008_prompt_layers.sql
    |-- icons/                 # generated desktop/mobile icon bundle
    |-- gen/schemas/           # generated Tauri capability schemas
    `-- src/
        |-- main.rs
        |-- lib.rs
        |-- app_state.rs
        |-- context.rs
        |-- errors.rs
        |-- events.rs
        |-- commands/
        |   |-- app_commands.rs
        |   |-- chat_commands.rs
        |   |-- conversation_commands.rs
        |   |-- engine_commands.rs
        |   |-- engine_package_commands.rs
        |   |-- hardware_commands.rs
        |   |-- model_commands.rs
        |   |-- prompt_commands.rs
        |   |-- settings_commands.rs
        |   `-- mod.rs
        |-- conversations/
        |   |-- repository.rs
        |   |-- service.rs
        |   |-- types.rs
        |   `-- mod.rs
        |-- engines/
        |   |-- llama_cpp.rs
        |   |-- service.rs
        |   |-- traits.rs
        |   `-- mod.rs
        |-- engine_packages/
        |   |-- repository.rs
        |   |-- service.rs
        |   |-- types.rs
        |   `-- mod.rs
        |-- hardware/
        |   |-- detector.rs
        |   |-- types.rs
        |   `-- mod.rs
        |-- models/
        |   |-- fit.rs
        |   |-- gguf.rs
        |   |-- path_grants.rs
        |   |-- repository.rs
        |   |-- service.rs
        |   |-- types.rs
        |   `-- mod.rs
        |-- processes/
        |   |-- manager.rs
        |   |-- lifecycle.rs
        |   `-- mod.rs
        |-- prompts/
        |   |-- parser.rs
        |   |-- path_grants.rs
        |   |-- repository.rs
        |   |-- service.rs
        |   |-- types.rs
        |   `-- mod.rs
        |-- scheduler/
        |   |-- job.rs
        |   |-- resource_policy.rs
        |   `-- mod.rs
        |-- settings/mod.rs
        `-- storage/
            |-- database.rs
            |-- migrations.rs
            `-- mod.rs
```

## Architectural Decisions

1. **Tauri IPC is the renderer boundary.** React calls a typed bridge; it does not receive raw process, database, shell, or unrestricted filesystem access.
2. **Rust owns native orchestration.** The central `ProcessManager` is the only child-process entry point used by the concrete llama.cpp adapter.
3. **Inference is delegated.** NeuraLoc-Core is an orchestration and UX layer. Proven native engines such as llama.cpp will perform inference.
4. **Local and private by default.** Network-related settings default off. The desktop shell opens no application API port, and the CSP restricts content to packaged/Tauri resources.
5. **Large assets remain files.** Models, outputs, prompts, downloads, cache, and logs live in the application data directory. SQLite stores metadata and relationships.
6. **Schema changes are additive migrations.** Applied migrations are recorded and each migration runs in a transaction. Existing migration files should not be edited after release; add `0002_*` and later files.
7. **Capability claims require evidence.** Hardware support uses available/unknown/experimental states and does not equate device presence with backend/model compatibility.
8. **Frontend browser mode is a demo adapter.** It is useful for layout work, but native process, database, filesystem, and hardware behavior must be tested in Tauri.
9. **Shared traits contain concrete engines.** The llama.cpp adapter implements lifecycle and health through `InferenceEngine` plus bounded streaming generation and cancellation through `ChatEngine`.
10. **Process ownership is explicit.** Only tracked child handles are stopped. NeuraLoc-Core does not kill by executable name or occupied port.

## Database and Migrations

The database file is `neuraloc-core.db` inside the Tauri-resolved platform application-data directory. On open, SQLite enables WAL mode, enables foreign-key enforcement, applies a five-second busy timeout, and runs pending migrations.

### Migration mechanism

- `src-tauri/src/storage/migrations.rs` owns the ordered migration registry.
- `src-tauri/migrations/0001_foundation.sql` is migration version 1, name `foundation`.
- `src-tauri/migrations/0002_model_library.sql` is migration version 2, name `model_library`; version 1 remains unchanged.
- `src-tauri/migrations/0003_engine_packages.sql` is migration version 3, name `engine_packages`; prior migration files remain unchanged.
- `src-tauri/migrations/0004_prompt_library.sql` is migration version 4, name `prompt_library`; it adds profile timestamps, exact raw documents, duplicate provenance, and library indexes.
- `src-tauri/migrations/0005_conversation_persistence.sql` is migration version 5, name `conversation_persistence`; it adds draft/job/usage/terminal fields, deterministic positions, recovery timestamps, and persistence indexes.
- `src-tauri/migrations/0006_conversation_branches.sql` is migration version 6, name `conversation_branches`; it adds nullable branch/source provenance and indexes without modifying prior migrations.
- `src-tauri/migrations/0008_prompt_layers.sql` is migration version 8, name `prompt_layers`.
- `src-tauri/migrations/0007_context_windows.sql` is migration version 7, name `context_windows`; it adds persisted context reports to assistant messages without modifying prior migrations.
- The runner creates `schema_migrations` defensively, checks each version, executes unapplied SQL in a transaction, then records the version and UTC timestamp.
- Tests run all migrations twice and upgrade a simulated version-1 database, confirming seven ledger rows plus the model, package, prompt, persistence, branch-provenance, and context-report additions.

### Foundation schema

| Table | Purpose | Current code usage |
| --- | --- | --- |
| `schema_migrations` | Applied version, name, and timestamp | Active |
| `settings` | JSON settings by stable key | Active through `get_setting`/`put_setting` |
| `prompt_profiles` | Stable prompt identity, collection, pin, soft delete, timestamps | Active through `PromptRepository`/`PromptService` |
| `prompt_versions` | Immutable prompt content, hash, source, raw document, front matter, version, provenance | Active through `PromptRepository`/`PromptService` |
| `models` | Local model identity, type, path, size, verification, GGUF metadata, file identity | Active through `ModelRepository`/`ModelService` |
| `engine_packages` | Installed engine version/route/path, archive checksum, file inventory, state, errors, timestamps | Active through `EnginePackageRepository`/`EnginePackageService` |
| `conversations` | Chat identity, selected model/prompt/settings, and branch provenance | Active through `ConversationRepository`/`ConversationService` |
| `messages` | Ordered parent-linked messages, drafts, exact context reports, usage, terminal state, and copied-source provenance | Active through `ConversationRepository`/`ConversationService` |
| `downloads` | Resumable download state, byte counts, ETag, checksum, errors | Stores transfer state for both GGUF and image checkpoints |
| `benchmarks` | Hardware/engine/model benchmark results | Schema only |
| `outputs` | Published PNG path, job ID, generation parameters and optional memory report | Image repository and Gallery, thumbnails generated on demand |
| `jobs` | Durable workload state, requests, results, and errors | Schema only |

Foreign keys connect prompt versions to profiles, conversations to models/prompt versions, and messages to conversations/parents. Deleting a conversation cascades to its messages. Unique constraints prevent duplicate model paths, duplicate prompt versions/hashes, and duplicate output paths.

Indexes exist for prompt library ordering/version history, pinned/updated conversation lists, deterministic conversation message order, unique non-null chat job IDs, model kind/verification/file identity, engine package state/route, download state/recency, output kind/recency, and benchmark lookup.

## Existing Tauri Commands

| Command | Input | Response | Current behavior |
| --- | --- | --- | --- |
| `get_app_snapshot` | none | `AppSnapshot` | Returns crate version, database ready, process count, and scaffold values for first-run/jobs |
| `list_engine_packages` | none | `EnginePackageStatus[]` | Returns bundled manifests joined with persisted installation state |
| `install_engine_package` | package ID | `EnginePackageRecord` | Downloads, verifies, safely extracts, inventories, and atomically installs the pinned package when internet access is enabled |
| `import_engine_package` | package ID and granted `.zip` path | `EnginePackageRecord` | Performs the same exact size/checksum/extraction/install flow for an offline archive |
| `verify_engine_package` | package ID | `EnginePackageRecord` | Verifies the exact installed file set, sizes, and SHA-256 inventory |
| `uninstall_engine_package` | package ID | none | Removes only the manifest-owned internal package directory and its database record |
| `get_engine_status` | none | `EngineRuntimeStatus` | Returns package/session lifecycle, process/model identity, backend version, loaded context capacity, exit metadata, and detail |
| `get_engine_health` | none | `EngineHealth` | Rechecks the owned loopback server and authenticated model/build identity |
| `start_engine` | model ID with optional context/threads or retrySessionId | `EngineRuntimeStatus` | Reverifies model/package/binary, launches the CPU server, and waits for owned ready state |
| `stop_engine` | session ID | `EngineRuntimeStatus` | Stops only the matching retained owned session and returns its final state |
| `get_engine_logs` | session ID | `EngineLogSnapshot` | Returns the process manager's bounded, redacted retained lines |
| `start_chat_generation` | job/conversation/user/assistant/session IDs, user/project/memory version IDs, bounded messages, output limit | `ChatGenerationResult` | Exact-counts the templated request, persists the bound turn/draft and rolling context report, streams admitted token batches, checkpoints growing drafts, then finalizes exact text, usage, and terminal state |
| `cancel_chat_generation` | job ID | boolean | Cancels only the matching active generation without stopping the loaded model |
| `list_conversations` | query, limit, offset | `ConversationSummary[]` | Returns deterministic pinned/recent summaries without loading message bodies |
| `get_conversation` | conversation ID | `ConversationDetail` | Lazily returns exact bindings/settings and ordered message content |
| `rename_conversation` | conversation ID and title | none | Validates and updates a durable title without loading messages |
| `set_conversation_pinned` | conversation ID and pin state | none | Updates durable pinned ordering without loading messages |
| `delete_conversation` | conversation ID | none | Deletes the conversation and cascades only its messages |
| `export_conversation` | conversation ID | `ConversationExport` | Returns a bounded Markdown transcript generated from durable messages with structured binding/settings provenance |
| `branch_conversation` | source/new conversation IDs and optional branch message ID | `ConversationDetail` | Transactionally clones the selected prefix with fresh IDs, remapped parents, copied bindings/settings, and source provenance |
| `get_hardware_snapshot` | none | `HardwareSnapshot` | Returns cached hardware data or performs the first native probe |
| `refresh_hardware` | none | `HardwareSnapshot` | Forces `sysinfo`, NVIDIA, and Windows NPU probes and replaces the cache |
| `get_settings` | none | `AppSettings` | Returns the in-memory settings loaded from SQLite/defaults |
| `update_settings` | typed partial `SettingsPatch` | `AppSettings` | Validates, normalizes dependent flags, persists JSON, and returns the full state |
| `get_image_catalog` | none | `ImageCatalogSnapshot` | Verifies the independent image catalog and previews system RAM needs offline |
| `get_model_catalog` | none | `CatalogSnapshot` | Authenticates embedded metadata and estimates CPU fit without network access |
| `list_model_downloads` | none | `Progress[]` | Local transfer snapshots, newest first |
| `start_model_download` | `catalogId`, `restart` | `Progress` | Starts/resumes one signed asset with Internet access enabled. Explicit restart discards its managed partial. |
| `pause_model_download` | `catalogId` | `boolean` | Requests a pause for the matching transfer |
| `list_models` | none | `ModelRecord[]` | Language models only |
| `list_image_checkpoints` | none | `ImageCheckpoint[]` | Local image checkpoint summaries with an optional verified digest |
| `list_image_vulkan_devices` | none | `DetectedVulkanDevice[]` | Verify the Vulkan package and list GPU indices, names and optional device-wide free and total VRAM |
| `preflight_image` | `ImageRequest` | `ImagePreflight` | Single-image system RAM estimate and optional Vulkan estimates without launching an engine |
| `start_image_generation` | ImageRequest | ImageJob | Start a managed job on CPU or the selected Vulkan device |
| `get_image_job` | none | ImageJob or null | Current or latest in-session job, including optional sampling progress, time estimate, process RAM report, optional Vulkan estimates and device-wide VRAM samples |
| `cancel_image_generation` | job ID | boolean | Request cancellation |
| `list_image_outputs` | zero-based page | `ImagePage` | Image summaries ordered by creation time and ID, newest first |
| `get_image_preview` | job ID, optional thumbnail flag | PNG bytes | Validated saved PNG or thumbnail, available after restart |
| `import_image_checkpoint` | granted path | ID | Bounded safetensors inspection and indexing |
| `recheck_image_checkpoint` | model ID | none | Refreshes image status |
| `remove_image_checkpoint` | model ID | none | Removes image record, not file |
| `list_model_fit_estimates` | none | `ModelFitEstimate[]` | Refreshes the hardware snapshot and returns conservative CPU-route estimates for ready models, including fit, confidence, context, components, reserve, headroom and optional 2,048-token comparison |
| `import_model` | granted absolute `.gguf` path | `ImportModelOutcome` | Canonicalizes, deduplicates, inspects, and persists ready/invalid state |
| `scan_model_folder` | scan ID and granted folder | `ModelScanSummary` | Recursively discovers/imports GGUF files with limits and progress events |
| `cancel_model_scan` | scan ID | boolean | Signals a live discovery/import scan to stop |
| `reverify_model` | model ID | `ModelRecord` | Refreshes file state/metadata or marks a missing record without deleting it |
| `remove_model_record` | model ID | none | Removes SQLite metadata only; the GGUF file remains on disk |
| `list_prompts` | optional search query | `PromptSummary[]` | Returns up to 200 active latest-version summaries, pinned and recently updated first |
| `import_prompt` | granted absolute `.md`/`.txt` path | `PromptMutationOutcome` | Parses and creates a profile, appends a changed source as a version, or reports a hash no-op |
| `create_prompt` | stable name and document | `PromptMutationOutcome` | Validates an authored document and creates immutable version 1 |
| `save_prompt` | profile/base-version IDs and document | `PromptMutationOutcome` | Appends a version or rejects a stale base-version conflict |
| `get_prompt_version` | version ID | `PromptVersionRecord` | Returns exact immutable content, metadata, source, raw document, and provenance, including soft-deleted history |
| `duplicate_prompt` | version ID and optional name | `PromptMutationOutcome` | Creates a new profile with source profile/version provenance |
| `set_prompt_pinned` | profile ID and pin state | `PromptSummary` | Updates library ordering metadata |
| `delete_prompt` | profile ID | none | Soft-deletes the profile while retaining all historical versions |
| `export_prompt` | version ID and original/normalized mode | `PromptExport` | Returns an exact original document or explicit normalized front matter plus content |
| `compile_prompt` | optional user, project and memory version IDs | `CompiledPrompt` | Returns ordered layer sources, exact combined content and approximate token estimates |

`get_app_snapshot` currently reports `databaseReady: true` and `firstRunComplete: false` as fixed values. `activeJobs` reflects the active llama.cpp generation registry and the top bar follows chat terminal events. `runningEngines` is the number of owned processes, which may include future non-engine owned processes unless that accounting is refined.

## Existing Events

`EventEnvelope<T>` is emitted through a central utility with `eventVersion: 1`, per-stream monotonic sequence, UTC `emittedAt`, and a typed payload.

`model://scan-progress` is consumed for discovery/import progress. `engine://state-changed` and bounded-batch `engine://log-line` are consumed by Model Manager and Chat for live and terminal session updates. `chat://context`, `chat://token`, `chat://usage`, and `chat://state-changed` are sequenced per generation and consumed by Chat. `download://progress` reports state changes and throttled byte counts per catalog ID. Job, telemetry, and settings events remain planned contracts.

## Passing Tests and Build Commands

Verified on Windows 11 with Node `v24.18.0`, npm `11.16.0`, Rust `1.97.0`, Cargo `1.97.0`, and the stable `x86_64-pc-windows-msvc` toolchain.

```powershell
npm.cmd run build
npm.cmd run test
cargo check --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets
$env:Path = "$HOME\.cargo\bin;$env:Path"
npm.cmd run tauri -- build --debug --no-bundle
```

Current automated tests:

- Frontend: 15 Vitest files, 85 tests covering memory report display and export, resolution guidance, Vulkan memory scenarios, missing readings, reserve boundaries, detection and launch budgets, image catalog routing, offline and unverified states, RAM shortfalls, download IPC, VRAM display and export exclusions, Vulkan discovery, stale device selections, Gallery export fields and filenames, image sampling progress, memory readings and stage transitions, Gallery IPC, demo isolation, settings reuse, verified catalog-to-library binding, transfer actions, catalog filtering and match confidence, prompt binding, clearing optional context, session-bound recovery, live context changes, context memory comparisons, page boundaries, direct restoration by ID, CPU timing labels, component and runtime gating, model preference migration and selection precedence, adaptive byte formatting, model metadata, fit-aware selector grouping/labels/readiness, exact/approximate context metrics, rolling kept/omitted reporting, stale-report rejection during preflight, immutable prompt/conversation restoration, persisted state mapping/order, inference-history filtering, first/later-turn retry planning, restored output-token bounds, and system-message ordering.
- Images: synthetic SD 1.x and SDXL base headers cover layout, malformed input, missing components, reopens, duplicate imports, recovery and isolation from GGUF operations. Edge with simulated IPC at 1280 x 620 and 900 x 620 covered import errors, search, long paths, navigation, recheck and removal. Full checkpoint validation with a real model is pending.
- Image downloads passed synthetic transfer tests for pause and range resume across database reopen, digest and header rejection, tensor layout mismatch, destination conflicts and reindexing. Simulated IPC in Edge covered declining and confirming a download, resuming during a Chat catalog failure, canceling restart, completing a transfer, preserving prompts, and keeping manual imports available during an image catalog failure.
- The native app at 900 × 620 displayed the signed image details and live RAM estimate with Internet access off. On restart, both Images and Downloads showed the interrupted fixture as paused. Its 3,072 bytes were unchanged and the app published no checkpoint. No image weights were downloaded.
- Rust: 137 passing default tests on Windows x64 plus twelve ignored opt-in integration tests. Coverage includes model transfer policy, resume from actual file length after restart, disk reserve, collision and tamper protection, verified indexing, timestamped llama.cpp diagnostics, explicit KV dimensions, reduced-context fit, malformed metadata, memory error classification, terminal stderr capture, pinned and tied-timestamp pagination, live-stream draft writes, ownership and terminal guards, Unicode restart recovery, timing persistence and invalidation, GGUF component classification, legacy settings, JSON patch omission and clearing, SQLite preference persistence across reopens, invalid model IDs, CPU model-fit estimates and confidence fallbacks, newest-complete-turn rolling admission, mandatory-message preservation, invalid role-order rejection, persisted exact context reports, migration 7, transactional conversation behavior, and the existing prompt, chat, hardware, database, GGUF, model, process, and package suites.
- Image preflight: Rust fixtures cover invalid requests, file replacement, explicit recheck, estimate scaling and the RAM reserve boundary. Headless Edge with simulated IPC passed form validation, estimate invalidation, insufficient RAM and changed-file states at 1280 x 620 and 900 x 620. Real image memory calibration remains pending.
- Rust tests check size suggestions across all 169 supported SDXL dimension pairs on CPU and Vulkan. Edge simulations covered repeated rechecks, aspect ratio changes, stale device selection and failed checks. In the Windows app at 900 × 620, a synthetic SDXL checkpoint exceeded the RAM budget at 1024 × 1024 and passed at the suggested 512 × 512. Restoring the original size cleared the report. The offline SD 1.5 preview showed a remaining shortfall at 256 × 256. These checks used no model weights and measured no generation peaks.
- Gallery tests cover database reopen, tied timestamps, last-page bounds, missing and restored files, invalid metadata, cross-kind records, path redirection, hard links, PNG validation and thumbnail sizing. Headless Edge with simulated IPC passed paging, refresh, error recovery, keyboard navigation, settings reuse including seed zero, unavailable checkpoints, job completion and blob URL cleanup at 1280 x 620 dark and 900 x 620 light. The opt-in CPU and Vulkan tests for SD 1.x and SDXL base remain unrun because no real checkpoint was available.
- Gallery memory reports passed native Windows checks in an isolated profile at 900 × 620 and 1280 × 820 with synthetic CPU and Vulkan records. The downloaded JSON matched the preview byte for byte. Keyboard navigation, a missing PNG, older reports without launch data, records without memory and invalid rows were covered. Rust fixtures checked launch budgets across reopens, inconsistent figures, a one-byte shortfall and both checkpoint families. No weights were downloaded and the figures do not establish real generation costs.
- Sampling progress tests cover fragmented output, invalid frames, model loading, oversized diagnostics, stale jobs and cancellation. A child process fixture reported progress without retaining CLI logs. Headless Edge with simulated jobs passed step display, optional time estimates, navigation and cancellation at 1280 x 620 and 900 x 620. A real checkpoint run is still needed.
- On 2026-12-26 a packaged Tauri debug build reopened an isolated profile with generated fixtures and removed an abandoned stage. Native WebView2 checks passed at 1280 × 620 dark and 900 × 620 light. The exported 512 × 320 PNG matched every source pixel and excluded the fixture text. JSON preserved seed zero and the Unicode model name. Missing, legacy and malformed records, focus recovery, keyboard navigation and URL cleanup passed.
- Image recovery tests forced an owned child to exit with two prompts and an incomplete output on disk. Restart removed those files while preserving an active job and a published PNG. Tests also covered a busy Windows prompt, mismatched and linked markers, and unrelated content.
- Managed images: isolated child fixtures passed success, timeout, cancellation, cleanup, PNG validation, indexing and a Windows peak working set check. Gallery reopened images with and without a measurement. Edge showed the launch estimate and peak at both widths and cleared the report on settings reuse. Edge simulated IPC passed tab changes, job count, stop and preview at both desktop sizes. No image model was loaded.
- On 2026-12-26, the opt-in package tests passed on Windows with both pinned ZIPs. A third opt-in test passed the Vulkan launch flags to the CLI device probe for both detected GPUs and rejected a changed device before opening a checkpoint.
- A separate offline Windows check on 2026-12-26 showed 6.06 GiB free at detection and 5.06 GiB after reserve on the RTX 5070 Laptop GPU. The SD 1.5 catalog preview showed 3.99 GiB with stored weights and 5.97 GiB with FP32 weights at 512 × 512. The app refreshed the reading, cleared the comparison on CPU selection and reopened a synthetic Gallery record with a separate launch budget. Simulated IPC at 900 × 620 covered missing and zero readings, warnings, stale device changes, RAM gating, launch and Gallery export exclusions.
- A fourth opt-in test paired the verified Vulkan device with live NVIDIA driver readings. It measured three samples during a short fixture process, checked the Hardware view's total and reopened the saved report and PNG. On the packaged desktop app, the RTX 5070 Laptop GPU showed 7.35 GiB free of 7.96 GiB when detected. Intel Graphics remained selectable without a reading. Edge simulations checked job and Gallery labels, export exclusions and settings reuse.
- An isolated Tauri profile with a local Vulkan package fixture listed Intel Graphics and an NVIDIA GeForce RTX 5070 Laptop GPU at 900 × 620. Missing-package guidance, explicit selection, refresh and CPU default on return passed. Edge with simulated model IPC covered pending RAM checks, probe failure, selection changes, cancelled jobs and Gallery reuse. Real image generation remains untested.
- Both packages passed build and prompt-file option checks. Integration tests covered tamper and edited-inventory rejection, uninstall and zero active children. Headless Edge with simulated IPC passed CPU package actions at 1280 × 620 and 900 × 620.
- Opt-in recovery integration: `recovers_real_crashes_without_replaying_chat` passed with Qwen3 4B and b9986 using an isolated database and runtime copy. It injects a simulated timestamped memory diagnostic without exhausting RAM, checks reload suppression and one-time 2,048-token recovery on supported models, rejects repeated and stale retries, interrupts owned test processes during generation and idle, checks replacement sessions, stale-request rejection, the two-attempt limit, manual loading, cancellation, missing-model failure and zero remaining children. Edge with simulated events passed recovery controls and manual fallback at 1280 x 620 and 900 x 620. Native end-to-end UI acceptance remains pending. One separate adapter smoke run timed out waiting for Busy and required cleanup of its test server. Both opt-in model tests now clean up children before propagating assertion failures. The serial rerun passed both with no remaining llama-server processes. The original timeout was not reproduced.
- Opt-in package integration: the ignored test downloads the pinned official archive, completes install, runs the real `llama-server.exe --version --help` probe and observes build `9986`, verifies the exact files, and uninstalls in a temporary application-data directory; it passed on 2026-07-13.
- Opt-in real-model integration: an environment-selected `llama-server.exe` and tensor-bearing GGUF are loaded with the same adapter, health-checked, exact-token-counted, required to return a known visible answer with thinking disabled, usage-checked, cancellation-checked, stopped, and checked for zero owned child processes. It passed with Qwen3 4B Q4_K_M and `b9986` on 2026-07-15 and 2026-12-22. The December sandbox run timed out waiting for readiness. The retry with normal Windows loopback access passed in 3.02 seconds total and left zero servers. This exercises the adapter. Separate SQLite tests cover timing persistence.
- Manual desktop acceptance: on 2026-07-15 the user confirmed that conversation branching and retry work with the local model, history survives application restart, and prompt import works end to end.
- Offline catalog UI: Edge with simulated IPC at 1280 x 620 and 900 x 620 passed verification failure/retry, search, quantization filters, unverified local match, details, recheck, overflow and tab navigation. Simulated transfer checks at both widths passed offline gating, navigation during transfer, pause/resume, restart cancellation, failed retry, verification, completion in Chat and installation state. The Chat dialog also passed Settings navigation, Escape during transfer, completion without automatic model switching, explicit load by verified library ID, memory gating and return to Model Manager at both widths. Native desktop download UI acceptance remains pending.
- Opt-in catalog integration: on 2026-12-22, `resumes_and_indexes_live_qwen` passed in 52.97 seconds against the real CDN. The transfer paused at 868,352 bytes and resumed at that offset after the database and services reopened. All 639,446,688 bytes of Qwen3 0.6B Q8_0 passed the signed size and SHA-256 checks, GGUF inspection and automatic indexing. A second reopen found one Ready model with no Chat role block. The temporary database, model and partial were removed. This did not launch inference or restart a desktop window.
- Prompt inspector: Edge at 1280 x 620 and 900 x 620 with simulated IPC passed layer selection, preview, outgoing system text and IDs, cancelled change, new-chat reset and project-only generation requests. Native multi-layer chat acceptance remains pending.
- Memory retry UI: Edge with simulated engine status passed Chat and Model Manager at 1280 x 620 and 900 x 620. Both sent the failed session ID, showed the new capacity, and made no stop or generation requests.
- History browser QA: Edge with 101 synthetic chats passed paging, scroll reset, off-page reload, stale and empty search, and final-page deletion fallback at 1280 x 800 and in the 900 x 620 drawer.
- Responsive browser QA: the Chat shell and fit controls have no document/status overflow or toolbar collisions at 1280 x 720 and the native 900 x 620 minimum. At 600 x 800 the compact fit readout hides while the selector retains its estimate; there is no horizontal overflow or console error.

The Tauri debug build also runs the production frontend build as its configured pre-build command.

## Generated Executable

The verified unpackaged Windows debug executable is:

```text
C:\Users\atrx07\atrx\NeuraLoc-Core\src-tauri\target\debug\neuraloc-core.exe
```

The local debug build includes the signed image catalog, shared transfer controls, the Vulkan device picker, per-checkpoint VRAM estimates, optional NVIDIA memory readings, Gallery memory reports and exports, recovery of interrupted image stages, sampling progress and peak process RAM. On 2026-12-26 the native window started and reopened with an isolated profile. Both smoke checks closed with exit code 0. The final debug build uses the normal app identifier. It is unsigned. `src-tauri/target` is ignored by Git and can be regenerated.

## Known Warnings and Limitations

- `cargo clippy --all-targets` passes but reports expected dead-code warnings for scheduler and other interfaces that remain scaffolded.
- Rust composes immutable user, project and memory versions and verifies the submitted system text before token counting. Prompt metadata recommendations and the tool-policy layer remain planned; system prompts larger than the current 256 KiB chat message bound are rejected at selection time.
- Rust is installed under `%USERPROFILE%\.cargo\bin`; terminals that do not inherit that user PATH require the session PATH command shown above.
- npm may print a non-fatal `could not canonicalize path C:\Users\atrx07` warning in the current host environment.
- The Images workspace detects GPUs through the installed Vulkan CLI. System-wide Vulkan enumeration, detailed Intel iGPU information, disk and power telemetry, instruction-set reporting, an OpenVINO probe and driver inventory remain pending.
- Chat model-fit guidance currently covers only the verified CPU llama.cpp route. It is deliberately conservative, uses medium/low confidence instead of claiming exact peak allocation, and does not yet include CUDA/Vulkan VRAM, projector memory, backend compatibility probes, or an override flow.
- CUDA readiness currently means `nvidia-smi` responded; a compatible llama.cpp CUDA package has not been installed or validated.
- Windows x64 packages cover llama.cpp `b9986` on CPU and stable-diffusion.cpp `9c4cbc6` on CPU and Vulkan. CUDA packages, Vulkan for Chat, resumable package downloads, package progress events, and package updates remain pending.
- NPU detection is name/text based through `pnputil`; model compatibility still requires a future OpenVINO compile probe.
- The current pinned llama.cpp server exposes no dedicated process-shutdown endpoint used by this adapter, so stop applies a 250 ms grace interval and then force-stops only the owned handle. Previously ready sessions reload automatically at most twice per rolling ten minutes. Recognized memory failures skip automatic reload. After stop, eligible models offer one explicit load at 2,048 tokens in Chat or Model Manager. Rust rechecks the failed session, model identity and live RAM budget. The default context and saved history do not change. Failed reloads require manual action and prompts are never replayed.
- The scheduler is a resource classification scaffold, not a queue or durable job runner. `activeJobs` currently reflects only the active llama.cpp generation.
- Model scan, engine lifecycle/log, and chat context/token/usage/state events are sequenced and consumed. Early model-loading state is polled while `start_engine` awaits readiness; download events update the global store and job count. General throttling, and broader stale-sequence handling remain unfinished.
- Settings, models, engine packages, prompts, and conversations/messages have repository/service implementations. Bundled downloads and image outputs have dedicated repositories. Benchmark and job repositories remain unfinished.
- The first-run flag is fixed false; setup flow and completion persistence are not implemented.
- The optional local API is only a setting. No server is started, and LAN access is not exposed in the UI.
- Frontend async initialization/settings updates have minimal error handling and no global error boundary.
- Model services use temporary-file database/fixture tests and process lifecycle uses copied deterministic test executables, but there are no direct Tauri command harness tests, automated native-window UI tests, or installer smoke tests.
- The NSIS target is configured, but release packaging, code signing, updater policy, and runtime/model package signing are unfinished.

## Unfinished or Scaffolded Functionality

- Full SHA-256 verification/catalog matching, startup-wide missing-file reconciliation, automatic relocation discovery, and deliberate delete-file workflows for imported models.
- Advanced GGUF compatibility normalization, RAM/VRAM estimates, projector pairing, hostile-format corpus coverage, and installed-engine validation.
- A redistributable tensor-bearing GGUF fixture for normal CI and graceful protocol-level request draining. The environment-selected real-model load/count/stream/cancel/stop test is opt-in and passed locally.
- Multi-backend model selector recommendations, broader vision-family detection, and multi-sample performance estimates. Live CPU fit groups, component/confidence explanations, over-budget disabling, library-backed selection, and runtime control are implemented.
- Tool policy when tools are enabled, metadata precedence and additional mid-chat change options. Markdown/text system-prompt import, versioning, editing, search, selector binding, and durable restoration are implemented.
- Model-template options, Markdown rendering and reasoning presentation. Exact rolling context budgeting, durable branched storage/history/restoration, startup interruption recovery, streaming, stop/retry, and live context visibility are implemented.
- Native desktop acceptance of the new paged rail and mid-stream interruption recovery with a real model remains pending.
- Release catalog key management, remote refresh, recommendations and live native download acceptance for Chat and Images.
- CPU and Vulkan image generation need real-model acceptance and peak memory calibration. Vulkan placement scenarios use provisional buffer allowances. They cannot guarantee a successful GPU run. Sampled VRAM readings cover the entire NVIDIA GPU, including other applications. They require a unique match and a working driver query. Gallery currently supports image outputs only. Speech recognition, text-to-speech and logs are visual empty states only.
- OpenVINO, Vulkan for Chat, CUDA, whisper.cpp and Kokoro runtime adapters.
- Real scheduler queue, durable jobs, telemetry samples, benchmark execution, and hardware-aware routing.
- Portable data mode, diagnostics export/redaction, optional authenticated API, updater, release installer, and signing.

See `NEXT_STEPS.md` for the dependency-aware next-phase plan.
