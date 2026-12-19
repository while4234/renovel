//! Allowlisted logical project packages. All rows and immutable blobs are
//! validated before a single database transaction publishes the project.

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};

use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use rusqlite::{
    Connection, OptionalExtension, TransactionBehavior, params, params_from_iter,
    types::{Value as SqlValue, ValueRef},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::{
    EntityId, Storage, StorageError, SyncEntityRecord, ensure_project_settings_unlocked_tx,
    sync_sha256_hex,
};

mod history;
#[cfg(test)]
mod illustration_tests;
pub(super) mod project_archive;

const SOURCE: &str = "SELECT id FROM sources WHERE project_id = ?1";
const RUN: &str = "SELECT id FROM runs WHERE project_id = ?1";
const PIPELINE: &str = "SELECT id FROM pipeline_runs WHERE project_id = ?1";
const SUMMARY: &str = "SELECT id FROM summary_runs WHERE project_id = ?1";
const SNAPSHOT_TEMPLATE: &str = "SELECT template_id FROM template_snapshots WHERE project_id = ?1";
const SNAPSHOT_MODEL: &str = "SELECT model_id FROM project_snapshots WHERE project_id = ?1";
// Project settings can bind different models to each processing stage. Keep
// every binding key in one list so project packages and sync imports preserve
// all foreign-key placeholders when the model catalog itself is omitted.
const MODEL_BINDING_KEYS: &[&str] = &[
    "modelId",
    "model_id",
    "summaryModelId",
    "summary_model_id",
    "rewriteModelId",
    "rewrite_model_id",
    "promptModelId",
    "prompt_model_id",
    "imageModelId",
    "image_model_id",
    "videoModelId",
    "video_model_id",
];

fn project_tables() -> Vec<(&'static str, String)> {
    vec![
        ("projects", "id = ?1".into()),
        ("sources", "project_id = ?1".into()),
        ("source_revisions", "project_id = ?1".into()),
        ("split_revisions", format!("source_id IN ({SOURCE})")),
        ("source_dependents", format!("source_id IN ({SOURCE})")),
        ("template_snapshots", "project_id = ?1".into()),
        ("project_snapshots", "project_id = ?1".into()),
        ("workbench_checkpoints", "project_id = ?1".into()),
        ("project_settings", "project_id = ?1".into()),
        ("project_settings_revisions", "project_id = ?1".into()),
        ("derived_invalidations", "project_id = ?1".into()),
        ("runs", "project_id = ?1".into()),
        ("jobs", format!("run_id IN ({RUN})")),
        (
            "results",
            format!("job_id IN (SELECT id FROM jobs WHERE run_id IN ({RUN}))"),
        ),
        ("pipeline_runs", "project_id = ?1".into()),
        ("pipeline_jobs", format!("run_id IN ({PIPELINE})")),
        (
            "pipeline_attempts",
            format!("job_id IN (SELECT id FROM pipeline_jobs WHERE run_id IN ({PIPELINE}))"),
        ),
        ("pipeline_results", format!("run_id IN ({PIPELINE})")),
        ("pipeline_events", format!("run_id IN ({PIPELINE})")),
        ("summary_runs", "project_id = ?1".into()),
        ("summary_chapters", format!("run_id IN ({SUMMARY})")),
        ("summary_revisions", format!("run_id IN ({SUMMARY})")),
        (
            "summary_attempts",
            format!("task_id IN (SELECT id FROM summary_chapters WHERE run_id IN ({SUMMARY}))"),
        ),
        ("approved_scene_sets", "project_id = ?1".into()),
        (
            "approved_scene_set_chapters",
            "set_id IN (SELECT id FROM approved_scene_sets WHERE project_id = ?1)".into(),
        ),
        ("rewrite_revisions", "project_id = ?1".into()),
        ("rewrite_current", format!("source_id IN ({SOURCE})")),
        ("rewrite_window_cache", "project_id = ?1".into()),
        ("export_snapshots", "project_id = ?1".into()),
        ("illustration_project_state", "project_id = ?1".into()),
        ("illustration_characters", "project_id = ?1".into()),
        ("illustration_character_redirects", "project_id = ?1".into()),
        (
            "illustration_character_manual_merges",
            "project_id = ?1".into(),
        ),
        ("illustration_identity_recovery", "project_id = ?1".into()),
        (
            "illustration_character_occurrences",
            "project_id = ?1".into(),
        ),
        ("illustration_scene_drafts", "project_id = ?1".into()),
        ("illustration_scene_characters", "project_id = ?1".into()),
        ("image_prompt_drafts", "project_id = ?1".into()),
        ("illustration_prompt_tasks", "project_id = ?1".into()),
        ("image_assets", "project_id = ?1".into()),
        (
            "illustration_asset_character_origins",
            "project_id = ?1".into(),
        ),
        ("illustration_primary_portraits", "project_id = ?1".into()),
        (
            "image_asset_references",
            "asset_id IN (SELECT id FROM image_assets WHERE project_id = ?1)".into(),
        ),
        ("image_generation_jobs", "project_id = ?1".into()),
        ("illustration_deleted_image_jobs", "project_id = ?1".into()),
        (
            "illustration_deleted_prompt_drafts",
            "project_id = ?1".into(),
        ),
        (
            "image_job_references",
            "job_id IN (SELECT id FROM image_generation_jobs WHERE project_id = ?1)".into(),
        ),
        ("project_cover_images", "project_id = ?1".into()),
        ("illustration_placements", "project_id = ?1".into()),
        ("video_frames", "project_id = ?1".into()),
        ("video_prompt_drafts", "project_id = ?1".into()),
        ("video_jobs", "project_id = ?1".into()),
        ("video_composer_drafts", "project_id = ?1".into()),
        (
            "export_snapshot_images",
            "snapshot_id IN (SELECT id FROM export_snapshots WHERE project_id = ?1)".into(),
        ),
    ]
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProjectPackage {
    package_version: u32,
    schema_version: i64,
    project_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    sync_key: String,
    #[serde(default)]
    source_hash: Option<String>,
    #[serde(default)]
    split_revision: Option<i64>,
    #[serde(default)]
    chapter_count: i64,
    #[serde(default)]
    rewritten_chapter_count: i64,
    tables: BTreeMap<String, Vec<Map<String, Value>>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    blobs: BTreeMap<String, String>,
}

trait PackageBlobs {
    fn byte_len(&self, hash: &str) -> Option<u64>;
    fn read(&self, hash: &str) -> Result<Cow<'_, [u8]>, StorageError>;
}

impl PackageBlobs for BTreeMap<String, Vec<u8>> {
    fn byte_len(&self, hash: &str) -> Option<u64> {
        self.get(hash).map(|bytes| bytes.len() as u64)
    }

    fn read(&self, hash: &str) -> Result<Cow<'_, [u8]>, StorageError> {
        self.get(hash)
            .map(|bytes| Cow::Borrowed(bytes.as_slice()))
            .ok_or_else(|| StorageError::BlobMissing(hash.to_owned()))
    }
}

/// Validate the identity and source-bound parts of a v2 package before any
/// rows are deleted or inserted.  A package is a logical export, so the
/// relationship between its rows is part of its integrity contract; SQLite
/// foreign keys alone cannot catch a source row that points at the wrong
/// project or a snapshot that points at an old split.
fn validate_package_integrity(
    package: &ProjectPackage,
    entity_project_id: EntityId,
    decoded_blobs: &impl PackageBlobs,
) -> Result<(), StorageError> {
    let root_rows = package
        .tables
        .get("projects")
        .map(Vec::as_slice)
        .unwrap_or_default();
    if root_rows.len() != 1 {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_ROOT_COUNT",
            "project package must contain exactly one root",
        ));
    }
    let root_id = required_string(&root_rows[0], "id", "SYNC_PACKAGE_ROOT_ID")?;
    required_string(&root_rows[0], "name", "SYNC_PACKAGE_ROOT_NAME")?;
    if root_id != package.project_id {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_ROOT_MISMATCH",
            format!(
                "root id {root_id} does not match package project id {}",
                package.project_id
            ),
        ));
    }
    EntityId::parse_str(&package.project_id).map_err(|_| {
        invalid_package_code(
            "SYNC_PACKAGE_PROJECT_ID",
            "package project id is not a UUID",
        )
    })?;
    // The entity id is the local id selected by the sync link.  It may differ
    // from the peer's root id, but must still be a valid project id.
    if entity_project_id == EntityId::nil() {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_PROJECT_ID",
            "target project id is nil",
        ));
    }
    if package.source_hash.is_none() {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_IDENTITY",
            "project package identity is incomplete",
        ));
    }

    let source_rows = package
        .tables
        .get("sources")
        .map(Vec::as_slice)
        .unwrap_or_default();
    if source_rows.len() != 1 {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_SOURCE_COUNT",
            "project package must contain exactly one source",
        ));
    }
    let source = &source_rows[0];
    let source_id = required_string(source, "id", "SYNC_PACKAGE_SOURCE_ID")?;
    if required_string(source, "project_id", "SYNC_PACKAGE_SOURCE_PROJECT")? != package.project_id {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_SOURCE_PROJECT_MISMATCH",
            "source project_id does not match package root",
        ));
    }
    let current_revision =
        required_i64(source, "current_revision", "SYNC_PACKAGE_SOURCE_REVISION")?;
    let current_split = required_i64(
        source,
        "current_split_revision",
        "SYNC_PACKAGE_SOURCE_SPLIT",
    )?;
    if current_revision < 1 || current_split < 0 || package.split_revision != Some(current_split) {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_SOURCE_STATE_MISMATCH",
            "source current revision or split revision is incomplete",
        ));
    }
    let current_revision_id = source
        .get("current_revision_id")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| {
            invalid_package_code(
                "SYNC_PACKAGE_SOURCE_REVISION_LINK",
                "source current_revision_id is missing",
            )
        })?;
    let revisions = package
        .tables
        .get("source_revisions")
        .map(Vec::as_slice)
        .unwrap_or_default();
    if !revisions.iter().any(|row| {
        row.get("id").and_then(Value::as_str) == Some(current_revision_id)
            && row.get("revision").and_then(Value::as_i64) == Some(current_revision)
    }) {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_SOURCE_REVISION_LINK",
            "source current_revision_id does not point at current revision",
        ));
    }

    let source_revisions = package
        .tables
        .get("source_revisions")
        .map(Vec::as_slice)
        .unwrap_or_default();
    let current_source_rows = source_revisions
        .iter()
        .filter(|row| row.get("revision").and_then(Value::as_i64) == Some(current_revision))
        .collect::<Vec<_>>();
    if current_source_rows.len() != 1 {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_SOURCE_REVISION_COUNT",
            "package must contain exactly one current source revision",
        ));
    }
    for row in source_revisions {
        if row.get("source_id").and_then(Value::as_str) != Some(source_id.as_str())
            || row.get("project_id").and_then(Value::as_str) != Some(package.project_id.as_str())
        {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_SOURCE_ROW_MISMATCH",
                "source revision is bound to a different project or source",
            ));
        }
        for column in ["blob_hash", "working_blob_hash"] {
            if let Some(hash) = row.get(column).and_then(Value::as_str) {
                require_blob(decoded_blobs, hash, "SYNC_PACKAGE_SOURCE_BLOB")?;
            }
        }
    }
    let current_source_hash = current_source_rows[0]
        .get("blob_hash")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            invalid_package_code("SYNC_PACKAGE_SOURCE_HASH", "current source hash is missing")
        })?;
    if package.source_hash.as_deref() != Some(current_source_hash) {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_SOURCE_HASH_MISMATCH",
            "package source hash does not match current source revision",
        ));
    }
    require_blob(
        decoded_blobs,
        current_source_hash,
        "SYNC_PACKAGE_SOURCE_BLOB",
    )?;

    let split_rows = package
        .tables
        .get("split_revisions")
        .map(Vec::as_slice)
        .unwrap_or_default();
    let current_split_rows = split_rows
        .iter()
        .filter(|row| row.get("revision").and_then(Value::as_i64) == Some(current_split))
        .collect::<Vec<_>>();
    if current_split > 0 && current_split_rows.len() != 1 {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_SPLIT_REVISION_COUNT",
            "package must contain exactly one current split revision",
        ));
    }
    for row in split_rows {
        if row.get("source_id").and_then(Value::as_str) != Some(source_id.as_str()) {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_SPLIT_SOURCE_MISMATCH",
                "split revision is bound to a different source",
            ));
        }
        let node_hash = required_string(row, "node_blob_hash", "SYNC_PACKAGE_SPLIT_BLOB")?;
        require_blob(decoded_blobs, &node_hash, "SYNC_PACKAGE_SPLIT_BLOB")?;
        let node_count = required_i64(row, "node_count", "SYNC_PACKAGE_SPLIT_INDEX")?;
        let chapter_count = required_i64(row, "chapter_count", "SYNC_PACKAGE_SPLIT_INDEX")?;
        if node_count < 1 || chapter_count < 0 {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_SPLIT_INDEX",
                "split node or chapter count is out of range",
            ));
        }
        validate_split_blob(&decoded_blobs.read(&node_hash)?, node_count, chapter_count)?;
    }
    if current_split > 0 {
        let current = current_split_rows[0];
        if current.get("source_revision").and_then(Value::as_i64) != Some(current_revision) {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_SPLIT_SOURCE_REVISION",
                "current split revision is bound to an old source revision",
            ));
        }
        if current.get("chapter_count").and_then(Value::as_i64) != Some(package.chapter_count) {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_CHAPTER_COUNT_MISMATCH",
                "chapter count does not match current split revision",
            ));
        }
        let current_id = source
            .get("current_split_revision_id")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                invalid_package_code(
                    "SYNC_PACKAGE_SPLIT_REVISION_LINK",
                    "source current_split_revision_id is missing",
                )
            })?;
        if current.get("id").and_then(Value::as_str) != Some(current_id) {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_SPLIT_REVISION_LINK",
                "source current_split_revision_id does not point at current split",
            ));
        }
    } else if package.chapter_count != 0 {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_CHAPTER_COUNT_MISMATCH",
            "a package without a current split cannot contain chapters",
        ));
    } else if source
        .get("current_split_revision_id")
        .is_some_and(|value| !value.is_null())
    {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_SPLIT_REVISION_LINK",
            "source points at a split while current_split_revision is zero",
        ));
    }

    let snapshots = package
        .tables
        .get("project_snapshots")
        .map(Vec::as_slice)
        .unwrap_or_default();
    if snapshots.len() > 1 {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_SNAPSHOT_COUNT",
            "project package contains multiple snapshots",
        ));
    }
    for snapshot in snapshots {
        let snapshot_project =
            required_string(snapshot, "project_id", "SYNC_PACKAGE_SNAPSHOT_MISMATCH")?;
        let snapshot_source =
            required_string(snapshot, "source_id", "SYNC_PACKAGE_SNAPSHOT_MISMATCH")?;
        let snapshot_source_revision = required_i64(
            snapshot,
            "source_revision",
            "SYNC_PACKAGE_SNAPSHOT_MISMATCH",
        )?;
        let snapshot_split_revision =
            required_i64(snapshot, "split_revision", "SYNC_PACKAGE_SNAPSHOT_MISMATCH")?;
        if snapshot_project != package.project_id
            || snapshot_source != source_id
            || snapshot_source_revision != current_revision
            || snapshot_split_revision != current_split
            || current_split <= 0
        {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_SNAPSHOT_MISMATCH",
                "project snapshot is not bound to the current source and split",
            ));
        }
    }

    // Check all explicit blob references before the transaction. This catches
    // a truncated package before any local project rows are removed.
    for rows in package.tables.values() {
        for row in rows {
            for (column, value) in row {
                if matches!(
                    column.as_str(),
                    "blob_hash"
                        | "frame_blob_hash"
                        | "working_blob_hash"
                        | "node_blob_hash"
                        | "result_blob_hash"
                        | "replacement_blob_hash"
                ) {
                    if let Some(hash) = value.as_str() {
                        require_blob(decoded_blobs, hash, "SYNC_PACKAGE_BLOB_REFERENCE")?;
                    }
                }
            }
        }
    }
    validate_illustration_package(package)?;
    for (table, required_version) in [
        ("video_frames", 30),
        ("video_prompt_drafts", 30),
        ("video_jobs", 30),
        ("video_composer_drafts", 31),
    ] {
        let rows = package.tables.get(table);
        if (package.schema_version >= required_version && rows.is_none())
            || (package.schema_version < required_version
                && rows.is_some_and(|rows| !rows.is_empty()))
        {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_VIDEO_SCHEMA",
                "video tables do not match the package schema",
            ));
        }
        for row in rows.into_iter().flatten() {
            if row.get("project_id").and_then(Value::as_str) != Some(package.project_id.as_str())
                || (table == "video_jobs"
                    && !matches!(
                        row.get("status").and_then(Value::as_str),
                        Some("succeeded" | "failed" | "cancelled")
                    ))
            {
                return Err(invalid_package_code(
                    "SYNC_PACKAGE_VIDEO_SCOPE",
                    "invalid project or active task in video history",
                ));
            }
        }
    }
    Ok(())
}

