//! Persistence-neutral domain records shared by native and web hosts.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod illustrations;
pub use illustrations::*;

pub type EntityId = uuid::Uuid;

pub const DEFAULT_AUTO_RETRY_COUNT: i64 = 3;

fn default_auto_retry_count() -> i64 {
    DEFAULT_AUTO_RETRY_COUNT
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: EntityId,
    pub name: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub id: EntityId,
    pub project_id: EntityId,
    pub current_revision: i64,
    pub current_split_revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRevision {
    pub id: EntityId,
    pub source_id: EntityId,
    pub project_id: EntityId,
    pub revision: i64,
    pub blob_hash: String,
    pub byte_len: i64,
    pub working_blob_hash: String,
    pub working_byte_len: i64,
    pub encoding: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceDependent {
    pub id: EntityId,
    pub source_id: EntityId,
    pub source_revision: i64,
    pub kind: String,
    pub input_hash: String,
    pub status: String,
    pub created_at: i64,
}

/// Immutable, source-bound chapter boundary snapshot.  A new split never
/// overwrites an earlier one; the source row only points at the latest
/// confirmed revision for convenient lookup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitRevision {
    pub id: EntityId,
    pub source_id: EntityId,
    pub source_revision: i64,
    pub revision: i64,
    pub input_hash: String,
    pub node_blob_hash: String,
    pub node_count: i64,
    pub chapter_count: i64,
    pub config_json: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Template {
    pub id: EntityId,
    pub name: String,
    pub current_revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateRevision {
    pub id: EntityId,
    pub template_id: EntityId,
    pub revision: i64,
    pub blob_hash: String,
    pub created_at: i64,
}

/// An immutable project-local copy of a template revision.
///
/// Projects keep this record so later edits to the global template library do
/// not change a run that has already frozen its configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateSnapshot {
    pub id: EntityId,
    pub project_id: EntityId,
    pub template_id: EntityId,
    pub template_revision: i64,
    pub blob_hash: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    pub id: EntityId,
    pub provider: String,
    pub model_id: String,
    pub display_name: String,
    pub config_json: String,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub id: EntityId,
    pub project_id: EntityId,
    pub status: String,
    pub config_json: String,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    pub id: EntityId,
    pub run_id: EntityId,
    pub stage: String,
    pub status: String,
    pub attempt: i64,
    pub idempotency_key: String,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultRecord {
    pub id: EntityId,
    pub job_id: EntityId,
    pub blob_hash: String,
    pub input_hash: String,
    pub status: String,
    pub revision: i64,
}

/// Last committed workbench stage for one source/split revision.
/// Execution status is recovered separately from the running workers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchCheckpoint {
    pub project_id: EntityId,
    pub source_id: EntityId,
    pub source_revision: i64,
    pub split_revision: i64,
    pub stage: i64,
    pub updated_at: i64,
}

/// Mutable project configuration is kept as an append-only revision stream.
/// The three JSON objects intentionally remain separate so the application can
/// invalidate only the derived records affected by one field group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSettings {
    pub id: EntityId,
    pub project_id: EntityId,
    pub revision: i64,
    pub base_json: String,
    pub ai_json: String,
    pub strategy_json: String,
    pub config_json: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSettingsRevision {
    pub id: EntityId,
    pub project_id: EntityId,
    pub revision: i64,
    pub base_json: String,
    pub ai_json: String,
    pub strategy_json: String,
    pub config_json: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectOperationLock {
    pub project_id: EntityId,
    pub lock_id: EntityId,
    pub kind: String,
    pub reason: String,
    pub affected_chapters: i64,
    pub acquired_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalConfig {
    pub revision: i64,
    pub provider_json: String,
    pub credential_refs_json: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DerivedInvalidation {
    pub id: EntityId,
    pub project_id: EntityId,
    pub kind: String,
    pub chapter_id: Option<String>,
    pub reason: String,
    pub settings_revision: i64,
    pub created_at: i64,
}

/// A persisted six-step project creation draft.  The draft only contains
/// references to immutable source/split/model/template revisions and the
/// values entered in the wizard, so refreshing the UI never changes global
/// configuration.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RewriteAllocationMode {
    #[default]
    Proportional,
    Model,
}

impl RewriteAllocationMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Proportional => "proportional",
            Self::Model => "model",
        }
    }

    const fn legacy_snapshot_default() -> Self {
        Self::Model
    }
}

fn default_legacy_rewrite_allocation_mode() -> RewriteAllocationMode {
    RewriteAllocationMode::legacy_snapshot_default()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectWizardDraft {
    pub id: EntityId,
    pub step: i64,
    pub project_name: String,
    #[serde(default)]
    pub parsed_title: Option<String>,
    #[serde(default)]
    pub parsed_author: Option<String>,
    #[serde(default)]
    pub detected_encoding: Option<String>,
    pub source_id: Option<EntityId>,
    pub source_revision: Option<i64>,
    pub split_revision: Option<i64>,
    /// Model used for the summary/scene-identification stage.  `None` keeps
    /// old drafts compatible; the wizard falls back to `model_id`.
    #[serde(default)]
    pub summary_model_id: Option<EntityId>,
    /// Model used for the final rewrite stage.  `None` keeps old drafts
    /// compatible; the wizard falls back to `model_id`.
    #[serde(default)]
    pub rewrite_model_id: Option<EntityId>,
    pub model_id: Option<EntityId>,
    /// Template used by the summary and scene-identification stages. `None`
    /// keeps old drafts compatible; the wizard falls back to the rewrite
    /// template (and then the legacy `template_id`).
    #[serde(default)]
    pub summary_template_id: Option<EntityId>,
    #[serde(default)]
    pub summary_template_revision: Option<i64>,
    /// Template used by the final rewrite stage. `None` keeps old drafts
    /// compatible and falls back to the legacy `template_id`.
    #[serde(default)]
    pub rewrite_template_id: Option<EntityId>,
    #[serde(default)]
    pub rewrite_template_revision: Option<i64>,
    pub template_id: Option<EntityId>,
    pub template_revision: Option<i64>,
    pub mode: String,
    #[serde(default = "default_auto_retry_count")]
    pub auto_retry_count: i64,
    pub concurrency: i64,
    pub target_characters: i64,
    #[serde(default = "default_min_scene_expansion_characters")]
    pub min_scene_expansion_characters: i64,
    #[serde(default)]
    pub max_scene_expansion_characters: i64,
    #[serde(default)]
    pub rewrite_allocation_mode: RewriteAllocationMode,
    pub idempotency_key: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub revision: i64,
}

/// Immutable project-local configuration captured by the creation transaction.
/// `config_json` contains the canonical copy of model parameters and wizard
/// settings; the referenced revisions remain available for audit/reopen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSnapshot {
    pub id: EntityId,
    pub project_id: EntityId,
    pub source_id: EntityId,
    pub source_revision: i64,
    pub split_revision: i64,
    pub model_id: EntityId,
    pub model_revision: i64,
    pub model_config_json: String,
    pub template_id: EntityId,
    pub template_revision: i64,
    pub template_snapshot_id: EntityId,
    pub mode: String,
    pub concurrency: i64,
    pub target_characters: i64,
    pub config_json: String,
    pub idempotency_key: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCreationRequest {
    pub project_name: String,
    pub source_id: EntityId,
    pub source_revision: i64,
    pub split_revision: i64,
    pub model_id: EntityId,
    pub template_id: EntityId,
    pub template_revision: i64,
    pub mode: String,
    pub concurrency: i64,
    pub target_characters: i64,
    pub config_json: String,
    pub idempotency_key: String,
}

/// Durable state for a write-oriented pipeline run.  The storage layer keeps
/// these values as strings so old callers can continue to use [`Run`]; this
/// record exposes the additional fencing and recovery metadata introduced by
/// the persistent scheduler.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineRun {
    pub id: EntityId,
    pub project_id: EntityId,
    pub generation: i64,
    pub status: String,
    pub snapshot_id: Option<EntityId>,
    pub snapshot_hash: String,
    pub snapshot_json: String,
    pub idempotency_key: String,
    pub stop_requested: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PipelineRunStatus {
    Queued,
    Running,
    Stopping,
    Paused,
    Interrupted,
    Completed,
    CompletedWithIssues,
    Cancelled,
}

impl PipelineRunStatus {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Stopping => "stopping",
            Self::Paused => "paused",
            Self::Interrupted => "interrupted",
            Self::Completed => "completed",
            Self::CompletedWithIssues => "completed_with_issues",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "queued" => Self::Queued,
            "running" => Self::Running,
            "stopping" => Self::Stopping,
            "paused" => Self::Paused,
            "interrupted" => Self::Interrupted,
            "completed" => Self::Completed,
            "completed_with_issues" => Self::CompletedWithIssues,
            "cancelled" => Self::Cancelled,
            _ => return None,
        })
    }

    pub const fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Completed | Self::CompletedWithIssues | Self::Cancelled
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineJob {
    pub id: EntityId,
    pub run_id: EntityId,
    pub stage: String,
    pub status: String,
    pub input_hash: String,
    pub idempotency_key: String,
    pub provider_scope: Option<String>,
    pub position: i64,
    pub attempt: i64,
    pub next_run_at: i64,
    pub payload_json: String,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PipelineJobStatus {
    Queued,
    Leased,
    Running,
    RetryWait,
    Succeeded,
    Failed,
    Cancelled,
    Skipped,
}

impl PipelineJobStatus {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Leased => "leased",
            Self::Running => "running",
            Self::RetryWait => "retry_wait",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Skipped => "skipped",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineAttempt {
    pub id: EntityId,
    pub job_id: EntityId,
    pub attempt_no: i64,
    pub status: String,
    pub lease_owner: String,
    pub lease_token: String,
    pub lease_expires_at: i64,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub error_code: Option<String>,
    pub retry_after: Option<i64>,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineEvent {
    pub run_id: EntityId,
    pub sequence: i64,
    pub event_type: String,
    pub payload_json: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineJobSpec {
    pub stage: String,
    pub input_hash: String,
    #[serde(default)]
    pub provider_scope: Option<String>,
    pub payload_json: String,
    pub idempotency_key: String,
    #[serde(default)]
    pub position: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineLease {
    pub attempt_id: EntityId,
    pub job_id: EntityId,
    pub run_id: EntityId,
    pub attempt_no: i64,
    pub lease_owner: String,
    pub lease_token: String,
    pub lease_expires_at: i64,
    pub generation: i64,
    pub stage: String,
    pub provider_scope: Option<String>,
    pub payload_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineResult {
    pub id: EntityId,
    pub run_id: EntityId,
    pub job_id: EntityId,
    pub attempt_id: EntityId,
    pub publication_key: String,
    pub input_hash: String,
    pub blob_hash: String,
    pub status: String,
    pub created_at: i64,
}

/// The stable, model-facing chapter summary contract.  The model only owns
/// these three fields; source coordinates and revision metadata are attached
/// by the application after validation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChapterSummary {
    pub characters: Vec<String>,
    pub key_events: Vec<String>,
    pub plot: String,
}

/// A scene candidate returned by the model.  Byte coordinates are deliberately
/// absent from this transport shape; the application computes them against the
/// immutable source chapter after checking paragraph IDs and quotes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SceneEvidence {
    pub category_id: String,
    pub start_paragraph_id: String,
    pub end_paragraph_id: String,
    pub start_quote: String,
    pub end_quote: String,
    pub evidence: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SceneAssessment {
    pub scenes: Vec<SceneEvidence>,
}

/// A validated scene with coordinates calculated by Rust.  A scene with an
/// unknown or ambiguous quote is retained for review instead of being made
/// executable by guessing a global string replacement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocatedScene {
    pub source: SceneEvidence,
    pub start_byte: Option<usize>,
    pub end_byte: Option<usize>,
    pub review_required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocatedSceneAssessment {
    pub scenes: Vec<LocatedScene>,
    pub source_hash: String,
}

/// A deterministic, source-bound identifier for a scene candidate shown in
/// the review workspace.  The identifier is derived by the application from
/// the chapter, candidate position, and evidence; it is never supplied as a
/// model coordinate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneCandidate {
    pub id: String,
    pub chapter_id: String,
    pub source_hash: String,
    pub source_revision: i64,
    pub split_revision: i64,
    pub source: SceneEvidence,
    pub start_byte: Option<usize>,
    pub end_byte: Option<usize>,
    pub review_required: bool,
    pub decision: String,
    pub highlight: Option<SceneHighlight>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneHighlight {
    pub start_byte: usize,
    pub end_byte: usize,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneReviewRecord {
    pub candidate_id: String,
    pub chapter_id: String,
    pub category_id: String,
    pub category_ids: Vec<String>,
    pub start_paragraph_id: String,
    pub end_paragraph_id: String,
    pub start_quote: String,
    pub end_quote: String,
    pub start_byte: Option<usize>,
    pub end_byte: Option<usize>,
    pub source_hash: String,
    pub evidence: String,
    pub decision: String,
    pub review_required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneCategoryRuleSnapshot {
    pub id: String,
    pub name: String,
    pub rule: String,
    pub enabled: bool,
}

/// The immutable result of one explicit review action.  `scenes` contains
/// approved, executable ranges only; `reviewed` retains rejected and adjusted
/// candidates so the decision history remains auditable.  A later revision is
/// appended when the user reviews another selection or source-bound data
/// changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovedSceneSet {
    pub id: EntityId,
    pub project_id: EntityId,
    pub source_id: EntityId,
    pub source_revision: i64,
    pub split_revision: i64,
    pub summary_run_id: EntityId,
    pub source_hash: String,
    pub revision: i64,
    pub status: String,
    pub scenes: Vec<SceneReviewRecord>,
    #[serde(default)]
    pub reviewed: Vec<SceneReviewRecord>,
    #[serde(default)]
    pub category_rules: Vec<SceneCategoryRuleSnapshot>,
    pub summary_revision_ids: Vec<EntityId>,
    pub created_at: i64,
}

/// A byte range that is either editable (when it came from an approved
/// scene) or protected (for example a chapter title).  Ranges are local to a
/// chapter's immutable working text and always use UTF-8 byte boundaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RewriteByteRange {
    pub start_byte: usize,
    pub end_byte: usize,
}

/// Source text and the explicit protected ranges supplied to the planner.
/// The planner never discovers or invents an editable range from this text;
/// it only intersects ranges already present in an ApprovedSceneSet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewriteChapter {
    pub chapter_id: String,
    pub text: String,
    #[serde(default)]
    pub protected_ranges: Vec<RewriteByteRange>,
    #[serde(default)]
    pub preceding_context: String,
    #[serde(default)]
    pub following_context: String,
}

/// A rule snapshot used by planning.  `conflicts_with` is explicit metadata;
/// the planner refuses conflicting category combinations instead of choosing
/// one rule implicitly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewriteCategoryRule {
    pub id: String,
    pub name: String,
    pub rule: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub conflicts_with: Vec<String>,
}

fn default_enabled() -> bool {
    true
}

/// Input to the deterministic local rewrite planner.  Zero token limits mean
/// that the caller has not supplied a limit; no provider is consulted by this
/// planner.  `fixed_facts` is copied into every window as read-only data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewritePlanRequest {
    pub source_revision: i64,
    pub split_revision: i64,
    pub source_hash: String,
    pub target_delta: usize,
    pub approved_scene_set: ApprovedSceneSet,
    pub chapters: Vec<RewriteChapter>,
    #[serde(default)]
    pub rules: Vec<RewriteCategoryRule>,
    #[serde(default)]
    pub fixed_facts: BTreeMap<String, String>,
    #[serde(default)]
    pub context_chars: usize,
    #[serde(default)]
    pub max_input_tokens: usize,
    #[serde(default)]
    pub max_output_tokens: usize,
    #[serde(default)]
    pub token_limit: usize,
}

impl Default for RewritePlanRequest {
    fn default() -> Self {
        Self {
            source_revision: 0,
            split_revision: 0,
            source_hash: String::new(),
            target_delta: 0,
            approved_scene_set: ApprovedSceneSet {
                id: uuid::Uuid::nil(),
                project_id: uuid::Uuid::nil(),
                source_id: uuid::Uuid::nil(),
                source_revision: 0,
                split_revision: 0,
                summary_run_id: uuid::Uuid::nil(),
                source_hash: String::new(),
                revision: 0,
                status: String::new(),
                scenes: Vec::new(),
                reviewed: Vec::new(),
                category_rules: Vec::new(),
                summary_revision_ids: Vec::new(),
                created_at: 0,
            },
            chapters: Vec::new(),
            rules: Vec::new(),
            fixed_facts: BTreeMap::new(),
            context_chars: 0,
            max_input_tokens: 0,
            max_output_tokens: 0,
            token_limit: 0,
        }
    }
}

/// One planned, non-overlapping edit window.  `original_text` and both hashes
/// are captured before any model call so PR-14 can reject stale or fabricated
/// patches without consulting a model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewriteWindow {
    pub window_id: String,
    pub chapter_id: String,
    pub start_byte: usize,
    pub end_byte: usize,
    pub category_ids: Vec<String>,
    pub category_rules: Vec<RewriteCategoryRule>,
    pub original_text: String,
    pub preceding_context: String,
    pub following_context: String,
    /// Evidence from the approved scene review that belongs only to this
    /// window.  It is kept separate from editable template rules so the model
    /// can judge the scene from the source-bound facts without changing the
    /// project's style or content instructions.
    #[serde(default)]
    pub approved_evidence: String,
    pub fixed_facts: BTreeMap<String, String>,
    pub target_delta: usize,
    pub weight: usize,
    pub estimated_input_tokens: usize,
    pub required_output_tokens: usize,
    pub expected_original_hash: String,
    pub input_hash: String,
}

/// A deterministic rewrite plan.  A skipped plan is a valid result when the
/// approved set has no executable scenes; its target and delta are both zero.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewritePlan {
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
    pub windows: Vec<RewriteWindow>,
    /// Present only after the chapter allocation has been finalized.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<RewriteBudgetSnapshot>,
}

