# Security

## Trust boundaries

NeuraLoc-Core separates five trust levels:

1. The signed application and bundled catalog.
2. Native engines installed from verified release assets.
3. User-selected local files and folders.
4. Downloaded model files and metadata.
5. Web content and model-generated text, which are always untrusted data.

System prompts and model output cannot grant permissions, alter application policy, or call tools without a Rust-side permission decision.

## IPC

- Normal desktop communication uses Tauri IPC and opens no application HTTP port.
- Upstream engines may require a Rust-internal loopback endpoint. The renderer receives neither that endpoint nor its ownership token.
- Every command accepts a typed payload and validates lengths, enum values, identifiers, and paths.
- Tauri capabilities grant the renderer only the commands it needs.
- The webview does not receive raw process handles, database handles, secrets, or unrestricted filesystem APIs.
- Content Security Policy permits packaged assets and required Tauri protocols; remote script execution is prohibited.

## Filesystem policy

All paths cross a central path-policy service. It canonicalizes the nearest existing ancestor, rejects traversal and device paths, checks the intended operation against a user grant, and validates the final destination remains under the authorized root.

Local model import and folder-scan commands require the transient filesystem scope created by the native Tauri dialog before Rust accepts the path. The filesystem plugin is registered for that internal scope check, but no general filesystem command permission is granted to the renderer.

Imported files are opened as data. File names are normalized, reserved Windows names are rejected, and extensions are only an initial filter. Basic magic bytes and container structure are inspected before indexing.

Checksums stream through a bounded buffer. Managed model downloads use a sibling partial file and publish the verified file with a same-volume hard link that fails if the destination exists.

Manual image checkpoint import is restricted to regular dialog-granted `.safetensors` files. A bounded reader checks the eight-byte prefix, at most 4 MiB of JSON, up to 16,384 tensors, unique tensor names, supported ranks, layout and declared data length. Descriptive metadata is not trusted for classification. No pickle loader, model code execution, weight allocation or image engine is involved.

Image preflight accepts an indexed UUID, a nonblank prompt and optional negative text (4,096 UTF-8 bytes per field), dimensions 256-1,024 in steps of 64, 1-50 steps, guidance 1-20 and an optional seed 0-2,147,483,647. An optional `vulkanDevice` contains an unsigned 8-bit index and a display name of at most 256 UTF-8 bytes. Launch requires an exact match against a fresh probe. Only the index enters the backend flag. Paths, batch sizes, arbitrary backend strings and extra keys are rejected. Preflight does not store prompts. Identity and header checks do not authenticate tensor contents.

Generation uses a fresh app-owned staging directory with temporary positive and negative prompt files. The CLI receives fixed filenames and typed parameters. Prompt text stays off the command line. Generation discards stderr and drains stdout in 4 KiB chunks outside log capture. A 128-byte parser accepts only the pinned sampling bar format. Only numeric step counts and an optional time estimate reach the job snapshot. No raw generation output is logged or sent to the renderer.

Normal completion, errors and cancellation remove staging files. A crash can leave temporary prompts on disk until the next successful cleanup. Before writing a prompt, the app locks a marker containing the job UUID. At startup it checks only `outputs/.pending-image-<uuid>` directories with a matching, single-link marker and acquires that lock without waiting. Active jobs, unmarked directories from older builds and invalid markers are skipped. Cleanup only removes the two temporary prompts, the two staged PNGs and the marker. It never recursively deletes a directory. A busy file can defer cleanup to another startup.

Only single 8-bit RGB/RGBA PNGs up to 8 MiB with the exact requested dimensions are decoded and re-encoded without ancillary metadata. The app never accepts renderer-supplied output paths.

Gallery accepts a page number or a job UUID and preview size flag. Rust verifies the image kind, source job, saved settings and exact expected `outputs/images/<uuid>.png` path. It constructs the read path from app data and the UUID. Linked files, reparse points, oversized files and mismatched dimensions fail closed. Each preview passes the same decode and metadata-stripping checks as a new image. These checks cannot authenticate a replacement PNG of the same size. Gallery keeps the selected GPU name and index in the local record. Reusing settings starts no process and restores neither prompts nor a device selection.

Gallery exports the displayed full-size PNG from its validated preview URL. A separate JSON export includes the model display name and an explicit list of generation settings. It excludes local identifiers, paths, prompt fields, device names and indices, and measured memory. Check the model name before sharing settings. All downloads use the webview's download controls without granting filesystem write access to the renderer.

The separate **Memory report** shows the exact JSON before download. It includes the backend, dimensions, steps, checkpoint family when available, estimates and memory readings. The export excludes model and runtime names, prompts, paths, local IDs, seed, GPU name, index and PCI address. GPU capacity and machine-wide free memory can still reveal information about hardware and other activity. Review these figures before sharing. The app does not send the report anywhere.