fn validate_illustration_package(package: &ProjectPackage) -> Result<(), StorageError> {
    if package.schema_version >= 28 {
        for table in [
            "illustration_deleted_image_jobs",
            "illustration_deleted_prompt_drafts",
        ] {
            if !package.tables.contains_key(table) {
                return Err(invalid_package_code(
                    "SYNC_IMAGE_HISTORY_TABLE",
                    "schema 28 package must preserve deleted generation history",
                ));
            }
        }
    }
    if package.schema_version >= 27 {
        for table in [
            "illustration_character_manual_merges",
            "illustration_asset_character_origins",
            "illustration_identity_recovery",
        ] {
            if !package.tables.contains_key(table) {
                return Err(invalid_package_code(
                    "SYNC_CHARACTER_EVIDENCE_TABLE",
                    "schema 27 package must preserve character identity evidence and asset origins",
                ));
            }
        }
    }
    if package.schema_version >= 26
        && !package
            .tables
            .contains_key("illustration_character_redirects")
    {
        return Err(invalid_package_code(
            "SYNC_CHARACTER_REDIRECT_TABLE",
            "schema 26 package must preserve canonical character redirects",
        ));
    }
    if package.schema_version >= 25
        && !package
            .tables
            .contains_key("illustration_primary_portraits")
    {
        return Err(invalid_package_code(
            "SYNC_PRIMARY_PORTRAIT_TABLE",
            "schema 25 package must preserve primary portrait choices",
        ));
    }
    let rows = |name: &str| {
        package
            .tables
            .get(name)
            .map(Vec::as_slice)
            .unwrap_or_default()
    };
    let assets = rows("image_assets")
        .iter()
        .filter_map(|r| r.get("id").and_then(Value::as_str).map(|id| (id, r)))
        .collect::<BTreeMap<_, _>>();
    let characters = rows("illustration_characters")
        .iter()
        .filter_map(|r| r.get("id").and_then(Value::as_str))
        .collect::<BTreeSet<_>>();
    let mut redirect_sources = BTreeSet::new();
    for row in rows("illustration_character_redirects") {
        let source = required_string(row, "source_character_id", "SYNC_CHARACTER_REFERENCE")?;
        let canonical = required_string(row, "canonical_character_id", "SYNC_CHARACTER_REFERENCE")?;
        if source == canonical
            || characters.contains(source.as_str())
            || !characters.contains(canonical.as_str())
            || !redirect_sources.insert(source)
        {
            return Err(invalid_package_code(
                "SYNC_CHARACTER_REFERENCE",
                "redirect must identify one removed identity and a current character in this project",
            ));
        }
    }
    let resolve = |id: &str| -> Option<String> {
        if characters.contains(id) {
            return Some(id.to_owned());
        }
        rows("illustration_character_redirects")
            .iter()
            .find(|row| row.get("source_character_id").and_then(Value::as_str) == Some(id))
            .and_then(|row| row.get("canonical_character_id").and_then(Value::as_str))
            .map(str::to_owned)
    };
    for row in rows("illustration_character_manual_merges") {
        let source = required_string(row, "source_character_id", "SYNC_CHARACTER_REFERENCE")?;
        let target = required_string(row, "target_character_id", "SYNC_CHARACTER_REFERENCE")?;
        let names = required_string(row, "source_names_json", "SYNC_CHARACTER_REFERENCE")?;
        let names: Vec<String> = serde_json::from_str(&names).map_err(invalid_package)?;
        if !redirect_sources.contains(&source)
            || source == target
            || resolve(&source).is_none()
            || resolve(&source) != resolve(&target)
            || names.is_empty()
            || names.iter().any(|name| name.trim().is_empty())
        {
            return Err(invalid_package_code(
                "SYNC_CHARACTER_REFERENCE",
                "manual merge must retain confirmed names and resolve within this project",
            ));
        }
    }
    for row in rows("illustration_asset_character_origins") {
        let id = required_string(row, "asset_id", "SYNC_IMAGE_REFERENCE")?;
        let character = required_string(row, "character_id", "SYNC_CHARACTER_REFERENCE")?;
        let evidence = required_string(row, "evidence", "SYNC_CHARACTER_REFERENCE")?;
        let asset = assets.get(id.as_str()).ok_or_else(|| {
            invalid_package_code(
                "SYNC_IMAGE_REFERENCE",
                "origin asset is outside this project",
            )
        })?;
        if asset.get("purpose").and_then(Value::as_str) != Some("character")
            || resolve(&character).is_none()
            || row.get("identity_name").and_then(Value::as_str).is_none()
            || (!evidence.starts_with("legacy_")
                && row
                    .get("identity_name")
                    .and_then(Value::as_str)
                    .is_none_or(|name| name.trim().is_empty()))
            || !matches!(
                evidence.as_str(),
                "asset_submission"
                    | "generation_request"
                    | "frozen_generation_target"
                    | "legacy_current_owner_uncertain"
                    | "legacy_target_identity_uncertain"
            )
        {
            return Err(invalid_package_code(
                "SYNC_CHARACTER_REFERENCE",
                "asset original identity must remain resolvable in this project",
            ));
        }
    }
    let jobs = rows("image_generation_jobs")
        .iter()
        .filter_map(|r| r.get("id").and_then(Value::as_str))
        .collect::<BTreeSet<_>>();
    let drafts = rows("image_prompt_drafts")
        .iter()
        .filter_map(|r| r.get("id").and_then(Value::as_str))
        .collect::<BTreeSet<_>>();
    let deleted_jobs = rows("illustration_deleted_image_jobs")
        .iter()
        .filter_map(|row| row.get("job_id").and_then(Value::as_str))
        .collect::<BTreeSet<_>>();
    let deleted_drafts = rows("illustration_deleted_prompt_drafts")
        .iter()
        .filter_map(|row| row.get("draft_id").and_then(Value::as_str))
        .collect::<BTreeSet<_>>();
    for row in rows("illustration_deleted_image_jobs") {
        let id = required_string(row, "job_id", "SYNC_IMAGE_HISTORY_REFERENCE")?;
        let job = rows("image_generation_jobs")
            .iter()
            .find(|job| job.get("id").and_then(Value::as_str) == Some(id.as_str()));
        if !jobs.contains(id.as_str())
            || required_i64(row, "deleted_at", "SYNC_IMAGE_HISTORY_REFERENCE")? < 0
            || !job
                .and_then(|job| job.get("status"))
                .and_then(Value::as_str)
                .is_some_and(|status| {
                    matches!(status, "succeeded" | "failed" | "cancelled" | "abandoned")
                })
            || rows("image_job_references").iter().any(|reference| {
                reference.get("job_id").and_then(Value::as_str) == Some(id.as_str())
            })
        {
            return Err(invalid_package_code(
                "SYNC_IMAGE_HISTORY_REFERENCE",
                "deleted history must refer to a terminal unpinned job in this project",
            ));
        }
    }
    for row in rows("illustration_deleted_prompt_drafts") {
        let id = required_string(row, "draft_id", "SYNC_IMAGE_HISTORY_REFERENCE")?;
        if !drafts.contains(id.as_str())
            || required_i64(row, "deleted_at", "SYNC_IMAGE_HISTORY_REFERENCE")? < 0
        {
            return Err(invalid_package_code(
                "SYNC_IMAGE_HISTORY_REFERENCE",
                "deleted prompt draft is outside this project",
            ));
        }
    }
    for row in rows("image_generation_jobs") {
        if row
            .get("id")
            .and_then(Value::as_str)
            .is_some_and(|id| deleted_jobs.contains(id))
        {
            continue;
        }
        if let Some(payload) = row.get("payload_json").and_then(Value::as_str) {
            let job: Value = serde_json::from_str(payload)
                .map_err(|e| invalid_package_code("SYNC_IMAGE_PAYLOAD", e))?;
            if job["request"]["promptDraftId"]
                .as_str()
                .is_some_and(|id| deleted_drafts.contains(id))
            {
                return Err(invalid_package_code(
                    "SYNC_IMAGE_HISTORY_REFERENCE",
                    "a visible job cannot use a deleted prompt draft",
                ));
            }
        }
    }
    for row in rows("illustration_primary_portraits") {
        let character = required_string(row, "character_id", "SYNC_CHARACTER_REFERENCE")?;
        if !characters.contains(character.as_str()) {
            return Err(invalid_package_code(
                "SYNC_CHARACTER_REFERENCE",
                "primary portrait character is outside this project",
            ));
        }
        if let Some(id) = row.get("asset_id").and_then(Value::as_str) {
            let asset = assets.get(id).ok_or_else(|| {
                invalid_package_code(
                    "SYNC_IMAGE_REFERENCE",
                    "primary portrait asset is outside this project",
                )
            })?;
            if asset.get("purpose").and_then(Value::as_str) != Some("character")
                || asset.get("target_id").and_then(Value::as_str) != Some(character.as_str())
            {
                return Err(invalid_package_code(
                    "SYNC_PRIMARY_PORTRAIT_TARGET",
                    "primary portrait must target its own character",
                ));
            }
        } else if row.get("asset_id") != Some(&Value::Null) {
            return Err(invalid_package_code(
                "SYNC_PRIMARY_PORTRAIT_TARGET",
                "primary portrait must explicitly contain an asset or null",
            ));
        }
    }
    for (name, values) in &package.tables {
        if !(name.starts_with("illustration_")
            || name.starts_with("image_")
            || name == "project_cover_images")
        {
            continue;
        }
        for row in values {
            if row
                .get("project_id")
                .and_then(Value::as_str)
                .is_some_and(|id| id != package.project_id)
            {
                return Err(invalid_package_code(
                    "SYNC_IMAGE_PROJECT",
                    "image data belongs to another project",
                ));
            }
            if let Some(payload) = row.get("payload_json").and_then(Value::as_str) {
                let value: Value = serde_json::from_str(payload)
                    .map_err(|e| invalid_package_code("SYNC_IMAGE_PAYLOAD", e))?;
                for (column, key) in [
                    ("project_id", "projectId"),
                    ("id", "id"),
                    ("blob_hash", "blobHash"),
                    ("purpose", "purpose"),
                    ("target_id", "targetId"),
                    ("status", "status"),
                    ("draft_id", "draftId"),
                    ("input_hash", "inputHash"),
                ] {
                    if let Some(expected) = row.get(column) {
                        if value.get(key) != Some(expected) {
                            return Err(invalid_package_code(
                                "SYNC_IMAGE_PAYLOAD",
                                "image payload differs from its indexed fields",
                            ));
                        }
                    }
                }
            }
        }
    }
    for table in [
        "project_cover_images",
        "illustration_placements",
        "image_job_references",
    ] {
        for row in rows(table) {
            let id = required_string(row, "asset_id", "SYNC_IMAGE_REFERENCE")?;
            if !assets.contains_key(id.as_str()) {
                return Err(invalid_package_code(
                    "SYNC_IMAGE_REFERENCE",
                    "referenced image is outside this project package",
                ));
            }
        }
    }
    for row in rows("image_job_references") {
        let job = required_string(row, "job_id", "SYNC_IMAGE_REFERENCE")?;
        if !jobs.contains(job.as_str()) {
            return Err(invalid_package_code(
                "SYNC_IMAGE_REFERENCE",
                "reference job is outside this project",
            ));
        }
        let id = required_string(row, "asset_id", "SYNC_IMAGE_REFERENCE")?;
        if row.get("blob_hash") != assets[id.as_str()].get("blob_hash") {
            return Err(invalid_package_code(
                "SYNC_IMAGE_REFERENCE",
                "reference bytes do not match the selected image",
            ));
        }
    }
    for row in rows("illustration_prompt_tasks") {
        if let Some(id) = row.get("draft_id").and_then(Value::as_str) {
            if !drafts.contains(id) {
                return Err(invalid_package_code(
                    "SYNC_IMAGE_REFERENCE",
                    "prompt task draft is outside this project package",
                ));
            }
        }
    }
    for row in rows("image_asset_references") {
        let id = required_string(row, "asset_id", "SYNC_IMAGE_REFERENCE")?;
        if !assets.contains_key(id.as_str()) {
            return Err(invalid_package_code(
                "SYNC_IMAGE_REFERENCE",
                "derived image is outside this project",
            ));
        }
        if let Some(id) = row.get("reference_asset_id").and_then(Value::as_str) {
            if !assets.contains_key(id) {
                return Err(invalid_package_code(
                    "SYNC_IMAGE_REFERENCE",
                    "source image is outside this project",
                ));
            }
        }
    }
    for table in [
        "illustration_scene_characters",
        "illustration_character_occurrences",
    ] {
        for row in rows(table) {
            let id = required_string(row, "character_id", "SYNC_CHARACTER_REFERENCE")?;
            if !characters.contains(id.as_str()) {
                return Err(invalid_package_code(
                    "SYNC_CHARACTER_REFERENCE",
                    "character is outside this project",
                ));
            }
        }
    }
    if rows("image_generation_jobs")
        .iter()
        .chain(rows("illustration_prompt_tasks"))
        .any(|r| {
            r.get("status")
                .and_then(Value::as_str)
                .is_some_and(|s| matches!(s, "queued" | "sent" | "running"))
        })
    {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_RUNNING_PROJECT",
            "finish or cancel image or prompt generation before synchronizing",
        ));
    }
    Ok(())
}

