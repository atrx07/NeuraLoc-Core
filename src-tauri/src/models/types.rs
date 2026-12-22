use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::scheduler::resource_policy::FitLabel;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationState {
    MetadataPending,
    Ready,
    Invalid,
    Missing,
}

impl VerificationState {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::MetadataPending => "metadata_pending",
            Self::Ready => "ready",
            Self::Invalid => "invalid",
            Self::Missing => "missing",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "metadata_pending" => Some(Self::MetadataPending),
            "ready" => Some(Self::Ready),
            "invalid" => Some(Self::Invalid),
            "missing" => Some(Self::Missing),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GgufMetadata {
    pub version: u32,
    pub tensor_count: u64,
    pub metadata_count: u64,
    pub architecture: Option<String>,
    pub general_type: Option<String>,
    pub name: Option<String>,
    pub file_type: Option<u32>,
    pub quantization: Option<String>,
    pub parameter_count: Option<u64>,
    pub context_length: Option<u64>,
    pub embedding_length: Option<u64>,
    pub layer_count: Option<u64>,
    pub has_chat_template: bool,
    pub metadata_bytes: u64,
    pub metadata_preview: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    Unconfirmed,
    Vision,
    Projector,
    Adapter,
}

impl GgufMetadata {
    pub fn chat_role(&self) -> ChatRole {
        // Older records may only have general.type in their bounded preview.
        let kind = self.general_type.as_deref().or_else(|| {
            self.metadata_preview
                .get("general.type")
                .and_then(Value::as_str)
        });
        match kind {
            Some("mmproj") => return ChatRole::Projector,
            Some("adapter") => return ChatRole::Adapter,
            _ => {}
        }
        match self.architecture.as_deref() {
            Some("clip" | "mmproj") => ChatRole::Projector,
            Some("qwen2vl" | "qwen3vl" | "qwen3vlmoe") => ChatRole::Vision,
            _ => ChatRole::Unconfirmed,
        }
    }
}

impl ChatRole {
    pub fn load_block(self) -> Option<&'static str> {
        match self {
            Self::Projector => Some("This GGUF is a projector. Select its base language model."),
            Self::Adapter => Some("This GGUF is an adapter. Select its base language model."),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRecord {
    pub id: String,
    pub kind: String,
    pub display_name: String,
    pub family: Option<String>,
    pub format: String,
    pub path: String,
    pub size_bytes: u64,
    pub sha256: Option<String>,
    pub verification_state: VerificationState,
    pub verification_error: Option<String>,
    pub gguf_metadata: Option<GgufMetadata>,
    pub chat_role: ChatRole,
    pub last_cpu_load_ms: Option<u64>,
    pub modified_at_unix_ms: i64,
    pub imported_at: String,
    pub last_verified_at: Option<String>,
    #[serde(skip_serializing)]
    pub(crate) file_identity: Option<String>,
}

impl ModelRecord {
    pub fn cpu_context_size(&self) -> u32 {
        self.gguf_metadata
            .as_ref()
            .and_then(|metadata| metadata.context_length)
            .unwrap_or(4_096)
            .clamp(256, 4_096) as u32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FitConfidence {
    Medium,
    Low,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextFit {
    pub context_size: u32,
    pub estimated_ram_bytes: u64,
    pub fit: FitLabel,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFitEstimate {
    pub model_id: String,
    pub route: String,
    pub fit: FitLabel,
    pub confidence: FitConfidence,
    pub context_size: u32,
    pub estimated_ram_bytes: u64,
    pub available_ram_bytes: u64,
    pub reserved_ram_bytes: u64,
    pub weight_bytes: u64,
    pub kv_cache_bytes: u64,
    pub smaller_context: Option<ContextFit>,
    pub runtime_overhead_bytes: u64,
    pub headroom_bytes: u64,
    pub reason: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportModelRequest {
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportModelOutcome {
    pub model: ModelRecord,
    pub already_indexed: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelIdRequest {
    pub model_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScanModelFolderRequest {
    pub scan_id: String,
    pub path: String,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanPhase {
    Discovering,
    Importing,
    Complete,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelScanProgress {
    pub scan_id: String,
    pub phase: ScanPhase,
    pub current_path: Option<String>,
    pub discovered: usize,
    pub processed: usize,
    pub imported: usize,
    pub duplicates: usize,
    pub invalid: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelScanIssue {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelScanSummary {
    pub scan_id: String,
    pub discovered: usize,
    pub processed: usize,
    pub imported: usize,
    pub duplicates: usize,
    pub invalid: usize,
    pub cancelled: bool,
    pub issues: Vec<ModelScanIssue>,
}