pub const fn default_min_scene_expansion_characters() -> i64 {
    150
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewriteWindowBudget {
    pub window_id: String,
    pub allocated_target_delta: usize,
    pub target_delta: usize,
}

/// The exact budget used by a published revision, independent of later settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewriteBudgetSnapshot {
    pub version: u8,
    pub requested_target_delta: usize,
    pub min_scene_expansion_characters: usize,
    #[serde(default)]
    pub max_scene_expansion_characters: usize,
    #[serde(default = "default_legacy_rewrite_allocation_mode")]
    pub allocation_mode: RewriteAllocationMode,
    pub effective_target_delta: usize,
    pub source: String,
    pub windows: Vec<RewriteWindowBudget>,
}

/// A validated replacement for one planned window.  The model never supplies
/// coordinates; those are copied from the source-bound plan by the
/// application after the response has passed the strict response contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewritePatch {
    pub window_id: String,
    pub chapter_id: String,
    pub start_byte: usize,
    pub end_byte: usize,
    pub expected_original_hash: String,
    pub original_text: String,
    pub replacement: String,
}

/// A complete, source-bound candidate for one chapter.  A patch set is
/// immutable and can be retained as a historical candidate even when it is
/// not the current revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PatchSet {
    pub plan_id: String,
    pub chapter_id: String,
    pub source_hash: String,
    pub original_hash: String,
    pub result_hash: String,
    pub quality_status: String,
    pub patches: Vec<RewritePatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<RewriteBudgetSnapshot>,
}