fn required_string(
    row: &Map<String, Value>,
    column: &str,
    code: &str,
) -> Result<String, StorageError> {
    row.get(column)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| invalid_package_code(code, format!("{column} is missing")))
}

fn required_i64(row: &Map<String, Value>, column: &str, code: &str) -> Result<i64, StorageError> {
    row.get(column)
        .and_then(Value::as_i64)
        .ok_or_else(|| invalid_package_code(code, format!("{column} is missing or invalid")))
}

fn require_blob(blobs: &impl PackageBlobs, hash: &str, code: &str) -> Result<(), StorageError> {
    if blobs.byte_len(hash).is_some() {
        Ok(())
    } else {
        Err(invalid_package_code(
            code,
            format!("blob {hash} is missing"),
        ))
    }
}

fn validate_split_blob(
    bytes: &[u8],
    node_count: i64,
    chapter_count: i64,
) -> Result<(), StorageError> {
    let value: Value = serde_json::from_slice(bytes).map_err(|error| {
        invalid_package_code(
            "SYNC_PACKAGE_SPLIT_BLOB",
            format!("split node blob is invalid JSON: {error}"),
        )
    })?;
    let Some(nodes) = value.get("nodes").and_then(Value::as_array) else {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_SPLIT_BLOB",
            "split node blob must contain a nodes array",
        ));
    };
    if nodes.len() as i64 != node_count {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_SPLIT_INDEX",
            format!(
                "node count {} does not match split index {node_count}",
                nodes.len()
            ),
        ));
    }
    // Older fixtures used scalar placeholder nodes.  For real split nodes,
    // count chapter entries from the node payload and verify the persisted
    // chapter count; scalar fixtures still get structural/hash validation.
    let typed_nodes = nodes
        .iter()
        .filter_map(Value::as_object)
        .collect::<Vec<_>>();
    if typed_nodes.len() == nodes.len() {
        let actual_chapters = typed_nodes
            .iter()
            .filter(|node| node.get("kind").and_then(Value::as_str) == Some("chapter"))
            .count() as i64;
        if actual_chapters != chapter_count {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_CHAPTER_COUNT_MISMATCH",
                format!(
                    "split node blob contains {actual_chapters} chapters, expected {chapter_count}"
                ),
            ));
        }
    }
    Ok(())
}

