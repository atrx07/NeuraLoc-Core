use serde::{Deserialize, Serialize};

use super::{fit::cpu_reserve, image::Inspection, types::FitConfidence};
use crate::{
    engine_packages::{ImageBackend, VulkanDevice},
    errors::{AppError, AppResult},
    hardware::MemoryInfo,
    scheduler::resource_policy::{FitLabel, ResourceEstimate, ResourcePolicy},
};

const GIB: u64 = 1 << 30;
const MIN_SIDE: u32 = 256;
const MAX_SIDE: u32 = 1024;
const SIDE_STEP: u32 = 64;
pub(crate) const IMAGE_VRAM_RESERVE_GIB: u64 = 1;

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

// Two full-placement scenarios, not upper or lower bounds on driver allocations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImageVramEstimate {
    stored_total_bytes: u64,
    fp32_total_bytes: u64,
    reserve_bytes: u64,
}

impl ImageVramEstimate {
    pub(crate) fn valid_for(self, ram: u64) -> bool {
        // Each scenario leaves out one weight copy. Their sum includes the
        // buffers twice. Check saved values before exposing them to JavaScript.
        (1..(1_u64 << 53)).contains(&ram)
            && self.stored_total_bytes < ram
            && self.fp32_total_bytes < ram
            && self.stored_total_bytes + self.fp32_total_bytes > ram
            && self.reserve_bytes == GIB
    }
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct SizeEstimate {
    width: u32,
    height: u32,
    estimated_ram_bytes: u64,
}

impl SizeEstimate {
    // Prefer the original aspect ratio, then the nearest ratio at the largest
    // area. Compare relative errors as fractions so portrait and landscape
    // requests give transposed answers. Each side is at most MAX_SIDE.
    fn preferred_to(&self, other: &Self, width: u32, height: u32) -> bool {
        let error = |size: &Self| {
            let a = u64::from(size.width) * u64::from(height);
            let b = u64::from(size.height) * u64::from(width);
            (a.abs_diff(b), a.max(b))
        };
        let (a, b) = error(self);
        let (c, d) = error(other);
        match (a * d).cmp(&(c * b)) {
            std::cmp::Ordering::Equal => self.width * self.height > other.width * other.height,
            order => order.is_lt(),
        }
    }
}

// Called only for an over-budget request. When nothing fits, return the
// smallest supported size so the UI can explain the remaining shortfall.
fn smaller_size(
    width: u32,
    height: u32,
    fixed_bytes: u64,
    bytes_per_pixel: u64,
    usable_bytes: u64,
) -> Option<SizeEstimate> {
    if (width, height) == (MIN_SIDE, MIN_SIDE) {
        return None;
    }
    // All candidates are bounded by the already checked original dimensions.
    let estimate = |w: u32, h: u32| SizeEstimate {
        width: w,
        height: h,
        estimated_ram_bytes: fixed_bytes + u64::from(w) * u64::from(h) * bytes_per_pixel,
    };
    let mut best = estimate(MIN_SIDE, MIN_SIDE);
    if best.estimated_ram_bytes <= usable_bytes {
        for w in (MIN_SIDE..=width).step_by(SIDE_STEP as usize) {
            for h in (MIN_SIDE..=height).step_by(SIDE_STEP as usize) {
                let candidate = estimate(w, h);
                if candidate.estimated_ram_bytes > usable_bytes {
                    break;
                }
                if candidate.preferred_to(&best, width, height) {
                    best = candidate;
                }
            }
        }
    }
    Some(best)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum ImageFamily {
    #[serde(rename = "SD 1.x")]
    Sd1,
    #[serde(rename = "SDXL base")]
    SdxlBase,
}

// Capture the admission sample and its breakdown together. Historical estimates
// must remain interpretable even if the planning coefficients change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImageRamPlan {
    family: ImageFamily,
    weight_bytes: u64,
    activation_bytes: u64,
    workspace_bytes: u64,
    reserved_ram_bytes: u64,
    available_ram_bytes: u64,
    usable_ram_bytes: u64,
}

impl ImageRamPlan {
    pub(crate) fn valid_at_launch(self, estimated: u64, vram: Option<ImageVramEstimate>) -> bool {
        // Only admitted jobs have launch records. Validate sums against their
        // stored totals, without rerunning the current estimator on old rows.
        let usable = self
            .available_ram_bytes
            .checked_sub(self.reserved_ram_bytes);
        let costs = [
            self.weight_bytes,
            self.activation_bytes,
            self.workspace_bytes,
        ];
        self.available_ram_bytes < 1 << 53
            && self.reserved_ram_bytes > 0
            && usable == Some(self.usable_ram_bytes)
            && estimated <= self.usable_ram_bytes
            && costs.iter().all(|bytes| (1..estimated).contains(bytes))
            && costs.iter().sum::<u64>() == estimated
            && vram.is_none_or(|gpu| {
                gpu.stored_total_bytes.checked_add(gpu.fp32_total_bytes)
                    == Some(estimated + self.activation_bytes + self.workspace_bytes)
            })
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImagePreflight {
    pub(super) fit: FitLabel,
    confidence: FitConfidence,
    #[serde(flatten)]
    pub(crate) ram: ImageRamPlan,
    pub(crate) estimated_ram_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    smaller_size: Option<SizeEstimate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) vram_estimate: Option<ImageVramEstimate>,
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

fn validate_dimensions(width: u32, height: u32) -> AppResult<()> {
    if [width, height]
        .iter()
        .any(|&n| !(MIN_SIDE..=MAX_SIDE).contains(&n) || n % SIDE_STEP != 0)
    {
        return Err(AppError::InvalidSetting(
            "Use dimensions from 256 to 1,024 pixels in multiples of 64.".into(),
        ));
    }
    Ok(())
}

pub(crate) fn validate_parameters(
    width: u32,
    height: u32,
    steps: u32,
    cfg_scale: f64,
    seed: Option<u32>,
) -> AppResult<()> {
    validate_dimensions(width, height)?;
    let invalid = |s: &str| AppError::InvalidSetting(s.into());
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
            (self.width, self.height),
            self.vulkan_device.is_some(),
            memory,
        )
    }
}

impl ImagePreflight {
    pub(crate) fn estimate(
        family: &str,
        size: u64,
        expanded: u64,
        (width, height): (u32, u32),
        include_vulkan: bool,
        memory: &MemoryInfo,
    ) -> AppResult<Self> {
        validate_dimensions(width, height)?;
        if memory.total_bytes == 0 || memory.available_bytes > memory.total_bytes {
            return Err(AppError::Probe(
                "Current RAM is unknown. Retry the memory check.".into(),
            ));
        }
        // Provisional allowances for one image, shared by both planning scenarios.
        let (family, bytes_per_pixel, workspace_bytes) = match family {
            "SD 1.x" => (ImageFamily::Sd1, 4096, GIB),
            "SDXL base" => (ImageFamily::SdxlBase, 6144, 2 * GIB),
            _ => {
                return Err(AppError::InvalidImage(
                    "Unsupported checkpoint family.".into(),
                ))
            }
        };
        let pixels = u64::from(width) * u64::from(height);
        let activation_bytes = pixels
            .checked_mul(bytes_per_pixel)
            .ok_or_else(|| AppError::InvalidImage("Activation estimate overflow.".into()))?;
        let buffers = activation_bytes
            .checked_add(workspace_bytes)
            .ok_or_else(|| AppError::InvalidImage("Workspace estimate overflow.".into()))?;
        let weight_bytes = size
            .checked_add(expanded)
            .ok_or_else(|| AppError::InvalidImage("Weight estimate overflow.".into()))?;
        let estimated_ram_bytes = weight_bytes
            .checked_add(buffers)
            .filter(|&n| n < (1u64 << 53))
            .ok_or_else(|| {
                AppError::InvalidImage("Checkpoint exceeds the supported memory range.".into())
            })?;
        // RAM plans for both copies. Each VRAM scenario includes only one copy
        // plus the same buffers, so both sums are bounded by the checked RAM total.
        // Placement and conversion are runtime decisions. Only RAM gates launch.
        let vram_estimate = include_vulkan.then_some(ImageVramEstimate {
            stored_total_bytes: size + buffers,
            fp32_total_bytes: expanded + buffers,
            reserve_bytes: IMAGE_VRAM_RESERVE_GIB * GIB,
        });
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
        let usable_ram_bytes = memory.available_bytes.saturating_sub(reserved_ram_bytes);
        let smaller_size = if fit == FitLabel::NotRecommended {
            smaller_size(
                width,
                height,
                estimated_ram_bytes - activation_bytes,
                bytes_per_pixel,
                usable_ram_bytes,
            )
        } else {
            None
        };
        Ok(ImagePreflight {
            fit,
            confidence: FitConfidence::Low,
            ram: ImageRamPlan {
                family,
                weight_bytes,
                activation_bytes,
                workspace_bytes,
                reserved_ram_bytes,
                available_ram_bytes: memory.available_bytes,
                usable_ram_bytes,
            },
            estimated_ram_bytes,
            smaller_size,
            vram_estimate,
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
            (
                "vulkanDevice",
                json!({"index":0,"name":"GPU","vram":{"freeBytes":1}}),
            ),
            ("vramEstimate", json!({"storedTotalBytes":1})),
            ("ramAtLaunch", json!({"availableRamBytes":1})),
            (
                "smallerSize",
                json!({"width":256,"height":256,"estimatedRamBytes":1}),
            ),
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
    fn smaller_square_includes_the_reserve_and_matches_a_fresh_check() {
        let mut memory = MemoryInfo {
            total_bytes: 16 * GIB,
            available_bytes: 10 * GIB,
        };
        let check = |side, sample: &MemoryInfo| {
            ImagePreflight::estimate("SD 1.x", 2 * GIB, 4 * GIB, (side, side), false, sample)
                .unwrap()
        };
        let report = check(512, &memory);
        assert_eq!(report.fit, FitLabel::Tight);
        assert!(serde_json::to_value(report)
            .unwrap()
            .get("smallerSize")
            .is_none());
        memory.available_bytes -= 1;
        let too_large = check(512, &memory);
        assert_eq!(too_large.fit, FitLabel::NotRecommended);
        let option = too_large.smaller_size.unwrap();
        assert_eq!((option.width, option.height), (448, 448));
        let smaller = check(448, &memory);
        assert_eq!(option.estimated_ram_bytes, smaller.estimated_ram_bytes);
        assert_ne!(smaller.fit, FitLabel::NotRecommended);
        // A later reading can still block this size.
        memory.available_bytes = smaller.estimated_ram_bytes + smaller.ram.reserved_ram_bytes - 1;
        assert_eq!(check(448, &memory).fit, FitLabel::NotRecommended);
        memory.available_bytes += 1;
        assert_eq!(check(512, &memory).smaller_size, Some(option));
    }

    #[test]
    fn closest_shape_is_symmetric_and_never_enlarges_either_side() {
        let shape = |width, height, area| {
            let choice = smaller_size(width, height, 0, 1, area).unwrap();
            (choice.width, choice.height)
        };
        assert_eq!(shape(1024, 768, 768 * 576), (768, 576));
        assert_eq!(shape(768, 1024, 768 * 576), (576, 768));
        // No exact 10:7 option exists on this grid below 640 × 448.
        assert_eq!(shape(640, 448, 448 * 320), (448, 320));
        assert_eq!(shape(448, 640, 448 * 320), (320, 448));
        assert_eq!(shape(256, 1024, 256 * 512), (256, 512));
    }

    #[test]
    fn no_size_fits_reports_the_minimum_once_even_below_reserve() {
        let memory = MemoryInfo {
            total_bytes: 16 * GIB,
            available_bytes: GIB,
        };
        let check = |side| {
            ImagePreflight::estimate("SDXL base", 2 * GIB, 4 * GIB, (side, side), true, &memory)
                .unwrap()
        };
        let report = check(1024);
        assert_eq!(report.ram.usable_ram_bytes, 0);
        let minimum = check(256);
        assert_eq!(minimum.fit, FitLabel::NotRecommended);
        assert!(minimum.smaller_size.is_none());
        assert_eq!(minimum.estimated_ram_bytes, 8 * GIB + 384 * (1 << 20));
        assert_eq!(
            serde_json::to_value(report).unwrap()["smallerSize"],
            json!({
                "width": 256, "height": 256, "estimatedRamBytes": minimum.estimated_ram_bytes,
            })
        );
    }

    #[test]
    fn every_sdxl_suggestion_is_valid_on_both_routes_and_rechecks_with_the_same_cost() {
        let memory = MemoryInfo {
            total_bytes: 32 * GIB,
            available_bytes: 19 * GIB,
        };
        for width in (MIN_SIDE..=MAX_SIDE).step_by(SIDE_STEP as usize) {
            for height in (MIN_SIDE..=MAX_SIDE).step_by(SIDE_STEP as usize) {
                let check = |w, h, gpu| {
                    ImagePreflight::estimate("SDXL base", 4 * GIB, 8 * GIB, (w, h), gpu, &memory)
                        .unwrap()
                };
                let report = check(width, height, true);
                assert_eq!(
                    report.smaller_size,
                    check(width, height, false).smaller_size
                );
                if report.fit != FitLabel::NotRecommended {
                    assert!(report.smaller_size.is_none());
                    continue;
                }
                let candidate = report.smaller_size.unwrap();
                let (w, h) = (candidate.width, candidate.height);
                assert!(w <= width && h <= height && w * h < width * height);
                let next = check(w, h, true);
                assert_ne!(next.fit, FitLabel::NotRecommended);
                assert_eq!(candidate.estimated_ram_bytes, next.estimated_ram_bytes);
                assert!(
                    next.vram_estimate.unwrap().stored_total_bytes
                        < report.vram_estimate.unwrap().stored_total_bytes
                );
            }
        }
    }

    #[test]
    fn vulkan_scenarios_keep_the_ram_gate_and_reserve_separate() {
        let mut request: ImageRequest = serde_json::from_value(input()).unwrap();
        let model = Inspection {
            family: "SD 1.x",
            tensor_count: 4,
            expanded_bytes: 4 * GIB,
        };
        let memory = MemoryInfo {
            total_bytes: 16 * GIB,
            available_bytes: 10 * GIB - 1,
        };
        let cpu = request.estimate(&model, 2 * GIB, &memory).unwrap();
        assert!(serde_json::to_value(&cpu)
            .unwrap()
            .get("vramEstimate")
            .is_none());
        request.vulkan_device = Some(VulkanDevice {
            index: 1,
            name: "Fixture".into(),
        });
        let gpu = request.estimate(&model, 2 * GIB, &memory).unwrap();
        assert_eq!(gpu.fit, FitLabel::NotRecommended);
        assert_eq!(cpu.fit, gpu.fit);
        assert_eq!(cpu.estimated_ram_bytes, gpu.estimated_ram_bytes);
        assert_eq!(
            serde_json::to_value(&gpu).unwrap()["vramEstimate"],
            json!({
                "storedTotalBytes": 4 * GIB, "fp32TotalBytes": 6 * GIB, "reserveBytes": GIB,
            })
        );
        assert_eq!(gpu.ram.reserved_ram_bytes, 2 * GIB);
    }

    #[test]
    fn vulkan_scenarios_use_the_requested_area_and_family_without_assuming_weight_order() {
        let mut request: ImageRequest = serde_json::from_value(input()).unwrap();
        request.vulkan_device = Some(VulkanDevice {
            index: 0,
            name: "Fixture".into(),
        });
        let model = Inspection {
            family: "SDXL base",
            tensor_count: 5,
            expanded_bytes: 3 * GIB,
        };
        let memory = MemoryInfo {
            total_bytes: 32 * GIB,
            available_bytes: 28 * GIB,
        };
        let estimate = |r: &ImageRequest| {
            r.estimate(&model, 4 * GIB, &memory)
                .unwrap()
                .vram_estimate
                .unwrap()
        };
        let square = estimate(&request);
        assert_eq!(square.stored_total_bytes, 7 * GIB + GIB / 2);
        assert_eq!(square.fp32_total_bytes, 6 * GIB + GIB / 2);
        request.width = 1024;
        let wide = estimate(&request);
        assert_eq!(wide.stored_total_bytes, 9 * GIB);
        assert_eq!(wide.fp32_total_bytes, 8 * GIB);
        request.width = u32::MAX;
        request.height = u32::MAX;
        assert!(request.estimate(&model, GIB, &memory).is_err());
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
        assert_eq!(wide.ram.activation_bytes, 2 * report.ram.activation_bytes);
        assert_eq!(wide.ram.reserved_ram_bytes, 4 * GIB);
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