/// An append-only published chapter candidate.  `result_blob_hash` points at
/// the complete chapter text; the source revision remains immutable and is
/// never replaced in place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewriteRevision {
    pub id: EntityId,
    pub project_id: EntityId,
    pub source_id: EntityId,
    pub source_revision: i64,
    pub split_revision: i64,
    pub chapter_id: String,
    pub source_hash: String,
    pub plan_id: String,
    pub input_hash: String,
    pub publication_key: String,
    pub patch_set_json: String,
    pub result_blob_hash: String,
    pub result_hash: String,
    pub status: String,
    pub quality_status: String,
    /// The measured quality result at publication time. Configuration edits
    /// must never overwrite this value; they set the companion flag below.
    #[serde(default)]
    pub quality_config_changed: bool,
    /// Machine-readable reason for the latest configuration invalidation.
    #[serde(default)]
    pub quality_config_change_reason: Option<String>,
    #[serde(default)]
    pub budget_snapshot_json: Option<String>,
    pub created_at: i64,
}

/// A valid window response retained independently of chapter publication so a
/// later retry can reuse it while still rebuilding the candidate from the
/// immutable original chapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewriteWindowCacheEntry {
    pub id: EntityId,
    pub project_id: EntityId,
    pub source_id: EntityId,
    pub source_revision: i64,
    pub split_revision: i64,
    pub chapter_id: String,
    pub plan_id: String,
    pub window_id: String,
    pub expected_original_hash: String,
    pub input_hash: String,
    pub replacement_blob_hash: String,
    pub response_hash: String,
    pub status: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SummaryFailureKind {
    Empty,
    JsonError,
    SchemaError,
    Truncated,
    Refused,
    ContextBudgetExceeded,
    ProviderError,
    EvidenceReviewRequired,
}