impl Storage {
    pub(super) fn export_sync_project_package(
        &self,
        project_id: EntityId,
        include_models: bool,
        include_templates: bool,
    ) -> Result<Value, StorageError> {
        let sync_key = self.get_or_create_sync_project_key(project_id)?;
        let mut connection = self.lock()?;
        // Export can repair missing image files from the verified sync cache.
        // Keep that publication and the captured references stable against GC.
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure_project_settings_unlocked_tx(&transaction, project_id)?;
        let active_images:bool=transaction.query_row("SELECT EXISTS(SELECT 1 FROM image_generation_jobs WHERE project_id=?1 AND status IN ('queued','sent','running')) OR EXISTS(SELECT 1 FROM illustration_prompt_tasks WHERE project_id=?1 AND status IN ('queued','running'))",[project_id.to_string()],|row|row.get(0))?;
        if active_images {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_RUNNING_PROJECT",
                "finish or cancel image generation before synchronizing",
            ));
        }
        if transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM video_jobs WHERE project_id=?1
              AND json_extract(input_json,'$.composer') IS NOT NULL AND status NOT IN ('succeeded','failed','cancelled'))",
            [project_id.to_string()], |row| row.get::<_, bool>(0),
        )? {
            return Err(invalid_package_code("SYNC_PACKAGE_VIDEO_ACTIVE", "请先结束项目的在途首帧或视频任务"));
        }
        let mut tables = BTreeMap::new();
        for (table, mut condition) in project_tables() {
            if table == "video_jobs" {
                condition.push_str(" AND status IN ('succeeded','failed','cancelled')");
            }
            tables.insert(
                table.to_owned(),
                dump_rows(&transaction, table, &condition, &project_id.to_string())?,
            );
        }
        let composer = tables
            .get("video_composer_drafts")
            .is_some_and(|rows| !rows.is_empty())
            || tables.get("image_assets").is_some_and(|rows| {
                rows.iter().any(|row| {
                    row.get("purpose").and_then(Value::as_str) == Some("video_first_frame")
                })
            })
            || tables.get("video_jobs").is_some_and(|rows| {
                rows.iter().any(|row| {
                    row.get("input_json")
                        .and_then(Value::as_str)
                        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
                        .is_some_and(|input| !input["composer"].is_null())
                })
            });
        let package_schema = if composer {
            31
        } else {
            tables.remove("video_composer_drafts");
            30
        };
        if include_models {
            let mut model_ids = referenced_ids(&tables, MODEL_BINDING_KEYS);
            model_ids.extend(query_ids(
                &transaction,
                SNAPSHOT_MODEL,
                &project_id.to_string(),
            )?);
            tables.insert(
                "models".into(),
                dump_rows_by_ids(&transaction, "models", "id", &model_ids)?,
            );
        }
        if include_templates {
            let mut template_ids = referenced_template_ids(&tables);
            template_ids.extend(query_ids(
                &transaction,
                SNAPSHOT_TEMPLATE,
                &project_id.to_string(),
            )?);
            tables.insert(
                "templates".into(),
                dump_rows_by_ids(&transaction, "templates", "id", &template_ids)?,
            );
            tables.insert(
                "template_revisions".into(),
                dump_rows_by_ids(
                    &transaction,
                    "template_revisions",
                    "template_id",
                    &template_ids,
                )?,
            );
        }
        let mut hashes = BTreeSet::new();
        for rows in tables.values() {
            for row in rows {
                for (column, value) in row {
                    if is_blob_reference_column(column)
                        && let Some(hash) = value.as_str()
                    {
                        hashes.insert(hash.to_owned());
                    }
                }
            }
        }
        // A previous sync catalog may contain a complete, checksummed copy of
        // the package.  Recover a missing immutable file from that copy before
        // giving up on preview.  The fallback is deliberately project-scoped
        // and every byte is verified against its content hash, so an old
        // catalog cannot silently supply unrelated data.
        let backup_blobs = load_sync_backup_blobs(&transaction, project_id)?;
        let mut blobs = BTreeMap::new();
        for hash in hashes {
            let bytes = match self.blobs.read(&hash) {
                Ok(bytes) => bytes,
                Err(StorageError::BlobMissing(_)) => {
                    let Some(bytes) = backup_blobs.get(&hash) else {
                        return Err(invalid_package_code(
                            "SYNC_PROJECT_BLOB_MISSING",
                            format!(
                                "project {project_id} blob {hash} is missing from the blob store and no verified sync backup is available"
                            ),
                        ));
                    };
                    self.blobs.publish(bytes)?;
                    #[cfg(test)]
                    super::illustrations::concurrency_tests::notify(
                        &hash,
                        super::illustrations::concurrency_tests::HookPoint::AfterImagePublish,
                    );
                    bytes.clone()
                }
                Err(error) => return Err(error),
            };
            blobs.insert(hash, BASE64.encode(bytes));
        }
        let (source_hash, split_revision, chapter_count) = transaction.query_row(
            "SELECT sr.blob_hash, s.current_split_revision, COALESCE((SELECT chapter_count FROM split_revisions sp WHERE sp.source_id=s.id AND sp.revision=s.current_split_revision),0) FROM sources s LEFT JOIN source_revisions sr ON sr.source_id=s.id AND sr.revision=s.current_revision WHERE s.project_id=?1",
            [project_id.to_string()],
            |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?)),
        ).optional()?.unwrap_or((None, 0, 0));
        let rewritten_chapter_count: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM rewrite_current rc JOIN sources s ON s.id=rc.source_id WHERE s.project_id=?1",
            [project_id.to_string()], |row| row.get(0)
        ).unwrap_or(0);
        transaction.commit()?;
        serde_json::to_value(ProjectPackage {
            package_version: 3,
            schema_version: package_schema,
            project_id: project_id.to_string(),
            sync_key,
            source_hash,
            split_revision: Some(split_revision),
            chapter_count,
            rewritten_chapter_count,
            tables,
            blobs,
        })
        .map_err(invalid_package)
    }

    pub(super) fn import_sync_project_package(
        &self,
        entity: &SyncEntityRecord,
    ) -> Result<(), StorageError> {
        let payload = entity.payload_json.as_deref().ok_or_else(|| {
            invalid_package_code("SYNC_PACKAGE_MISSING", "missing project package")
        })?;
        let mut package: ProjectPackage = serde_json::from_str(payload)
            .map_err(|error| invalid_package_code("SYNC_PACKAGE_JSON", error))?;
        let compatible = (package.package_version == 3
            && matches!(package.schema_version, 24 | 25 | 26 | 27 | 29 | 30 | 31))
            || (matches!(package.package_version, 1 | 2) && package.schema_version == 22);
        if !compatible {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_VERSION",
                "unsupported project package version",
            ));
        }
        if package.schema_version < 28
            && [
                "illustration_deleted_image_jobs",
                "illustration_deleted_prompt_drafts",
            ]
            .iter()
            .any(|table| package.tables.contains_key(*table))
        {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_VERSION",
                "deleted generation history requires schema version 28",
            ));
        }
        if package.schema_version < 27
            && [
                "illustration_character_manual_merges",
                "illustration_asset_character_origins",
                "illustration_identity_recovery",
            ]
            .iter()
            .any(|table| package.tables.contains_key(*table))
        {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_VERSION",
                "character evidence and asset origins require schema version 27",
            ));
        }
        if package.schema_version < 26
            && package
                .tables
                .contains_key("illustration_character_redirects")
        {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_VERSION",
                "character redirect data requires schema version 26",
            ));
        }
        if package.schema_version < 25
            && package
                .tables
                .contains_key("illustration_primary_portraits")
        {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_VERSION",
                "primary portrait data requires schema version 25",
            ));
        }
        let project_id = EntityId::parse_str(&entity.entity_id).map_err(invalid_package)?;
        let owned_tables = project_tables();
        let allowed = owned_tables
            .iter()
            .map(|(table, _)| *table)
            .chain(["models", "templates", "template_revisions"])
            .collect::<BTreeSet<_>>();
        if package
            .tables
            .keys()
            .any(|table| !allowed.contains(table.as_str()))
        {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_TABLE",
                "unexpected project table",
            ));
        }
        if package.package_version >= 2 {
            let source_rows = package
                .tables
                .get("sources")
                .map(Vec::as_slice)
                .unwrap_or_default();
            if source_rows.len() != 1 {
                return Err(invalid_package_code(
                    "SYNC_PACKAGE_SOURCE_COUNT",
                    "project package must contain exactly one source",
                ));
            }
            let source = &source_rows[0];
            let current_revision = source
                .get("current_revision")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let current_split = source
                .get("current_split_revision")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            if current_revision <= 0
                || (current_split <= 0 && package.chapter_count > 0)
                || package.split_revision != Some(current_split)
            {
                return Err(invalid_package_code(
                    "SYNC_PACKAGE_SOURCE_STATE_MISMATCH",
                    "source current revision or split revision is incomplete",
                ));
            }
            let split_count = package
                .tables
                .get("split_revisions")
                .into_iter()
                .flatten()
                .find(|row| row.get("revision").and_then(Value::as_i64) == Some(current_split))
                .and_then(|row| row.get("chapter_count").and_then(Value::as_i64))
                .unwrap_or(-1);
            if current_split > 0 && split_count != package.chapter_count {
                return Err(invalid_package_code(
                    "SYNC_PACKAGE_CHAPTER_COUNT_MISMATCH",
                    "chapter count does not match split revision",
                ));
            }
        }
        if package
            .tables
            .get("projects")
            .is_none_or(|rows| rows.len() != 1)
        {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_ROOT_COUNT",
                "project package must contain exactly one root",
            ));
        }
        // Decode and validate before taking the writer lock. Publication must
        // wait for that lock so GC cannot remove deduplicated files before the
        // imported references become visible.
        let mut decoded_blobs = BTreeMap::new();
        for (hash, encoded) in &package.blobs {
            let bytes = BASE64
                .decode(encoded)
                .map_err(|error| invalid_package_code("SYNC_PACKAGE_BLOB_ENCODING", error))?;
            if sync_sha256_hex(&bytes) != *hash {
                return Err(invalid_package_code(
                    "SYNC_PACKAGE_BLOB_CHECKSUM",
                    format!("project blob checksum mismatch for {hash}"),
                ));
            }
            decoded_blobs.insert(hash.clone(), bytes);
        }
        if package.package_version >= 2 {
            if package.sync_key.trim().is_empty() {
                return Err(invalid_package_code(
                    "SYNC_PACKAGE_IDENTITY",
                    "project package identity is incomplete",
                ));
            }
            validate_package_integrity(&package, project_id, &decoded_blobs)?;
        }
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute_batch("PRAGMA defer_foreign_keys = ON;")?;
        ensure_project_settings_unlocked_tx(&transaction, project_id)?;
        history::merge_local_deletions(&transaction, &mut package, project_id)?;
        let has_images:bool=transaction.query_row("SELECT EXISTS(SELECT 1 FROM image_assets WHERE project_id=?1) OR EXISTS(SELECT 1 FROM image_prompt_drafts WHERE project_id=?1) OR EXISTS(SELECT 1 FROM illustration_characters WHERE project_id=?1) OR EXISTS(SELECT 1 FROM illustration_prompt_tasks WHERE project_id=?1)",[project_id.to_string()],|row|row.get(0))?;
        let has_primary_choices: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM illustration_primary_portraits WHERE project_id=?1)",
            [project_id.to_string()],
            |row| row.get(0),
        )?;
        let has_redirects: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM illustration_character_redirects WHERE project_id=?1)",
            [project_id.to_string()],
            |row| row.get(0),
        )?;
        if package.schema_version < 27 && has_images {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_VERSION",
                "older package cannot replace conservative character identity evidence; upgrade the sending app",
            ));
        }
        if package.schema_version < 26 && has_redirects {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_VERSION",
                "older package cannot replace canonical character redirects; upgrade the sending app",
            ));
        }
        if package.schema_version < 25 && has_primary_choices {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_VERSION",
                "older package cannot replace explicit primary portrait choices; upgrade the sending app",
            ));
        }
        if package.package_version < 3 && has_images {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_VERSION",
                "legacy package cannot replace a project containing illustration data",
            ));
        }
        let (has_video, active_video): (bool, bool) = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM video_jobs WHERE project_id=?1) OR EXISTS(SELECT 1 FROM video_frames WHERE project_id=?1) OR EXISTS(SELECT 1 FROM video_prompt_drafts WHERE project_id=?1), EXISTS(SELECT 1 FROM video_jobs WHERE project_id=?1 AND status NOT IN ('succeeded','failed','cancelled'))",
            [project_id.to_string()], |row| Ok((row.get(0)?,row.get(1)?)),
        )?;
        if active_video || (has_video && package.schema_version < 30) {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_VIDEO_ACTIVE",
                "resolve current video tasks and use a video-capable sender before replacing the project",
            ));
        }
        if package.schema_version < 31 && transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM video_composer_drafts WHERE project_id=?1)
                OR EXISTS(SELECT 1 FROM video_jobs WHERE project_id=?1 AND json_extract(input_json,'$.composer') IS NOT NULL)
                OR EXISTS(SELECT 1 FROM image_assets WHERE project_id=?1 AND purpose='video_first_frame')",
            [project_id.to_string()], |row| row.get::<_, bool>(0),
        )? {
            return Err(invalid_package_code("SYNC_PACKAGE_VIDEO_SCHEMA",
                "请升级发送端应用，保护项目的场景首帧和视频定制记录。"));
        }
        let active_images = history::has_blocking_tasks(&transaction, &package, project_id)?;
        if active_images {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_RUNNING_PROJECT",
                "finish image generation or explicitly abandon unknown outcomes before replacing this project",
            ));
        }
        if package.package_version >= 2 {
            let source_id = package
                .tables
                .get("sources")
                .and_then(|rows| rows.first())
                .and_then(|row| row.get("id"))
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    invalid_package_code("SYNC_PACKAGE_SOURCE_ID", "source id is missing")
                })?;
            let root_name = package
                .tables
                .get("projects")
                .and_then(|rows| rows.first())
                .map(|row| required_string(row, "name", "SYNC_PACKAGE_ROOT_NAME"))
                .transpose()?
                .ok_or_else(|| {
                    invalid_package_code("SYNC_PACKAGE_ROOT_NAME", "project name is missing")
                })?;
            let source_owner: Option<String> = transaction
                .query_row(
                    "SELECT project_id FROM sources WHERE id = ?1",
                    [source_id],
                    |row| row.get(0),
                )
                .optional()?;
            if source_owner
                .as_deref()
                .is_some_and(|owner| owner != project_id.to_string())
            {
                return Err(invalid_package_code(
                    "SYNC_PACKAGE_SOURCE_ID_CONFLICT",
                    "source id is already owned by another local project",
                ));
            }
            let sync_key_owner: Option<String> = transaction
                .query_row(
                    "SELECT project_id FROM sync_project_keys WHERE sync_key = ?1",
                    [package.sync_key.as_str()],
                    |row| row.get(0),
                )
                .optional()?;
            if sync_key_owner
                .as_deref()
                .is_some_and(|owner| owner != project_id.to_string())
            {
                return Err(invalid_package_code(
                    "SYNC_PACKAGE_SYNC_KEY_CONFLICT",
                    "sync key is already linked to another local project",
                ));
            }
            let target_exists: Option<String> = transaction
                .query_row(
                    "SELECT id FROM projects WHERE id = ?1",
                    [project_id.to_string()],
                    |row| row.get(0),
                )
                .optional()?;
            if target_exists.is_none() {
                let same_name: Option<String> = transaction
                    .query_row(
                        "SELECT id FROM projects WHERE lower(trim(name)) = lower(trim(?1)) LIMIT 1",
                        [root_name.as_str()],
                        |row| row.get(0),
                    )
                    .optional()?;
                if same_name.is_some() {
                    return Err(invalid_package_code(
                        "SYNC_PACKAGE_NAME_CONFLICT",
                        "same-name local project requires an existing sync link",
                    ));
                }
            }
        }
        ensure_dependency_placeholders(&transaction, &mut package.tables)?;
        // Import dependencies without overwriting independently newer model
        // or prompt catalogs. A unique name association supplies a local ID.
        let mut mapping = BTreeMap::new();
        mapping.insert(package.project_id.clone(), project_id.to_string());
        for (table, name_column) in [("templates", "name"), ("models", "display_name")] {
            for row in package.tables.get(table).into_iter().flatten() {
                let Some(id) = row.get("id").and_then(Value::as_str) else {
                    return Err(invalid_package("dependency missing id"));
                };
                let name = row
                    .get(name_column)
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let existing: Option<String> = transaction.query_row(&format!("SELECT id FROM {table} WHERE id = ?1 OR lower(trim({name_column})) = lower(trim(?2)) ORDER BY (id = ?1) DESC LIMIT 1"), params![id, name], |row| row.get(0)).optional()?;
                if let Some(existing) = existing {
                    mapping.insert(id.to_owned(), existing);
                }
            }
        }
        for rows in package.tables.values_mut() {
            for row in rows {
                for value in row.values_mut() {
                    remap_value(value, &mapping);
                }
            }
        }
        // The package was validated against the peer root above.  Once the
        // peer id is remapped to the local sync-link id, validate the same
        // relationships again so an old/empty shell cannot silently retain a
        // source or snapshot belonging to another project.
        if package.package_version >= 2 {
            let remapped_root = package
                .tables
                .get("projects")
                .and_then(|rows| rows.first())
                .and_then(|row| row.get("id"))
                .and_then(Value::as_str);
            if remapped_root != Some(project_id.to_string().as_str()) {
                return Err(invalid_package_code(
                    "SYNC_PACKAGE_TARGET_MISMATCH",
                    "project root did not map to the requested local project",
                ));
            }
            let remapped_source_project = package
                .tables
                .get("sources")
                .and_then(|rows| rows.first())
                .and_then(|row| row.get("project_id"))
                .and_then(Value::as_str);
            if remapped_source_project != Some(project_id.to_string().as_str()) {
                return Err(invalid_package_code(
                    "SYNC_PACKAGE_SOURCE_PROJECT_MISMATCH",
                    "remapped source does not belong to requested local project",
                ));
            }
        }
        for table in ["pipeline_runs", "summary_runs"] {
            if package.tables.get(table).into_iter().flatten().any(|row| {
                row.get("status")
                    .and_then(Value::as_str)
                    .is_some_and(|status| matches!(status, "queued" | "running" | "stopping"))
            }) {
                return Err(invalid_package_code(
                    "SYNC_PACKAGE_RUNNING_PROJECT",
                    "running project packages are prohibited",
                ));
            }
        }
        // Immutable publication, registration and every imported reference are
        // serialized with image deletion/GC, including other Storage instances.
        // A failed transaction may leave collectible files, never live rows
        // referring to files collected between publication and reference commit.
        for bytes in decoded_blobs.values() {
            let blob = self.blobs.publish(bytes)?;
            #[cfg(test)]
            super::illustrations::concurrency_tests::notify(
                &blob.hash,
                super::illustrations::concurrency_tests::HookPoint::AfterImagePublish,
            );
            transaction.execute(
                "INSERT OR IGNORE INTO blobs(hash, byte_len, created_at) VALUES (?1, ?2, ?3)",
                params![blob.hash, blob.byte_len, super::now()],
            )?;
        }
        // Clear in reverse dependency order. All related rows are selected
        // using the existing local root; global catalog dependencies remain.
        for (table, condition) in owned_tables.iter().rev() {
            transaction.execute(
                &format!("DELETE FROM {table} WHERE {condition}"),
                [project_id.to_string()],
            )?;
        }
        for table in ["models", "templates", "template_revisions"] {
            insert_rows(
                &transaction,
                table,
                package
                    .tables
                    .get(table)
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
                true,
            )?;
        }
        for (table, _) in &owned_tables {
            insert_rows(
                &transaction,
                table,
                package
                    .tables
                    .get(*table)
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
                false,
            )?;
        }
        if package.schema_version < 25 {
            super::illustrations::backfill_primary_portraits(&transaction, Some(project_id))?;
        }
        if package.schema_version < 26 {
            super::illustrations::reconcile_character_identities(&transaction, project_id, &[])?;
        }
        if package.schema_version < 27 {
            super::illustrations::repair_legacy_character_identities(
                &transaction,
                Some(project_id),
            )?;
        }
        if package.schema_version < 28 {
            super::illustrations::backfill_abandoned_history(&transaction, Some(project_id))?;
        }
        // Template snapshots are project-owned rows and are inserted above;
        // only now can placeholder templates be promoted to the revision that
        // the imported project actually references.
        repair_imported_template_revisions(&transaction, project_id)?;
        if package.package_version >= 2 && !package.sync_key.trim().is_empty() {
            transaction.execute(
                "INSERT INTO sync_project_keys(project_id,sync_key,created_at) VALUES (?1,?2,?3) ON CONFLICT(project_id) DO UPDATE SET sync_key=excluded.sync_key",
                params![project_id.to_string(), package.sync_key, super::now()],
            )?;
        }
        if package.package_version >= 2 {
            let actual: i64 = transaction.query_row(
                "SELECT COALESCE((SELECT chapter_count FROM split_revisions sp JOIN sources s ON s.id=sp.source_id WHERE s.project_id=?1 AND sp.revision=s.current_split_revision),0)",
                [project_id.to_string()], |row| row.get(0)
            )?;
            if actual != package.chapter_count {
                return Err(invalid_package("post-import chapter count mismatch"));
            }
            let actual_rewrites: i64 = transaction.query_row(
                "SELECT COUNT(*) FROM rewrite_current rc JOIN sources s ON s.id=rc.source_id WHERE s.project_id=?1",
                [project_id.to_string()], |row| row.get(0)
            )?;
            if actual_rewrites != package.rewritten_chapter_count {
                return Err(invalid_package_code(
                    "SYNC_PACKAGE_REWRITTEN_COUNT_MISMATCH",
                    "post-import rewritten chapter count mismatch",
                ));
            }
            let actual_source_hash: Option<String> = transaction.query_row(
                "SELECT sr.blob_hash FROM source_revisions sr JOIN sources s ON s.id=sr.source_id WHERE s.project_id=?1 AND sr.revision=s.current_revision",
                [project_id.to_string()], |row| row.get(0)
            ).optional()?;
            if actual_source_hash != package.source_hash {
                return Err(invalid_package_code(
                    "SYNC_PACKAGE_SOURCE_HASH_MISMATCH",
                    "post-import source hash mismatch",
                ));
            }
            validate_imported_workspace(&transaction, project_id, &decoded_blobs)?;
        }
        transaction.commit()?;
        Ok(())
    }
}

