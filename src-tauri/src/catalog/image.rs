//! Independently signed, offline image catalog. A failure here leaves Chat intact.
use serde::{Deserialize, Serialize};

use super::{hex, invalid, signed_document};
use crate::{
    errors::AppResult,
    hardware::{HardwareService, MemoryInfo},
    models::ImagePreflight,
};

const DOCUMENT: &[u8] = include_bytes!("../../../catalog/image.json");
const SIGNATURE: &str = include_str!("../../../catalog/image.sig");
const PUBLIC_KEY: [u8; 32] = [
    0x14, 0xf3, 0xc9, 0xdf, 0x88, 0xf6, 0x70, 0x00, 0x81, 0x77, 0x1b, 0x37, 0xff, 0x98, 0x81, 0xb6,
    0x6e, 0x19, 0xef, 0x94, 0x84, 0xd8, 0xc4, 0x72, 0xd5, 0x78, 0x2d, 0xf9, 0xaf, 0x07, 0xef, 0x5f,
];
pub(crate) const ID: &str = "sd15-ema-fp16";
const SIDE: u32 = 512;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Entry {
    schema_version: u32,
    catalog_version: u32,
    created_at: chrono::DateTime<chrono::Utc>,
    key_id: String,
    pub(super) id: String,
    name: String,
    family: String,
    task: String,
    format: String,
    precision: String,
    license: String,
    license_url: String,
    pub(super) file_name: String,
    pub(super) url: String,
    pub(super) size_bytes: u64,
    pub(super) sha256: String,
    pub(super) tensor_count: u32,
    pub(super) expanded_bytes: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    entry: Entry,
    side: u32,
    estimate: Option<ImagePreflight>,
}

impl Entry {
    fn valid(&self) -> bool {
        let Some((revision, file)) = self
            .url
            .strip_prefix("https://huggingface.co/Comfy-Org/stable-diffusion-1.5/resolve/")
            .and_then(|s| s.split_once('/'))
        else {
            return false;
        };
        self.schema_version == 1
            && self.catalog_version == 1
            && self.key_id == "image-dev-1"
            && self.id == ID
            && self.name == "Stable Diffusion 1.5"
            && self.task == "text-to-image"
            && self.family == "SD 1.x"
            && self.format == "safetensors"
            && self.precision == "FP16"
            && self.license == "CreativeML Open RAIL-M"
            && self.license_url == "https://huggingface.co/spaces/CompVis/stable-diffusion-license"
            && self.file_name == "v1-5-pruned-emaonly-fp16.safetensors"
            && file == self.file_name
            && hex(revision, 40)
            && hex(&self.sha256, 64)
            && self.size_bytes == 2_132_696_762
            && self.tensor_count == 1_145
            && self.expanded_bytes == 4_264_989_544
    }

    fn snapshot(self, memory: &MemoryInfo) -> Snapshot {
        // Missing telemetry leaves offline metadata and local imports available.
        let estimate = ImagePreflight::estimate(
            &self.family,
            self.size_bytes,
            self.expanded_bytes,
            (SIDE, SIDE),
            true, // Supply both CPU and Vulkan previews without probing a device.
            memory,
        )
        .ok();
        Snapshot {
            entry: self,
            side: SIDE,
            estimate,
        }
    }
}

pub(super) fn bundled() -> AppResult<Entry> {
    let entry: Entry = signed_document(DOCUMENT, SIGNATURE, &PUBLIC_KEY)?;
    entry.valid().then_some(entry).ok_or_else(invalid)
}

pub fn snapshot() -> AppResult<Snapshot> {
    Ok(bundled()?.snapshot(&HardwareService::live_memory()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authenticates_image_metadata_independently_of_the_chat_catalog() {
        let entry = bundled().unwrap();
        assert_eq!(entry.id, ID);
        assert_eq!(
            entry.sha256,
            "e9476a13728cd75d8279f6ec8bad753a66a1957ca375a1464dc63b37db6e3916"
        );
        let mut changed = DOCUMENT.to_vec();
        changed.push(b' ');
        assert!(signed_document::<Entry>(&changed, SIGNATURE, &PUBLIC_KEY).is_err());
        assert!(signed_document::<Entry>(DOCUMENT, SIGNATURE, &super::super::PUBLIC_KEY).is_err());
        assert!(super::super::verify(DOCUMENT, SIGNATURE).is_err());
    }

    #[test]
    fn rejects_changed_sources_formats_and_memory_metadata() {
        let mut entry = bundled().unwrap();
        let original = entry.url.clone();
        for bad in [
            original.replace("huggingface.co", "huggingface.co.example.org"),
            original.replace("/resolve/", "/resolve/main/"),
            format!("{original}?other"),
            original.replace("safetensors", "ckpt"),
        ] {
            entry.url = bad;
            assert!(!entry.valid());
        }
        entry.url = original;
        entry.expanded_bytes = 1;
        assert!(!entry.valid());
        let mut entry = bundled().unwrap();
        entry.file_name = "../outside.safetensors".into();
        assert!(!entry.valid());
    }

    #[test]
    fn preview_uses_image_admission_policy_without_requiring_a_file_or_driver() {
        let gib = 1 << 30;
        let memory = MemoryInfo {
            total_bytes: 32 * gib,
            available_bytes: 8 * gib,
        };
        let preview = bundled().unwrap().snapshot(&memory);
        assert_eq!(preview.side, 512);
        let report = preview.estimate.unwrap();
        assert_eq!(
            report.estimated_ram_bytes,
            2_132_696_762 + 4_264_989_544 + 2 * gib
        );
        let json = serde_json::to_value(report).unwrap();
        assert_eq!(json["fit"], "not_recommended");
        assert_eq!(
            json["smallerSize"],
            serde_json::json!({
                "width": 256, "height": 256,
                "estimatedRamBytes": 2_132_696_762 + 4_264_989_544 + gib + gib / 4,
            })
        );
        let tight = MemoryInfo {
            total_bytes: 16 * gib,
            available_bytes: 2_132_696_762 + 4_264_989_544 + 3 * gib + 448 * 448 * 4096,
        };
        let next = serde_json::to_value(bundled().unwrap().snapshot(&tight)).unwrap();
        assert_eq!(next["estimate"]["smallerSize"]["width"], 448);
        assert_eq!(next["estimate"]["smallerSize"]["height"], 448);
        assert_eq!(
            json["vramEstimate"]["storedTotalBytes"],
            2_132_696_762 + 2 * gib
        );
        assert_eq!(
            json["vramEstimate"]["fp32TotalBytes"],
            4_264_989_544 + 2 * gib
        );
        assert_eq!(json["vramEstimate"]["reserveBytes"], gib);
        let unknown = MemoryInfo {
            total_bytes: 0,
            available_bytes: 0,
        };
        assert!(bundled().unwrap().snapshot(&unknown).estimate.is_none());
    }
}
