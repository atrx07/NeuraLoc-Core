# Model Catalog

## Bundled v1 (development)

`catalog/models.json` is embedded at build time. Rust verifies the detached Ed25519 signature in `catalog/models.sig` over the exact UTF-8 bytes (LF, including the final newline) before parsing. The signature is lowercase hex. The verification key is pinned in `src-tauri/src/catalog.rs`, not supplied by JSON. The one-time development key `bundled-dev-1` was generated in memory and its private half was not saved. This authenticates data against the application key; it is not a production trust root or Windows code signature.

Schema 1 accepts only the reviewed Qwen3 text models, exact filenames at immutable Hugging Face revisions, and the pinned Windows CPU package. The GGUF repositories supply parameter counts, context metadata, byte sizes, LFS SHA-256 values and licenses: [0.6B](https://huggingface.co/Qwen/Qwen3-0.6B-GGUF/tree/23749fefcc72300e3a2ad315e1317431b06b590a), [1.7B](https://huggingface.co/Qwen/Qwen3-1.7B-GGUF/tree/90862c4b9d2787eaed51d12237eafdfe7c5f6077), [4B](https://huggingface.co/Qwen/Qwen3-4B-GGUF/tree/bc640142c66e1fdd12af0bd68f40445458f3869b). KV bytes per token use the published Qwen configurations (layers x 8 KV heads x 128 dimensions x 4 bytes for fp16 keys and values). The installed-library CPU budget applies at 4,096 tokens. Estimates are not measured peak allocations.

`get_model_catalog` takes no arguments and returns the verified catalog and a fresh CPU fit estimate per ID. Failure disables catalog data only; local imports remain independent. No refresh endpoint is enabled.

### Image catalog

`catalog/image.json` is an independent, offline development snapshot. Rust checks `image.sig` with its own pinned Ed25519 public key before parsing it. The one-time `image-dev-1` private key was generated in memory and discarded. A verification failure leaves the Chat catalog and local checkpoint import available.

The single entry is [Comfy-Org's FP16 conversion of Stable Diffusion 1.5](https://huggingface.co/Comfy-Org/stable-diffusion-1.5). The [pinned file](https://huggingface.co/Comfy-Org/stable-diffusion-1.5/blob/4fddeb7f9096623f1b77f4708feb96126a08a0cf/v1-5-pruned-emaonly-fp16.safetensors) has a published SHA-256 and length of 2,132,696,762 bytes. Review the [CreativeML Open RAIL-M license](https://huggingface.co/spaces/CompVis/stable-diffusion-license) before use. No model weights ship in the repository or application.

`get_image_catalog` requires no arguments or network access. The signed entry records 1,145 tensors and a 4,264,989,544-byte potential float32 copy from the safetensors header. The desktop app uses the same memory calculation as Image Studio for a single 512 × 512 image with the current system reserve. The preview includes two provisional [Vulkan estimates](HARDWARE_ACCELERATION.md#vulkan-planning-estimates) shown when a GPU is selected. A missing system RAM reading leaves the preview estimates unavailable. A missing GPU reading affects only the VRAM budget comparison.

Images shows the source, license, file size, checksum and current RAM estimate before a user starts a transfer. A fresh download or reinstall requires confirmation. Downloads can display and resume an image transfer independently of Chat catalog verification. The renderer uses the bundled image ID to route the row and checks it against the verified snapshot. Rust resolves the asset again at start.

### Native model transfers

The native commands accept a catalog ID, never a renderer URL or path. Each start rechecks the signed entry and Internet access. Disabling access requests a pause. Only one transfer runs at a time; startup marks interrupted work paused and never reconnects automatically. Expand a Catalog entry to start a transfer. The Downloads view shares progress and pause/resume, retry and confirmed restart actions with Catalog. A completed transfer refreshes the library and Chat model options without selecting a different model. Chat embeds the same catalog in a modal. Use in Chat resolves the exact Ready library record by size and SHA-256 before routing its ID through the usual runtime, memory and conversation-switch checks. A filename match alone never enables this action.

Rust follows at most four redirects over HTTPS to huggingface.co, us.aws.cdn.hf.co or cas-bridge.xethub.hf.co. Each hop pins public IPv4 answers with proxies disabled. Signed redirect URLs are not persisted or returned. Transfer progress is stored in SQLite and emitted on state changes and at half-second intervals during writes.

The destination is fixed by asset type. GGUF files go to `models/llm` and the SD 1.5 checkpoint goes to `models/image`. Both require space for the remaining bytes plus 512 MiB. Resume uses the actual sibling `.partial` length, a strong ETag, Range and If-Range. Changed validators or unexpected ranges require an explicit restart.

Before publishing, Rust checks the signed length and SHA-256, then inspects the GGUF metadata or checks the safetensors header against the expected SD 1.x family, tensor count and expanded bytes. A same-volume hard link makes the complete file available without overwriting another file. The corresponding library stores its verified digest. Retrying verifies an existing destination in place and can restore a removed library record. An image header check alone cannot grant a digest. Rechecking a changed file clears the previous digest.

The image transfer tests use a small synthetic checkpoint on loopback. They cover persisted pause and resume across a restart, rejection of corrupt or mismatched data, destination conflicts and reindexing. A full model download from the public host remains untested for Images.

## Signing and rotation

1. Review upstream metadata, pinned revision, license, checksum and runtime constraints. Increment the catalog version and update the creation timestamp and key ID.
2. For a new development snapshot use a fresh one-time key and update the pinned public key and accepted version in the same reviewed build. For releases use an offline, maintainer-controlled Ed25519 signing key outside the repo. Sign the exact JSON bytes, encode the detached signature as hex and run the Rust catalog tests on a clean checkout.
3. Before remote refresh, ship a trusted app update with approved release keys, version floors and revoked key IDs. Require a valid signature from an active key and a newer version before atomic replacement. Retain a verified fallback. Rotate by shipping the new key before signing new catalogs, then revoke the old key through another trusted update. Never accept a replacement key from catalog data itself.

## Target behavior

The curated catalog is versioned data, not executable code. Each release has a schema version, catalog version, creation time, signing key ID, detached signature, and explicit model assets.

Entries include identity, family, task, exact asset URL, filename, format, quantization, parameter count, context length, byte size, SHA-256, license, tags, backend compatibility constraints, memory estimates, projector requirements, and runtime version bounds.

Catalog refresh is user-controlled and may use the network only when internet metadata access is enabled. A failed signature keeps the last verified catalog. Model repositories are never cloned and remote Python or JavaScript is never executed.

Recommendations combine catalog compatibility with the local capability matrix and measured benchmarks as described in `HARDWARE_ACCELERATION.md`. Badges are estimates and expose their confidence. Locally imported models remain usable without a catalog entry but begin with conservative compatibility and require validation.
