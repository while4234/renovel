//! Persistence-neutral domain records shared by native and web hosts.

use serde::{Deserialize, Serialize};

pub type EntityId = uuid::Uuid;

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
