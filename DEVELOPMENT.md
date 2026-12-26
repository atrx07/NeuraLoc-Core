# Development

Canonical repository: [atrx07/NeuraLoc-Core](https://github.com/atrx07/NeuraLoc-Core)

## Prerequisites

- Windows 11
- Node.js 22 or newer
- Rust stable MSVC toolchain
- Microsoft C++ Build Tools and Windows SDK
- WebView2 runtime

After installing Rust, open a new terminal and verify the toolchain is discoverable:

```powershell
rustc --version
cargo --version
rustup show active-toolchain
```

If those commands are not found, add `%USERPROFILE%\.cargo\bin` to the user `PATH`
and restart the terminal or Codex app.

## Commands

```powershell
npm.cmd install
npm.cmd run dev
npm.cmd run build
npm.cmd run test
npm.cmd run tauri dev
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets
```

The networked package integration remains opt-in and downloads only the pinned official archive into a temporary application-data directory:

```powershell
cargo test --manifest-path src-tauri/Cargo.toml engine_packages::service::tests::installs_verifies_and_uninstalls_the_pinned_package -- --ignored --exact
```

The default image download tests use a synthetic safetensors file and a loopback server. They cover restart and range resume, validation before publication, reindexing, and isolation from Chat. These checks need no model weights, GPU or Internet access.

```powershell
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib catalog::image::tests
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib models::downloads::tests
npm.cmd test -- src/features/images/ImageCatalog.test.tsx src/features/models/ModelCatalog.test.tsx
```

Run the image RAM checks offline with synthetic memory readings. The Rust suite checks both CPU and Vulkan sizing, including aspect ratios, the reserve boundary and the minimum size. The UI tests check when a recheck is available and how the catalog explains a shortfall.

```powershell
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib models::image_fit::tests
npm.cmd test -- src/features/images/ImageRamAdvice.test.tsx src/features/images/ImageCatalog.test.tsx
```

The live Chat catalog test is opt-in. It uses about 640 MB of bandwidth and requires an additional 512 MiB disk reserve on the temporary drive. It enables Internet access only in a temporary database, pauses Qwen3 0.6B, reopens the services, resumes via the real CDN, checks the persisted GGUF record and removes its temporary library. Do not run on a metered connection without approval.

```powershell
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib models::downloads::tests::resumes_and_indexes_live_qwen -- --ignored --exact --nocapture
```

Real-model load/count/stream/cancel/stop validation is also opt-in. It uses existing local files, never modifies the selected GGUF, verifies the authenticated chat-token-count route before inference, and leaves no server running:

```powershell
$env:NEURALOC_TEST_LLAMA_SERVER="C:\path\to\llama-server.exe"
$env:NEURALOC_TEST_GGUF="C:\path\to\model.gguf"
cargo test --manifest-path src-tauri/Cargo.toml engines::llama_cpp::tests::loads_streams_and_stops_a_real_local_model -- --ignored --exact
```

The browser Vite build uses a typed demo bridge when Tauri IPC is unavailable. This supports UI development only; process, filesystem, SQLite, and hardware behavior must be verified in Tauri.

## Engineering rules

- Commands remain thin and typed.
- Child processes are launched only through `ProcessManager`.
- SQL lives in migrations or repositories.
- Hardware and backend decisions go through the capability matrix and scheduler.
- Long operations accept cancellation and emit progress events.
- Tests use small fixtures and injected hardware probes; normal CI never downloads models or engine packages. The ignored package test validates the official runtime build separately, and the ignored real-model test runs only when explicit local paths are supplied.

To exercise the image package service on Windows x64, set `NEURALOC_SD_CPU_ZIP` to the absolute path of the unchanged ZIP linked in the README and run `cargo test --manifest-path src-tauri/Cargo.toml verifies_official_image_runtime_without_a_model -- --ignored`. It uses a temporary database and installation, runs the owned probes, checks tamper detection and uninstalls. No model is needed.

### Image runtime device checks

On a Windows x64 machine with Vulkan drivers, test both ZIPs in temporary installations. The probes require no model weights or network access.

```powershell
$env:NEURALOC_SD_CPU_ZIP="C:\path\to\sd-master-9c4cbc6-bin-win-cpu-x64.zip"
$env:NEURALOC_SD_VULKAN_ZIP="C:\path\to\sd-master-9c4cbc6-bin-win-vulkan-x64.zip"
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib engine_packages::service::tests::verifies_official_ -- --ignored --nocapture --test-threads=1
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib images::tests::probes_vulkan_arguments -- --ignored --nocapture
```

The Vulkan tests check indexed devices, package locking, altered files, edited inventory, uninstall and child cleanup. A CPU-only result fails Vulkan verification. The second command exercises the CLI options with `--list-devices` on each detected index and simulates a device change before model access.

With a uniquely named NVIDIA Vulkan device and `nvidia-smi.exe` in the Windows system directory, the following opt-in check uses the same Vulkan ZIP. It compares the device reading with Hardware, verifies the synthetic Vulkan estimate in job status, samples GPU-wide free memory during a short test process, saves a fixture PNG and reopens its Gallery report. It uses no checkpoint and measures no model allocations.

```powershell
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib images::tests::samples_nvidia_memory -- --ignored --nocapture
```

### Local SD 1.x and SDXL base acceptance tests

On Windows x64, use a trusted single-file checkpoint and the matching pinned runtime ZIP from the README. Run one test at a time. These opt-in tests use temporary application directories, read the supplied files and perform no downloads. The default size is 512 × 512 for SD 1.x and 1024 × 1024 for SDXL base. To try a smaller size, set `$env:NEURALOC_TEST_IMAGE_SIZE="448x448"` before the test. Each side must be 256–1024 in increments of 64. Set `$env:NEURALOC_TEST_IMAGE_SIZE=$null` to restore the family default.

For SD 1.x on CPU, set both paths to existing files.

```powershell
$env:NEURALOC_SD_CPU_ZIP="C:\path\to\sd-master-9c4cbc6-bin-win-cpu-x64.zip"
$env:NEURALOC_TEST_SD1="C:\path\to\sd1.safetensors"
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib images::tests::generates_and_cancels_local_sd1 -- --ignored --exact --nocapture
```

For the experimental Vulkan route, keep `NEURALOC_TEST_SD1` set and use the Vulkan ZIP above. Replace the example index with one reported by **Detect Vulkan** in Images.

```powershell
$env:NEURALOC_TEST_VULKAN_INDEX="0"
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib images::tests::generates_and_cancels_local_sd1_vulkan -- --ignored --exact --nocapture
```

For SDXL base, set the checkpoint path and the corresponding ZIP variable from **Image runtime device checks**. Choose the CPU or Vulkan command. Vulkan also requires the device index above.

```powershell
$env:NEURALOC_TEST_SDXL="C:\path\to\sdxl-base.safetensors"
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib images::tests::generates_and_cancels_local_sdxl -- --ignored --exact --nocapture
```

```powershell
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib images::tests::generates_and_cancels_local_sdxl_vulkan -- --ignored --exact --nocapture
```

Each test checks the imported family and uses normal memory admission. It checks 8/8 sampling steps and the saved PNG, cancels a second job after its CLI starts and reopens Gallery. The output includes the preflight, launch budget, Windows peak working set, any Vulkan estimates and available GPU-wide readings. The test verifies that the completed job's memory fields survive publication and restart. It also checks for leftover children and removes its temporary output.

To check both families, supported dimensions and Gallery report handling using fixtures only, run the following commands.

```powershell
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib images::tests::local_checkpoint_trials
npm.cmd test -- src/features/gallery
```

### Gallery desktop checks

In a disposable profile, open a saved image and use **Save PNG** and **Settings JSON**. Compare the decoded PNG pixels and dimensions with the full original, and check that embedded text is absent. Check the exported settings against the displayed values, including seed zero. Verify that the JSON excludes paths, IDs, prompts and memory figures.

For an image with memory data, open **Memory report**. Compare the displayed budget with available RAM minus the system reserve. Verify that **Save memory JSON** matches the exact preview and excludes paths, names, IDs, prompts and seed. Check that **Back to image** preserves the loaded PNG. An older record can have a peak without a launch breakdown. A record without memory should have no report button.

Use the arrow keys from an export link to move among valid, missing and invalid records. A missing file still permits settings and any saved memory export. An invalid record offers no downloads. Move back with the keyboard, verify the new PNG link and press Esc. Repeat at the minimum desktop size of 900 × 620.

## Packaging

Production packaging uses `npm.cmd run tauri build`. Native engine packages and the catalog are versioned separately and verified during installation. Portable mode is a data-location option, not an unsigned repack of the application.