/// Read verified blob bytes from the last persisted project package, if one
/// exists.  Sync catalog payloads are treated as an optional repair cache: a
/// malformed payload or a checksum mismatch is ignored, while the current
/// export still reports the actual missing hash with a structured code.
fn load_sync_backup_blobs(
    connection: &Connection,
    project_id: EntityId,
) -> Result<BTreeMap<String, Vec<u8>>, StorageError> {
    let payload: Option<String> = connection
        .query_row(
            "SELECT payload_json FROM sync_entities WHERE scope = 'projects' AND entity_kind = 'project' AND entity_id = ?1",
            [project_id.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    let Some(payload) = payload else {
        return Ok(BTreeMap::new());
    };
    let Ok(value) = serde_json::from_str::<Value>(&payload) else {
        return Ok(BTreeMap::new());
    };
    let Some(entries) = value.get("blobs").and_then(Value::as_object) else {
        return Ok(BTreeMap::new());
    };
    let mut verified = BTreeMap::new();
    for (hash, encoded) in entries {
        let Some(encoded) = encoded.as_str() else {
            continue;
        };
        let Ok(bytes) = BASE64.decode(encoded) else {
            continue;
        };
        if sync_sha256_hex(&bytes) == *hash {
            verified.insert(hash.clone(), bytes);
        }
    }
    Ok(verified)
}

fn is_blob_reference_column(column: &str) -> bool {
    matches!(
        column,
        "blob_hash"
            | "frame_blob_hash"
            | "working_blob_hash"
            | "node_blob_hash"
            | "result_blob_hash"
            | "replacement_blob_hash"
    )
}

fn dump_rows(
    connection: &Connection,
    table: &str,
    condition: &str,
    project_id: &str,
) -> Result<Vec<Map<String, Value>>, StorageError> {
    let project_id = project_id.replace('\'', "''");
    let condition = condition.replace("?1", &format!("'{project_id}'"));
    let mut statement = connection.prepare(&format!("SELECT * FROM {table} WHERE {condition}"))?;
    let columns = statement
        .column_names()
        .iter()
        .map(|name| (*name).to_owned())
        .collect::<Vec<_>>();
    let rows = statement.query_map([], |row| {
        let mut object = Map::new();
        for (index, column) in columns.iter().enumerate() {
            let value = match row.get_ref(index)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(number) => json!(number),
                ValueRef::Real(number) => json!(number),
                ValueRef::Text(bytes) => Value::String(String::from_utf8_lossy(bytes).into_owned()),
                ValueRef::Blob(bytes) => json!({"sqliteBlob": BASE64.encode(bytes)}),
            };
            object.insert(column.clone(), value);
        }
        Ok(object)
    })?;
    let mut rows = rows.collect::<Result<Vec<_>, _>>()?;
    rows.sort_by_cached_key(|row| serde_json::to_string(row).unwrap_or_default());
    Ok(rows)
}

fn dump_rows_by_ids(
    connection: &Connection,
    table: &str,
    column: &str,
    ids: &BTreeSet<String>,
) -> Result<Vec<Map<String, Value>>, StorageError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let quoted = ids
        .iter()
        .map(|id| format!("'{}'", id.replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(",");
    dump_rows(connection, table, &format!("{column} IN ({quoted})"), "")
}

fn query_ids(
    connection: &Connection,
    query: &str,
    project_id: &str,
) -> Result<BTreeSet<String>, StorageError> {
    let mut statement = connection.prepare(query)?;
    let rows = statement.query_map([project_id], |row| row.get::<_, String>(0))?;
    Ok(rows.collect::<Result<BTreeSet<_>, _>>()?)
}

fn referenced_ids(
    tables: &BTreeMap<String, Vec<Map<String, Value>>>,
    keys: &[&str],
) -> BTreeSet<String> {
    referenced_ids_in_rows(tables.values().flatten(), keys)
}

fn referenced_ids_in_rows<'a>(
    rows: impl Iterator<Item = &'a Map<String, Value>>,
    keys: &[&str],
) -> BTreeSet<String> {
    fn visit(value: &Value, keys: &[&str], ids: &mut BTreeSet<String>) {
        match value {
            Value::Object(map) => {
                for (key, value) in map {
                    if keys.iter().any(|candidate| key == candidate) {
                        if let Some(id) = value.as_str() {
                            if uuid::Uuid::parse_str(id).is_ok() {
                                ids.insert(id.to_owned());
                            }
                        }
                    }
                    visit(value, keys, ids);
                }
            }
            Value::Array(values) => values.iter().for_each(|value| visit(value, keys, ids)),
            Value::String(text) => {
                if let Ok(parsed) = serde_json::from_str::<Value>(text) {
                    visit(&parsed, keys, ids);
                }
            }
            _ => {}
        }
    }
    let mut ids = BTreeSet::new();
    for row in rows {
        for (key, value) in row {
            if keys.contains(&key.as_str())
                && let Some(id) = value.as_str()
                && EntityId::parse_str(id).is_ok()
            {
                ids.insert(id.to_owned());
            }
            visit(value, keys, &mut ids);
        }
    }
    ids
}

/// v5 drawing contexts freeze a template snapshot under context.promptTemplate,
/// whose `id` must not be mistaken for every unrelated record's generic id.
fn referenced_template_ids(tables: &BTreeMap<String, Vec<Map<String, Value>>>) -> BTreeSet<String> {
    let mut ids = referenced_ids(tables, &["templateId", "template_id"]);
    ids.extend(referenced_drawing_template_ids(tables));
    ids
}

fn referenced_drawing_template_ids(
    tables: &BTreeMap<String, Vec<Map<String, Value>>>,
) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for table in ["image_prompt_drafts", "illustration_prompt_tasks"] {
        for row in tables.get(table).into_iter().flatten() {
            // Parse only the database record, never JSON-shaped novel/prompt
            // strings contained inside its user-authored material fields.
            let payload = row
                .get("payload_json")
                .and_then(Value::as_str)
                .and_then(|text| serde_json::from_str::<Value>(text).ok());
            if let Some(id) = payload
                .as_ref()
                .and_then(|value| value.pointer("/context/promptTemplate/id"))
                .and_then(Value::as_str)
                .filter(|id| EntityId::parse_str(id).is_ok())
            {
                ids.insert(id.to_owned());
            }
        }
    }
    ids
}

