use crate::{
    app_state::AppState,
    engine_packages::ImageBackend,
    errors::{AppError, IpcError},
    images::{vram, ImagePage, ImageStatus},
    models::ImageRequest,
};
use tauri::State;

static PREVIEW_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

#[tauri::command]
pub async fn list_image_vulkan_devices(
    state: State<'_, AppState>,
) -> Result<Vec<vram::DetectedDevice>, IpcError> {
    let runtime = state
        .engine_packages
        .acquire_image(ImageBackend::Vulkan)
        .await?;
    Ok(vram::detect(&state.processes, runtime.devices).await)
}

#[tauri::command]
pub fn start_image_generation(
    state: State<'_, AppState>,
    request: ImageRequest,
) -> Result<ImageStatus, IpcError> {
    state.images.start(request).map_err(Into::into)
}

#[tauri::command]
pub fn get_image_job(state: State<'_, AppState>) -> Option<ImageStatus> {
    state.images.status()
}

#[tauri::command]
pub fn cancel_image_generation(state: State<'_, AppState>, job_id: uuid::Uuid) -> bool {
    state.images.cancel(job_id)
}

#[tauri::command]
pub async fn list_image_outputs(
    state: State<'_, AppState>,
    page: u32,
) -> Result<ImagePage, IpcError> {
    let images = state.images.clone();
    tauri::async_runtime::spawn_blocking(move || images.list(page))
        .await
        .map_err(|_| AppError::Operation("Could not read Gallery.".into()))?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn get_image_preview(
    state: State<'_, AppState>,
    job_id: uuid::Uuid,
    thumbnail: Option<bool>,
) -> Result<tauri::ipc::Response, IpcError> {
    let images = state.images.clone();
    let slot = PREVIEW_SLOTS
        .acquire()
        .await
        .map_err(|_| AppError::ImageUnavailable)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _slot = slot;
        images.preview(job_id, thumbnail.unwrap_or(false))
    })
    .await
    .map_err(|_| AppError::ImageUnavailable)?
    .map(tauri::ipc::Response::new)
    .map_err(Into::into)
}
