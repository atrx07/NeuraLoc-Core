use std::sync::Arc;

use crate::models::downloads::Progress;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_fs::FsExt;

use crate::{
    app_state::AppState,
    errors::{AppError, IpcError},
    models::{
        ImageCheckpoint, ImagePreflight, ImageRequest, ImportModelOutcome, ImportModelRequest,
        ModelFitEstimate, ModelIdRequest, ModelRecord, ModelScanSummary, ScanModelFolderRequest,
    },
};

#[tauri::command]
pub fn list_model_downloads(state: State<'_, AppState>) -> Result<Vec<Progress>, IpcError> {
    state.downloads.list().map_err(Into::into)
}

#[tauri::command]
pub fn pause_model_download(state: State<'_, AppState>, catalog_id: String) -> bool {
    state.downloads.pause(Some(&catalog_id))
}

#[tauri::command]
pub async fn discard_model_download(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    catalog_id: String,
) -> Result<bool, IpcError> {
    state
        .downloads
        .discard(&catalog_id, |name, bytes| async move {
            let message = if bytes == 0 {
                format!("Remove {name} from Downloads? There is no saved data to resume.")
            } else {
                let size = if bytes >= 1_000_000 {
                    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
                } else {
                    format!("{bytes} bytes")
                };
                format!("Discard {name}? This deletes {size} of partial data. A future download will start from zero.")
            };
            let (tx, rx) = tokio::sync::oneshot::channel();
            window
                .dialog()
                .message(message)
                .parent(&window)
                .title("Discard download")
                .kind(MessageDialogKind::Warning)
                .buttons(MessageDialogButtons::OkCancelCustom(
                    "Discard".into(),
                    "Keep download".into(),
                ))
                .show(move |confirmed| {
                    let _ = tx.send(confirmed);
                });
            rx.await.unwrap_or(false)
        })
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn start_model_download(
    app: AppHandle,
    state: State<'_, AppState>,
    catalog_id: String,
    restart: bool,
) -> Result<Progress, IpcError> {
    let result = state
        .downloads
        .start(
            &catalog_id,
            restart,
            &state.settings,
            Arc::clone(&state.models),
            |progress| {
                if let Err(error) =
                    state
                        .events
                        .emit(&app, "download://progress", &catalog_id, progress)
                {
                    tracing::warn!(%error,"download event failed");
                }
            },
        )
        .await;
    result.map_err(Into::into)
}

#[tauri::command]
pub fn get_model_catalog() -> Result<crate::catalog::CatalogSnapshot, IpcError> {
    crate::catalog::snapshot().map_err(Into::into)
}

#[tauri::command]
pub fn get_image_catalog() -> Result<crate::catalog::image::Snapshot, IpcError> {
    crate::catalog::image::snapshot().map_err(Into::into)
}

#[tauri::command]
pub fn list_image_checkpoints(
    state: State<'_, AppState>,
) -> Result<Vec<ImageCheckpoint>, IpcError> {
    state.models.list_images().map_err(Into::into)
}

#[tauri::command]
pub async fn preflight_image(
    state: State<'_, AppState>,
    request: ImageRequest,
) -> Result<ImagePreflight, IpcError> {
    let models = Arc::clone(&state.models);
    tauri::async_runtime::spawn_blocking(move || models.preflight_image(&request))
        .await
        .map_err(task_error)?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn import_image_checkpoint(
    app: AppHandle,
    state: State<'_, AppState>,
    request: ImportModelRequest,
) -> Result<String, IpcError> {
    ensure_dialog_grant(&app, &request.path)?;
    let models = Arc::clone(&state.models);
    tauri::async_runtime::spawn_blocking(move || models.import_image(&request.path))
        .await
        .map_err(task_error)?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn recheck_image_checkpoint(
    state: State<'_, AppState>,
    request: ModelIdRequest,
) -> Result<(), IpcError> {
    let models = Arc::clone(&state.models);
    tauri::async_runtime::spawn_blocking(move || models.recheck_image(&request.model_id))
        .await
        .map_err(task_error)?
        .map_err(Into::into)
}

#[tauri::command]
pub fn remove_image_checkpoint(
    state: State<'_, AppState>,
    request: ModelIdRequest,
) -> Result<(), IpcError> {
    state
        .models
        .remove_image(&request.model_id)
        .map_err(Into::into)
}

#[tauri::command]
pub fn list_models(state: State<'_, AppState>) -> Result<Vec<ModelRecord>, IpcError> {
    state.models.list().map_err(Into::into)
}

#[tauri::command]
pub async fn list_model_fit_estimates(
    state: State<'_, AppState>,
) -> Result<Vec<ModelFitEstimate>, IpcError> {
    let hardware = state.hardware.refresh().await?;
    state
        .models
        .list_fit_estimates(&hardware)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn import_model(
    app: AppHandle,
    state: State<'_, AppState>,
    request: ImportModelRequest,
) -> Result<ImportModelOutcome, IpcError> {
    ensure_dialog_grant(&app, &request.path)?;
    let models = Arc::clone(&state.models);
    tauri::async_runtime::spawn_blocking(move || models.import_model(&request.path))
        .await
        .map_err(task_error)?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn reverify_model(
    state: State<'_, AppState>,
    request: ModelIdRequest,
) -> Result<ModelRecord, IpcError> {
    let models = Arc::clone(&state.models);
    tauri::async_runtime::spawn_blocking(move || models.reverify(&request.model_id))
        .await
        .map_err(task_error)?
        .map_err(Into::into)
}

#[tauri::command]
pub fn remove_model_record(
    state: State<'_, AppState>,
    request: ModelIdRequest,
) -> Result<(), IpcError> {
    state
        .models
        .remove_record(&request.model_id)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn scan_model_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    request: ScanModelFolderRequest,
) -> Result<ModelScanSummary, IpcError> {
    ensure_dialog_grant(&app, &request.path)?;
    let models = Arc::clone(&state.models);
    let events = Arc::clone(&state.events);
    let stream_id = request.scan_id.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let result = models.scan_folder(request, |progress| {
            if let Err(error) = events.emit(&app, "model://scan-progress", &stream_id, progress) {
                tracing::warn!(%error, "model scan progress event failed");
            }
        });
        events.clear_stream("model://scan-progress", &stream_id);
        result
    })
    .await
    .map_err(task_error)?
    .map_err(Into::into)
}

#[tauri::command]
pub fn cancel_model_scan(state: State<'_, AppState>, scan_id: String) -> bool {
    state.models.cancel_scan(&scan_id)
}

fn task_error(error: impl std::fmt::Display) -> IpcError {
    AppError::Operation(format!(
        "the background model task stopped unexpectedly: {error}"
    ))
    .into()
}

fn ensure_dialog_grant(app: &AppHandle, path: &str) -> Result<(), IpcError> {
    if app.fs_scope().is_allowed(path) {
        Ok(())
    } else {
        Err(
            AppError::InvalidPath("the path was not granted by the native import dialog".into())
                .into(),
        )
    }
}