/// A project package may intentionally omit global model/template catalogs.
/// Keep the project snapshot's foreign keys valid with empty local bindings;
/// users can replace them from project settings after the import. These rows
/// carry no provider configuration, template content, or credential reference.
fn ensure_dependency_placeholders(
    transaction: &rusqlite::Transaction<'_>,
    tables: &mut BTreeMap<String, Vec<Map<String, Value>>>,
) -> Result<(), StorageError> {
    let model_ids = referenced_ids(tables, MODEL_BINDING_KEYS);
    let model_rows = tables.entry("models".to_owned()).or_default();
    for id in model_ids {
        if model_rows
            .iter()
            .any(|row| row.get("id").and_then(Value::as_str) == Some(id.as_str()))
        {
            continue;
        }
        let exists = transaction
            .query_row("SELECT 1 FROM models WHERE id = ?1", [&id], |row| {
                row.get::<_, i64>(0)
            })
            .optional()?;
        if exists.is_some() {
            continue;
        }
        let short_id = id.chars().take(8).collect::<String>();
        model_rows.push(Map::from_iter([
            ("id".to_owned(), Value::String(id.clone())),
            ("provider".to_owned(), Value::String("custom".to_owned())),
            (
                "model_id".to_owned(),
                Value::String(format!("imported-{short_id}")),
            ),
            (
                "display_name".to_owned(),
                Value::String(format!("待配置模型 {short_id}")),
            ),
            ("config_json".to_owned(), Value::String("{}".to_owned())),
            ("revision".to_owned(), Value::from(1)),
            ("credential_ref".to_owned(), Value::String(String::new())),
            ("is_default".to_owned(), Value::from(0)),
            (
                "config_hash".to_owned(),
                Value::String(sync_sha256_hex(b"{}")),
            ),
            // Project-only packages deliberately do not carry model
            // configuration or credentials. Keep the FK dependency hidden
            // from the active model catalog.
            ("deleted_at".to_owned(), Value::from(super::now())),
        ]));
    }

    let template_ids = referenced_template_ids(tables);
    let template_rows = tables.entry("templates".to_owned()).or_default();
    for id in template_ids {
        if template_rows
            .iter()
            .any(|row| row.get("id").and_then(Value::as_str) == Some(id.as_str()))
        {
            continue;
        }
        let exists = transaction
            .query_row("SELECT 1 FROM templates WHERE id = ?1", [&id], |row| {
                row.get::<_, i64>(0)
            })
            .optional()?;
        if exists.is_some() {
            continue;
        }
        let short_id = id.chars().take(8).collect::<String>();
        template_rows.push(Map::from_iter([
            ("id".to_owned(), Value::String(id)),
            (
                "name".to_owned(),
                Value::String(format!("待配置模板 {short_id}")),
            ),
            ("current_revision".to_owned(), Value::from(0)),
            ("current_revision_id".to_owned(), Value::Null),
            ("external_id".to_owned(), Value::Null),
            // Project-only packages carry the immutable snapshot content, not
            // a global prompt template catalog entry.
            ("deleted_at".to_owned(), Value::from(super::now())),
        ]));
    }

    // A project package may intentionally omit the global template catalog.
    // Project snapshots still retain immutable template snapshots, though,
    // and the workbench needs a readable template revision when it rebuilds
    // project settings. Promote each project-local snapshot into a minimal
    // template revision so a scoped `projects` transfer remains self-contained.
    // The revision points at the already checksummed snapshot blob; no prompt
    // or credential is copied into the global catalog.
    let snapshots = tables
        .get("template_snapshots")
        .cloned()
        .unwrap_or_default();
    let revisions = tables.entry("template_revisions".to_owned()).or_default();
    for snapshot in snapshots {
        let Some(template_id) = snapshot.get("template_id").and_then(Value::as_str) else {
            continue;
        };
        let Some(revision) = snapshot.get("template_revision").and_then(Value::as_i64) else {
            continue;
        };
        let Some(blob_hash) = snapshot.get("blob_hash").and_then(Value::as_str) else {
            continue;
        };
        if revisions.iter().any(|row| {
            row.get("template_id").and_then(Value::as_str) == Some(template_id)
                && row.get("revision").and_then(Value::as_i64) == Some(revision)
        }) {
            continue;
        }
        revisions.push(Map::from_iter([
            (
                "id".to_owned(),
                Value::String(EntityId::new_v4().to_string()),
            ),
            (
                "template_id".to_owned(),
                Value::String(template_id.to_owned()),
            ),
            ("revision".to_owned(), Value::from(revision)),
            ("blob_hash".to_owned(), Value::String(blob_hash.to_owned())),
            (
                "created_at".to_owned(),
                snapshot
                    .get("created_at")
                    .cloned()
                    .unwrap_or_else(|| Value::from(super::now())),
            ),
        ]));
    }
    Ok(())
}

