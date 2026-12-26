mod output;
mod progress;
mod repository;
pub(crate) mod vram;
pub use repository::ImagePage;
#[cfg(test)]
mod tests;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;

use crate::{
    engine_packages::{EnginePackageService, ImageBackend, VulkanDevice},
    engines::EngineRuntimeService,
    errors::{AppError, AppResult},
    models::{
        ImagePreflight, ImageRamPlan, ImageRequest, ImageVramEstimate, ModelService,
        IMAGE_VRAM_RESERVE_GIB,
    },
    processes::{EngineLifecycle, ProcessManager, SpawnedProcess},
    storage::Database,
};

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Preparing,
    Running,
    Cancelling,
    Saving,
    Completed,
    Cancelled,
    Failed,
}

impl Phase {
    fn active(self) -> bool {
        matches!(
            self,
            Self::Preparing | Self::Running | Self::Cancelling | Self::Saving
        )
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImageMemory {
    estimated_ram_bytes: u64,
    peak_working_set_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ram_at_launch: Option<ImageRamPlan>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vram_estimate: Option<ImageVramEstimate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vram: Option<vram::VramReport>,
}

impl ImageMemory {
    fn at_launch(estimate: &ImagePreflight, gpu: Option<&vram::Adapter>) -> Self {
        Self {
            estimated_ram_bytes: estimate.estimated_ram_bytes,
            peak_working_set_bytes: None,
            ram_at_launch: Some(estimate.ram),
            vram_estimate: estimate.vram_estimate,
            vram: gpu.map(vram::Adapter::report),
        }
    }

    fn valid_for(self, backend: ImageBackend) -> bool {
        let valid_bytes = |bytes| (1..(1u64 << 53)).contains(&bytes);
        if !valid_bytes(self.estimated_ram_bytes)
            || !self.peak_working_set_bytes.is_none_or(valid_bytes)
            || !self.ram_at_launch.is_none_or(|plan| {
                plan.valid_at_launch(self.estimated_ram_bytes, self.vram_estimate)
            })
        {
            return false;
        }
        match backend {
            ImageBackend::Cpu => self.vram.is_none() && self.vram_estimate.is_none(),
            ImageBackend::Vulkan => {
                self.vram.is_none_or(|report| report.valid())
                    && self
                        .vram_estimate
                        .is_none_or(|estimate| estimate.valid_for(self.estimated_ram_bytes))
            }
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageStatus {
    id: Uuid,
    model_id: String,
    vulkan_device: Option<VulkanDevice>,
    phase: Phase,
    elapsed_seconds: u64,
    sampling: Option<progress::Sampling>,
    memory: Option<ImageMemory>,
    seed: u32,
    path: Option<String>,
    error: Option<String>,
}

struct Job {
    status: ImageStatus,
    started: Instant,
}

pub struct ImageJobs {
    current: Mutex<Option<Job>>,
    data: PathBuf,
    database: Arc<Database>,
    engines: Arc<EngineRuntimeService>,
    packages: Arc<EnginePackageService>,
    models: Arc<ModelService>,
    processes: Arc<ProcessManager>,
}

impl ImageJobs {
    pub fn new(
        data: &Path,
        database: Arc<Database>,
        engines: Arc<EngineRuntimeService>,
        packages: Arc<EnginePackageService>,
        models: Arc<ModelService>,
        processes: Arc<ProcessManager>,
    ) -> Self {
        output::recover_interrupted(data);
        Self {
            current: Mutex::new(None),
            data: data.into(),
            database,
            engines,
            packages,
            models,
            processes,
        }
    }

    pub fn status(&self) -> Option<ImageStatus> {
        let current = self.current.lock();
        let job = current.as_ref()?;
        let mut status = job.status.clone();
        if status.phase.active() {
            status.elapsed_seconds = job.started.elapsed().as_secs();
        }
        Some(status)
    }

    pub fn list(&self, page: u32) -> AppResult<ImagePage> {
        repository::list(&self.database, &self.data, page)
    }

    pub fn preview(&self, id: Uuid, thumbnail: bool) -> AppResult<Vec<u8>> {
        let saved = repository::get(&self.database, &self.data, id)?;
        let parameters = saved.parameters.ok_or(AppError::ImageUnavailable)?;
        output::preview(
            &self.data,
            id,
            parameters.width,
            parameters.height,
            thumbnail,
        )
    }

    pub fn cancel(&self, id: Uuid) -> bool {
        let mut current = self.current.lock();
        let Some(job) = current.as_mut() else {
            return false;
        };
        if job.status.id != id || !matches!(job.status.phase, Phase::Preparing | Phase::Running) {
            return false;
        }
        job.status.phase = Phase::Cancelling;
        true
    }

    pub async fn shutdown(&self) {
        if let Some(status) = self.status() {
            self.cancel(status.id);
        }
        self.processes.stop_all().await;
        // Let the owner remove temporary prompt and output files after the child exits.
        let _ = tokio::time::timeout(Duration::from_secs(3), async {
            while self.status().is_some_and(|s| s.phase.active()) {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await;
    }

    fn advance(&self, phase: Phase) -> AppResult<()> {
        let mut current = self.current.lock();
        let job = current.as_mut().expect("active image job");
        if job.status.phase == Phase::Cancelling {
            return Err(AppError::Cancelled("Image generation stopped.".into()));
        }
        job.status.phase = phase;
        Ok(())
    }

    fn begin(&self, request: &ImageRequest) -> AppResult<ImageStatus> {
        request.validate()?;
        let mut current = self.current.lock();
        if current
            .as_ref()
            .is_some_and(|job| job.status.phase.active())
        {
            return Err(AppError::Conflict(
                "An image job is already running.".into(),
            ));
        }
        let status = ImageStatus {
            id: Uuid::new_v4(),
            model_id: request.model_id.clone(),
            vulkan_device: request.vulkan_device.clone(),
            phase: Phase::Preparing,
            elapsed_seconds: 0,
            sampling: None,
            memory: None,
            seed: request
                .seed
                .unwrap_or_else(|| (Uuid::new_v4().as_u128() as u32) & 0x7fff_ffff),
            path: None,
            error: None,
        };
        *current = Some(Job {
            status: status.clone(),
            started: Instant::now(),
        });
        Ok(status)
    }

    pub fn start(self: &Arc<Self>, request: ImageRequest) -> AppResult<ImageStatus> {
        let status = self.begin(&request)?;
        let jobs = Arc::clone(self);
        let started = status.clone();
        tauri::async_runtime::spawn(async move {
            let result = jobs.run(started, request).await;
            jobs.finish(result);
        });
        Ok(status)
    }

    fn finish(&self, result: AppResult<String>) {
        let mut current = self.current.lock();
        let job = current.as_mut().expect("active image job");
        job.status.elapsed_seconds = job.started.elapsed().as_secs();
        job.status.phase = match result {
            Ok(path) => {
                job.status.path = Some(path);
                Phase::Completed
            }
            Err(_) if job.status.phase == Phase::Cancelling => Phase::Cancelled,
            Err(error) => {
                job.status.error = Some(error.to_string());
                Phase::Failed
            }
        };
    }

    fn progress_reader(
        self: &Arc<Self>,
        id: Uuid,
        steps: u32,
    ) -> impl FnMut(&[u8]) + Send + 'static {
        let jobs = Arc::downgrade(self);
        let mut decoder = progress::Decoder::new(steps);
        move |bytes| {
            decoder.push(bytes, |step| {
                let Some(jobs) = jobs.upgrade() else { return };
                let mut current = jobs.current.lock();
                let Some(job) = current.as_mut() else { return };
                // A late pipe read must never update a cancelled, finished or replacement job.
                if job.status.id == id
                    && job.status.phase == Phase::Running
                    && job
                        .status
                        .sampling
                        .is_none_or(|last| step.completed > last.completed)
                {
                    job.status.sampling = Some(step);
                }
            })
        }
    }

    async fn run(
        self: &Arc<Self>,
        status: ImageStatus,
        request: ImageRequest,
    ) -> AppResult<String> {
        let _reservation = self.engines.reserve_image().await?;
        let runtime = self.packages.acquire_image(request.backend()).await?;
        self.advance(Phase::Preparing)?;
        let route = route_arguments(request.vulkan_device.as_ref(), &runtime.devices)?;
        let gpu = vram::Adapter::at_launch(
            &self.processes,
            &runtime.devices,
            request.vulkan_device.as_ref(),
        )
        .await;
        self.advance(Phase::Preparing)?;
        let models = Arc::clone(&self.models);
        let (request, (file, estimate)) = tokio::task::spawn_blocking(move || {
            models
                .admit_image(&request)
                .map(|admission| (request, admission))
        })
        .await
        .map_err(|_| AppError::Operation("Image admission stopped.".into()))??;
        let args = arguments(&request, &file.canonical_path, status.seed, route)?;
        let stage = output::Stage::new(&self.data, status.id)?;
        stage.prompts(&request.prompt, &request.negative_prompt)?;
        self.advance(Phase::Running)?;
        let process = self
            .processes
            .spawn_image(
                &runtime.executable,
                &args,
                &stage.directory,
                self.progress_reader(status.id, request.steps),
            )
            .await?;
        let memory = self
            .wait(
                &process,
                &estimate,
                Duration::from_secs(30 * 60),
                gpu.as_ref(),
            )
            .await?;
        self.advance(Phase::Saving)?;
        let parameters = repository::ImageParameters::new(
            &request,
            file.display_name,
            status.seed,
            Some(memory),
        );
        let db = Arc::clone(&self.database);
        tokio::task::spawn_blocking(move || stage.publish(&db, &parameters))
            .await
            .map_err(|_| AppError::Operation("Image validation stopped.".into()))?
    }

    async fn wait(
        &self,
        process: &SpawnedProcess,
        estimate: &ImagePreflight,
        limit: Duration,
        gpu: Option<&vram::Adapter>,
    ) -> AppResult<ImageMemory> {
        let started = Instant::now();
        let mut memory = ImageMemory::at_launch(estimate, gpu);
        let sample = vram::Adapter::sample(&self.processes, gpu);
        tokio::pin!(sample);
        let mut free = None;
        loop {
            let summary = self
                .processes
                .summary(&process.id)
                .await
                .ok_or_else(|| AppError::Process("Image process missing.".into()))?;
            // Include one last read after exit. A failed read must not erase a
            // previous high-water mark or turn a valid generation into a failure.
            memory.peak_working_set_bytes = memory
                .peak_working_set_bytes
                .max(process.peak_working_set_bytes());
            if !summary.state.is_terminal() {
                if let (Some(report), Some(bytes)) = (&mut memory.vram, free.take()) {
                    report.record(bytes);
                }
            }
            let cancelled = {
                let mut current = self.current.lock();
                let job = current.as_mut().expect("active image job");
                job.status.memory = Some(memory);
                job.status.phase == Phase::Cancelling
            };
            if cancelled || started.elapsed() >= limit {
                self.processes
                    .stop_with_grace(&process.id, Duration::from_millis(100))
                    .await?;
                return Err(if cancelled {
                    AppError::Cancelled("Image generation stopped.".into())
                } else {
                    AppError::Engine("Image generation timed out.".into())
                });
            }
            if summary.state.is_terminal() {
                if summary.state == EngineLifecycle::Stopped && summary.exit_code == Some(0) {
                    return Ok(memory);
                }
                return Err(AppError::Engine(format!(
                    "Image runtime stopped (exit {:?}). Check the checkpoint and available memory.",
                    summary.exit_code
                )));
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(150)) => {},
                reading = &mut sample => {
                    free = reading;
                    sample.set(vram::Adapter::sample(&self.processes, gpu));
                }
            }
        }
    }
}

fn route_arguments(
    selected: Option<&VulkanDevice>,
    devices: &[VulkanDevice],
) -> AppResult<Vec<String>> {
    let Some(selected) = selected else {
        return Ok(vec!["--backend".into(), "cpu".into()]);
    };
    // Index order can change after a driver update. The name is only compared,
    // never passed to the CLI. Do not substitute a different GPU or CPU.
    if !devices.contains(selected) {
        return Err(AppError::Engine(
            "The selected Vulkan device changed. Detect devices again and choose a GPU.".into(),
        ));
    }
    Ok(vec![
        "--backend".into(),
        format!("vulkan{}", selected.index),
        "--auto-fit".into(),
        "off".into(),
        // The pinned CLI interprets a negative GiB budget as a free VRAM reserve.
        "--max-vram".into(),
        format!("-{IMAGE_VRAM_RESERVE_GIB}"),
    ])
}

fn arguments(
    request: &ImageRequest,
    model: &Path,
    seed: u32,
    mut args: Vec<String>,
) -> AppResult<Vec<String>> {
    let model = model
        .to_str()
        .ok_or_else(|| AppError::InvalidPath("Invalid checkpoint path.".into()))?;
    let threads = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 8));
    args.extend([
        "--model".into(),
        model.into(),
        "--threads".into(),
        threads.to_string(),
        "--sampling-method".into(),
        "euler".into(),
        "--prompt-file".into(),
        "prompt.txt".into(),
        "--negative-prompt-file".into(),
        "negative.txt".into(),
        "--width".into(),
        request.width.to_string(),
        "--height".into(),
        request.height.to_string(),
        "--steps".into(),
        request.steps.to_string(),
        "--cfg-scale".into(),
        request.cfg_scale.to_string(),
        "--seed".into(),
        seed.to_string(),
        "--output".into(),
        "result.png".into(),
    ]);
    Ok(args)
}
