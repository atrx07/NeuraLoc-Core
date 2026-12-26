use std::{path::Path, sync::Arc};

use rusqlite::{params, OptionalExtension, Row};

use crate::{
    engine_packages::LLAMA_CPP_CPU_PACKAGE_ID,
    errors::{AppError, AppResult},
    storage::Database,
};

use super::types::{ChatRole, GgufMetadata, ModelRecord, VerificationState};
use super::{
    image::{ImageCheckpoint, Inspection},
    path_grants::GrantedModelFile,
};

const MODEL_COLUMNS: &str = "
    id, kind, display_name, family, format, path, size_bytes, sha256,
    verification_state, verification_error, gguf_metadata_json,
    modified_at_unix_ms, imported_at, last_verified_at, file_identity,
    CASE WHEN json_valid(compatibility_json)
         THEN CAST(json_extract(compatibility_json, '$.cpuLoad') AS TEXT) END
";

pub struct ModelRepository {
    database: Arc<Database>,
}

impl ModelRepository {
    pub fn new(database: Arc<Database>) -> Self {
        Self { database }
    }

    pub fn images(&self) -> AppResult<Vec<ImageCheckpoint>> {
        let db = self.database.connection();
        let mut query = db.prepare(
            "SELECT id,display_name,path,size_bytes,family,json_extract(compatibility_json,'$.tensorCount'),
                    verification_state,verification_error,sha256
             FROM models WHERE kind='image' AND format='safetensors'
             ORDER BY display_name COLLATE NOCASE,id")?;
        let rows = query.query_map([], |row| {
            Ok(ImageCheckpoint {
                id: row.get(0)?,
                display_name: row.get(1)?,
                path: row.get(2)?,
                size_bytes: row.get(3)?,
                family: row.get(4)?,
                tensor_count: row.get(5)?,
                verification_state: VerificationState::parse(&row.get::<_, String>(6)?)
                    .unwrap_or(VerificationState::Invalid),
                verification_error: row.get(7)?,
                sha256: row.get(8)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn image_path(&self, id: &str) -> AppResult<String> {
        self.database
            .connection()
            .query_row(
                "SELECT path FROM models WHERE id=?1 AND kind='image' AND format='safetensors'",
                [id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| AppError::ModelNotFound(id.into()))
    }

    pub fn check_image_identity(
        &self,
        id: &str,
        file: &GrantedModelFile,
        inspection: &Inspection,
    ) -> AppResult<()> {
        let unchanged: bool = self.database.connection().query_row(
            "SELECT EXISTS(SELECT 1 FROM models
             WHERE id=?1 AND kind='image' AND format='safetensors' AND verification_state='ready'
             AND path=?2 AND size_bytes=?3 AND file_identity=?4 AND modified_at_unix_ms=?5
             AND family=?6 AND json_extract(compatibility_json,'$.tensorCount')=?7)",
            params![
                id,
                file.canonical_path.to_string_lossy(),
                file.size_bytes,
                file.file_identity,
                file.modified_at_unix_ms,
                inspection.family,
                inspection.tensor_count
            ],
            |row| row.get(0),
        )?;
        if !unchanged || file.modified_at_unix_ms == 0 {
            return Err(AppError::Conflict(
                "Checkpoint changed or unverified. Recheck the header first.".into(),
            ));
        }
        Ok(())
    }

    pub fn image_id(&self, file: &GrantedModelFile) -> AppResult<Option<String>> {
        Ok(self
            .database
            .connection()
            .query_row(
                "SELECT id FROM models WHERE kind='image' AND format='safetensors'
             AND (path=?1 OR file_identity=?2) ORDER BY path=?1 DESC LIMIT 1",
                params![file.canonical_path.to_string_lossy(), file.file_identity],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn save_image(
        &self,
        file: &GrantedModelFile,
        inspection: Inspection,
        expected_id: Option<&str>,
        verified_digest: Option<&str>,
    ) -> AppResult<String> {
        let db = self.database.connection();
        let path = file.canonical_path.to_string_lossy();
        let now = chrono::Utc::now().to_rfc3339();
        let id = expected_id
            .map(str::to_owned)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        // Only update an existing image at the same path. A recheck cannot recreate a removed row.
        let saved = db.query_row(
            "INSERT INTO models(id,kind,display_name,family,format,path,size_bytes,compatibility_json,
             imported_at,last_verified_at,verification_state,modified_at_unix_ms,file_identity,sha256)
             SELECT ?1,'image',?2,?3,'safetensors',?4,?5,json_object('tensorCount',?6),
                    ?7,?7,'ready',?8,?9,?11
             WHERE ?10 IS NULL OR EXISTS(SELECT 1 FROM models WHERE id=?10 AND path=?4 AND kind='image')
             ON CONFLICT(path) DO UPDATE SET family=excluded.family,size_bytes=excluded.size_bytes,
                compatibility_json=excluded.compatibility_json,last_verified_at=excluded.last_verified_at,
                verification_state='ready',verification_error=NULL,
                sha256=COALESCE(excluded.sha256, CASE
                    WHEN models.file_identity=excluded.file_identity AND models.size_bytes=excluded.size_bytes
                         AND models.modified_at_unix_ms=excluded.modified_at_unix_ms AND excluded.modified_at_unix_ms>0
                    THEN models.sha256 END),
                modified_at_unix_ms=excluded.modified_at_unix_ms,file_identity=excluded.file_identity
             WHERE models.kind='image' AND models.format='safetensors'
             RETURNING id",
            params![
                id, file.display_name, inspection.family, path, file.size_bytes,
                inspection.tensor_count, now, file.modified_at_unix_ms, file.file_identity, expected_id, verified_digest
            ],
            |row| row.get(0),
        ).optional()?;
        saved.ok_or_else(|| AppError::Conflict("The image record was changed or removed.".into()))
    }

    pub fn mark_image_error(
        &self,
        id: &str,
        state: VerificationState,
        error: &str,
    ) -> AppResult<()> {
        self.database.connection().execute(
            "UPDATE models SET verification_state=?2,verification_error=?3,last_verified_at=?4,sha256=NULL
             WHERE id=?1 AND kind='image' AND format='safetensors'",
            params![id,state.as_str(),error,chrono::Utc::now().to_rfc3339()])?;
        Ok(())
    }

    pub fn remove_image(&self, id: &str) -> AppResult<()> {
        if self.database.connection().execute(
            "DELETE FROM models WHERE id=?1 AND kind='image' AND format='safetensors'",
            [id],
        )? == 0
        {
            return Err(AppError::ModelNotFound(id.into()));
        }
        Ok(())
    }

    pub fn list(&self) -> AppResult<Vec<ModelRecord>> {
        let connection = self.database.connection();
        let mut statement = connection.prepare(&format!(
            "SELECT {MODEL_COLUMNS} FROM models WHERE kind = 'llm' ORDER BY display_name COLLATE NOCASE, imported_at"
        ))?;
        let stored = statement
            .query_map([], StoredModel::from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        stored.into_iter().map(ModelRecord::try_from).collect()
    }

    pub fn get(&self, model_id: &str) -> AppResult<Option<ModelRecord>> {
        let connection = self.database.connection();
        let stored = connection
            .query_row(
                &format!("SELECT {MODEL_COLUMNS} FROM models WHERE id = ?1 AND kind = 'llm'"),
                [model_id],
                StoredModel::from_row,
            )
            .optional()?;
        stored.map(ModelRecord::try_from).transpose()
    }

    pub fn find_existing(
        &self,
        path: &Path,
        file_identity: Option<&str>,
    ) -> AppResult<Option<ModelRecord>> {
        let path = path.to_string_lossy();
        let connection = self.database.connection();
        let stored = connection
            .query_row(
                &format!(
                    "SELECT {MODEL_COLUMNS} FROM models
                     WHERE kind = 'llm' AND (path = ?1 OR (?2 IS NOT NULL AND file_identity = ?2))
                     LIMIT 1"
                ),
                params![path.as_ref(), file_identity],
                StoredModel::from_row,
            )
            .optional()?;
        stored.map(ModelRecord::try_from).transpose()
    }

    pub fn insert(&self, model: &ModelRecord) -> AppResult<()> {
        let metadata_json = serde_json::to_string(&model.gguf_metadata).map_err(|error| {
            AppError::Operation(format!("GGUF metadata could not be serialized: {error}"))
        })?;
        let size_bytes = i64::try_from(model.size_bytes)
            .map_err(|_| AppError::InvalidModel("the model size cannot be stored".into()))?;
        let connection = self.database.connection();
        connection.execute(
            "INSERT INTO models(
               id, kind, display_name, family, format, path, size_bytes, sha256,
               compatibility_json, imported_at, last_verified_at, verification_state,
               verification_error, gguf_metadata_json, modified_at_unix_ms, file_identity
             ) VALUES (
               ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, '{}', ?9, ?10, ?11, ?12, ?13, ?14, ?15
             )",
            params![
                model.id,
                model.kind,
                model.display_name,
                model.family,
                model.format,
                model.path,
                size_bytes,
                model.sha256,
                model.imported_at,
                model.last_verified_at,
                model.verification_state.as_str(),
                model.verification_error,
                metadata_json,
                model.modified_at_unix_ms,
                model.file_identity,
            ],
        )?;
        Ok(())
    }

    pub fn update_verification(&self, model: &ModelRecord) -> AppResult<()> {
        let metadata_json = serde_json::to_string(&model.gguf_metadata).map_err(|error| {
            AppError::Operation(format!("GGUF metadata could not be serialized: {error}"))
        })?;
        let size_bytes = i64::try_from(model.size_bytes)
            .map_err(|_| AppError::InvalidModel("the model size cannot be stored".into()))?;
        let connection = self.database.connection();
        let changed = connection.execute(
            "UPDATE models SET
               path = ?2,
               display_name = ?3,
               family = ?4,
               size_bytes = ?5,
               verification_state = ?6,
               verification_error = ?7,
               gguf_metadata_json = ?8,
               modified_at_unix_ms = ?9,
               last_verified_at = ?10,
               file_identity = ?11,
               sha256 = ?12,
               compatibility_json = CASE
                 WHEN NOT json_valid(compatibility_json) THEN '{}'
                 WHEN ?6 <> 'ready' OR size_bytes <> ?5 OR modified_at_unix_ms <> ?9
                      OR file_identity IS NOT ?11
                 THEN json_remove(compatibility_json, '$.cpuLoad')
                 ELSE compatibility_json END
             WHERE id = ?1 AND kind = 'llm'",
            params![
                model.id,
                model.path,
                model.display_name,
                model.family,
                size_bytes,
                model.verification_state.as_str(),
                model.verification_error,
                metadata_json,
                model.modified_at_unix_ms,
                model.last_verified_at,
                model.file_identity,
                model.sha256,
            ],
        )?;
        if changed == 0 {
            return Err(AppError::ModelNotFound(model.id.clone()));
        }
        Ok(())
    }

    pub fn record_cpu_load(&self, model: &ModelRecord, elapsed_ms: u64) -> AppResult<()> {
        // A concurrent reimport may have replaced the file while the engine started.
        self.database.connection().execute(
            "UPDATE models SET compatibility_json = json_set(compatibility_json, '$.cpuLoad',
               json_object('packageId', ?1, 'contextSize', ?2, 'elapsedMs', ?3))
             WHERE id = ?4 AND kind = 'llm' AND verification_state = 'ready' AND size_bytes = ?5
               AND modified_at_unix_ms = ?6 AND file_identity IS ?7",
            params![
                LLAMA_CPP_CPU_PACKAGE_ID,
                model.cpu_context_size(),
                elapsed_ms,
                model.id,
                model.size_bytes,
                model.modified_at_unix_ms,
                model.file_identity,
            ],
        )?;
        Ok(())
    }

    pub fn remove_record(&self, model_id: &str) -> AppResult<bool> {
        let connection = self.database.connection();
        Ok(connection.execute(
            "DELETE FROM models WHERE id = ?1 AND kind = 'llm'",
            [model_id],
        )? > 0)
    }
}

struct StoredModel {
    cpu_load: Option<String>,
    id: String,
    kind: String,
    display_name: String,
    family: Option<String>,
    format: String,
    path: String,
    size_bytes: i64,
    sha256: Option<String>,
    verification_state: String,
    verification_error: Option<String>,
    gguf_metadata_json: String,
    modified_at_unix_ms: i64,
    imported_at: String,
    last_verified_at: Option<String>,
    file_identity: Option<String>,
}

impl StoredModel {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            kind: row.get(1)?,
            display_name: row.get(2)?,
            family: row.get(3)?,
            format: row.get(4)?,
            path: row.get(5)?,
            size_bytes: row.get(6)?,
            sha256: row.get(7)?,
            verification_state: row.get(8)?,
            verification_error: row.get(9)?,
            gguf_metadata_json: row.get(10)?,
            modified_at_unix_ms: row.get(11)?,
            imported_at: row.get(12)?,
            last_verified_at: row.get(13)?,
            file_identity: row.get(14)?,
            cpu_load: row.get(15)?,
        })
    }
}

impl TryFrom<StoredModel> for ModelRecord {
    type Error = AppError;

    fn try_from(value: StoredModel) -> Result<Self, Self::Error> {
        let verification_state =
            VerificationState::parse(&value.verification_state).ok_or_else(|| {
                AppError::Operation(format!(
                    "model {} has unknown verification state {}",
                    value.id, value.verification_state
                ))
            })?;
        let gguf_metadata: Option<GgufMetadata> = serde_json::from_str(&value.gguf_metadata_json)
            .map_err(|error| {
            AppError::Operation(format!(
                "model {} has corrupt GGUF metadata: {error}",
                value.id
            ))
        })?;
        let size_bytes = u64::try_from(value.size_bytes)
            .map_err(|_| AppError::Operation(format!("model {} has an invalid size", value.id)))?;
        let mut model = ModelRecord {
            last_cpu_load_ms: None,
            id: value.id,
            kind: value.kind,
            display_name: value.display_name,
            family: value.family,
            format: value.format,
            path: value.path,
            size_bytes,
            sha256: value.sha256,
            verification_state,
            verification_error: value.verification_error,
            chat_role: gguf_metadata
                .as_ref()
                .map_or(ChatRole::Unconfirmed, GgufMetadata::chat_role),
            gguf_metadata,
            modified_at_unix_ms: value.modified_at_unix_ms,
            imported_at: value.imported_at,
            last_verified_at: value.last_verified_at,
            file_identity: value.file_identity,
        };
        if let Some(sample) = value
            .cpu_load
            .and_then(|json| serde_json::from_str::<CpuLoad>(&json).ok())
        {
            if model.verification_state == VerificationState::Ready
                && sample.package_id == LLAMA_CPP_CPU_PACKAGE_ID
                && sample.context_size == model.cpu_context_size()
                && sample.elapsed_ms > 0
            {
                model.last_cpu_load_ms = Some(sample.elapsed_ms);
            }
        }
        Ok(model)
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct CpuLoad {
    package_id: String,
    context_size: u32,
    elapsed_ms: u64,
}