fn repair_imported_template_revisions(
    transaction: &rusqlite::Transaction<'_>,
    project_id: EntityId,
) -> Result<(), StorageError> {
    // Only repair placeholders or older local revisions. A separately synced
    // global template with a newer revision remains authoritative.
    transaction.execute(
        "UPDATE templates SET current_revision = (SELECT MAX(tr.revision) FROM template_revisions tr JOIN template_snapshots ts ON ts.template_id = tr.template_id AND ts.template_revision = tr.revision WHERE ts.project_id = ?1 AND ts.template_id = templates.id), current_revision_id = (SELECT tr.id FROM template_revisions tr JOIN template_snapshots ts ON ts.template_id = tr.template_id AND ts.template_revision = tr.revision WHERE ts.project_id = ?1 AND ts.template_id = templates.id ORDER BY tr.revision DESC, tr.id DESC LIMIT 1) WHERE id IN (SELECT template_id FROM template_snapshots WHERE project_id = ?1) AND current_revision < (SELECT MAX(ts.template_revision) FROM template_snapshots ts WHERE ts.project_id = ?1 AND ts.template_id = templates.id)",
        [project_id.to_string()],
    )?;
    Ok(())
}

fn insert_rows(
    connection: &Connection,
    table: &str,
    rows: &[Map<String, Value>],
    ignore_existing: bool,
) -> Result<(), StorageError> {
    let mut statement = connection.prepare(&format!("PRAGMA table_info({table})"))?;
    let columns = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<BTreeSet<_>, _>>()?;
    for row in rows {
        if row.is_empty() || row.keys().any(|column| !columns.contains(column)) {
            return Err(invalid_package("project row contains unexpected columns"));
        }
        let names = row
            .keys()
            .map(|name| format!("\"{name}\""))
            .collect::<Vec<_>>()
            .join(",");
        let placeholders = vec!["?"; row.len()].join(",");
        let values = row.values().map(sql_value).collect::<Result<Vec<_>, _>>()?;
        let conflict = if ignore_existing { "OR IGNORE " } else { "" };
        connection.execute(
            &format!("INSERT {conflict}INTO {table}({names}) VALUES ({placeholders})"),
            params_from_iter(values),
        )?;
    }
    Ok(())
}

