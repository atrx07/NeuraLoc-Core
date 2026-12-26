use super::*;
use crate::app_state::AppState;
use std::fs;

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("neuraloc-image-{}", Uuid::new_v4())))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn request() -> ImageRequest {
    ImageRequest {
        model_id: Uuid::new_v4().to_string(),
        vulkan_device: None,
        prompt: "private-text --output elsewhere".into(),
        negative_prompt: "low quality".into(),
        seed: Some(0),
        steps: 1,
        width: 256,
        height: 256,
        cfg_scale: 7.0,
    }
}

fn fixture_estimate(input: &ImageRequest) -> ImagePreflight {
    ImagePreflight::estimate(
        "SD 1.x",
        256 << 20,
        512 << 20,
        (input.width, input.height),
        input.vulkan_device.is_some(),
        &crate::hardware::MemoryInfo {
            total_bytes: 16 << 30,
            available_bytes: 10 << 30,
        },
    )
    .unwrap()
}

fn publish_fixture(app: &AppState, id: Uuid) -> PathBuf {
    let stage = output::Stage::new(&app.images.data, id).unwrap();
    fs::write(stage.directory.join("result.png"), output::fixture()).unwrap();
    let params = repository::ImageParameters::new(&request(), "Fixture".into(), 0, None);
    stage.publish(&app.database, &params).unwrap().into()
}

#[derive(Clone, Copy)]
struct LocalCheckpoint {
    variable: &'static str,
    family: &'static str,
    side: u32,
}

const SD1: LocalCheckpoint = LocalCheckpoint {
    variable: "NEURALOC_TEST_SD1",
    family: "SD 1.x",
    side: 512,
};
const SDXL: LocalCheckpoint = LocalCheckpoint {
    variable: "NEURALOC_TEST_SDXL",
    family: "SDXL base",
    side: 1024,
};

impl LocalCheckpoint {
    fn dimensions(self, size: Option<&str>) -> Option<(u32, u32)> {
        let (width, height) = match size {
            None => (self.side, self.side),
            Some(size) => {
                let (w, h) = size.split_once('x')?;
                (w.parse().ok()?, h.parse().ok()?)
            }
        };
        crate::models::validate_image_parameters(width, height, 8, 7.0, Some(42)).ok()?;
        Some((width, height))
    }
}

