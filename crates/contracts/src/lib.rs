//! Stable DTOs shared by every runtime host.
//!
//! This crate intentionally contains only transport-safe data and the small
//! read-only port used by host adapters. Domain and persistence behavior belong
//! to later PRs.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub mod listening;

pub const CONTRACT_VERSION: &str = "runtime.v1";
pub const SERVICE_NAME: &str = "renovel-runtime";

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum HostKind {
    Native,
    Web,
}

impl HostKind {
    pub const fn mode(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Web => "web",
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HealthResponse {
    pub status: String,
    pub service: String,
    pub contract_version: String,
    pub host: HostKind,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeResponse {
    pub contract_version: String,
    pub service: String,
    pub host: HostKind,
    pub mode: String,
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExportRequest {
    pub project_id: String,
    pub source_id: String,
    pub source_revision: i64,
    pub split_revision: i64,
    pub mode: String,
    pub chapter_ids: Vec<String>,
    pub include_short_candidates: bool,
    pub merged_txt: bool,
    #[serde(default)]
    pub merged_epub: bool,
    pub chapters_zip: bool,
    pub summary_markdown: bool,
    pub summary_json: bool,
    pub filename_stem: String,
    pub destination: String,
    pub conflict_policy: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExportFileResponse {
    pub filename: String,
    pub format: String,
    pub byte_len: usize,
    pub sha256: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PipelineRunResponse {
    pub id: String,
    pub project_id: String,
    pub generation: i64,
    pub status: String,
    pub snapshot_id: Option<String>,
    pub snapshot_hash: String,
    pub snapshot_json: String,
    pub idempotency_key: String,
    pub stop_requested: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub revision: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PipelineEventResponse {
    pub run_id: String,
    pub sequence: i64,
    pub event_type: String,
    pub payload_json: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SummaryRunResponse {
    pub id: String,
    pub project_id: String,
    pub source_id: String,
    pub source_revision: i64,
    pub split_revision: i64,
    pub source_hash: String,
    pub snapshot_hash: String,
    pub snapshot_json: String,
    pub status: String,
    pub idempotency_key: String,
    pub stop_requested: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub revision: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SummaryChapterResponse {
    pub id: String,
    pub run_id: String,
    pub chapter_id: String,
    pub chapter_order: i64,
    pub source_hash: String,
    pub snapshot_hash: String,
    pub summary_status: String,
    pub identification_status: String,
    pub status: String,
    pub current_revision_id: Option<String>,
    pub error_kind: Option<String>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SceneHighlightResponse {
    pub start_byte: usize,
    pub end_byte: usize,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SceneCandidateResponse {
    pub id: String,
    pub chapter_id: String,
    pub source_hash: String,
    pub source_revision: i64,
    pub split_revision: i64,
    pub source: serde_json::Value,
    pub start_byte: Option<usize>,
    pub end_byte: Option<usize>,
    pub review_required: bool,
    pub decision: String,
    pub highlight: Option<SceneHighlightResponse>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApprovedSceneSetResponse {
    pub id: String,
    pub project_id: String,
    pub source_id: String,
    pub source_revision: i64,
    pub split_revision: i64,
    pub summary_run_id: String,
    pub source_hash: String,
    pub revision: i64,
    pub status: String,
    pub scenes: Vec<serde_json::Value>,
    pub reviewed: Vec<serde_json::Value>,
    pub category_rules: Vec<serde_json::Value>,
    pub summary_revision_ids: Vec<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RewriteCategoryRuleResponse {
    pub id: String,
    pub name: String,
    pub rule: String,
    pub enabled: bool,
    pub conflicts_with: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RewriteWindowResponse {
    pub window_id: String,
    pub chapter_id: String,
    pub start_byte: usize,
    pub end_byte: usize,
    pub category_ids: Vec<String>,
    pub category_rules: Vec<RewriteCategoryRuleResponse>,
    pub original_text: String,
    pub preceding_context: String,
    pub following_context: String,
    pub fixed_facts: BTreeMap<String, String>,
    pub target_delta: usize,
    pub weight: usize,
    pub estimated_input_tokens: usize,
    pub required_output_tokens: usize,
    pub expected_original_hash: String,
    pub input_hash: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RewritePlanResponse {
    pub plan_id: String,
    pub source_revision: i64,
    pub split_revision: i64,
    pub source_hash: String,
    pub target_delta: usize,
    pub total_target_delta: usize,
    pub input_hash: String,
    pub skipped: bool,
    pub skip_reason: Option<String>,
    pub fixed_facts: BTreeMap<String, String>,
    pub windows: Vec<RewriteWindowResponse>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RewriteWindowReplacementResponse {
    pub window_id: String,
    pub replacement: String,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum RewriteRetryKind {
    #[default]
    Initial,
    TechnicalFailure,
    QualityRepair,
    UserRegenerate,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RewritePublicationRequest {
    pub project_id: String,
    pub source_id: String,
    pub source_revision: i64,
    pub split_revision: i64,
    pub plan: RewritePlanResponse,
    pub chapters: Vec<serde_json::Value>,
    pub response_json: String,
    #[serde(default)]
    pub cancelled: bool,
    #[serde(default)]
    pub generation: Option<u64>,
    #[serde(default)]
    pub response_id: Option<String>,
    #[serde(default)]
    pub retry_kind: RewriteRetryKind,
    #[serde(default)]
    pub quality_repair_round: u8,
    #[serde(default)]
    pub quality_tolerance: QualityToleranceResponse,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QualityToleranceResponse {
    #[serde(default = "default_tolerance_percent")]
    pub upper_percent: u8,
}

impl Default for QualityToleranceResponse {
    fn default() -> Self {
        Self {
            upper_percent: default_tolerance_percent(),
        }
    }
}

const fn default_tolerance_percent() -> u8 {
    30
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RewritePatchResponse {
    pub window_id: String,
    pub chapter_id: String,
    pub start_byte: usize,
    pub end_byte: usize,
    pub expected_original_hash: String,
    pub original_text: String,
    pub replacement: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RewritePatchSetResponse {
    pub plan_id: String,
    pub chapter_id: String,
    pub source_hash: String,
    pub original_hash: String,
    pub result_hash: String,
    pub quality_status: String,
    pub patches: Vec<RewritePatchResponse>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RewriteQualityResponse {
    pub metric_version: String,
    pub original_count: usize,
    pub result_count: usize,
    pub actual_delta: i64,
    pub target_delta: usize,
    pub lower_bound: usize,
    pub upper_bound: usize,
    pub status: String,
    pub export_allowed: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RewriteChapterQualityResponse {
    pub chapter_id: String,
    pub evaluation: RewriteQualityResponse,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RewritePublicationResponse {
    pub response_hash: String,
    pub patch_sets: Vec<RewritePatchSetResponse>,
    pub revisions: Vec<serde_json::Value>,
    pub quality: Vec<RewriteChapterQualityResponse>,
    pub skipped: bool,
}

pub trait RuntimePort {
    fn health(&self) -> HealthResponse;
    fn runtime(&self) -> RuntimeResponse;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_serialization_is_stable() {
        let response = HealthResponse {
            status: "ok".to_owned(),
            service: SERVICE_NAME.to_owned(),
            contract_version: CONTRACT_VERSION.to_owned(),
            host: HostKind::Web,
        };

        let value = serde_json::to_value(response).expect("health DTO serializes");
        assert_eq!(value["status"], "ok");
        assert_eq!(value["contractVersion"], CONTRACT_VERSION);
        assert_eq!(value["host"], "web");
    }

    #[test]
    fn runtime_serialization_keeps_capabilities_explicit() {
        let response = RuntimeResponse {
            contract_version: CONTRACT_VERSION.to_owned(),
            service: SERVICE_NAME.to_owned(),
            host: HostKind::Native,
            mode: "native".to_owned(),
            capabilities: vec!["runtime.health".to_owned(), "runtime.info".to_owned()],
        };

        let value = serde_json::to_value(response).expect("runtime DTO serializes");
        assert_eq!(value["capabilities"][0], "runtime.health");
        assert!(value.get("businessData").is_none());
    }

    #[test]
    fn rewrite_quality_tolerance_defaults_to_thirty_percent_shortfall() {
        let value = serde_json::to_value(QualityToleranceResponse::default())
            .expect("quality tolerance serializes");
        assert_eq!(value["upperPercent"], 30);
        let decoded: QualityToleranceResponse =
            serde_json::from_value(serde_json::json!({})).expect("default tolerance decodes");
        assert_eq!(decoded.upper_percent, 30);
    }
}