fn sql_value(value: &Value) -> Result<SqlValue, StorageError> {
    match value {
        Value::Null => Ok(SqlValue::Null),
        Value::Bool(value) => Ok(SqlValue::Integer(i64::from(*value))),
        Value::Number(value) if value.is_i64() => {
            Ok(SqlValue::Integer(value.as_i64().unwrap_or_default()))
        }
        Value::Number(value) => value
            .as_f64()
            .map(SqlValue::Real)
            .ok_or_else(|| invalid_package("invalid number")),
        Value::String(value) => Ok(SqlValue::Text(value.clone())),
        Value::Object(map) if map.len() == 1 && map.contains_key("sqliteBlob") => BASE64
            .decode(map["sqliteBlob"].as_str().unwrap_or_default())
            .map(SqlValue::Blob)
            .map_err(invalid_package),
        _ => Err(invalid_package("project row is not a scalar")),
    }
}

fn validate_imported_workspace(
    transaction: &rusqlite::Transaction<'_>,
    project_id: EntityId,
    decoded_blobs: &impl PackageBlobs,
) -> Result<(), StorageError> {
    let source: Option<(String, i64, i64, Option<String>, Option<String>)> = transaction
        .query_row(
            "SELECT id, current_revision, current_split_revision, current_revision_id, current_split_revision_id FROM sources WHERE project_id = ?1",
            [project_id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .optional()?;
    let Some((source_id, current_revision, current_split, current_revision_id, current_split_id)) =
        source
    else {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_WORKSPACE_MISSING",
            "imported project has no readable source",
        ));
    };
    let current_source: (String, String, i64) = transaction
        .query_row(
            "SELECT id, blob_hash, byte_len FROM source_revisions WHERE source_id = ?1 AND revision = ?2",
            params![source_id, current_revision],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(|error| match error {
            rusqlite::Error::QueryReturnedNoRows => invalid_package_code(
                "SYNC_PACKAGE_WORKSPACE_MISSING",
                "imported project has no current source revision",
            ),
            other => StorageError::Sqlite(other),
        })?;
    if current_revision_id.as_deref() != Some(current_source.0.as_str()) {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_SOURCE_REVISION_LINK",
            "imported source current revision link is unreadable",
        ));
    }
    let source_byte_len = decoded_blobs.byte_len(&current_source.1).ok_or_else(|| {
        invalid_package_code(
            "SYNC_PACKAGE_WORKSPACE_MISSING",
            "current source blob is missing",
        )
    })?;
    if i64::try_from(source_byte_len).ok() != Some(current_source.2) {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_SOURCE_BLOB",
            "current source blob cannot be read or verified",
        ));
    }
    if current_split == 0 {
        if current_split_id.is_some() {
            return Err(invalid_package_code(
                "SYNC_PACKAGE_SPLIT_REVISION_LINK",
                "source points at a missing current split",
            ));
        }
        return Ok(());
    }
    let split: (String, i64, String, i64, i64) = transaction
        .query_row(
            "SELECT id, source_revision, node_blob_hash, node_count, chapter_count FROM split_revisions WHERE source_id = ?1 AND revision = ?2",
            params![source_id, current_split],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .map_err(|error| match error {
            rusqlite::Error::QueryReturnedNoRows => invalid_package_code(
                "SYNC_PACKAGE_WORKSPACE_MISSING",
                "imported project has no current split revision",
            ),
            other => StorageError::Sqlite(other),
        })?;
    if split.0 != current_split_id.unwrap_or_default() || split.1 != current_revision {
        return Err(invalid_package_code(
            "SYNC_PACKAGE_SPLIT_REVISION_LINK",
            "imported current split is not bound to current source",
        ));
    }
    require_blob(decoded_blobs, &split.2, "SYNC_PACKAGE_SPLIT_BLOB")?;
    validate_split_blob(&decoded_blobs.read(&split.2)?, split.3, split.4)
}

fn remap_value(value: &mut Value, mapping: &BTreeMap<String, String>) {
    match value {
        Value::String(text) => {
            if let Some(replacement) = mapping.get(text) {
                *text = replacement.clone();
            } else if (text.starts_with('{') || text.starts_with('['))
                && let Ok(mut nested) = serde_json::from_str::<Value>(text)
            {
                remap_value(&mut nested, mapping);
                *text = nested.to_string();
            }
        }
        Value::Array(values) => values
            .iter_mut()
            .for_each(|value| remap_value(value, mapping)),
        Value::Object(map) => map
            .values_mut()
            .for_each(|value| remap_value(value, mapping)),
        _ => {}
    }
}

fn invalid_package(error: impl std::fmt::Display) -> StorageError {
    StorageError::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        error.to_string(),
    ))
}

fn invalid_package_code(code: &str, error: impl std::fmt::Display) -> StorageError {
    invalid_package(format!("{code}: {error}"))
}
