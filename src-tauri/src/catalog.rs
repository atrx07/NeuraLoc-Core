pub(crate) mod image;

use std::collections::HashSet;

use aws_lc_rs::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};

use crate::{
    engine_packages::LLAMA_CPP_CPU_PACKAGE_ID,
    errors::{AppError, AppResult},
    hardware::HardwareService,
    models::{cpu_budget, ModelFitEstimate},
};

const DOCUMENT: &[u8] = include_bytes!("../../catalog/models.json");
const SIGNATURE: &str = include_str!("../../catalog/models.sig");
const PUBLIC_KEY: [u8; 32] = [
    0xee, 0x6b, 0x5f, 0x47, 0x7b, 0x15, 0x86, 0x6e, 0x20, 0x30, 0x2e, 0x76, 0x3d, 0xdc, 0x4e, 0x48,
    0x7e, 0x2f, 0x8e, 0x25, 0xcc, 0xe7, 0x59, 0x79, 0xdf, 0xf9, 0x1d, 0x05, 0xdb, 0xb7, 0x64, 0xd4,
];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogSnapshot {
    pub catalog: Catalog,
    pub estimates: Vec<ModelFitEstimate>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Catalog {
    schema_version: u32,
    catalog_version: u32,
    created_at: chrono::DateTime<chrono::Utc>,
    key_id: String,
    entries: Vec<Entry>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Entry {
    pub id: String,
    name: String,
    family: String,
    task: String,
    format: String,
    quantization: String,
    parameter_count: u64,
    context_length: u32,
    pub size_bytes: u64,
    pub sha256: String,
    license: String,
    tags: Vec<String>,
    pub file_name: String,
    pub url: String,
    projector_required: bool,
    package_id: String,
    kv_bytes_per_token: u64,
}

pub fn snapshot() -> AppResult<CatalogSnapshot> {
    let catalog = bundled()?;
    let memory = HardwareService::live_memory();
    let estimates = catalog
        .entries
        .iter()
        .map(|entry| {
            cpu_budget(
                &entry.id,
                entry.size_bytes,
                entry.context_length.min(4096),
                Some(entry.kv_bytes_per_token),
                None,
                &memory,
            )
        })
        .collect();
    Ok(CatalogSnapshot { catalog, estimates })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AssetKind {
    Gguf,
    Sd1 {
        tensor_count: u32,
        expanded_bytes: u64,
    },
}

// Only authenticated catalog entries are projected into transfer instructions.
#[derive(Clone)]
pub(crate) struct Asset {
    pub kind: AssetKind,
    pub id: String,
    pub file_name: String,
    pub url: String,
    pub sha256: String,
    pub size_bytes: u64,
}

pub(crate) fn asset(id: &str) -> AppResult<Asset> {
    if id == image::ID {
        let entry = image::bundled()?;
        return Ok(Asset {
            kind: AssetKind::Sd1 {
                tensor_count: entry.tensor_count,
                expanded_bytes: entry.expanded_bytes,
            },
            id: entry.id,
            file_name: entry.file_name,
            url: entry.url,
            sha256: entry.sha256,
            size_bytes: entry.size_bytes,
        });
    }
    let entry = bundled()?
        .entries
        .into_iter()
        .find(|entry| entry.id == id)
        .ok_or_else(|| AppError::Operation("Unknown catalog model.".into()))?;
    Ok(Asset {
        kind: AssetKind::Gguf,
        id: entry.id,
        file_name: entry.file_name,
        url: entry.url,
        sha256: entry.sha256,
        size_bytes: entry.size_bytes,
    })
}

fn bundled() -> AppResult<Catalog> {
    verify(DOCUMENT, SIGNATURE)
}

fn invalid() -> AppError {
    AppError::Operation("The bundled model catalog failed verification.".into())
}

fn verify(bytes: &[u8], signature: &str) -> AppResult<Catalog> {
    let catalog: Catalog = signed_document(bytes, signature, &PUBLIC_KEY)?;
    catalog.validate()?;
    Ok(catalog)
}

fn signed_document<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    signature: &str,
    key: &[u8; 32],
) -> AppResult<T> {
    let signature = signature.trim();
    if bytes.len() > 512 * 1024 || !hex(signature, 128) {
        return Err(invalid());
    }
    let mut detached = [0u8; 64];
    for (index, byte) in detached.iter_mut().enumerate() {
        *byte =
            u8::from_str_radix(&signature[index * 2..index * 2 + 2], 16).map_err(|_| invalid())?;
    }
    UnparsedPublicKey::new(&ED25519, key)
        .verify(bytes, &detached)
        .map_err(|_| invalid())?;
    serde_json::from_slice(bytes).map_err(|_| invalid())
}

fn hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

impl Catalog {
    fn validate(&self) -> AppResult<()> {
        if self.schema_version != 1
            || self.catalog_version != 1
            || self.key_id != "bundled-dev-1"
            || !(1..=256).contains(&self.entries.len())
        {
            return Err(invalid());
        }
        let mut ids = HashSet::new();
        let mut files = HashSet::new();
        let mut hashes = HashSet::new();
        for entry in &self.entries {
            if !ids.insert(&entry.id)
                || !files.insert(entry.file_name.to_ascii_lowercase())
                || !hashes.insert(&entry.sha256)
                || !entry.valid()
            {
                return Err(invalid());
            }
        }
        Ok(())
    }
}

impl Entry {
    fn valid(&self) -> bool {
        // v1 accepts only reviewed, single-file Qwen text models on the pinned CPU build.
        let (stem, params, kv) = match self.name.as_str() {
            "Qwen3 0.6B" => ("Qwen3-0.6B", 596_049_920, 114_688),
            "Qwen3 1.7B" => ("Qwen3-1.7B", 1_720_574_976, 114_688),
            "Qwen3 4B" => ("Qwen3-4B", 4_022_468_096, 147_456),
            _ => return false,
        };
        let prefix = format!("https://huggingface.co/Qwen/{stem}-GGUF/resolve/");
        let Some((revision, file)) = self
            .url
            .strip_prefix(&prefix)
            .and_then(|s| s.split_once('/'))
        else {
            return false;
        };
        hex(revision, 40)
            && file == self.file_name
            && matches!(self.quantization.as_str(), "Q4_K_M" | "Q8_0")
            && self.file_name == format!("{stem}-{}.gguf", self.quantization)
            && self.id
                == format!("{stem}-{}", self.quantization)
                    .to_ascii_lowercase()
                    .replace(['.', '_'], "-")
            && hex(&self.sha256, 64)
            && (1..=64 * 1024 * 1024 * 1024).contains(&self.size_bytes)
            && self.package_id == LLAMA_CPP_CPU_PACKAGE_ID
            && self.format == "gguf"
            && self.family == "qwen3"
            && self.task == "chat"
            && self.license == "Apache-2.0"
            && !self.projector_required
            && self.parameter_count == params
            && self.kv_bytes_per_token == kv
            && self.context_length == 40_960
            && self.tags.len() <= 16
            && self.tags.iter().all(|t| !t.is_empty() && t.len() <= 32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_cpu_budget_to_every_signed_asset() {
        let snapshot = snapshot().unwrap();
        assert_eq!(snapshot.estimates.len(), 3);
        for (entry, estimate) in snapshot.catalog.entries.iter().zip(snapshot.estimates) {
            assert_eq!(entry.id, estimate.model_id);
            assert_eq!(entry.size_bytes, estimate.weight_bytes);
            assert_eq!(estimate.context_size, 4096);
            assert_eq!(estimate.kv_cache_bytes, entry.kv_bytes_per_token * 4096);
        }
    }

    #[test]
    fn authenticates_exact_bundled_bytes_before_parsing() {
        assert_eq!(bundled().unwrap().entries.len(), 3);
        let mut edited = DOCUMENT.to_vec();
        edited.push(b' ');
        assert!(verify(&edited, SIGNATURE).is_err());
        for bad in ["", "invalid", &"00".repeat(64), &"ff".repeat(65)] {
            assert!(verify(DOCUMENT, bad).is_err());
        }
    }

    #[test]
    fn rejects_unsupported_or_ambiguous_catalogs() {
        let mut catalog = bundled().unwrap();
        catalog.schema_version += 1;
        assert!(catalog.validate().is_err());
        let mut catalog = bundled().unwrap();
        catalog.entries[1].id = catalog.entries[0].id.clone();
        assert!(catalog.validate().is_err());
        let mut catalog = bundled().unwrap();
        catalog.entries[1].sha256 = catalog.entries[0].sha256.clone();
        assert!(catalog.validate().is_err());
    }

    #[test]
    fn only_accepts_pinned_assets_on_the_exact_source_host() {
        let mut entry = bundled().unwrap().entries.remove(0);
        let url = entry.url.clone();
        for bad in [
            url.replace("https:", "http:"),
            url.replace("huggingface.co", "huggingface.co.example.org"),
            url.replace("huggingface.co", "127.0.0.1"),
            url.replace("huggingface.co", "huggingface.co@evil.example"),
            url.replace("/resolve/", "/resolve/main/"),
            format!("{url}?download=1"),
        ] {
            entry.url = bad;
            assert!(!entry.valid());
        }
        entry.url = url;
        entry.file_name = "../outside.gguf".into();
        assert!(!entry.valid());
    }
}
