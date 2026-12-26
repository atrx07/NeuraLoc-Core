use std::path::Path;

use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{ImageBackend, ImageMemory, ImageRequest, VulkanDevice};
use crate::{
    errors::{AppError, AppResult},
    models::validate_image_parameters,
    storage::Database,
};

const PAGE_SIZE: u32 = 12;

// This is also the schema of previously published images. Prompts are never persisted.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageParameters {
    model_id: String,
    model_name: String,
    package_id: String,
    pub width: u32,
    pub height: u32,
    steps: u32,
    seed: u32,
    cfg_scale: f64,
    sampler: String,
    pub(super) backend: ImageBackend,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) vulkan_device: Option<VulkanDevice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) memory: Option<ImageMemory>,
}

impl ImageParameters {
    pub(super) fn new(
        request: &ImageRequest,
        model_name: String,
        seed: u32,
        memory: Option<ImageMemory>,
    ) -> Self {
        Self {
            model_id: request.model_id.clone(),
            model_name,
            package_id: request.backend().package_id().into(),
            width: request.width,
            height: request.height,
            steps: request.steps,
            seed,
            cfg_scale: request.cfg_scale,
            sampler: "euler".into(),
            backend: request.backend(),
            vulkan_device: request.vulkan_device.clone(),
            memory,
        }
    }

    fn valid(&self) -> bool {
        Uuid::parse_str(&self.model_id).is_ok()
            && !self.model_name.is_empty()
            && self
                .memory
                .and_then(|m| m.vram)
                .is_none_or(|report| self.vulkan_device.is_some() && report.valid())
            && match (&self.backend, &self.vulkan_device) {
                (ImageBackend::Cpu, None) => true,
                (ImageBackend::Vulkan, Some(device)) => VulkanDevice::valid_name(&device.name),
                _ => false,
            }
            && validate_image_parameters(
                self.width,
                self.height,
                self.steps,
                self.cfg_scale,
                Some(self.seed),
            )
            .is_ok()
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageOutput {
    pub id: String,
    created_at: String,
    path: Option<String>,
    pub parameters: Option<ImageParameters>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImagePage {
    pub items: Vec<ImageOutput>,
    pub total: u32,
    pub page: u32,
    pub page_count: u32,
}

pub(super) fn insert(
    db: &Database,
    id: Uuid,
    path: &str,
    parameters: &ImageParameters,
) -> AppResult<()> {
    let metadata = serde_json::to_string(parameters).map_err(|_| AppError::ImageUnavailable)?;
    db.connection().execute(
        "INSERT INTO outputs(id, kind, file_path, source_job_id, metadata_json, created_at)
         VALUES (?1,'image',?2,?1,?3,?4)",
        params![
            id.to_string(),
            path,
            metadata,
            chrono::Utc::now().to_rfc3339()
        ],
    )?;
    Ok(())
}

fn read_row(data: &Path, row: &Row<'_>) -> rusqlite::Result<ImageOutput> {
    let id: String = row.get("id")?;
    // A damaged row stays visible, but it cannot direct file reads or leak arbitrary JSON.
    let path = Uuid::parse_str(&id)
        .ok()
        .filter(|uuid| uuid.to_string() == id)
        .filter(|_| row.get::<_, String>("source_job_id").as_deref() == Ok(id.as_str()))
        .map(|uuid| {
            data.join("outputs")
                .join("images")
                .join(format!("{uuid}.png"))
        })
        .and_then(|path| path.into_os_string().into_string().ok())
        .filter(|path| row.get::<_, String>("file_path").as_ref() == Ok(path));
    let parameters = path
        .as_ref()
        .and_then(|_| row.get_ref("metadata_json").ok()?.as_str().ok())
        .filter(|text| text.len() <= 8192)
        .and_then(|text| serde_json::from_str::<ImageParameters>(text).ok())
        .filter(ImageParameters::valid);
    Ok(ImageOutput {
        id,
        created_at: row.get("created_at")?,
        path,
        parameters,
    })
}

pub(super) fn list(db: &Database, data: &Path, requested: u32) -> AppResult<ImagePage> {
    let db = db.connection();
    let total: u32 = db.query_row("SELECT COUNT(*) FROM outputs WHERE kind='image'", [], |r| {
        r.get(0)
    })?;
    let page_count = total.div_ceil(PAGE_SIZE).max(1);
    let page = requested.min(page_count - 1);
    let mut statement = db.prepare(
        "SELECT id, source_job_id, created_at, file_path, metadata_json FROM outputs
         WHERE kind='image' ORDER BY created_at DESC, id DESC LIMIT ?1 OFFSET ?2",
    )?;
    let items = statement
        .query_map(params![PAGE_SIZE, page * PAGE_SIZE], |row| {
            read_row(data, row)
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ImagePage {
        items,
        total,
        page,
        page_count,
    })
}

pub(super) fn get(db: &Database, data: &Path, id: Uuid) -> AppResult<ImageOutput> {
    db.connection()
        .query_row(
            "SELECT id, source_job_id, created_at, file_path, metadata_json FROM outputs
         WHERE kind='image' AND id=?1",
            [id.to_string()],
            |row| read_row(data, row),
        )
        .optional()?
        .ok_or(AppError::ImageUnavailable)
}
