//! A merge analysis is a draft over existing identities, never a second cast.
use super::IllustrationCharacter;
use crate::EntityId;
use serde::{Deserialize, Serialize};

pub const DEFAULT_CHARACTER_MERGE_INPUT_LIMIT: usize = 50_000;

fn legacy_input_token_limit() -> usize {
    10_000
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterMergeEvidence {
    pub id: String,
    pub chapter_id: String,
    pub chapter_order: i64,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterMergeCard {
    pub character: IllustrationCharacter,
    pub evidence: Vec<CharacterMergeEvidence>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CharacterMergeEdge {
    pub source: usize,
    pub target: usize,
    pub reason: String,
    pub evidence_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterMergeBatch {
    pub stage: String,
    pub character_indices: Vec<usize>,
    pub pairs: Vec<[usize; 2]>,
    pub status: String,
    pub input_tokens: usize,
    pub reported_input_tokens: Option<u64>,
    #[serde(default)]
    pub reported_cached_input_tokens: Option<u64>,
    #[serde(default)]
    pub cache_ratio_bps: Option<u16>,
    #[serde(default)]
    pub cache_key_hash: Option<String>,
    pub attempts: usize,
    pub edges: Vec<CharacterMergeEdge>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterMergeAnalysis {
    pub id: EntityId,
    pub project_id: EntityId,
    pub request_id: String,
    pub revision: i64,
    pub model_id: EntityId,
    pub model_revision: i64,
    pub model_name: String,
    pub tokenizer: String,
    /// Existing drafts must keep the budget used when their batches were created.
    #[serde(default = "legacy_input_token_limit")]
    pub input_token_limit: usize,
    pub source_signature: String,
    /// Missing fields in pre-configuration drafts mean an all-character snapshot.
    #[serde(default)]
    pub minimum_appearance_percent: f64,
    #[serde(default)]
    pub project_character_count: usize,
    pub status: String,
    pub stage: String,
    pub error_message: Option<String>,
    pub cards: Vec<CharacterMergeCard>,
    pub batches: Vec<CharacterMergeBatch>,
    pub proposals: Vec<CharacterMergeEdge>,
    pub selected_source_ids: Vec<EntityId>,
    pub applied_source_ids: Vec<EntityId>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CharacterMergeSelection {
    pub source_character_ids: Vec<EntityId>,
}
