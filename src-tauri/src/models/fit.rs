use crate::{
    hardware::{HardwareSnapshot, MemoryInfo},
    scheduler::resource_policy::{FitLabel, ResourceEstimate, ResourcePolicy},
};

use super::types::{ContextFit, FitConfidence, GgufMetadata, ModelFitEstimate, ModelRecord};

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;
const MIN_RAM_RESERVE_BYTES: u64 = 2 * GIB;
const KV_BYTES_PER_EMBEDDING_PER_LAYER: u64 = 4;
const SMALLER_CONTEXT: u32 = 2_048;

pub(super) fn cpu_reserve(total_bytes: u64) -> u64 {
    (total_bytes / 10).max(MIN_RAM_RESERVE_BYTES)
}

// The pinned CPU route uses fp16 keys and values. Only use an explicit, uniform
// attention layout; hybrid and array-valued layouts need their own estimator.
fn kv_bytes_per_token(metadata: &GgufMetadata) -> Option<u64> {
    let arch = metadata.architecture.as_deref()?;
    if !matches!(arch, "qwen3" | "llama" | "qwen2") {
        return None;
    }
    let field = |name: &str| {
        metadata
            .metadata_preview
            .get(&format!("{arch}.{name}"))?
            .as_u64()
            .filter(|n| *n > 0)
    };
    let layers = field("block_count")?;
    let embedding = field("embedding_length")?;
    let heads = field("attention.head_count")?;
    let kv_heads = field("attention.head_count_kv")?;
    let key = field("attention.key_length")?;
    let value = field("attention.value_length")?;
    if metadata.layer_count != Some(layers)
        || metadata.embedding_length != Some(embedding)
        || kv_heads > heads
        || heads % kv_heads != 0
        || heads.checked_mul(key)? < embedding
        || heads.checked_mul(value)? < embedding
    {
        return None;
    }
    layers
        .checked_mul(kv_heads)?
        .checked_mul(key.checked_add(value)?)?
        .checked_mul(2)
}

fn cache_bytes(per_token: u64, context: u32) -> u64 {
    // Round up to avoid undercounting padded slots for non-aligned contexts.
    per_token.saturating_mul(u64::from(context).div_ceil(256) * 256)
}

pub(crate) fn estimate_cpu_fit(
    model: &ModelRecord,
    hardware: &HardwareSnapshot,
) -> ModelFitEstimate {
    cpu_fit(model, &hardware.memory)
}

pub(crate) fn smaller_context(model: &ModelRecord, failed_context: u32) -> Option<u32> {
    let width = kv_bytes_per_token(model.gguf_metadata.as_ref()?)?;
    (failed_context == model.cpu_context_size()
        && cache_bytes(width, SMALLER_CONTEXT) < cache_bytes(width, failed_context))
    .then_some(SMALLER_CONTEXT)
}

pub(crate) fn retry_context(model: &ModelRecord, memory: &MemoryInfo) -> Option<u32> {
    if memory.total_bytes == 0 || memory.available_bytes > memory.total_bytes {
        return None;
    }
    cpu_fit(model, memory)
        .smaller_context
        .filter(|candidate| candidate.fit != FitLabel::NotRecommended)
        .map(|candidate| candidate.context_size)
}

fn cpu_fit(model: &ModelRecord, memory: &MemoryInfo) -> ModelFitEstimate {
    let metadata = model.gguf_metadata.as_ref();
    let context_size = model.cpu_context_size();
    let explicit = metadata.and_then(kv_bytes_per_token);
    let full_width = metadata.and_then(|value| {
        let (layers, embedding) = value.layer_count.zip(value.embedding_length)?;
        (layers > 0 && embedding > 0).then(|| {
            layers
                .saturating_mul(embedding)
                .saturating_mul(KV_BYTES_PER_EMBEDDING_PER_LAYER)
        })
    });
    cpu_budget(
        &model.id,
        model.size_bytes,
        context_size,
        explicit,
        full_width,
        memory,
    )
}