impl SummaryFailureKind {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::JsonError => "json_error",
            Self::SchemaError => "schema_error",
            Self::Truncated => "truncated",
            Self::Refused => "refused",
            Self::ContextBudgetExceeded => "context_budget_exceeded",
            Self::ProviderError => "provider_error",
            Self::EvidenceReviewRequired => "evidence_review_required",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryRun {
    pub id: EntityId,
    pub project_id: EntityId,
    pub source_id: EntityId,
    pub source_revision: i64,
    pub split_revision: i64,
    pub source_hash: String,
    pub snapshot_hash: String,
    pub snapshot_json: String,
    /// The last explicitly requested processing phase.  A completed summary
    /// run remains at `summary` until the user presses Continue; this marker
    /// is durable so a native restart cannot infer scene identification from
    /// the fact that all summary chapters are ready.
    pub process_stage: String,
    pub status: String,
    pub idempotency_key: String,
    pub stop_requested: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryChapterTask {
    pub id: EntityId,
    pub run_id: EntityId,
    pub chapter_id: String,
    pub chapter_order: i64,
    pub source_hash: String,
    pub snapshot_hash: String,
    pub summary_status: String,
    pub identification_status: String,
    pub status: String,
    pub current_revision_id: Option<EntityId>,
    pub error_kind: Option<String>,
    pub error_message: Option<String>,
    pub revision: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryRevision {
    pub id: EntityId,
    pub task_id: EntityId,
    pub run_id: EntityId,
    pub chapter_id: String,
    pub source_hash: String,
    pub snapshot_hash: String,
    pub summary_status: String,
    pub identification_status: String,
    pub status: String,
    pub summary_json: Option<String>,
    pub identification_json: Option<String>,
    pub error_kind: Option<String>,
    pub error_message: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryAttempt {
    pub id: EntityId,
    pub task_id: EntityId,
    pub stage: String,
    pub attempt_no: i64,
    pub status: String,
    pub error_kind: Option<String>,
    pub created_at: i64,
}

/// The source selected for one chapter in an immutable export snapshot.
/// Rewrite candidates are referenced by their revision id; chapters without a
/// current exportable candidate are explicitly represented as original text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportChapterSource {
    Original,
    Rewrite,
}

/// A chapter and the exact text selected for an export.  The original text is
/// retained alongside the output so statistics can be recomputed from the
/// same range without reading mutable project state later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportChapterSnapshot {
    pub chapter_id: String,
    pub chapter_order: i64,
    pub title: Option<String>,
    pub source: ExportChapterSource,
    pub revision_id: Option<EntityId>,
    pub quality_status: String,
    pub status: String,
    pub original_text: String,
    pub output_text: String,
    pub original_hash: String,
    pub output_hash: String,
    pub summary_json: Option<String>,
    pub identification_json: Option<String>,
    pub warning: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<ExportImagePlacement>,
}

/// A frozen, source-bound export selection.  All rendering and statistics use
/// this record, so completing another task cannot change an in-flight export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSnapshot {
    pub id: EntityId,
    pub project_id: EntityId,
    pub source_id: EntityId,
    pub source_revision: i64,
    pub split_revision: i64,
    pub source_hash: String,
    pub mode: String,
    pub selected_chapter_ids: Vec<String>,
    pub chapters: Vec<ExportChapterSnapshot>,
    pub full_original_text: String,
    pub scope_original_text: String,
    pub scope_output_text: String,
    pub include_short_candidates: bool,
    pub created_at: i64,
    pub snapshot_hash: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<ExportImagePlacement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<ImageAsset>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportStatistics {
    pub metric_version: String,
    pub full_original_count: usize,
    pub same_scope_original_count: usize,
    pub output_count: usize,
    pub actual_delta: i64,
    pub net_added: i64,
    pub growth_rate: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportFileManifest {
    pub filename: String,
    pub format: String,
    pub byte_len: usize,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportManifest {
    pub snapshot_id: EntityId,
    pub project_id: EntityId,
    pub source_id: EntityId,
    pub source_revision: i64,
    pub split_revision: i64,
    pub mode: String,
    pub chapters: Vec<ExportChapterSnapshot>,
    pub statistics: ExportStatistics,
    pub files: Vec<ExportFileManifest>,
    pub warnings: Vec<String>,
    pub created_at: i64,
}

/// A persisted export snapshot record.  `snapshot_json` is intentionally
/// append-only and contains no credentials or absolute destination paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSnapshotRecord {
    pub id: EntityId,
    pub project_id: EntityId,
    pub source_id: EntityId,
    pub source_revision: i64,
    pub split_revision: i64,
    pub source_hash: String,
    pub mode: String,
    pub snapshot_hash: String,
    pub snapshot_json: String,
    pub created_at: i64,
}
