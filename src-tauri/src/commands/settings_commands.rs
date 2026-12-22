use tauri::State;

use crate::{
    app_state::AppState,
    errors::IpcError,
    settings::{AppSettings, SettingsPatch},
};

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppSettings {
    state.settings.get()
}

#[tauri::command]
pub fn update_settings(
    state: State<'_, AppState>,
    patch: SettingsPatch,
) -> Result<AppSettings, IpcError> {
    let settings = state.settings.update(patch)?;
    if !settings.internet_access {
        state.downloads.pause(None);
    }
    Ok(settings)
}