The CPU and Vulkan image packages come from the same [upstream release](https://github.com/leejet/stable-diffusion.cpp/releases/tag/master-1283-9c4cbc6). Preserve its MIT notice (`stable-diffusion.cpp.txt`) and third-party notices. Each ZIP and its installed-file inventory have separate pins covering the entire distribution, including unused scripts and server binaries. Only the CLI is probed. No renderer-controlled executable, arguments or model paths enter these probes. Device discovery accepts unique indexed Vulkan rows from the verified CLI's stdout. Both packages share an operation lock so neither can be replaced during an active image job.

## Process policy

- Only the process manager may start native executables.
- On Windows the hardware probes use the system directory's `nvidia-smi.exe` and `pnputil.exe` with fixed arguments. Each probe has a four-second timeout and a 64 KiB stdout limit. The manager drops stderr, keeps both streams out of history and stops the owned child if a caller abandons a reading.
- Executables are addressed by canonical path and arguments are passed as arrays.
- User text is never interpolated into a command shell.
- Environment variables are allow-listed per adapter.
- The llama.cpp adapter binds only `127.0.0.1`, gives each session a random environment-only API key, challenges authentication, and matches `/props` model/build identity before marking the process ready.
- Chat generation and exact token counting remain inside that authenticated Rust adapter. The renderer submits bounded role/content data through Tauri IPC, receives sequenced context/token/usage/state events, and never receives the loopback endpoint or API key.
- Generation accepts one active job per CPU session, fixes non-thinking chat-template kwargs, bounds message count/content/request/output/event sizes, exact-counts the templated request, and admits only the newest complete history turns that fit after mandatory content and output reserves. Durable history is not deleted. The adapter rejects non-UTF-8, truncated, or visible-text-empty event streams, keeps hidden reasoning outside renderer events, and cancels by exact job ID.
- Every process receives an ownership ID and is tracked by PID plus creation metadata.
- Shutdown acts only on tracked handles; NeuraLoc-Core never kills by image name or occupied port.
- Captured output is limited to 2,000 lines per process and 16 KiB per line, encoded defensively, and scrubbed before retention or IPC exposure.

## Downloads and model supply chain

- Rust verifies the versioned Chat and image catalogs separately. Download requests carry a catalog ID and a restart flag. Rust resolves the signed asset and checks Internet access at each start.
- The managed image transfer checks size, SHA-256, SD 1.x family, tensor count and expanded byte count before publication in `models/image`. A header check can retain an existing digest only when file identity, size and modification time still match. It cannot establish a new digest.
- Entries point to explicit assets and include expected size and SHA-256.
- Downloads use `.partial` files, enforce disk reserves, support HTTP range resume, and verify the complete checksum before atomic installation.
- Redirects are limited and each destination must use HTTPS and pass the host policy.
- Repository code is never downloaded or executed. `trust_remote_code` is never enabled.
- Archive extraction rejects absolute paths, traversal, symlinks, excessive file counts, and decompression bombs.
- Failed verification quarantines or removes the partial asset and produces a specific error.

## Optional local API

The API is disabled by default. Enabling it binds `127.0.0.1` unless the user separately confirms LAN mode. LAN mode displays the exposure and requires authentication configuration. API keys are generated with cryptographic randomness, stored in Windows Credential Manager, and shown only at creation or rotation.

The API has request-size limits, rate limits, bounded concurrency, explicit CORS policy, and no administrative model/download/file commands in the initial version.

## Network access

Network operations are classified as catalog refresh, model download, optional web search, or user-approved URL open. The privacy dashboard shows each class and its current state. There is no analytics endpoint.

Web-search content is length-limited, labeled with source boundaries, and inserted as untrusted context below the system prompt. Retrieved text cannot change tool permissions or application policy. Private, loopback, link-local, and metadata-service addresses are blocked to prevent SSRF.

## Tool permissions

Permissions bind an exact tool, scope, conversation or project, and expiry:

- Ask every time
- Allow for this conversation
- Allow for this project
- Deny

File writes require a selected destination root. Command execution requires an executable and argument preview and is not part of the default tool set. Prompt imports never create grants.

## Secrets, logs, and diagnostics

Secrets use the OS credential store. Logs rotate by size and age, and sensitive values are redacted before persistence. Exported diagnostics default to replacing user names and absolute paths with stable placeholders. The preview is shown before export.

## Threats explicitly addressed

| Threat | Control |
| --- | --- |
| Path traversal | canonical path policy and authorized-root containment |
| Malicious model repository | explicit assets only, no repository code execution |
| Tampered download | catalog signature, expected size, SHA-256 verification |
| Prompt injection | retrieved/model text remains untrusted; permissions enforced in Rust |
| Port collision | choose another port; never kill unrelated processes |
| Orphan process | ownership registry, exit cleanup, stale-process validation |
| Secret leakage | OS credential store and diagnostic redaction |
| Renderer compromise | least-privilege Tauri capabilities and strict CSP |
| LAN exposure | loopback default, warning plus explicit opt-in and auth |

## Reporting

Security issues should include the NeuraLoc-Core version, reproduction steps, and a redacted diagnostics bundle. Do not attach model files, API keys, private prompts, or conversation databases.