#[test]
fn local_checkpoint_trials_cover_both_families_and_only_supported_sizes() {
    assert_ne!(SD1.variable, SDXL.variable);
    for (case, side, gib) in [(SD1, 512, 8u64), (SDXL, 1024, 14)] {
        assert_eq!(case.dimensions(None), Some((side, side)));
        assert_eq!(case.dimensions(Some("448x320")), Some((448, 320)));
        for size in [
            "",
            "512",
            "256x0",
            "255x512",
            "512x513",
            "1088x512",
            "512x512x2",
        ] {
            assert_eq!(case.dimensions(Some(size)), None, "{size}");
        }
        for backend in [ImageBackend::Cpu, ImageBackend::Vulkan] {
            let vulkan = backend == ImageBackend::Vulkan;
            let preflight = ImagePreflight::estimate(
                case.family,
                2 << 30,
                4 << 30,
                (side, side),
                vulkan,
                &crate::hardware::MemoryInfo {
                    total_bytes: 32 << 30,
                    available_bytes: 24 << 30,
                },
            )
            .unwrap();
            let memory = ImageMemory::at_launch(&preflight, None);
            assert!(memory.valid_for(backend));
            assert_eq!(memory.estimated_ram_bytes, gib << 30);
            let saved = serde_json::to_value(memory).unwrap();
            assert_eq!(saved["ramAtLaunch"]["family"], case.family);
            assert_eq!(saved["vramEstimate"].is_object(), vulkan);
        }
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn selected_vulkan_index() -> u8 {
    std::env::var("NEURALOC_TEST_VULKAN_INDEX")
        .expect("Select a Vulkan device explicitly")
        .parse()
        .expect("Expected a Vulkan device index")
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[tokio::test]
#[ignore = "requires NEURALOC_TEST_SD1 and NEURALOC_SD_CPU_ZIP, runs real CPU inference"]
async fn generates_and_cancels_local_sd1() {
    exercise_checkpoint(SD1, None).await;
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[tokio::test]
#[ignore = "requires NEURALOC_TEST_SD1, NEURALOC_SD_VULKAN_ZIP and NEURALOC_TEST_VULKAN_INDEX"]
async fn generates_and_cancels_local_sd1_vulkan() {
    exercise_checkpoint(SD1, Some(selected_vulkan_index())).await;
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[tokio::test]
#[ignore = "requires NEURALOC_TEST_SDXL and NEURALOC_SD_CPU_ZIP, runs real CPU inference"]
async fn generates_and_cancels_local_sdxl() {
    exercise_checkpoint(SDXL, None).await;
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[tokio::test]
#[ignore = "requires NEURALOC_TEST_SDXL, NEURALOC_SD_VULKAN_ZIP and NEURALOC_TEST_VULKAN_INDEX"]
async fn generates_and_cancels_local_sdxl_vulkan() {
    exercise_checkpoint(SDXL, Some(selected_vulkan_index())).await;
}

#[cfg(all(windows, target_arch = "x86_64"))]
async fn exercise_checkpoint(case: LocalCheckpoint, index: Option<u8>) {
    let checkpoint = std::env::var(case.variable).unwrap_or_else(|_| {
        panic!(
            "Set {} to a trusted {} .safetensors file",
            case.variable, case.family
        )
    });
    let size = std::env::var_os("NEURALOC_TEST_IMAGE_SIZE")
        .map(|value| value.into_string().expect("Expected WIDTHxHEIGHT"));
    let (width, height) = case
        .dimensions(size.as_deref())
        .expect("Set NEURALOC_TEST_IMAGE_SIZE to a supported WIDTHxHEIGHT, e.g. 512x512");
    let (backend, variable) = match index {
        None => (ImageBackend::Cpu, "NEURALOC_SD_CPU_ZIP"),
        Some(_) => (ImageBackend::Vulkan, "NEURALOC_SD_VULKAN_ZIP"),
    };
    let archive = std::env::var(variable).expect("Set the matching image runtime archive");
    let dir = Directory::new();
    let app = AppState::new(&dir.0).unwrap();
    let model_id = app.models.import_image(&checkpoint).unwrap();
    assert_eq!(app.models.list_images().unwrap()[0].family, case.family);
    let jobs = app.images.clone();
    app.processes
        .run_test_with_cleanup(async move {
            jobs.packages
                .install_offline(backend.package_id(), &archive)
                .await
                .unwrap();
            let selected = if let Some(index) = index {
                let runtime = jobs.packages.acquire_image(backend).await.unwrap();
                Some(
                    runtime
                        .devices
                        .into_iter()
                        .find(|d| d.index == index)
                        .expect("Vulkan index not found"),
                )
            } else {
                None
            };
            for cancel in [false, true] {
                let input = ImageRequest {
                    model_id: model_id.clone(),
                    vulkan_device: selected.clone(),
                    prompt: "A red ceramic cup on a white table".into(),
                    negative_prompt: String::new(),
                    seed: Some(42),
                    steps: 8,
                    width,
                    height,
                    cfg_scale: 7.0,
                };
                let preflight = jobs.models.preflight_image(&input).unwrap();
                eprintln!("{backend:?} {width}x{height} preflight {preflight:?}");
                let id = jobs.start(input).unwrap().id;
                let mut stopped = false;
                let status = tokio::time::timeout(Duration::from_secs(32 * 60), async {
                    loop {
                        let status = jobs.status().unwrap();
                        if !status.phase.active() {
                            break status;
                        }
                        if cancel
                            && !stopped
                            && status.phase == Phase::Running
                            && status.memory.is_some()
                        {
                            stopped = jobs.cancel(id);
                        }
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                })
                .await
                .expect("image job did not finish");
                assert_eq!(status.id, id);
                assert_eq!(status.vulkan_device, selected);
                assert!(status.error.is_none(), "{:?}", status.error);
                let memory = status.memory.unwrap();
                assert!(memory.ram_at_launch.is_some() && memory.valid_for(backend));
                assert_eq!(preflight.estimated_ram_bytes, memory.estimated_ram_bytes);
                assert_eq!(preflight.vram_estimate, memory.vram_estimate);
                let readings = serde_json::to_value(memory).unwrap();
                assert_eq!(readings["ramAtLaunch"]["family"], case.family);
                eprintln!(
                    "{} after {} s, memory {readings}",
                    if cancel {
                        "Cancellation trial"
                    } else {
                        "Generation trial"
                    },
                    status.elapsed_seconds
                );
                if cancel {
                    assert!(stopped && status.phase == Phase::Cancelled);
                    assert!(jobs.preview(id, false).is_err());
                } else {
                    assert!(status.phase == Phase::Completed);
                    assert!(memory.peak_working_set_bytes.is_some_and(|peak| peak > 0));
                    assert_eq!(
                        status.sampling.map(|s| (s.completed, s.total)),
                        Some((8, 8))
                    );
                    assert!(jobs.preview(id, false).is_ok());
                    let page = jobs.list(0).unwrap();
                    assert_eq!(page.items[0].id, id.to_string());
                    let saved = page.items[0].parameters.as_ref().unwrap();
                    assert_eq!(serde_json::to_value(saved.memory).unwrap(), readings);
                }
                assert_eq!(jobs.list(0).unwrap().total, 1);
                assert_eq!(jobs.processes.active_count().await, 0);
            }
            jobs.packages.uninstall(backend.package_id()).await.unwrap();
        })
        .await;
    let before = app.images.list(0).unwrap();
    drop(app);
    let reopened = AppState::new(&dir.0).unwrap();
    let page = reopened.images.list(0).unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].id, before.items[0].id);
    let saved = page.items[0].parameters.as_ref().unwrap();
    assert_eq!((saved.width, saved.height), (width, height));
    assert_eq!(saved.backend, backend);
    assert_eq!(saved.vulkan_device.as_ref().map(|d| d.index), index);
    let memory = saved.memory.unwrap();
    assert_eq!(
        serde_json::to_value(memory).unwrap(),
        serde_json::to_value(before.items[0].parameters.as_ref().unwrap().memory).unwrap()
    );
    assert!(memory.estimated_ram_bytes > 0 && memory.peak_working_set_bytes.is_some());
    let id = Uuid::parse_str(&page.items[0].id).unwrap();
    assert!(reopened.images.preview(id, true).is_ok());
    assert_eq!(
        fs::read_dir(dir.0.join("outputs/images")).unwrap().count(),
        1
    );
}

#[test]
fn vulkan_requires_the_selected_index_and_name_and_never_passes_display_text() {
    let selected = VulkanDevice {
        index: 1,
        name: "Example GPU --output fake.png".into(),
    };
    let other = VulkanDevice {
        index: 0,
        name: "Other".into(),
    };
    assert!(route_arguments(Some(&selected), &[]).is_err());
    assert!(route_arguments(
        Some(&selected),
        &[VulkanDevice {
            index: 1,
            ..other.clone()
        }]
    )
    .is_err());
    assert!(route_arguments(
        Some(&selected),
        &[VulkanDevice {
            index: 0,
            ..selected.clone()
        }]
    )
    .is_err());
    let devices = [other, selected.clone()];
    let route = route_arguments(Some(&selected), &devices).unwrap();
    assert_eq!(
        route,
        [
            "--backend",
            "vulkan1",
            "--auto-fit",
            "off",
            "--max-vram",
            "-1"
        ]
    );
    assert_eq!(
        route_arguments(None, &devices).unwrap(),
        ["--backend", "cpu"]
    );
    let mut input = request();
    input.vulkan_device = Some(selected);
    let args = arguments(&input, Path::new("test.safetensors"), 0, route).unwrap();
    assert!(!args.join(" ").contains("fake.png"));
    assert_eq!(args.iter().filter(|s| s.as_str() == "--backend").count(), 1);
}

#[test]
fn saves_vulkan_device_and_package_with_the_matching_job() {
    let dir = Directory::new();
    let app = AppState::new(&dir.0).unwrap();
    let mut input = request();
    input.vulkan_device = Some(VulkanDevice {
        index: 1,
        name: "Example GPU".into(),
    });
    let started = app.images.begin(&input).unwrap();
    assert_eq!(started.vulkan_device, input.vulkan_device);
    let stage = output::Stage::new(&dir.0, started.id).unwrap();
    fs::write(stage.directory.join("result.png"), output::fixture()).unwrap();
    let params = repository::ImageParameters::new(&input, "Fixture".into(), 0, None);
    app.images.finish(stage.publish(&app.database, &params));
    let page = serde_json::to_value(app.images.list(0).unwrap()).unwrap();
    let p = &page["items"][0]["parameters"];
    assert_eq!(p["backend"], "vulkan");
    assert_eq!(p["packageId"], ImageBackend::Vulkan.package_id());
    assert_eq!(p["vulkanDevice"]["index"], 1);
    assert_eq!(p["vulkanDevice"]["name"], "Example GPU");
    assert!(!page.to_string().contains("private-text"));
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[tokio::test]
#[ignore = "requires Vulkan and the pinned NEURALOC_SD_VULKAN_ZIP"]
async fn probes_vulkan_arguments_and_rejects_a_stale_device_before_model_access() {
    let dir = Directory::new();
    let app = AppState::new(&dir.0).unwrap();
    let backend = ImageBackend::Vulkan;
    let archive = std::env::var("NEURALOC_SD_VULKAN_ZIP").unwrap();
    app.engine_packages
        .install_offline(backend.package_id(), &archive)
        .await
        .unwrap();
    let runtime = app.engine_packages.acquire_image(backend).await.unwrap();
    for device in &runtime.devices {
        let mut args = route_arguments(Some(device), &runtime.devices).unwrap();
        args.push("--list-devices".into());
        let lines = app
            .processes
            .run_owned_probe(
                "Image route probe",
                &runtime.executable,
                &args,
                Default::default(),
                Duration::from_secs(15),
            )
            .await
            .unwrap();
        assert!(lines.contains(&format!("[stdout] Vulkan{}\t{}", device.index, device.name)));
    }
    let mut stale = runtime.devices[0].clone();
    stale.name.push_str(" (removed)");
    drop(runtime);
    let mut input = request();
    input.vulkan_device = Some(stale);
    let status = app.images.begin(&input).unwrap();
    let error = app.images.run(status, input).await.unwrap_err();
    assert!(
        error.to_string().contains("Vulkan device changed"),
        "{error}"
    );
    app.images.finish(Err(error));
    assert_eq!(app.images.list(0).unwrap().total, 0);
    assert_eq!(app.processes.active_count().await, 0);
    assert!(!app
        .processes
        .summaries()
        .await
        .iter()
        .any(|s| s.label == "Image generation"));
    app.engine_packages
        .uninstall(backend.package_id())
        .await
        .unwrap();
}

#[test]
fn interrupted_stage_child() {
    let Ok(data) = std::env::var("NEURALOC_TEST_IMAGE_STAGE") else {
        return;
    };
    let stage = output::Stage::new(Path::new(&data), Uuid::from_u128(7)).unwrap();
    stage.prompts("positive", "negative").unwrap();
    fs::write(stage.directory.join("result.png"), b"unfinished").unwrap();
    // Simulate a hard exit. The OS must release the lock without any destructors.
    std::process::exit(0);
}

#[tokio::test]
async fn restart_cleans_interrupted_prompts_and_leaves_live_jobs_and_saved_images_alone() {
    let dir = Directory::new();
    let app = AppState::new(&dir.0).unwrap();
    let id = Uuid::new_v4();
    let png = publish_fixture(&app, id);
    let active = output::Stage::new(&dir.0, Uuid::new_v4()).unwrap();
    active.prompts("live job", "negative").unwrap();
    let mut options = crate::processes::SpawnOptions::default();
    options.environment.insert(
        "NEURALOC_TEST_IMAGE_STAGE".into(),
        dir.0.to_str().unwrap().into(),
    );
    app.processes
        .run_owned_probe(
            "Image interruption fixture",
            &std::env::current_exe().unwrap(),
            &[
                "--exact".into(),
                "images::tests::interrupted_stage_child".into(),
            ],
            options,
            Duration::from_secs(10),
        )
        .await
        .unwrap();
    assert_eq!(app.processes.active_count().await, 0);
    let abandoned = dir
        .0
        .join("outputs")
        .join(format!(".pending-image-{}", Uuid::from_u128(7)));
    assert!(abandoned.join("prompt.txt").is_file());
    assert!(abandoned.join("negative.txt").is_file());
    drop(app);
    let reopened = AppState::new(&dir.0).unwrap();
    assert!(!abandoned.exists());
    assert_eq!(
        fs::read_to_string(active.directory.join("prompt.txt")).unwrap(),
        "live job"
    );
    assert!(png.is_file());
    assert!(reopened.images.preview(id, false).is_ok());
    let active_path = active.directory.clone();
    drop(active);
    assert!(!active_path.exists());
}

#[test]
#[cfg(windows)]
fn restart_retries_cleanup_after_a_locked_prompt_is_released() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Directory::new();
    let _app = AppState::new(&dir.0).unwrap();
    let stage = output::Stage::new(&dir.0, Uuid::new_v4()).unwrap();
    let path = stage.directory.clone();
    stage.prompts("busy", "unused").unwrap();
    let busy = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(path.join("prompt.txt"))
        .unwrap();
    drop(stage);
    assert!(path.join("prompt.txt").exists());
    assert!(!path.join("negative.txt").exists());
    drop(busy);
    output::recover_interrupted(&dir.0);
    assert!(!path.exists());
}

#[test]
fn recovery_skips_unowned_stages_and_never_recurses_into_user_content() {
    let dir = Directory::new();
    let app = AppState::new(&dir.0).unwrap();
    let outputs = dir.0.join("outputs");
    let mut protected = Vec::new();
    for mode in [
        "unmarked",
        "wrong-id",
        "bad-name",
        "linked-marker",
        "oversized",
    ] {
        let id = Uuid::new_v4();
        let folder = outputs.join(if mode == "bad-name" {
            ".pending-image-other".into()
        } else {
            format!(".pending-image-{id}")
        });
        fs::create_dir(&folder).unwrap();
        let prompt = folder.join("prompt.txt");
        fs::write(&prompt, "leave intact").unwrap();
        protected.push(prompt);
        let marker = folder.join(".neuraloc-owner-v1");
        match mode {
            "unmarked" => (),
            "wrong-id" => fs::write(marker, Uuid::new_v4().as_bytes()).unwrap(),
            "linked-marker" => {
                let outside = dir.0.join("outside");
                fs::write(&outside, id.as_bytes()).unwrap();
                fs::hard_link(&outside, marker).unwrap();
            }
            "oversized" => fs::write(marker, [1; 17]).unwrap(),
            _ => fs::write(marker, id.as_bytes()).unwrap(),
        }
    }
    let id = Uuid::new_v4();
    let folder = outputs.join(format!(".pending-image-{id}"));
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join(".neuraloc-owner-v1"), id.as_bytes()).unwrap();
    fs::write(folder.join("prompt.txt"), "stale").unwrap();
    fs::create_dir(folder.join("nested")).unwrap();
    let unrelated = folder.join("nested/prompt.txt");
    fs::write(&unrelated, "leave intact").unwrap();
    protected.push(unrelated);
    drop(app);
    for _ in 0..2 {
        output::recover_interrupted(&dir.0);
        assert!(!folder.join("prompt.txt").exists());
        for path in &protected {
            assert_eq!(fs::read_to_string(path).unwrap(), "leave intact");
        }
    }
}

#[test]
fn gallery_reopens_vulkan_estimates_without_telemetry_and_accepts_pre_estimate_history() {
    let dir = Directory::new();
    let app = AppState::new(&dir.0).unwrap();
    let mut input = request();
    input.vulkan_device = Some(VulkanDevice {
        index: 1,
        name: "Fixture".into(),
    });
    let memory = ImageMemory::at_launch(&fixture_estimate(&input), None);
    assert!(memory.vram.is_none() && memory.vram_estimate.is_some());
    let id = Uuid::new_v4();
    let stage = output::Stage::new(&dir.0, id).unwrap();
    fs::write(stage.directory.join("result.png"), output::fixture()).unwrap();
    let params = repository::ImageParameters::new(&input, "Fixture".into(), 0, Some(memory));
    stage.publish(&app.database, &params).unwrap();
    drop(app);

    let app = AppState::new(&dir.0).unwrap();
    let saved = repository::get(&app.database, &dir.0, id)
        .unwrap()
        .parameters
        .unwrap();
    assert_eq!(saved.memory.unwrap().vram_estimate, memory.vram_estimate);
    assert_eq!(saved.memory.unwrap().ram_at_launch, memory.ram_at_launch);
    let mut old = serde_json::to_value(saved).unwrap();
    old["memory"]
        .as_object_mut()
        .unwrap()
        .remove("vramEstimate");
    app.database
        .connection()
        .execute(
            "UPDATE outputs SET metadata_json=?1 WHERE id=?2",
            rusqlite::params![old.to_string(), id.to_string()],
        )
        .unwrap();
    let previous = repository::get(&app.database, &dir.0, id)
        .unwrap()
        .parameters
        .unwrap();
    assert!(previous.memory.unwrap().vram_estimate.is_none());
}

#[test]
fn saved_vram_estimates_reject_inconsistent_numbers_and_cpu_jobs() {
    let mut input = request();
    input.vulkan_device = Some(VulkanDevice {
        index: 0,
        name: "Fixture".into(),
    });
    let memory = ImageMemory::at_launch(&fixture_estimate(&input), None);
    assert!(memory.valid_for(ImageBackend::Vulkan));
    assert!(!memory.valid_for(ImageBackend::Cpu));
    for (field, value) in [
        ("reserveBytes", 0),
        ("storedTotalBytes", u64::MAX),
        ("fp32TotalBytes", 1),
        ("fp32TotalBytes", 1 << 53),
        // Separately plausible VRAM totals must agree with the saved RAM buffers.
        ("fp32TotalBytes", (1792 << 20) + 1),
    ] {
        let mut json = serde_json::to_value(memory).unwrap();
        json["vramEstimate"][field] = value.into();
        let changed: ImageMemory = serde_json::from_value(json).unwrap();
        assert!(!changed.valid_for(ImageBackend::Vulkan));
    }
}

#[test]
fn gallery_reopens_an_sdxl_launch_budget_and_reads_older_reports_without_one() {
    let dir = Directory::new();
    let app = AppState::new(&dir.0).unwrap();
    let input = request();
    let estimate = ImagePreflight::estimate(
        "SDXL base",
        4 << 30,
        8 << 30,
        (input.width, input.height),
        false,
        &crate::hardware::MemoryInfo {
            total_bytes: 40 << 30,
            available_bytes: 19 << 30,
        },
    )
    .unwrap();
    let memory = ImageMemory::at_launch(&estimate, None);
    let id = Uuid::new_v4();
    let stage = output::Stage::new(&dir.0, id).unwrap();
    fs::write(stage.directory.join("result.png"), output::fixture()).unwrap();
    let params = repository::ImageParameters::new(&input, "Fixture".into(), 0, Some(memory));
    stage.publish(&app.database, &params).unwrap();
    drop(app);

    let app = AppState::new(&dir.0).unwrap();
    let row = || {
        repository::get(&app.database, &dir.0, id)
            .unwrap()
            .parameters
    };
    let mut saved = serde_json::to_value(row().unwrap()).unwrap();
    let launch = &saved["memory"]["ramAtLaunch"];
    assert_eq!(launch["family"], "SDXL base");
    assert_eq!(launch["usableRamBytes"], 15u64 << 30);
    let report = serde_json::to_value(&estimate).unwrap();
    for (key, value) in launch.as_object().unwrap() {
        assert_eq!(&report[key], value);
    }
    let update = |value: &serde_json::Value| {
        app.database
            .connection()
            .execute(
                "UPDATE outputs SET metadata_json=?1 WHERE id=?2",
                rusqlite::params![value.to_string(), id.to_string()],
            )
            .unwrap();
    };
    for (key, bad) in [
        ("weightBytes", serde_json::json!(u64::MAX)),
        ("activationBytes", serde_json::json!(0)),
        ("workspaceBytes", serde_json::json!(1)),
        ("usableRamBytes", serde_json::json!(17u64 << 30)),
        ("reservedRamBytes", serde_json::json!(21u64 << 30)),
        ("availableRamBytes", serde_json::json!(1u64 << 53)),
        ("family", serde_json::json!("private model name")),
    ] {
        let mut invalid = saved.clone();
        invalid["memory"]["ramAtLaunch"][key] = bad;
        update(&invalid);
        assert!(row().is_none(), "{key}");
    }
    saved["memory"]
        .as_object_mut()
        .unwrap()
        .remove("ramAtLaunch");
    update(&saved);
    let legacy = row().unwrap().memory.unwrap();
    assert!(legacy.ram_at_launch.is_none());
    assert_eq!(legacy.estimated_ram_bytes, memory.estimated_ram_bytes);
    assert!(app.images.preview(id, false).is_ok());
}

#[test]
fn only_admitted_launch_budgets_and_safe_process_readings_are_valid() {
    let memory = ImageMemory::at_launch(&fixture_estimate(&request()), None);
    let mut saved = serde_json::to_value(memory).unwrap();
    // Leave exactly the 2 GiB required by this fixture after the 2 GiB reserve.
    saved["ramAtLaunch"]["availableRamBytes"] = (4u64 << 30).into();
    saved["ramAtLaunch"]["usableRamBytes"] = (2u64 << 30).into();
    let valid = |value| {
        serde_json::from_value::<ImageMemory>(value)
            .unwrap()
            .valid_for(ImageBackend::Cpu)
    };
    assert!(valid(saved.clone()));
    for peak in [0, 1u64 << 53] {
        let mut invalid = saved.clone();
        invalid["peakWorkingSetBytes"] = peak.into();
        assert!(!valid(invalid));
    }
    saved["ramAtLaunch"]["availableRamBytes"] = ((4u64 << 30) - 1).into();
    saved["ramAtLaunch"]["usableRamBytes"] = ((2u64 << 30) - 1).into();
    assert!(!valid(saved));
}

#[test]
fn gallery_reopens_memory_reports_with_or_without_a_peak() {
    let dir = Directory::new();
    let app = AppState::new(&dir.0).unwrap();
    let readings = [(Uuid::new_v4(), Some(5u64 << 30)), (Uuid::new_v4(), None)];
    for (id, peak) in readings {
        let stage = output::Stage::new(&app.images.data, id).unwrap();
        fs::write(stage.directory.join("result.png"), output::fixture()).unwrap();
        let memory = ImageMemory {
            estimated_ram_bytes: 8 << 30,
            peak_working_set_bytes: peak,
            ram_at_launch: None,
            vram_estimate: None,
            vram: None,
        };
        let params =
            repository::ImageParameters::new(&request(), "Fixture".into(), 0, Some(memory));
        stage.publish(&app.database, &params).unwrap();
    }
    drop(app);
    let app = AppState::new(&dir.0).unwrap();
    let page = app.images.list(0).unwrap();
    for (id, peak) in readings {
        let saved = page
            .items
            .iter()
            .find(|item| item.id == id.to_string())
            .unwrap();
        let memory = saved.parameters.as_ref().unwrap().memory.unwrap();
        assert_eq!(memory.estimated_ram_bytes, 8 << 30);
        assert_eq!(memory.peak_working_set_bytes, peak);
        assert!(app.images.preview(id, true).is_ok());
    }
}

#[test]
fn gallery_reopens_saved_images_and_handles_missing_or_invalid_files() {
    let dir = Directory::new();
    let id = Uuid::new_v4();
    let app = AppState::new(&dir.0).unwrap();
    assert!(app.images.list(0).unwrap().items.is_empty());
    let path = publish_fixture(&app, id);
    drop(app);

    let app = AppState::new(&dir.0).unwrap();
    assert!(app.images.status().is_none());
    let page = serde_json::to_value(app.images.list(0).unwrap()).unwrap();
    assert_eq!(page["items"][0]["parameters"]["seed"], 0);
    assert_eq!(page["items"][0]["parameters"]["modelName"], "Fixture");
    assert!(page["items"][0]["parameters"].get("memory").is_none());
    assert_eq!(page["items"][0]["path"], path.to_str().unwrap());
    assert!(!page.to_string().contains("private-text"));
    for (thumbnail, side) in [(false, 256), (true, 128)] {
        let bytes = app.images.preview(id, thumbnail).unwrap();
        let reader = png::Decoder::new(bytes.as_slice()).read_info().unwrap();
        assert_eq!(reader.info().size(), (side, side));
        assert!(reader.info().uncompressed_latin1_text.is_empty());
    }
    fs::remove_file(&path).unwrap();
    assert!(matches!(
        app.images.preview(id, false),
        Err(AppError::ImageMissing)
    ));
    assert_eq!(app.images.list(0).unwrap().total, 1);
    fs::write(&path, b"broken").unwrap();
    assert!(matches!(
        app.images.preview(id, true),
        Err(AppError::ImageUnavailable)
    ));
    fs::write(&path, output::fixture()).unwrap();
    let restored = app.images.preview(id, false).unwrap();
    assert!(!String::from_utf8_lossy(&restored).contains("private-text"));
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
}

#[test]
fn gallery_rejects_redirects_linked_files_and_mismatched_records() {
    let dir = Directory::new();
    let app = AppState::new(&dir.0).unwrap();
    let id = Uuid::new_v4();
    let path = publish_fixture(&app, id);
    let outside = dir.0.join("other.png");
    fs::hard_link(&path, &outside).unwrap();
    assert!(matches!(
        app.images.preview(id, false),
        Err(AppError::ImageUnavailable)
    ));
    fs::remove_file(&outside).unwrap();
    fs::copy(&path, &outside).unwrap();
    assert!(app.images.preview(id, false).is_ok());
    for sql in [
        "UPDATE outputs SET file_path=?1",
        "UPDATE outputs SET source_job_id='other'",
        "UPDATE outputs SET metadata_json='invalid'",
        "UPDATE outputs SET metadata_json=json_set(metadata_json,'$.width',320)",
        "UPDATE outputs SET metadata_json=json_set(metadata_json,'$.height',1025)",
        "UPDATE outputs SET kind='speech'",
    ] {
        {
            let db = app.database.connection();
            db.execute_batch("SAVEPOINT change_row").unwrap();
            if sql.contains("?1") {
                db.execute(sql, [outside.to_str().unwrap()]).unwrap();
            } else {
                db.execute(sql, []).unwrap();
            }
        }
        assert!(
            matches!(
                app.images.preview(id, true),
                Err(AppError::ImageUnavailable)
            ),
            "{sql}"
        );
        let page = serde_json::to_string(&app.images.list(0).unwrap()).unwrap();
        assert!(!page.contains("other.png"));
        app.database
            .connection()
            .execute_batch("ROLLBACK TO change_row; RELEASE change_row")
            .unwrap();
    }
}

#[test]
fn gallery_pages_tied_timestamps_and_isolates_malformed_metadata() {
    let dir = Directory::new();
    let app = AppState::new(&dir.0).unwrap();
    let params = repository::ImageParameters::new(&request(), "fixture".into(), 42, None);
    for i in 1..=14 {
        let id = Uuid::from_u128(i);
        let path = dir
            .0
            .join("outputs")
            .join("images")
            .join(format!("{id}.png"));
        repository::insert(&app.database, id, path.to_str().unwrap(), &params).unwrap();
    }
    let db = app.database.connection();
    db.execute("UPDATE outputs SET created_at='2026-12-23T12:00:00Z'", [])
        .unwrap();
    db.execute(
        "UPDATE outputs SET kind='transcript' WHERE id=?1",
        [Uuid::from_u128(14).to_string()],
    )
    .unwrap();
    db.execute(
        "UPDATE outputs SET metadata_json='{' WHERE id=?1",
        [Uuid::from_u128(13).to_string()],
    )
    .unwrap();
    drop(db);
    let first = app.images.list(0).unwrap();
    assert_eq!(
        (first.total, first.page_count, first.items.len()),
        (13, 2, 12)
    );
    assert_eq!(first.items[0].id, Uuid::from_u128(13).to_string());
    assert!(first.items[0].parameters.is_none());
    assert!(first.items[1].parameters.is_some());
    let last = app.images.list(u32::MAX).unwrap();
    assert_eq!((last.page, last.items.len()), (1, 1));
    assert_eq!(last.items[0].id, Uuid::from_u128(1).to_string());
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[tokio::test]
#[ignore = "requires a uniquely named NVIDIA GPU and NEURALOC_SD_VULKAN_ZIP"]
async fn samples_nvidia_memory_during_an_owned_image_fixture() {
    let dir = Directory::new();
    let app = AppState::new(&dir.0).unwrap();
    let archive = std::env::var("NEURALOC_SD_VULKAN_ZIP").unwrap();
    let jobs = app.images.clone();
    let backend = ImageBackend::Vulkan;
    jobs.packages
        .install_offline(backend.package_id(), &archive)
        .await
        .unwrap();
    let runtime = jobs.packages.acquire_image(backend).await.unwrap();
    let detected = vram::detect(&jobs.processes, runtime.devices.clone()).await;
    let rows = serde_json::to_value(&detected).unwrap();
    let rows = rows.as_array().unwrap();
    assert!(rows
        .iter()
        .filter(|row| !row["name"].as_str().unwrap().starts_with("NVIDIA "))
        .all(|row| row["vram"].is_null()));
    let row = rows
        .iter()
        .find(|row| !row["vram"].is_null())
        .expect("no matching adapter");
    let device = runtime
        .devices
        .iter()
        .find(|device| device.index == row["index"].as_u64().unwrap() as u8)
        .unwrap();
    let mut input = request();
    input.vulkan_device = Some(device.clone());
    let gpu = vram::Adapter::at_launch(&jobs.processes, &runtime.devices, Some(device))
        .await
        .unwrap();
    let snapshot = app.hardware.refresh().await.unwrap();
    assert!(snapshot.devices.iter().any(
        |d| d.name == device.name && d.memory_total_bytes == row["vram"]["totalBytes"].as_u64()
    ));
    drop(runtime);
    let started = jobs.begin(&input).unwrap();
    let id = started.id;
    app.processes
        .run_test_with_cleanup(async move {
            let stage = output::Stage::new(&jobs.data, id).unwrap();
            stage.prompts("sample-vram", "").unwrap();
            jobs.advance(Phase::Running).unwrap();
            let process = jobs
                .processes
                .spawn_image(
                    &std::env::current_exe().unwrap(),
                    &[
                        "--exact".into(),
                        "images::tests::image_child".into(),
                        "--nocapture".into(),
                    ],
                    &stage.directory,
                    jobs.progress_reader(id, 1),
                )
                .await
                .unwrap();
            let memory = jobs
                .wait(
                    &process,
                    &fixture_estimate(&input),
                    Duration::from_secs(12),
                    Some(&gpu),
                )
                .await
                .unwrap();
            let live = serde_json::to_value(jobs.status().unwrap()).unwrap();
            let report = &live["memory"]["vram"];
            assert!(live["memory"]["vramEstimate"]["storedTotalBytes"].is_u64());
            println!("Image device probe {report}");
            assert!(report["samples"].as_u64().unwrap() >= 2);
            assert!(report["lowestFreeBytes"].is_u64());
            assert!(!live.to_string().contains("location"));
            jobs.advance(Phase::Saving).unwrap();
            let params =
                repository::ImageParameters::new(&input, "Test".into(), started.seed, Some(memory));
            jobs.finish(stage.publish(&jobs.database, &params));
        })
        .await;
    app.engine_packages
        .uninstall(backend.package_id())
        .await
        .unwrap();
    let saved = serde_json::to_value(app.images.status().unwrap()).unwrap();
    drop(app);
    let reopened = AppState::new(&dir.0).unwrap();
    let page = serde_json::to_value(reopened.images.list(0).unwrap()).unwrap();
    assert_eq!(
        page["items"][0]["parameters"]["memory"]["vram"],
        saved["memory"]["vram"]
    );
    assert!(reopened.images.preview(id, false).is_ok());
}

#[test]
fn image_child() {
    if !std::env::current_dir()
        .unwrap()
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with(".pending-"))
    {
        return;
    }
    let prompt = fs::read_to_string("prompt.txt").unwrap();
    println!("{prompt}");
    eprintln!("private diagnostics {prompt}");
    print!("\r  |==================================================| 1/1 -   1.25s/it\x1b[K");
    std::io::Write::flush(&mut std::io::stdout()).unwrap();
    if prompt == "wait" {
        std::thread::sleep(Duration::from_secs(20));
    }
    if prompt == "sample-vram" {
        std::thread::sleep(Duration::from_millis(3200));
    }
    // Touch resident pages in a real owned child without needing a model.
    let pages = vec![42u8; 8 * 1024 * 1024];
    std::thread::sleep(Duration::from_millis(320));
    std::hint::black_box(&pages);
    fs::write("result.png", output::fixture()).unwrap();
}

#[tokio::test]
async fn owns_child_checks_output_and_stops_exact_jobs() {
    let dir = Directory::new();
    let app = AppState::new(&dir.0).unwrap();
    let jobs = app.images.clone();
    app.processes
        .run_test_with_cleanup(async move {
            let request = request();
            let args = arguments(
                &request,
                Path::new("checkpoint.safetensors"),
                0,
                route_arguments(None, &[]).unwrap(),
            )
            .unwrap();
            assert!(!args.join(" ").contains("private-text"));
            assert!(args.windows(2).any(|pair| pair == ["--backend", "cpu"]));
            let cpu = jobs.engines.reserve_image().await.unwrap();
            assert!(jobs.engines.reserve_image().await.is_err());
            drop(cpu);
            for mode in ["success", "cancel", "timeout"] {
                let status = jobs.begin(&request).unwrap();
                assert!(status.memory.is_none());
                assert!(jobs.begin(&request).is_err());
                let stage = output::Stage::new(&jobs.data, status.id).unwrap();
                let path = stage.directory.clone();
                stage
                    .prompts(
                        if mode == "success" {
                            &request.prompt
                        } else {
                            "wait"
                        },
                        "",
                    )
                    .unwrap();
                jobs.advance(Phase::Running).unwrap();
                let process = jobs
                    .processes
                    .spawn_image(
                        &std::env::current_exe().unwrap(),
                        &[
                            "--exact".into(),
                            "images::tests::image_child".into(),
                            "--nocapture".into(),
                        ],
                        &path,
                        jobs.progress_reader(status.id, request.steps),
                    )
                    .await
                    .unwrap();
                assert!(!jobs.cancel(Uuid::new_v4()));
                if mode == "cancel" {
                    assert!(jobs.cancel(status.id));
                }
                let limit = if mode == "timeout" {
                    Duration::from_millis(100)
                } else {
                    Duration::from_secs(5)
                };
                let result = jobs
                    .wait(&process, &fixture_estimate(&request), limit, None)
                    .await;
                assert!(jobs.processes.logs(&process.id).await.is_empty());
                if mode == "success" {
                    let memory = result.unwrap();
                    assert_eq!(memory.estimated_ram_bytes, 2 << 30);
                    assert!(memory.vram_estimate.is_none());
                    #[cfg(windows)]
                    assert!(memory
                        .peak_working_set_bytes
                        .is_some_and(|bytes| bytes >= 8 << 20));
                    #[cfg(not(windows))]
                    assert!(memory.peak_working_set_bytes.is_none());
                    let snapshot = serde_json::to_value(jobs.status().unwrap()).unwrap();
                    assert_eq!(snapshot["memory"]["ramAtLaunch"]["family"], "SD 1.x");
                    assert_eq!(
                        snapshot["memory"]["ramAtLaunch"]["usableRamBytes"],
                        8u64 << 30
                    );
                    assert_eq!(snapshot["memory"], serde_json::to_value(memory).unwrap());
                    assert_eq!(snapshot["sampling"]["completed"], 1);
                    assert_eq!(snapshot["sampling"]["total"], 1);
                    assert!(!snapshot.to_string().contains("private"));
                    jobs.advance(Phase::Saving).unwrap();
                    assert!(!jobs.cancel(status.id));
                    let params = repository::ImageParameters::new(
                        &request,
                        "test".into(),
                        status.seed,
                        Some(memory),
                    );
                    let published = stage.publish(&jobs.database, &params).unwrap();
                    assert!(Path::new(&published).is_file());
                    jobs.finish(Ok(published));
                    let saved = serde_json::to_value(jobs.list(0).unwrap()).unwrap();
                    assert_eq!(
                        saved["items"][0]["parameters"]["memory"],
                        snapshot["memory"]
                    );
                    assert!(jobs
                        .preview(status.id, false)
                        .unwrap()
                        .starts_with(b"\x89PNG"));
                    assert!(jobs.preview(Uuid::new_v4(), false).is_err());
                } else {
                    jobs.finish(Err(result.unwrap_err()));
                    assert!(
                        jobs.status().unwrap().phase
                            == if mode == "cancel" {
                                Phase::Cancelled
                            } else {
                                Phase::Failed
                            }
                    );
                }
                drop(stage);
                assert!(!path.exists());
            }
            assert_eq!(
                jobs.database
                    .connection()
                    .query_row("SELECT COUNT(*) FROM outputs WHERE kind='image'", [], |r| r
                        .get::<_, i64>(0))
                    .unwrap(),
                1
            );
            let status = jobs.begin(&request).unwrap();
            let failure = jobs.run(status, request).await.unwrap_err();
            assert!(matches!(failure, AppError::EnginePackage(_)));
            jobs.finish(Err(failure));
            assert!(!jobs.status().unwrap().phase.active());
        })
        .await;
}

#[test]
fn sampling_only_advances_the_matching_running_job() {
    let dir = Directory::new();
    let app = AppState::new(&dir.0).unwrap();
    let jobs = &app.images;
    let mut input = request();
    input.steps = 2;
    let status = jobs.begin(&input).unwrap();
    let mut update = jobs.progress_reader(status.id, input.steps);
    let first = b"\r  |=========================>                        | 1/2 -   1.13s/it\x1b[K";
    let last = b"\r  |==================================================| 2/2 -   1.21s/it\x1b[K";
    let step = || jobs.status().unwrap().sampling.map(|s| s.completed);
    update(first);
    assert_eq!(step(), None);
    jobs.advance(Phase::Running).unwrap();
    update(first);
    assert_eq!(step(), Some(1));
    assert!(jobs.cancel(status.id));
    update(last);
    assert_eq!(step(), Some(1));
    jobs.finish(Err(AppError::Cancelled("stopped".into())));
    let next = jobs.begin(&input).unwrap();
    jobs.advance(Phase::Running).unwrap();
    update(last);
    assert_eq!(step(), None);
    let mut report = jobs.progress_reader(next.id, input.steps);
    report(last);
    report(first);
    assert_eq!(step(), Some(2));
    assert!(jobs.status().unwrap().phase == Phase::Running);
}
