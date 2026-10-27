//! Project-owned illustration records. Image bytes remain in content-addressed storage.

use crate::EntityId;
use serde::{Deserialize, Serialize};
use serde_json::Value;

mod identity;
mod merging;
pub use identity::{
    CharacterIdentity, normalize_character_name, parse_character_identity, split_character_summary,
};
pub use merging::*;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IllustrationCharacter {
    pub id: EntityId,
    pub project_id: EntityId,
    pub name: String,
    pub aliases: Vec<String>,
    pub description: String,
    pub appearance_chapters: usize,
    pub summarized_chapters: usize,
    pub appearance_probability: f64,
    pub first_chapter_order: i64,
    pub revision: i64,
    #[serde(default)]
    pub primary_portrait_asset_id: Option<EntityId>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CharacterPage {
    pub items: Vec<IllustrationCharacter>,
    pub page: usize,
    pub page_size: usize,
    pub total: usize,
    pub total_pages: usize,
    pub summarized_chapters: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterUpdate {
    pub expected_revision: i64,
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub merge_character_ids: Vec<EntityId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CharacterMergeRequest {
    pub target_character_id: EntityId,
    pub expected_source_revision: i64,
    pub expected_target_revision: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IllustrationSourceBinding {
    pub source_id: EntityId,
    pub source_revision: i64,
    pub split_revision: i64,
    pub chapter_id: String,
    pub chapter_hash: String,
    pub summary_revision_id: EntityId,
    pub candidate_id: String,
    pub start_byte: Option<usize>,
    pub end_byte: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IllustrationScene {
    pub id: String,
    pub project_id: EntityId,
    pub chapter_order: i64,
    /// The source chapter heading as it appeared in the confirmed split.
    /// Keeping the heading with the scene prevents consumers from rebuilding
    /// a display label from the zero-based internal order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chapter_title: Option<String>,
    pub source: IllustrationSourceBinding,
    /// The human-readable name of the identification template category. This
    /// is display metadata; the source category id remains in the evidence
    /// contract and is never replaced by this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_id: Option<String>,
    pub evidence: String,
    pub review_required: bool,
    pub rewrite_decision: String,
    #[serde(default)]
    pub candidate_character_ids: Vec<EntityId>,
    #[serde(default)]
    pub participant_selection_required: bool,
    pub draft: Option<IllustrationSceneDraft>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneDraftRequest {
    pub project_id: EntityId,
    pub scene_id: String,
    #[serde(default)]
    pub expected_revision: i64,
    pub description: String,
    #[serde(default)]
    pub character_ids: Vec<EntityId>,
    pub characters_confirmed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IllustrationSceneDraft {
    pub project_id: EntityId,
    pub scene_id: String,
    pub source: IllustrationSourceBinding,
    pub description: String,
    pub character_ids: Vec<EntityId>,
    pub characters_confirmed: bool,
    pub revision: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageAssetFilter {
    pub purpose: Option<String>,
    pub target_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageAssetRequest {
    pub project_id: EntityId,
    pub purpose: String,
    #[serde(default)]
    pub target_id: Option<String>,
    pub mime_type: String,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub requested_size: Option<String>,
    #[serde(default)]
    pub origin_style_group: Option<String>,
    #[serde(default)]
    pub prompt_draft_id: Option<EntityId>,
    #[serde(default)]
    pub provenance: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImageAsset {
    pub id: EntityId,
    pub project_id: EntityId,
    pub purpose: String,
    pub target_id: Option<String>,
    pub blob_hash: String,
    pub mime_type: String,
    pub width: u32,
    pub height: u32,
    pub requested_size: Option<String>,
    pub byte_len: usize,
    pub origin_style_group: Option<String>,
    pub prompt_draft_id: Option<EntityId>,
    pub provenance: Value,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImageReferenceBinding {
    pub ordinal: usize,
    pub character_id: Option<EntityId>,
    pub asset_id: EntityId,
    #[serde(default)]
    pub blob_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IllustrationInput {
    pub project_id: EntityId,
    pub purpose: String,
    pub mode: String,
    #[serde(default)]
    pub target_id: Option<String>,
    #[serde(default)]
    pub style_id: Option<String>,
    #[serde(default)]
    pub user_instructions: String,
    #[serde(default)]
    pub reference_asset_ids: Vec<EntityId>,
    #[serde(default)]
    pub participant_character_ids: Vec<EntityId>,
    #[serde(default)]
    pub unknown_style_confirmed: bool,
    #[serde(default = "default_requested_size")]
    pub requested_size: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    #[serde(default)]
    pub context_revision: Option<String>,
}

fn default_requested_size() -> String {
    "1024x1536".to_owned()
}
pub type PromptContextRequest = IllustrationInput;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptSourceReference {
    pub ordinal: usize,
    pub kind: String,
    pub chapter_id: Option<String>,
    pub summary_revision_id: Option<EntityId>,
    pub content_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IllustrationPromptTemplateSnapshot {
    pub id: EntityId,
    pub revision: i64,
    pub hash: String,
    pub system_prompt: String,
    pub system_prompt_after: String,
    /// Rewriting guidance is kept separately from system sections so the
    /// prompt builder can compose it with both generation modes. Older
    /// snapshots omit this field and remain readable.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rewrite_context: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptCharacterCoverage {
    pub character_id: EntityId,
    pub available_aliases: usize,
    pub included_aliases: usize,
    pub available_facts: usize,
    pub included_facts: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptMaterialCoverage {
    pub available_chapters: usize,
    pub included_chapters: usize,
    pub characters: Vec<PromptCharacterCoverage>,
    pub compacted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IllustrationPromptContext {
    pub project_id: EntityId,
    pub purpose: String,
    pub mode: String,
    pub style_id: Option<String>,
    pub model_scope: String,
    pub model_id: Option<EntityId>,
    pub model_revision: Option<i64>,
    pub settings_revision: i64,
    pub source_id: EntityId,
    pub source_revision: i64,
    pub split_revision: i64,
    pub material: String,
    pub source_references: Vec<PromptSourceReference>,
    pub references: Vec<ImageReferenceBinding>,
    pub available_chapters: usize,
    pub included_chapters: usize,
    pub context_hash: String,
    pub template_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_template: Option<IllustrationPromptTemplateSnapshot>,
    /// Budget of the material's JSON-escaped Unicode scalar values, excluding quotes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_budget: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_coverage: Option<PromptMaterialCoverage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptDraftRequest {
    #[serde(flatten)]
    pub input: IllustrationInput,
    pub draft_key: String,
    #[serde(default)]
    pub expected_revision: i64,
    pub generated_prompt: String,
    pub effective_prompt: String,
    pub context: IllustrationPromptContext,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImagePromptDraft {
    pub id: EntityId,
    pub project_id: EntityId,
    pub target_id: Option<String>,
    pub draft_key: String,
    pub revision: i64,
    pub purpose: String,
    pub mode: String,
    pub style_id: Option<String>,
    pub generated_prompt: String,
    pub effective_prompt: String,
    pub effective_prompt_hash: String,
    pub context: IllustrationPromptContext,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageJobRequest {
    #[serde(flatten)]
    pub input: IllustrationInput,
    pub request_id: String,
    pub model_id: EntityId,
    #[serde(default)]
    pub model_revision: i64,
    pub effective_prompt: String,
    #[serde(default)]
    pub prompt_draft_id: Option<EntityId>,
    #[serde(default)]
    pub reference_bindings: Vec<ImageReferenceBinding>,
    #[serde(default)]
    pub parameters: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageGenerationJob {
    pub id: EntityId,
    pub project_id: EntityId,
    pub request_id: String,
    pub request_hash: String,
    pub request: ImageJobRequest,
    pub status: String,
    pub error: Option<String>,
    pub asset_id: Option<EntityId>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct GeneratedImage {
    pub bytes: Vec<u8>,
    pub mime_type: String,
    pub width: u32,
    pub height: u32,
    pub provenance: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlacementRequest {
    pub project_id: EntityId,
    pub scene_id: String,
    pub asset_id: EntityId,
    #[serde(default)]
    pub expected_output_hash: Option<String>,
    #[serde(default)]
    pub manual_after_byte: Option<usize>,
    #[serde(default)]
    pub caption: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IllustrationPlacement {
    pub id: EntityId,
    pub project_id: EntityId,
    pub scene_id: String,
    pub asset_id: EntityId,
    pub source: IllustrationSourceBinding,
    pub output_hash: String,
    pub rewrite_revision_id: Option<EntityId>,
    pub after_byte: usize,
    pub manual: bool,
    pub caption: String,
    pub ordinal: i64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum IllustratedBlock {
    Text {
        text: String,
    },
    Image {
        asset: ImageAsset,
        caption: String,
        placement_id: EntityId,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IllustratedChapter {
    pub chapter_id: String,
    pub output_hash: String,
    pub rewrite_revision_id: Option<EntityId>,
    pub blocks: Vec<IllustratedBlock>,
    pub unresolved_placement_ids: Vec<EntityId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IllustrationBatchConfig {
    pub mode: String,
    pub style_id: Option<String>,
    #[serde(default)]
    pub style_ids: Vec<String>,
    #[serde(default)]
    pub skip_existing_portraits: bool,
    pub prompt_model_id: Option<EntityId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_model_revision: Option<i64>,
    pub prompt_template_id: Option<EntityId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_template_snapshot: Option<IllustrationPromptTemplateSnapshot>,
    #[serde(default)]
    pub prompt_template_frozen: bool,
    pub image_model_id: EntityId,
    #[serde(default)]
    pub image_model_revision: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub image_model_config_hash: String,
    pub requested_size: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    pub concurrency: u8,
    pub prompt_max_attempts: u8,
    pub image_max_attempts: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IllustrationBatchProgress {
    pub id: EntityId,
    pub batch_id: EntityId,
    pub project_id: EntityId,
    pub status: String,
    pub prompt_attempts: u8,
    pub image_attempts: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_task_id: Option<EntityId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_job_id: Option<EntityId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_draft_id: Option<EntityId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_id: Option<EntityId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IllustrationBatchScene {
    #[serde(flatten)]
    pub progress: IllustrationBatchProgress,
    pub scene_id: String,
    pub chapter_id: String,
    pub chapter_order: i64,
    pub participant_character_ids: Vec<EntityId>,
    pub reference_asset_ids: Vec<EntityId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement_id: Option<EntityId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IllustrationBatchCharacter {
    #[serde(flatten)]
    pub progress: IllustrationBatchProgress,
    pub character_id: EntityId,
    pub character_name: String,
    pub character_revision: i64,
    pub ordinal: usize,
    pub style_id: Option<String>,
    #[serde(default)]
    pub reference_style_id: Option<String>,
    pub reference_asset_ids: Vec<EntityId>,
    #[serde(default)]
    pub matched_asset_id: Option<EntityId>,
}

macro_rules! batch_progress_access {
    ($($item:ty),+ $(,)?) => {$(
        impl std::ops::Deref for $item {
            type Target = IllustrationBatchProgress;
            fn deref(&self) -> &Self::Target { &self.progress }
        }
        impl std::ops::DerefMut for $item {
            fn deref_mut(&mut self) -> &mut Self::Target { &mut self.progress }
        }
    )+};
}
batch_progress_access!(IllustrationBatchScene, IllustrationBatchCharacter);

pub fn default_batch_purpose() -> String {
    "scene".to_owned()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IllustrationBatch {
    pub id: EntityId,
    pub project_id: EntityId,
    #[serde(default = "default_batch_purpose")]
    pub purpose: String,
    #[serde(default)]
    pub request_id: Option<String>,
    #[serde(default)]
    pub request_hash: Option<String>,
    pub config: IllustrationBatchConfig,
    pub status: String,
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub cancelled: usize,
    #[serde(default)]
    pub skipped: usize,
    pub created_at: i64,
    pub updated_at: i64,
    pub cancel_requested: bool,
    #[serde(default)]
    pub scenes: Vec<IllustrationBatchScene>,
    #[serde(default)]
    pub character_items: Vec<IllustrationBatchCharacter>,
}

impl IllustrationBatch {
    pub fn progress_items(&self) -> impl Iterator<Item = &IllustrationBatchProgress> {
        self.scenes
            .iter()
            .map(|item| &item.progress)
            .chain(self.character_items.iter().map(|item| &item.progress))
    }
}

/// A frozen position in an exported text range. Image bytes are held by the
/// export snapshot's explicit blob references, independently of live assets.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExportImagePlacement {
    pub after_byte: usize,
    pub asset: ImageAsset,
    pub caption: String,
    pub placement_id: EntityId,
}

/// The event the user confirmed removing. Lifecycle changes after confirmation
/// are skipped instead of deleting a newer result.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageHistoryDeleteSelection {
    pub project_id: EntityId,
    pub job_id: EntityId,
    pub expected_status: String,
    pub expected_updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageHistoryDeleteRequest {
    #[serde(default)]
    pub jobs: Vec<ImageHistoryDeleteSelection>,
    #[serde(default)]
    pub batches: Vec<IllustrationBatchHistoryDeleteSelection>,
}

/// The event the user confirmed removing from the global batch history.
/// Lifecycle changes after confirmation are skipped instead of deleting a
/// newer batch result.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IllustrationBatchHistoryDeleteSelection {
    pub project_id: EntityId,
    pub batch_id: EntityId,
    pub expected_status: String,
    pub expected_updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImageHistoryDeleteSkipped {
    pub job_id: EntityId,
    /// `active`, `changed`, or `missing`.
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IllustrationBatchHistoryDeleteSkipped {
    pub batch_id: EntityId,
    /// `active`, `changed`, or `missing`.
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImageHistoryDeleteResult {
    pub deleted_job_ids: Vec<EntityId>,
    pub deleted_prompt_draft_ids: Vec<EntityId>,
    pub skipped: Vec<ImageHistoryDeleteSkipped>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deleted_batch_ids: Vec<EntityId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped_batches: Vec<IllustrationBatchHistoryDeleteSkipped>,
}

#[cfg(test)]
mod tests {
    use super::IllustrationInput;
    use serde_json::json;

    #[test]
    fn illustration_input_defaults_to_portrait_size_without_overriding_explicit_size() {
        let mut value = json!({
            "projectId": "00000000-0000-0000-0000-000000000001",
            "purpose": "cover",
            "mode": "text_to_image"
        });
        let input: IllustrationInput = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(input.requested_size, "1024x1536");

        value["requestedSize"] = json!("1536x1024");
        let explicit: IllustrationInput = serde_json::from_value(value).unwrap();
        assert_eq!(explicit.requested_size, "1536x1024");
    }
}
