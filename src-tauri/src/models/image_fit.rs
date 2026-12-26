use serde::{Deserialize, Serialize};

use super::{fit::cpu_reserve, image::Inspection, types::FitConfidence};
use crate::{
    engine_packages::{ImageBackend, VulkanDevice},
    errors::{AppError, AppResult},
    hardware::MemoryInfo,
    scheduler::resource_policy::{FitLabel, ResourceEstimate, ResourcePolicy},
};

const GIB: u64 = 1 << 30;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImageRequest {
    pub model_id: String,
    pub vulkan_device: Option<VulkanDevice>,
    pub prompt: String,
    pub negative_prompt: String,
    pub width: u32,
    pub height: u32,
    pub steps: u32,
    pub cfg_scale: f64,
    pub seed: Option<u32>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImagePreflight {
    pub(super) fit: FitLabel,
    confidence: FitConfidence,
    weight_bytes: u64,
    activation_bytes: u64,
    workspace_bytes: u64,
    pub(crate) estimated_ram_bytes: u64,
    reserved_ram_bytes: u64,
    available_ram_bytes: u64,
    usable_ram_bytes: u64,
}

impl ImageRequest {
    pub(crate) fn backend(&self) -> ImageBackend {
        if self.vulkan_device.is_some() {
            ImageBackend::Vulkan
        } else {
            ImageBackend::Cpu
        }
    }

    pub(crate) fn validate(&self) -> AppResult<()> {
        let invalid = |s: &str| AppError::InvalidSetting(s.into());
        if self.model_id.len() != 36 || uuid::Uuid::parse_str(&self.model_id).is_err() {
            return Err(invalid("Select an indexed image checkpoint."));
        }
        if self
            .vulkan_device
            .as_ref()
            .is_some_and(|device| !VulkanDevice::valid_name(&device.name))
        {
            return Err(invalid("Choose a detected Vulkan device."));
        }
        if self.prompt.trim().is_empty() {
            return Err(invalid("Enter a prompt."));
        }
        for text in [&self.prompt, &self.negative_prompt] {
            if text.len() > 4096
                || text
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
            {
                return Err(invalid("Each prompt must be at most 4,096 UTF-8 bytes without unsupported control characters."));
            }
        }
        validate_parameters(
            self.width,
            self.height,
            self.steps,
            self.cfg_scale,
            self.seed,
        )
    }
}

pub(crate) fn validate_parameters(
    width: u32,
    height: u32,
    steps: u32,
    cfg_scale: f64,
    seed: Option<u32>,
) -> AppResult<()> {
    let invalid = |s: &str| AppError::InvalidSetting(s.into());
    if [width, height]
        .iter()
        .any(|&n| !(256..=1024).contains(&n) || n % 64 != 0)
    {
        return Err(invalid(
            "Use dimensions from 256 to 1,024 pixels in multiples of 64.",
        ));
    }
    if !(1..=50).contains(&steps) || !(1.0..=20.0).contains(&cfg_scale) {
        return Err(invalid("Use 1-50 steps and a guidance scale from 1 to 20."));
    }
    if seed.is_some_and(|n| n > i32::MAX as u32) {
        return Err(invalid(
            "Use a seed from 0 to 2147483647 or leave it blank.",
        ));
    }
    Ok(())
}

impl ImageRequest {
    pub(super) fn estimate(
        &self,
        model: &Inspection,
        size: u64,
        memory: &MemoryInfo,
    ) -> AppResult<ImagePreflight> {
        ImagePreflight::estimate(
            model.family,
            size,
            model.expanded_bytes,
            self.width,
            self.height,
            memory,
        )
    }
}

impl ImagePreflight {
    pub(crate) fn estimate(
        family: &str,
        size: u64,
        expanded: u64,
        width: u32,
        height: u32,
        memory: &MemoryInfo,
    ) -> AppResult<Self> {
        if memory.total_bytes == 0 || memory.available_bytes > memory.total_bytes {
            return Err(AppError::Probe(
                "Current RAM is unknown. Retry the memory check.".into(),
            ));
        }
        // Provisional CPU allowances for one image, not measured engine peaks.
        let (bytes_per_pixel, workspace_bytes) = match family {
            "SD 1.x" => (4096, GIB),
            "SDXL base" => (6144, 2 * GIB),
            _ => {
                return Err(AppError::InvalidImage(
                    "Unsupported checkpoint family.".into(),
                ))
            }
        };
        let activation_bytes = u64::from(width) * u64::from(height) * bytes_per_pixel;
        let weight_bytes = size
            .checked_add(expanded)
            .ok_or_else(|| AppError::InvalidImage("Weight estimate overflow.".into()))?;
        let estimated_ram_bytes = weight_bytes
            .checked_add(activation_bytes + workspace_bytes)
            .filter(|&n| n < (1u64 << 53))
            .ok_or_else(|| {
                AppError::InvalidImage("Checkpoint exceeds the supported memory range.".into())
            })?;
        let reserved_ram_bytes = cpu_reserve(memory.total_bytes);
        let policy = ResourcePolicy {
            ram_reserve_bytes: reserved_ram_bytes,
            vram_reserve_bytes: 0,
        };
        let fit = policy.classify(
            ResourceEstimate {
                required_ram_bytes: estimated_ram_bytes,
                required_vram_bytes: 0,
            },
            memory.available_bytes,
            0,
        );
        Ok(ImagePreflight {
            fit,
            confidence: FitConfidence::Low,
            weight_bytes,
            activation_bytes,
            workspace_bytes,
            estimated_ram_bytes,
            reserved_ram_bytes,
            available_ram_bytes: memory.available_bytes,
            usable_ram_bytes: memory.available_bytes.saturating_sub(reserved_ram_bytes),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn input() -> serde_json::Value {
        json!({"modelId":uuid::Uuid::new_v4().to_string(),"prompt":"mountains","negativePrompt":"",
               "width":512,"height":512,"steps":20,"cfgScale":7,"seed":null})
    }

    #[test]
    fn rejects_invalid_or_extra_options_before_accessing_files() {
        for (field, bad) in [
            ("modelId", json!("../file")),
            ("width", json!(255)),
            ("width", json!(513)),
            ("height", json!(1088)),
            ("steps", json!(0)),
            ("steps", json!(51)),
            ("cfgScale", json!(0.9)),
            ("cfgScale", json!(20.1)),
            ("seed", json!(2147483648u64)),
            ("prompt", json!(" \n ")),
            ("negativePrompt", json!("bad\0text")),
            ("prompt", json!("\u{e9}".repeat(2049))),
            ("output", json!("C:/x.png")),
            ("batch", json!(2)),
            ("backend", json!("cuda")),
            (
                "vulkanDevice",
                json!({"index":0,"name":"GPU","backend":"cpu"}),
            ),
            ("vulkanDevice", json!({"index":256,"name":"GPU"})),
            ("vulkanDevice", json!({"index":0,"name":"GPU\n--model"})),
            ("vulkanDevice", json!({"index":0,"name":"x".repeat(257)})),
            ("vulkanDevice", json!({"index":0,"name":""})),
        ] {
            let mut value = input();
            value[field] = bad;
            if let Ok(request) = serde_json::from_value::<ImageRequest>(value) {
                assert!(request.validate().is_err(), "{field}");
            }
        }
    }

    #[test]
    fn scales_by_pixels_and_family_and_preserves_the_system_reserve() {
        let mut request: ImageRequest = serde_json::from_value(input()).unwrap();
        request.validate().unwrap();
        let mut model = Inspection {
            family: "SD 1.x",
            tensor_count: 4,
            expanded_bytes: 4 * GIB,
        };
        let mut memory = MemoryInfo {
            total_bytes: 16 * GIB,
            available_bytes: 10 * GIB,
        };
        let report = request.estimate(&model, 2 * GIB, &memory).unwrap();
        assert_eq!(report.estimated_ram_bytes, 8 * GIB);
        assert_eq!(report.fit, FitLabel::Tight);
        memory.available_bytes -= 1;
        assert_eq!(
            request.estimate(&model, 2 * GIB, &memory).unwrap().fit,
            FitLabel::NotRecommended
        );
        memory.total_bytes = 40 * GIB;
        request.width = 1024;
        let wide = request.estimate(&model, 2 * GIB, &memory).unwrap();
        assert_eq!(wide.activation_bytes, 2 * report.activation_bytes);
        assert_eq!(wide.reserved_ram_bytes, 4 * GIB);
        model.family = "SDXL base";
        assert!(
            request
                .estimate(&model, 2 * GIB, &memory)
                .unwrap()
                .estimated_ram_bytes
                > wide.estimated_ram_bytes
        );
        assert!(request.estimate(&model, u64::MAX, &memory).is_err());
        memory.total_bytes = 0;
        assert!(request.estimate(&model, 2 * GIB, &memory).is_err());
    }
}
