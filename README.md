# NeuraLoc-Core

NeuraLoc-Core is a privacy-first Windows desktop application for discovering, managing, and running local AI models through verified native inference engines. The application uses React and TypeScript for the interface, Tauri 2 for the desktop boundary, Rust for orchestration, and SQLite for durable metadata.

Canonical repository: [atrx07/NeuraLoc-Core](https://github.com/atrx07/NeuraLoc-Core)

Current version: `0.1.0`, local chat and experimental CPU and Vulkan text-to-image generation. Hardware/settings functionality, local GGUF indexing, the verified pinned llama.cpp Windows x64 CPU package, owned model launch/stop, bounded crash recovery and opt-in smaller-context recovery, bounded streaming chat, exact model-tokenized rolling context admission, conservative live CPU-route fit estimates, the versioned Prompt Library and compiled prompt inspector, paged conversation history with partial reply recovery, independent branches/retry, and provenance-preserving Markdown export are implemented. A real opt-in Qwen3 4B load/count/stream/cancel/stop test passed on 2026-07-15. Model Manager now includes a signed, offline development catalog and resumable, checksum-verified model downloads. A live Qwen3 0.6B pause, resume and installation test passed on 2026-12-22. Native download UI acceptance and multi-backend recommendations remain ahead. See `STATUS.md` for the exact implementation state and `NEXT_STEPS.md` for the dependency-aware plan.

## Requirements

- Windows 11
- Node.js 22 or newer (verified with `v24.18.0`)
- npm (verified with `11.16.0`)
- Rust stable MSVC toolchain (verified with Rust/Cargo `1.97.0`)
- Microsoft Visual Studio 2022 Build Tools with Desktop development with C++ and a Windows SDK
- Microsoft Edge WebView2 Runtime

Verify the native toolchain in a new PowerShell window:

```powershell
rustc --version
cargo --version
rustup show active-toolchain
node --version
npm.cmd --version
```

The Rust toolchain should end in `x86_64-pc-windows-msvc`. If `rustc` or `cargo` is not found, add `%USERPROFILE%\.cargo\bin` to the user `PATH`, restart PowerShell/Codex, or set it for the current session:

```powershell
$env:Path = "$HOME\.cargo\bin;$env:Path"
```

## Install

From the standalone project directory:

```powershell
Set-Location C:\Users\atrx07\atrx\NeuraLoc-Core
npm.cmd ci
```

`npm ci` uses the committed lock file and is preferred for a reproducible checkout. Use `npm.cmd install` only when intentionally changing JavaScript dependencies.

## Run the Desktop App

```powershell
Set-Location C:\Users\atrx07\atrx\NeuraLoc-Core
$env:Path = "$HOME\.cargo\bin;$env:Path"
npm.cmd run tauri -- dev
```

Tauri starts Vite on `http://localhost:1420` and opens the native NeuraLoc-Core window. Port 1420 is configured as strict, so stop another process using it before launching development mode.

## First Local Model Test

The current prototype runs GGUF models locally through the verified llama.cpp CPU runtime. Download a bundled GGUF from Catalog or import an existing `.gguf` file without network access. The llama.cpp runtime package can be installed or imported from Model Manager.

1. Start the desktop app with `npm.cmd run tauri -- dev`.
2. Open `Model Manager` from the left navigation. Optional: select `Catalog` to compare model sizes, quantizations, licenses and CPU RAM estimates offline. Expand a row to inspect the pinned URL, expected SHA-256 and context budget. `Unverified match` means a local filename and size match but no full checksum is recorded. Return to `Installed` for runtime controls.
3. In the runtime section, install or import the pinned `llama.cpp CPU runtime`, then click `Verify` until it reports `Ready`. Online installation requires Internet access to be enabled in Settings; offline package import is supported when you already have the approved archive.
4. For a first download, enable `Settings > Internet access`. In Chat, click `Find a model` or select `Browse model catalog...` from the model dropdown. You can also use `Model Manager > Catalog`. Expand `Qwen3 0.6B` (Q8_0, about 640 MB), and click `Download`. Allow an extra 512 MiB of free space. To stay offline instead, choose `Import GGUF` or `Scan folder` and select your own files.
5. Open `Downloads` to monitor progress. To test recovery, click `Pause`, restart the app, then click `Resume`. Turning Internet access off also pauses a transfer. `Retry` keeps partial data; if the source changed, the restart icon requests confirmation before discarding it. After SHA-256 and GGUF verification the model is indexed automatically. Closing the Chat catalog leaves the download running. Expand the verified entry and choose `Use in Chat` to load it; completion alone never switches your conversation. Return to `Model Manager > Installed` and wait for `Ready`. If the model is listed as missing or invalid, use `Verify` after confirming that the file still exists and is a regular `.gguf` file.
6. Open `Chat` and review the model's live CPU fit label and estimated RAM. Ready models are grouped as `Recommended`, `Tight or unconfirmed`, or disabled `Not recommended`; hover the compact fit readout for weights, KV cache, runtime overhead, current free RAM, safety reserve, context, and confidence. Choose a permitted model and wait for `Ready on CPU`. Selecting it loads the owned local runtime. For an already selected model, click `Load model`. After the first successful load, check `Last CPU load` in the model dropdown or Model Manager. This is the duration of the last matching startup, including verification. Cached files and system load can change the next result.
7. Optional prompt test: open `Prompt Library`, import a UTF-8 `.md`/`.txt` document or create one locally, then return to Chat and choose its immutable version from the `System prompt` selector. Use the layers icon beside the selector to open **Compiled prompt**. Choose optional **Project instructions** and **Memory / context** versions from the library, expand a token count to see its source, review the exact system message, then choose **Apply layers**. Memory is manually selected text, not automatic collection. Changing layers in a saved chat asks to start a new conversation.
8. Send a small first prompt such as:

   ```text
   Hello. Confirm that you are running locally in one short sentence.
   ```

9. Read the response. The usage line appears at the bottom of the assistant message and reports output tokens, prompt tokens, and measured speed. The compact strip above the composer shows exact admitted input usage, context capacity, how many history messages were kept or omitted, selected prompt version, output progress, generation state, speed, and the active CPU/backend route.
10. Use the conversation rail to rename or pin the saved chat, export its bounded Markdown transcript with the download icon, start another conversation, then reopen the first one. The rail shows 50 chats per page. Search covers all pages. Restarting the app restores the last opened durable conversation and its exact model/prompt bindings. To check versioning, edit a project prompt in the library and reopen the old chat: its inspector should still show the original version. **New conversation** keeps only the base prompt; branches keep all layers. Use `Load model` beside the composer to resume after a restart.
11. To test branching, use a message's `Branch from here` icon. Chat should open a new history entry labeled `Branch`, preserve the selected prefix and settings, and leave the original conversation unchanged.
12. To test retry, use the assistant message's `Retry in new branch` icon while its model is loaded. Chat should branch immediately before that user turn, resend it, and stream a fresh answer into the new branch. Reopen the original from history to verify its response is unchanged.
13. To test rolling context, use a smaller loaded context such as 4096, reserve part of it with the maximum-output setting, and continue a conversation until the status strip reports omitted history. The newest complete turns should remain admitted, the response should complete, and reopening or exporting the conversation should still contain the full durable transcript.
14. To test cancellation, send a longer prompt and press the square `Stop generation` button while the model is responding. The partial turn should end as stopped and remain identifiable in local history.
15. Use the square button in the Chat header to unload the model. Start a new conversation and restart the app. The model you last chose in Chat should be selected and unloaded. Opening saved conversations leaves this preference unchanged.
16. Choose `No model selected` in a new chat and restart again. The selector should stay empty. Reopen your saved conversation to verify its original model is still listed.

The first verified local run used a Qwen3 4B Q4_K_M GGUF with the pinned llama.cpp `b9986` Windows x64 CPU build. On a CPU-only route, high CPU utilization during generation is expected. The first response can also take longer while the model is loading into memory.

### First-Test Troubleshooting

- For a runtime warning, open Model Manager and install, reverify or reinstall the pinned CPU package as indicated. A verified GGUF header alone cannot guarantee a successful load.
- `Projector only` and `Adapter only` files need a base model. Select the language GGUF for Chat. Recognized Qwen2-VL and Qwen3-VL files can attempt text chat. Image input and projector pairing are still pending.

- If an imported model does not appear in Chat, return to Model Manager and confirm that its verification state is `Ready`, then reopen Chat so it refreshes the model library.
- If Chat says `No model selected`, choose the model from the selector rather than typing into the composer. The composer stays disabled until the matching runtime session is ready.
- If a model is disabled as `Not recommended`, current free RAM after NeuraLoc-Core's system reserve is below its conservative CPU estimate. Close memory-heavy applications or choose a smaller/stronger quantization; the current checkpoint does not silently override the safety gate.
- If a response is still generating, use the visible stop button. Open `Logs` or the runtime log section in Model Manager if the process reports an error.
- Before the model reports its admission decision, the context strip may show a `~` approximate preview. The authenticated llama.cpp tokenizer then replaces it with the exact input count and rolling-window kept/omitted totals. If the system prompt plus current user message cannot fit beside the selected output reserve, shorten them or lower maximum output.
- Hover over the RAM estimate in Chat to see the KV cache breakdown. For supported models with explicit attention dimensions and a larger default window, it also estimates RAM at 2,048 tokens. This comparison does not change your session.
- If an already loaded llama.cpp server exits unexpectedly, Chat tries to reload the same model and settings. Stop cancels the reload. Automatic attempts are limited to two per ten minutes across the running app. A detected out-of-memory crash skips automatic reload. A failed reload or exhausted limit also requires manual loading. Interrupted prompts are never resent automatically. Use Retry after the model is ready.
- After a memory error, eligible models offer **Load at 2,048 tokens** in Chat and Model Manager once stopped. If the server is still ready, unload it first. This checks free RAM again and starts a smaller window once, without changing the default or resending your prompt. Older turns may no longer fit but stay in history. If the button is absent or the check fails, free RAM or choose a smaller GGUF.
- Native chat turns are transactionally stored in SQLite before generation and finalized with usage/terminal state afterward. Chat saves the first streamed text and checkpoints changes after one second or 8 KiB of new output. After an unexpected shutdown, the last saved text appears as interrupted. Unsaved tokens may be lost. The rail supports search, lazy open, rename, pin, branch, provenance-preserving Markdown export, delete, and restart restoration; Retry always generates into a new branch.

## Image Checkpoint Library

Open **Images** to add an existing checkpoint or review the optional [Stable Diffusion 1.5 FP16 checkpoint](https://huggingface.co/Comfy-Org/stable-diffusion-1.5/blob/4fddeb7f9096623f1b77f4708feb96126a08a0cf/v1-5-pruned-emaonly-fp16.safetensors). Browsing the signed catalog and checking RAM work offline. No weights ship with the app.

### Download Stable Diffusion 1.5

1. In **Images**, expand **Get a checkpoint** if you already have models. Review **Source, license and checksum** and the [CreativeML Open RAIL-M license](https://huggingface.co/spaces/CompVis/stable-diffusion-license). The file is 2.13 GB. Allow an extra 512 MiB of free disk space.
2. Check the estimate for a 512 × 512 image. If RAM is low, the panel shows how much more to free before generation. You can still download the file.
3. To proceed, enable **Settings > Internet access**, return to **Images**, choose **Download** and confirm. The checkpoint and image runtime are installed separately.
4. Use **Images** or **Downloads** to pause or resume. Interrupted transfers stay paused after restart. A restart from zero requires confirmation.

After checking the file size, SHA-256 and tensor layout, the app adds the checkpoint to **Images**. **SHA-256 verified** records the successful download check. Generating an image requires a fresh RAM check and an explicit action.

### Import a local checkpoint

Choose **Import checkpoint** and select a trusted single-file SD 1.x or SDXL base `.safetensors` file. The app indexes it in place. **Header checked** means the tensor layout and selected component markers passed inspection. Matching a catalog filename and size alone leaves the checksum unverified. Standalone LoRAs, split pipelines and pickle-based `.ckpt` files are unsupported.

Search by name, family or path. Recheck after replacing a file. Removing a library record leaves the file on disk. For a previously downloaded checkpoint, **Reinstall** can verify the existing file and restore its record.

### Estimate RAM before generation

In **Images**, choose the memory icon beside a header-checked checkpoint. Enter a prompt and select **Check RAM**. The check reads the header and samples available RAM without loading weights, starting the runtime or saving the prompt. Recheck the header explicitly if the file changed.

If the estimate exceeds usable RAM, Images looks for a smaller size and flags any change in aspect ratio. Select **Try … and recheck** to apply the suggested dimensions and take a fresh reading. Your prompts, steps, CFG scale, seed and compute device stay the same. **Restore …** brings back the original dimensions and clears the report. Starting a job still requires **Generate image**.

If even 256 × 256 exceeds the budget, Images shows how much more free RAM you need. The offline SD 1.5 catalog preview also shows size guidance before you download anything.

The estimate covers one image and leaves the larger of 2 GiB or 10% of system RAM in reserve. Both routes use the same low-confidence system RAM estimate. Run it again after other apps change memory usage. Insufficient system RAM blocks generation on both CPU and Vulkan.

### Verify the image runtime (no model needed)

In **Model Manager > Installed**, find **stable-diffusion.cpp CPU runtime**. Choose **Install** with internet access enabled, or use **Offline package** with the unchanged [official Windows x64 CPU ZIP](https://github.com/leejet/stable-diffusion.cpp/releases/download/master-1283-9c4cbc6/sd-master-9c4cbc6-bin-win-cpu-x64.zip). The app checks the pinned archive, installed files, CLI build, required options and CPU detection. **Verify** repeats the installed checks. Uninstalling this runtime leaves Chat and model files alone.

For experimental GPU support, install **stable-diffusion.cpp Vulkan runtime** separately or import the [official Windows x64 Vulkan ZIP](https://github.com/leejet/stable-diffusion.cpp/releases/download/master-1283-9c4cbc6/sd-master-9c4cbc6-bin-win-vulkan-x64.zip). Verification requires the runtime to enumerate a Vulkan device. If that fails, check your graphics driver or use the CPU runtime.

In **Images**, select **Detect Vulkan**. This works before importing a checkpoint. After detection, choose a GPU in **Compute device**. CPU stays selected until you choose a GPU. **Refresh devices** checks the list again. If the index or name changes, select a device again. Switching devices clears the RAM report and keeps your prompt. Reopening Images starts with CPU.

On a uniquely matched NVIDIA GPU, the **VRAM** meter shows free and total memory at detection. Use **Refresh devices** for a new reading. A missing or ambiguous reading leaves the GPU selectable.

### Compare Vulkan memory estimates

Select a GPU to see **Vulkan VRAM estimates** in the SD 1.5 catalog entry, even before downloading the checkpoint. For a local model, choose its memory icon, set the dimensions, enter a prompt and select **Check RAM**.

- **With stored weights** uses the checkpoint file size. **With FP32 weights** allows four bytes for each tensor element. Each estimate includes space for activations and workspace. Compare the two separately.
- **Budget at detection** uses the last GPU reading minus the runtime's 1 GiB reserve. If the reading is unavailable, the panel still shows the estimates. Use **Refresh devices** to update the budget and **Check RAM** to recalculate after editing the dimensions.
- A VRAM warning is advisory. Actual memory use depends on how the runtime places and converts weights. If an estimate exceeds the budget, try a smaller image, close GPU-intensive apps or choose CPU.

Image Studio and Gallery show **Budget at launch** based on the reading taken for that job. A later sample or a device refresh leaves this comparison unchanged. Older jobs may lack estimates. See [Vulkan planning estimates](HARDWARE_ACCELERATION.md#vulkan-planning-estimates) for the assumptions.

**Verified** here means the runtime probes passed. A checkpoint still needs to fit and run successfully on the selected hardware.

### First image on CPU or Vulkan (experimental)

1. Stop any loaded Chat model. Install the runtime for your chosen device and download or import an SD 1.x checkpoint in **Images**. Leave **CPU** selected or detect and select your Vulkan GPU.
2. Open its memory icon. Try `A red ceramic cup on a white table`, 512 x 512, 8 steps, CFG 7 and seed 42.
3. Select **Check RAM**. If RAM is sufficient, select **Generate image**. The app checks the package, selected device, file and RAM again. An unavailable or over-budget reading blocks launch.
4. Switch to Hardware and back. The job shows its stage and elapsed time. As the runtime reports sampling steps, the bar shows the completed count and an estimate of sampling time left when available. PNG processing and saving follow the last step.
5. Wait for **Image saved** and check the preview and saved path. Run again and use **Stop generation** before saving to check cancellation.

After launch, compare **Estimated RAM** with **Peak working set** in Image Studio or Gallery. The first value comes from the launch check. The second is the highest resident memory Windows reported for the image process. It excludes dedicated GPU memory. If the reading is unavailable, generation can still finish. Older images may have neither value.

For supported NVIDIA GPUs, **VRAM across all apps** shows free memory at launch and the lowest free amount observed during generation. Gallery saves these readings and the sample count. Other apps can change the readings, and short peaks may fall between samples. A short job may finish with only a launch reading.

The app runs one image job at a time. The CPU and Vulkan packages passed their model-free checks. Real SD checkpoint runs are still pending on both routes. See [Development](DEVELOPMENT.md) for the opt-in SD 1.x and SDXL base tests.

### Browse saved images

Open **Gallery** from the sidebar or a completed image job. The newest images appear first, 12 per page. Select a thumbnail to inspect the PNG, checkpoint, seed, dimensions, steps, CFG scale, sampler, runtime, selected Vulkan device if applicable, and saved path. Use the left and right arrow keys to move within the page and Esc to close.

- **Save PNG** downloads the full-resolution image shown in the viewer. The app strips embedded text and metadata. The link becomes available once the full preview loads.
- **Settings JSON** downloads the checkpoint name, runtime, backend, sampler, dimensions, steps, guidance scale and seed. The PNG and settings filenames share the dimensions and seed. The JSON omits prompts, file paths, local IDs, device names, device indices and memory readings. Settings can still be exported when the original PNG is missing.
- **Memory report** compares the usable RAM at launch, the estimate and the runtime’s peak working set. For new images, it also shows how much of the estimate came from weights, activations and workspace. Vulkan reports include any saved estimates and GPU-wide readings. Older records may have fewer readings or no report.
- Review the **JSON preview** before choosing **Save memory JSON**. The file includes dimensions, steps, backend, memory figures and the checkpoint family when recorded. It omits prompts, seed, filenames, paths, local IDs and device identifiers. **Back to image** returns to the same record.
- **Reuse settings** opens the original indexed checkpoint in Image Studio. Select a GPU again if you want Vulkan. Enter a new prompt and select **Check RAM** before generating. Gallery leaves both prompt fields blank.

Files stay under `outputs/images` in app data. The Gallery index survives restarts. If a PNG is missing or unreadable, its record stays visible. Restore the original file at the displayed path and select **Refresh Gallery**. Gallery only lists images saved by the desktop app.

## Browser UI Preview

```powershell
npm.cmd run dev
```

Open `http://localhost:1420`. Browser mode uses representative hardware data and in-memory settings. It does not test native hardware probes, SQLite, child processes, filesystem access, or Tauri IPC.

Browser mode includes read-only sample prompt and conversation records plus a representative CPU fit estimate for layout, selector, history, and restoration testing. Native hardware values, mutations, and SQLite persistence require the Tauri desktop app.

## Verification

Run the frontend checks:

```powershell
npm.cmd run build
npm.cmd run test
```

Run the Rust checks:

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo check --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets
```

Clippy currently reports expected dead-code warnings for future engine, scheduler, event, and process interfaces; it exits successfully.

Build an unpackaged Windows debug executable:

```powershell
$env:Path = "$HOME\.cargo\bin;$env:Path"
npm.cmd run tauri -- build --debug --no-bundle
```

Output:

```text
C:\Users\atrx07\atrx\NeuraLoc-Core\src-tauri\target\debug\neuraloc-core.exe
```

Build the configured NSIS release bundle when release packaging is needed:

```powershell
$env:Path = "$HOME\.cargo\bin;$env:Path"
npm.cmd run tauri -- build
```

Release packaging is not yet code-signed and should not be treated as a production distribution.

## Data and Privacy

On first native launch, NeuraLoc-Core resolves the platform application-data directory and creates `neuraloc-core.db` plus workload-specific folders under `models` and `outputs`, along with `prompts`, `downloads`, `cache`, and `logs`. SQLite uses WAL mode and foreign keys. Browser preview does not use this data directory or native model imports.

Normal desktop communication uses Tauri IPC. Network features default off, and no local API server is currently implemented. Models and large outputs remain ordinary files; SQLite stores metadata.

## Project Guide

- `project.md`: product goals, scope, principles, and delivery definition.
- `STATUS.md`: implemented behavior, architecture, schema, commands, tests, warnings, executable, and unfinished work.
- `NEXT_STEPS.md`: ordered next-phase implementation plan.
- `ARCHITECTURE.md`: intended system boundaries and contracts.
- `SECURITY.md`: trust boundaries and security policy.
- `HARDWARE_ACCELERATION.md`: detection, fit estimates, and routing policy.
- `PROMPT_SYSTEM.md`: prompt import, versioning, composition, and binding design.
- `MODEL_CATALOG.md`: catalog and supply-chain design.
- `DEVELOPMENT.md`: concise contributor commands and engineering rules.
- `ROADMAP.md`: longer product phases beyond the next checkpoint.