pub(crate) fn cpu_budget(
    id: &str,
    size_bytes: u64,
    context_size: u32,
    explicit: Option<u64>,
    full_width: Option<u64>,
    memory: &MemoryInfo,
) -> ModelFitEstimate {
    let (kv_cache_bytes, confidence) = match explicit.or(full_width) {
        Some(bytes) => (cache_bytes(bytes, context_size), FitConfidence::Medium),
        None => ((size_bytes / 4).max(256 * MIB), FitConfidence::Low),
    };
    let runtime_overhead_bytes = (size_bytes / 10).max(512 * MIB);
    let fixed_bytes = size_bytes.saturating_add(runtime_overhead_bytes);
    let estimated_ram_bytes = fixed_bytes.saturating_add(kv_cache_bytes);
    let reserved_ram_bytes = cpu_reserve(memory.total_bytes);
    let policy = ResourcePolicy {
        ram_reserve_bytes: reserved_ram_bytes,
        vram_reserve_bytes: 0,
    };
    let classify = |required_ram_bytes| {
        policy.classify(
            ResourceEstimate {
                required_ram_bytes,
                required_vram_bytes: 0,
            },
            memory.available_bytes,
            0,
        )
    };
    let fit = classify(estimated_ram_bytes);
    let smaller_context = explicit
        .filter(|_| context_size > SMALLER_CONTEXT)
        .and_then(|bytes| {
            let reduced = fixed_bytes.checked_add(cache_bytes(bytes, SMALLER_CONTEXT))?;
            (reduced < estimated_ram_bytes).then(|| ContextFit {
                context_size: SMALLER_CONTEXT,
                estimated_ram_bytes: reduced,
                fit: classify(reduced),
            })
        });
    let usable_ram = memory.available_bytes.saturating_sub(reserved_ram_bytes);
    let headroom_bytes = usable_ram.saturating_sub(estimated_ram_bytes);
    let fit_reason = match fit {
        FitLabel::Excellent => "At least 30% estimated RAM headroom on the verified CPU route.",
        FitLabel::Good => "At least 15% estimated RAM headroom on the verified CPU route.",
        FitLabel::Tight => "Estimated to fit the CPU route with less than 15% RAM headroom.",
        FitLabel::NotRecommended => {
            "Estimated RAM exceeds current memory after the system safety reserve."
        }
    };
    let basis = if explicit.is_some() {
        "KV estimate uses GGUF attention heads and fp16 keys and values."
    } else if full_width.is_some() {
        "KV estimate uses full embedding width."
    } else {
        "KV estimate uses file size because model dimensions are incomplete."
    };
    let reason = format!("{fit_reason} {basis}");

    ModelFitEstimate {
        model_id: id.into(),
        route: "cpu".into(),
        fit,
        confidence,
        context_size,
        estimated_ram_bytes,
        available_ram_bytes: memory.available_bytes,
        reserved_ram_bytes,
        weight_bytes: size_bytes,
        kv_cache_bytes,
        smaller_context,
        runtime_overhead_bytes,
        headroom_bytes,
        reason,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use crate::{hardware::HardwareSnapshot, models::VerificationState};

    use super::*;

    fn model(metadata: Option<GgufMetadata>) -> ModelRecord {
        ModelRecord {
            id: "qwen-4b".into(),
            kind: "llm".into(),
            display_name: "Qwen3 4B".into(),
            family: Some("qwen3".into()),
            format: "gguf".into(),
            path: r"C:\models\qwen.gguf".into(),
            size_bytes: 2_300 * MIB,
            sha256: None,
            verification_state: VerificationState::Ready,
            verification_error: None,
            gguf_metadata: metadata,
            chat_role: crate::models::types::ChatRole::Unconfirmed,
            last_cpu_load_ms: None,
            modified_at_unix_ms: 1,
            imported_at: "2026-07-15T00:00:00Z".into(),
            last_verified_at: Some("2026-07-15T00:00:00Z".into()),
            file_identity: None,
        }
    }

    fn hardware(total_gib: u64, available_gib: u64) -> HardwareSnapshot {
        HardwareSnapshot {
            captured_at: "2026-07-15T00:00:00Z".into(),
            source: "test",
            cpu: crate::hardware::CpuInfo {
                name: "Test CPU".into(),
                physical_cores: Some(8),
                logical_cores: 16,
                utilization_percent: None,
            },
            memory: crate::hardware::MemoryInfo {
                total_bytes: total_gib * GIB,
                available_bytes: available_gib * GIB,
            },
            devices: Vec::new(),
            capabilities: Vec::new(),
            warnings: Vec::new(),
        }
    }

    fn qwen_metadata() -> GgufMetadata {
        GgufMetadata {
            version: 3,
            tensor_count: 1,
            metadata_count: 1,
            general_type: None,
            architecture: Some("qwen3".into()),
            name: Some("Qwen3 4B".into()),
            file_type: Some(15),
            quantization: Some("Q4_K_M".into()),
            parameter_count: Some(4_000_000_000),
            context_length: Some(40_960),
            embedding_length: Some(2_560),
            layer_count: Some(36),
            has_chat_template: true,
            metadata_bytes: 100,
            metadata_preview: BTreeMap::new(),
        }
    }

    #[test]
    fn memory_retry_requires_a_real_reduction_and_a_valid_live_budget() {
        let mut metadata = qwen_metadata();
        let plenty = hardware(16, 10).memory;
        assert_eq!(retry_context(&model(Some(metadata.clone())), &plenty), None);
        metadata.metadata_preview = attention_preview();
        let model = model(Some(metadata));
        assert_eq!(smaller_context(&model, 4096), Some(2048));
        assert_eq!(smaller_context(&model, 2048), None);
        assert_eq!(smaller_context(&model, 1024), None);
        assert_eq!(retry_context(&model, &plenty), Some(2048));
        for memory in [hardware(16, 4), hardware(0, 0), hardware(8, 10)] {
            assert_eq!(retry_context(&model, &memory.memory), None);
        }
    }

    #[test]
    fn grouped_attention_uses_explicit_key_and_value_widths_and_the_same_reserve() {
        let mut metadata = qwen_metadata();
        metadata.metadata_preview = attention_preview();
        let mut snapshot = hardware(16, 5);
        snapshot.memory.available_bytes = 2 * GIB + 3_200 * MIB;
        let estimate = estimate_cpu_fit(&model(Some(metadata.clone())), &snapshot);
        assert_eq!(estimate.kv_cache_bytes, 576 * MIB);
        assert_eq!(estimate.fit, FitLabel::NotRecommended);
        let reduced = estimate.smaller_context.unwrap();
        assert_eq!(reduced.context_size, 2_048);
        assert_eq!(reduced.estimated_ram_bytes, (2_300 + 512 + 288) * MIB);
        assert_eq!(reduced.fit, FitLabel::Tight);
        let low_ram = estimate_cpu_fit(&model(Some(metadata.clone())), &hardware(16, 4));
        assert_eq!(
            low_ram.smaller_context.unwrap().fit,
            FitLabel::NotRecommended
        );
        metadata.context_length = Some(2_048);
        let small = estimate_cpu_fit(&model(Some(metadata)), &snapshot);
        assert_eq!(small.estimated_ram_bytes, reduced.estimated_ram_bytes);
        assert!(small.smaller_context.is_none());
    }

    fn attention_preview() -> BTreeMap<String, serde_json::Value> {
        [
            ("block_count", 36),
            ("embedding_length", 2_560),
            ("attention.head_count", 32),
            ("attention.head_count_kv", 8),
            ("attention.key_length", 128),
            ("attention.value_length", 128),
        ]
        .into_iter()
        .map(|(field, value)| (format!("qwen3.{field}"), value.into()))
        .collect()
    }

    #[test]
    fn malformed_or_incomplete_attention_keeps_the_full_width_estimate() {
        for (key, value) in [
            ("head_count_kv", 0.into()),
            ("head_count_kv", 7.into()),
            ("head_count_kv", 64.into()),
            ("value_length", serde_json::Value::Null),
            ("key_length", u64::MAX.into()),
            ("head_count", serde_json::json!([32])),
        ] {
            let mut metadata = qwen_metadata();
            metadata.metadata_preview = attention_preview();
            metadata
                .metadata_preview
                .insert(format!("qwen3.attention.{key}"), value);
            let estimate = estimate_cpu_fit(&model(Some(metadata)), &hardware(32, 16));
            assert_eq!(estimate.kv_cache_bytes, 1_440 * MIB);
            assert!(estimate.smaller_context.is_none());
        }
    }

    #[test]
    fn pads_unaligned_slots_and_never_wraps_the_cache_estimate() {
        assert_eq!(cache_bytes(100, 2_049), 100 * 2_304);
        assert_eq!(cache_bytes(u64::MAX, 4_096), u64::MAX);
        let mut metadata = qwen_metadata();
        metadata.layer_count = Some(0);
        let estimate = estimate_cpu_fit(&model(Some(metadata)), &hardware(32, 16));
        assert_eq!(estimate.confidence, FitConfidence::Low);
        assert!(estimate.smaller_context.is_none());
    }

    #[test]
    fn estimates_a_conservative_cpu_fit_from_gguf_metadata() {
        let estimate = estimate_cpu_fit(&model(Some(qwen_metadata())), &hardware(32, 16));

        assert_eq!(estimate.fit, FitLabel::Excellent);
        assert_eq!(estimate.confidence, FitConfidence::Medium);
        assert_eq!(estimate.context_size, 4_096);
        assert!(estimate.kv_cache_bytes > GIB);
        assert!(estimate.estimated_ram_bytes > estimate.weight_bytes);
        assert!(estimate.headroom_bytes > 0);
    }

    #[test]
    fn rejects_a_model_that_exceeds_available_ram_after_reserve() {
        let estimate = estimate_cpu_fit(&model(Some(qwen_metadata())), &hardware(16, 5));

        assert_eq!(estimate.fit, FitLabel::NotRecommended);
        assert_eq!(estimate.headroom_bytes, 0);
    }

    #[test]
    fn labels_missing_shape_metadata_as_low_confidence() {
        let estimate = estimate_cpu_fit(&model(None), &hardware(32, 16));

        assert_eq!(estimate.confidence, FitConfidence::Low);
        assert!(estimate.kv_cache_bytes >= 256 * MIB);
    }
}
