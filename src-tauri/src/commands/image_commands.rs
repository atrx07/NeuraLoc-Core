use crate::{app_state::AppState, errors::IpcError, images::ImageStatus, models::ImageRequest};
use tauri::State;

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
pub fn get_image_preview(
    state: State<'_, AppState>,
    job_id: uuid::Uuid,
) -> Result<tauri::ipc::Response, IpcError> {
    state
        .images
        .preview(job_id)
        .map(tauri::ipc::Response::new)
        .map_err(Into::into)
}
