use std::sync::Arc;

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

use crate::{
    errors::{AppError, AppResult},
    storage::Database,
};

const MAX_MODEL_ID_BYTES: usize = 128;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PerformanceProfile {
    Maximum,
    Balanced,
    LowPower,
    Quiet,
    Manual,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub theme: Theme,
    pub performance_profile: PerformanceProfile,
    pub keep_models_loaded: bool,
    pub idle_unload_minutes: u16,
    pub internet_access: bool,
    pub web_search: bool,
    pub api_enabled: bool,
    pub api_port: u16,
    pub lan_access: bool,
    pub last_model_id: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            performance_profile: PerformanceProfile::Balanced,
            keep_models_loaded: false,
            idle_unload_minutes: 15,
            internet_access: false,
            web_search: false,
            api_enabled: false,
            api_port: 11434,
            lan_access: false,
            last_model_id: None,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsPatch {
    pub theme: Option<Theme>,
    pub performance_profile: Option<PerformanceProfile>,
    pub keep_models_loaded: Option<bool>,
    pub idle_unload_minutes: Option<u16>,
    pub internet_access: Option<bool>,
    pub web_search: Option<bool>,
    pub api_enabled: Option<bool>,
    pub api_port: Option<u16>,
    pub lan_access: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_model_patch")]
    pub last_model_id: Option<Option<String>>,
}

// Omission keeps the preference. A present JSON null explicitly clears it.
fn deserialize_model_patch<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(deserializer).map(Some)
}

pub struct SettingsService {
    database: Arc<Database>,
    current: RwLock<AppSettings>,
}

impl SettingsService {
    pub fn load(database: Arc<Database>) -> AppResult<Self> {
        let current = match database.get_setting("app")? {
            Some(value) => serde_json::from_str(&value).map_err(|error| {
                AppError::InvalidSetting(format!("stored settings are corrupt: {error}"))
            })?,
            None => AppSettings::default(),
        };
        Ok(Self {
            database,
            current: RwLock::new(current),
        })
    }

    pub fn get(&self) -> AppSettings {
        self.current.read().clone()
    }

    pub fn update(&self, patch: SettingsPatch) -> AppResult<AppSettings> {
        let mut current = self.current.write();
        let mut next = current.clone();
        if let Some(value) = patch.theme {
            next.theme = value;
        }
        if let Some(value) = patch.performance_profile {
            next.performance_profile = value;
        }
        if let Some(value) = patch.keep_models_loaded {
            next.keep_models_loaded = value;
        }
        if let Some(value) = patch.idle_unload_minutes {
            if !(1..=240).contains(&value) {
                return Err(AppError::InvalidSetting(
                    "idle unload must be between 1 and 240 minutes".into(),
                ));
            }
            next.idle_unload_minutes = value;
        }
        if let Some(value) = patch.internet_access {
            next.internet_access = value;
        }
        if let Some(value) = patch.web_search {
            next.web_search = value;
        }
        if let Some(value) = patch.api_enabled {
            next.api_enabled = value;
        }
        if let Some(value) = patch.api_port {
            if value < 1024 {
                return Err(AppError::InvalidSetting(
                    "API port must be 1024 or higher".into(),
                ));
            }
            next.api_port = value;
        }
        if let Some(value) = patch.lan_access {
            next.lan_access = value;
        }
        if let Some(value) = patch.last_model_id {
            next.last_model_id = validate_model_id(value)?;
        }
        if !next.internet_access {
            next.web_search = false;
        }
        if !next.api_enabled {
            next.lan_access = false;
        }

        let json = serde_json::to_string(&next).map_err(|error| {
            AppError::InvalidSetting(format!("settings could not be serialized: {error}"))
        })?;
        self.database.put_setting("app", &json)?;
        *current = next.clone();
        Ok(next)
    }
}

fn validate_model_id(value: Option<String>) -> AppResult<Option<String>> {
    let Some(value) = value else {
        return Ok(None);
    };
    if value.is_empty()
        || value.len() > MAX_MODEL_ID_BYTES
        || value.trim() != value
        || value.chars().any(char::is_control)
    {
        return Err(AppError::InvalidSetting(
            "last model ID must be a bounded single-line identifier".into(),
        ));
    }
    Ok(Some(value))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use uuid::Uuid;

    use super::*;

    fn database() -> (Arc<Database>, std::path::PathBuf) {
        let directory = std::env::temp_dir().join(format!("neuraloc-settings-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&directory).unwrap();
        (
            Arc::new(Database::open(&directory.join("test.db")).unwrap()),
            directory,
        )
    }

    #[test]
    fn loads_legacy_settings_and_persists_model_preference() {
        let (database, directory) = database();
        database.put_setting("app", r#"{"theme":"dark","performanceProfile":"balanced","keepModelsLoaded":false,"idleUnloadMinutes":15,"internetAccess":false,"webSearch":false,"apiEnabled":false,"apiPort":11434,"lanAccess":false}"#).unwrap();
        let service = SettingsService::load(Arc::clone(&database)).unwrap();

        assert_eq!(service.get().last_model_id, None);
        let updated = service
            .update(serde_json::from_str(r#"{"lastModelId":"model-1"}"#).unwrap())
            .unwrap();
        assert_eq!(updated.last_model_id.as_deref(), Some("model-1"));
        service
            .update(serde_json::from_str(r#"{"idleUnloadMinutes":30}"#).unwrap())
            .unwrap();

        drop(service);
        drop(database);
        let reopened = Arc::new(Database::open(&directory.join("test.db")).unwrap());
        let service = SettingsService::load(Arc::clone(&reopened)).unwrap();
        assert_eq!(service.get().last_model_id.as_deref(), Some("model-1"));

        let cleared = service
            .update(serde_json::from_str(r#"{"lastModelId":null}"#).unwrap())
            .unwrap();
        assert_eq!(cleared.last_model_id, None);
        drop(service);
        drop(reopened);
        let reopened = Arc::new(Database::open(&directory.join("test.db")).unwrap());
        let settings = SettingsService::load(reopened).unwrap().get();
        assert_eq!(settings.last_model_id, None);
        assert_eq!(settings.idle_unload_minutes, 30);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn rejects_invalid_model_preferences_without_changing_settings() {
        let (database, directory) = database();
        let service = SettingsService::load(Arc::clone(&database)).unwrap();
        service
            .update(serde_json::from_str(r#"{"lastModelId":"valid"}"#).unwrap())
            .unwrap();
        for id in ["", " leading", "trailing ", "model\n1", &"x".repeat(129)] {
            let patch = serde_json::json!({"lastModelId": id, "idleUnloadMinutes": 60});
            let result = service.update(serde_json::from_value(patch).unwrap());
            assert!(matches!(result, Err(AppError::InvalidSetting(_))));
        }
        assert_eq!(service.get().last_model_id.as_deref(), Some("valid"));
        assert_eq!(service.get().idle_unload_minutes, 15);
        drop(service);
        drop(database);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
