//! SQLite persistence and immutable content storage.
//!
//! The storage API is intentionally independent from Tauri and HTTP. Both
//! hosts can construct a [`Storage`] and call the same repository methods.

mod app_updates;

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use renovel_domain::{
    ApprovedSceneSet, DerivedInvalidation, EntityId, ExportSnapshot, ExportSnapshotRecord,
    GlobalConfig, Job, Model, PatchSet, PipelineAttempt, PipelineEvent, PipelineJob,
    PipelineJobSpec, PipelineLease, PipelineResult, PipelineRun, Project, ProjectCreationRequest,
    ProjectOperationLock, ProjectSettings, ProjectSettingsRevision, ProjectSnapshot,
    ProjectWizardDraft, ResultRecord, RewriteRevision, RewriteWindowCacheEntry, Run,
    SceneCategoryRuleSnapshot, Source, SourceDependent, SourceRevision, SplitRevision,
    SummaryAttempt, SummaryChapterTask, SummaryRevision, SummaryRun, Template, TemplateRevision,
    TemplateSnapshot,
};
use renovel_sync::{
    SyncManifestIssue, SyncScope, SyncVersion, now_seconds as sync_now_seconds,
    sha256_hex as sync_sha256_hex,
};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;

// Images add durable blob references. Older clients must reject this schema
// instead of silently discarding assets or garbage-collecting their bytes.
pub const SCHEMA_VERSION: i64 = 32;
const MAX_SUPPORTED_SCHEMA_VERSION: i64 = SCHEMA_VERSION;
mod blob_cleanup;
mod chapter_index;
mod rewrite_activity;
pub use rewrite_activity::RewriteActivity;
mod model_image_capabilities;
use model_image_capabilities::{
    model_config_with_image_capability, refresh_image_model_capabilities,
};
pub mod illustration_prompt_tasks;
mod illustrations;
mod sync_package;
pub use sync_package::project_archive::{
    MAX_PROJECT_ARCHIVE_BYTES, ProjectArchiveError, ProjectArchiveImport, ProjectReaderProgress,
};
pub mod videos;
mod workbench;
pub use chapter_index::SplitChapterIndex;
pub use illustrations::CharacterObservation;

const MIGRATION_1: &str = r#"
CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY,
    applied_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS blobs (
    hash TEXT PRIMARY KEY,
    byte_len INTEGER NOT NULL CHECK (byte_len >= 0),
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE CHECK (length(trim(name)) > 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    revision INTEGER NOT NULL CHECK (revision >= 1)
);

CREATE TABLE IF NOT EXISTS sources (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL UNIQUE REFERENCES projects(id) ON DELETE CASCADE,
    current_revision INTEGER NOT NULL DEFAULT 0 CHECK (current_revision >= 0),
    current_revision_id TEXT
);

CREATE TABLE IF NOT EXISTS source_revisions (
    id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    blob_hash TEXT NOT NULL REFERENCES blobs(hash),
    byte_len INTEGER NOT NULL CHECK (byte_len >= 0),
    encoding TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(source_id, revision),
    UNIQUE(source_id, blob_hash)
);

CREATE TABLE IF NOT EXISTS templates (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE CHECK (length(trim(name)) > 0),
    current_revision INTEGER NOT NULL DEFAULT 0 CHECK (current_revision >= 0),
    current_revision_id TEXT
);

CREATE TABLE IF NOT EXISTS template_revisions (
    id TEXT PRIMARY KEY,
    template_id TEXT NOT NULL REFERENCES templates(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    blob_hash TEXT NOT NULL REFERENCES blobs(hash),
    created_at INTEGER NOT NULL,
    UNIQUE(template_id, revision)
);

CREATE TABLE IF NOT EXISTS models (
    id TEXT PRIMARY KEY,
    provider TEXT NOT NULL CHECK (length(trim(provider)) > 0),
    model_id TEXT NOT NULL CHECK (length(trim(model_id)) > 0),
    display_name TEXT NOT NULL CHECK (length(trim(display_name)) > 0),
    config_json TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    UNIQUE(provider, model_id)
);

CREATE TABLE IF NOT EXISTS runs (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    status TEXT NOT NULL,
    config_json TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision >= 1)
);

CREATE TABLE IF NOT EXISTS jobs (
    id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    stage TEXT NOT NULL,
    status TEXT NOT NULL,
    attempt INTEGER NOT NULL CHECK (attempt >= 0),
    idempotency_key TEXT NOT NULL UNIQUE,
    revision INTEGER NOT NULL CHECK (revision >= 1)
);

CREATE TABLE IF NOT EXISTS results (
    id TEXT PRIMARY KEY,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    blob_hash TEXT NOT NULL REFERENCES blobs(hash),
    input_hash TEXT NOT NULL,
    status TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    UNIQUE(job_id, input_hash)
);

CREATE INDEX IF NOT EXISTS idx_source_revisions_project ON source_revisions(project_id);
CREATE INDEX IF NOT EXISTS idx_runs_project ON runs(project_id);
CREATE INDEX IF NOT EXISTS idx_jobs_run ON jobs(run_id);
CREATE INDEX IF NOT EXISTS idx_results_job ON results(job_id);
"#;

const MIGRATION_2: &str = r#"
ALTER TABLE templates ADD COLUMN external_id TEXT;
ALTER TABLE templates ADD COLUMN deleted_at INTEGER;
CREATE UNIQUE INDEX IF NOT EXISTS idx_templates_external_id
    ON templates(external_id) WHERE external_id IS NOT NULL;
CREATE TABLE IF NOT EXISTS template_snapshots (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    template_id TEXT NOT NULL REFERENCES templates(id) ON DELETE RESTRICT,
    template_revision INTEGER NOT NULL CHECK (template_revision >= 1),
    blob_hash TEXT NOT NULL REFERENCES blobs(hash),
    created_at INTEGER NOT NULL,
    UNIQUE(project_id, template_id, template_revision)
);
CREATE INDEX IF NOT EXISTS idx_template_snapshots_project
    ON template_snapshots(project_id);
"#;

const MIGRATION_3: &str = r#"
ALTER TABLE source_revisions ADD COLUMN working_blob_hash TEXT;
ALTER TABLE source_revisions ADD COLUMN working_byte_len INTEGER;
UPDATE source_revisions SET working_blob_hash = blob_hash, working_byte_len = byte_len
    WHERE working_blob_hash IS NULL;
CREATE TABLE IF NOT EXISTS source_dependents (
    id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    source_revision INTEGER NOT NULL CHECK (source_revision >= 1),
    kind TEXT NOT NULL CHECK (length(trim(kind)) > 0),
    input_hash TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('current', 'stale', 'rejected')),
    created_at INTEGER NOT NULL,
    UNIQUE(source_id, source_revision, kind, input_hash)
);
CREATE INDEX IF NOT EXISTS idx_source_dependents_source
    ON source_dependents(source_id, source_revision, status);
"#;

const MIGRATION_4: &str = r#"
ALTER TABLE sources ADD COLUMN current_split_revision INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sources ADD COLUMN current_split_revision_id TEXT;
CREATE TABLE IF NOT EXISTS split_revisions (
    id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    source_revision INTEGER NOT NULL CHECK (source_revision >= 1),
    revision INTEGER NOT NULL CHECK (revision >= 1),
    input_hash TEXT NOT NULL,
    node_blob_hash TEXT NOT NULL REFERENCES blobs(hash),
    node_count INTEGER NOT NULL CHECK (node_count >= 1),
    chapter_count INTEGER NOT NULL CHECK (chapter_count >= 0),
    config_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(source_id, revision),
    UNIQUE(source_id, source_revision, input_hash)
);
CREATE INDEX IF NOT EXISTS idx_split_revisions_source
    ON split_revisions(source_id, source_revision, revision);
"#;

const MIGRATION_5: &str = r#"
CREATE TABLE IF NOT EXISTS wizard_drafts (
    id TEXT PRIMARY KEY,
    step INTEGER NOT NULL CHECK (step BETWEEN 1 AND 6),
    payload_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    revision INTEGER NOT NULL CHECK (revision >= 1)
);
CREATE TABLE IF NOT EXISTS wizard_sources (
    draft_id TEXT PRIMARY KEY REFERENCES wizard_drafts(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL UNIQUE REFERENCES projects(id) ON DELETE CASCADE,
    source_id TEXT NOT NULL UNIQUE REFERENCES sources(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS project_snapshots (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL UNIQUE REFERENCES projects(id) ON DELETE CASCADE,
    source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE RESTRICT,
    source_revision INTEGER NOT NULL CHECK (source_revision >= 1),
    split_revision INTEGER NOT NULL CHECK (split_revision >= 1),
    model_id TEXT NOT NULL REFERENCES models(id) ON DELETE RESTRICT,
    model_revision INTEGER NOT NULL CHECK (model_revision >= 1),
    model_config_json TEXT NOT NULL,
    template_id TEXT NOT NULL REFERENCES templates(id) ON DELETE RESTRICT,
    template_revision INTEGER NOT NULL CHECK (template_revision >= 1),
    template_snapshot_id TEXT NOT NULL REFERENCES template_snapshots(id) ON DELETE RESTRICT,
    mode TEXT NOT NULL CHECK (mode = 'automatic'),
    concurrency INTEGER NOT NULL CHECK (concurrency BETWEEN 1 AND 64),
    target_characters INTEGER NOT NULL CHECK (target_characters BETWEEN 500 AND 20000),
    config_json TEXT NOT NULL,
    idempotency_key TEXT NOT NULL UNIQUE,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_project_snapshots_source
    ON project_snapshots(source_id, source_revision, split_revision);
"#;

const MIGRATION_6: &str = r#"
-- Persistent scheduler records. These tables are additive so PR-09 data and
-- all immutable source/template revisions remain valid during rollback.
CREATE TABLE IF NOT EXISTS pipeline_runs (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    generation INTEGER NOT NULL CHECK (generation >= 1),
    status TEXT NOT NULL CHECK (status IN ('queued', 'running', 'stopping', 'paused', 'interrupted', 'completed', 'completed_with_issues', 'cancelled')),
    snapshot_json TEXT NOT NULL,
    idempotency_key TEXT NOT NULL UNIQUE,
    stop_requested INTEGER NOT NULL DEFAULT 0 CHECK (stop_requested IN (0, 1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    UNIQUE(project_id, generation)
);

CREATE TABLE IF NOT EXISTS pipeline_project_locks (
    project_id TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
    run_id TEXT NOT NULL UNIQUE REFERENCES pipeline_runs(id) ON DELETE CASCADE,
    generation INTEGER NOT NULL CHECK (generation >= 1),
    acquired_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS pipeline_jobs (
    id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES pipeline_runs(id) ON DELETE CASCADE,
    stage TEXT NOT NULL CHECK (length(trim(stage)) > 0),
    status TEXT NOT NULL CHECK (status IN ('queued', 'leased', 'running', 'retry_wait', 'succeeded', 'failed', 'cancelled', 'skipped')),
    input_hash TEXT NOT NULL,
    idempotency_key TEXT NOT NULL UNIQUE,
    provider_scope TEXT,
    attempt INTEGER NOT NULL DEFAULT 0 CHECK (attempt >= 0),
    next_run_at INTEGER NOT NULL,
    payload_json TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    UNIQUE(run_id, idempotency_key)
);

CREATE INDEX IF NOT EXISTS idx_pipeline_jobs_ready
    ON pipeline_jobs(run_id, status, next_run_at, id);
CREATE INDEX IF NOT EXISTS idx_pipeline_jobs_provider
    ON pipeline_jobs(provider_scope, status);

CREATE TABLE IF NOT EXISTS pipeline_attempts (
    id TEXT PRIMARY KEY,
    job_id TEXT NOT NULL REFERENCES pipeline_jobs(id) ON DELETE CASCADE,
    attempt_no INTEGER NOT NULL CHECK (attempt_no >= 1),
    status TEXT NOT NULL CHECK (status IN ('leased', 'running', 'succeeded', 'retry_wait', 'failed', 'cancelled', 'fenced')),
    lease_owner TEXT NOT NULL,
    lease_token TEXT NOT NULL UNIQUE,
    lease_expires_at INTEGER NOT NULL,
    started_at INTEGER NOT NULL,
    finished_at INTEGER,
    error_code TEXT,
    retry_after INTEGER,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    UNIQUE(job_id, attempt_no)
);
CREATE INDEX IF NOT EXISTS idx_pipeline_attempts_active
    ON pipeline_attempts(status, lease_expires_at);

CREATE TABLE IF NOT EXISTS pipeline_results (
    id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES pipeline_runs(id) ON DELETE CASCADE,
    job_id TEXT NOT NULL REFERENCES pipeline_jobs(id) ON DELETE CASCADE,
    attempt_id TEXT NOT NULL REFERENCES pipeline_attempts(id) ON DELETE RESTRICT,
    publication_key TEXT NOT NULL UNIQUE,
    input_hash TEXT NOT NULL,
    blob_hash TEXT NOT NULL REFERENCES blobs(hash),
    status TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS pipeline_events (
    run_id TEXT NOT NULL REFERENCES pipeline_runs(id) ON DELETE CASCADE,
    sequence INTEGER NOT NULL CHECK (sequence >= 1),
    event_type TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY(run_id, sequence)
);

CREATE TABLE IF NOT EXISTS pipeline_global_limits (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    max_concurrency INTEGER NOT NULL CHECK (max_concurrency >= 1),
    updated_at INTEGER NOT NULL
);
INSERT OR IGNORE INTO pipeline_global_limits(id, max_concurrency, updated_at)
VALUES (1, 4, strftime('%s','now'));

CREATE TABLE IF NOT EXISTS pipeline_provider_limits (
    provider_scope TEXT PRIMARY KEY,
    max_concurrency INTEGER NOT NULL CHECK (max_concurrency >= 1),
    requests_per_minute INTEGER,
    updated_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_pipeline_events_run ON pipeline_events(run_id, sequence);
"#;

const MIGRATION_7: &str = r#"
ALTER TABLE pipeline_runs ADD COLUMN snapshot_id TEXT REFERENCES project_snapshots(id) ON DELETE RESTRICT;
ALTER TABLE pipeline_runs ADD COLUMN snapshot_hash TEXT NOT NULL DEFAULT '';
ALTER TABLE pipeline_jobs ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
CREATE INDEX IF NOT EXISTS idx_pipeline_jobs_order
    ON pipeline_jobs(run_id, position, id);
"#;

const MIGRATION_8: &str = r#"
-- PR-11 keeps chapter analysis append-only and source-bound.  Summary and
-- identification are separate statuses so a failed identification can be
-- retried without paying for a successful summary again.
CREATE TABLE IF NOT EXISTS summary_runs (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE RESTRICT,
    source_revision INTEGER NOT NULL,
    split_revision INTEGER NOT NULL,
    source_hash TEXT NOT NULL,
    snapshot_hash TEXT NOT NULL,
    snapshot_json TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('queued', 'running', 'stopping', 'paused', 'completed', 'completed_with_issues', 'cancelled')),
    idempotency_key TEXT NOT NULL UNIQUE,
    stop_requested INTEGER NOT NULL DEFAULT 0 CHECK (stop_requested IN (0, 1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    revision INTEGER NOT NULL CHECK (revision >= 1)
);

CREATE TABLE IF NOT EXISTS summary_chapters (
    id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES summary_runs(id) ON DELETE CASCADE,
    chapter_id TEXT NOT NULL,
    chapter_order INTEGER NOT NULL CHECK (chapter_order >= 0),
    source_hash TEXT NOT NULL,
    snapshot_hash TEXT NOT NULL,
    summary_status TEXT NOT NULL,
    identification_status TEXT NOT NULL,
    status TEXT NOT NULL,
    current_revision_id TEXT,
    error_kind TEXT,
    error_message TEXT,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE(run_id, chapter_id)
);

CREATE INDEX IF NOT EXISTS idx_summary_chapters_order
    ON summary_chapters(run_id, chapter_order, id);

CREATE TABLE IF NOT EXISTS summary_revisions (
    id TEXT PRIMARY KEY,
    task_id TEXT NOT NULL REFERENCES summary_chapters(id) ON DELETE CASCADE,
    run_id TEXT NOT NULL REFERENCES summary_runs(id) ON DELETE CASCADE,
    chapter_id TEXT NOT NULL,
    source_hash TEXT NOT NULL,
    snapshot_hash TEXT NOT NULL,
    summary_status TEXT NOT NULL,
    identification_status TEXT NOT NULL,
    status TEXT NOT NULL,
    summary_json TEXT,
    identification_json TEXT,
    error_kind TEXT,
    error_message TEXT,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_summary_revisions_history
    ON summary_revisions(task_id, created_at, id);

CREATE TABLE IF NOT EXISTS summary_attempts (
    id TEXT PRIMARY KEY,
    task_id TEXT NOT NULL REFERENCES summary_chapters(id) ON DELETE CASCADE,
    stage TEXT NOT NULL CHECK (stage IN ('summary', 'identification', 'repair_summary', 'repair_identification')),
    attempt_no INTEGER NOT NULL CHECK (attempt_no >= 1),
    status TEXT NOT NULL,
    error_kind TEXT,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_summary_attempts_task ON summary_attempts(task_id, stage, attempt_no);
"#;

const MIGRATION_9: &str = r#"
-- PR-12 stores explicit review decisions as append-only, source-bound sets.
-- The chapter join preserves the summary revision used for each reviewed
-- chapter so regeneration can invalidate only affected approvals.
CREATE TABLE IF NOT EXISTS approved_scene_sets (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE RESTRICT,
    source_revision INTEGER NOT NULL CHECK (source_revision >= 1),
    split_revision INTEGER NOT NULL CHECK (split_revision >= 1),
    summary_run_id TEXT NOT NULL REFERENCES summary_runs(id) ON DELETE RESTRICT,
    source_hash TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    status TEXT NOT NULL CHECK (status IN ('current', 'stale', 'superseded')),
    scenes_json TEXT NOT NULL,
    summary_revision_ids_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(summary_run_id, revision)
);

CREATE INDEX IF NOT EXISTS idx_approved_scene_sets_source
    ON approved_scene_sets(source_id, source_revision, revision);
CREATE INDEX IF NOT EXISTS idx_approved_scene_sets_run
    ON approved_scene_sets(summary_run_id, status, revision);

CREATE TABLE IF NOT EXISTS approved_scene_set_chapters (
    set_id TEXT NOT NULL REFERENCES approved_scene_sets(id) ON DELETE CASCADE,
    chapter_id TEXT NOT NULL,
    summary_revision_id TEXT NOT NULL REFERENCES summary_revisions(id) ON DELETE RESTRICT,
    PRIMARY KEY(set_id, chapter_id)
);
CREATE INDEX IF NOT EXISTS idx_approved_scene_set_chapters_revision
    ON approved_scene_set_chapters(summary_revision_id);
"#;

const MIGRATION_10: &str = r#"
-- PR-14 stores complete chapter candidates append-only.  The current pointer
-- is updated in the same transaction as the revision insert, so an interrupted
-- publication leaves the previous valid candidate selected.
CREATE TABLE IF NOT EXISTS rewrite_revisions (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE RESTRICT,
    source_revision INTEGER NOT NULL CHECK (source_revision >= 1),
    split_revision INTEGER NOT NULL CHECK (split_revision >= 1),
    chapter_id TEXT NOT NULL CHECK (length(trim(chapter_id)) > 0),
    source_hash TEXT NOT NULL,
    plan_id TEXT NOT NULL,
    input_hash TEXT NOT NULL,
    publication_key TEXT NOT NULL UNIQUE,
    patch_set_json TEXT NOT NULL,
    result_blob_hash TEXT NOT NULL REFERENCES blobs(hash),
    result_hash TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('current', 'historical', 'rejected')),
    quality_status TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_rewrite_revisions_chapter
    ON rewrite_revisions(source_id, source_revision, chapter_id, created_at, id);

CREATE TABLE IF NOT EXISTS rewrite_current (
    source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    source_revision INTEGER NOT NULL CHECK (source_revision >= 1),
    chapter_id TEXT NOT NULL CHECK (length(trim(chapter_id)) > 0),
    revision_id TEXT NOT NULL REFERENCES rewrite_revisions(id) ON DELETE RESTRICT,
    PRIMARY KEY(source_id, source_revision, chapter_id)
);

CREATE TABLE IF NOT EXISTS rewrite_window_cache (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE RESTRICT,
    source_revision INTEGER NOT NULL CHECK (source_revision >= 1),
    split_revision INTEGER NOT NULL CHECK (split_revision >= 1),
    chapter_id TEXT NOT NULL CHECK (length(trim(chapter_id)) > 0),
    plan_id TEXT NOT NULL,
    window_id TEXT NOT NULL,
    expected_original_hash TEXT NOT NULL,
    input_hash TEXT NOT NULL,
    replacement_blob_hash TEXT NOT NULL REFERENCES blobs(hash),
    response_hash TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('valid', 'stale', 'rejected')),
    created_at INTEGER NOT NULL,
    UNIQUE(source_id, source_revision, chapter_id, plan_id, window_id, response_hash)
);
CREATE INDEX IF NOT EXISTS idx_rewrite_window_cache_plan
    ON rewrite_window_cache(source_id, source_revision, chapter_id, plan_id, window_id, created_at);
"#;

const MIGRATION_11: &str = r#"
-- PR-17 keeps mutable project settings and invalidation decisions separate
-- from immutable snapshots.  A single operation lock is shared by native and
-- HTTP hosts, so disabling a button is never the concurrency boundary.
CREATE TABLE IF NOT EXISTS project_settings (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL UNIQUE REFERENCES projects(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    base_json TEXT NOT NULL,
    ai_json TEXT NOT NULL,
    strategy_json TEXT NOT NULL,
    config_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS project_settings_revisions (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    base_json TEXT NOT NULL,
    ai_json TEXT NOT NULL,
    strategy_json TEXT NOT NULL,
    config_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(project_id, revision)
);
CREATE INDEX IF NOT EXISTS idx_project_settings_revisions_project
    ON project_settings_revisions(project_id, revision);

CREATE TABLE IF NOT EXISTS project_operation_locks (
    project_id TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
    lock_id TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL,
    reason TEXT NOT NULL,
    affected_chapters INTEGER NOT NULL CHECK (affected_chapters >= 0),
    acquired_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS derived_invalidations (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    chapter_id TEXT,
    reason TEXT NOT NULL,
    settings_revision INTEGER NOT NULL CHECK (settings_revision >= 0),
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_derived_invalidations_project
    ON derived_invalidations(project_id, kind, chapter_id, created_at);

CREATE TABLE IF NOT EXISTS global_config (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    revision INTEGER NOT NULL CHECK (revision >= 1),
    provider_json TEXT NOT NULL,
    credential_refs_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
INSERT OR IGNORE INTO global_config(id, revision, provider_json, credential_refs_json, updated_at)
VALUES (1, 1, '{}', '[]', strftime('%s','now'));
"#;

const MIGRATION_12: &str = r#"
-- PR-18 freezes every export selection before rendering.  The JSON payload
-- contains the chapter text and source decisions, so later task completion
-- cannot mutate an in-flight export.
CREATE TABLE IF NOT EXISTS export_snapshots (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE RESTRICT,
    source_revision INTEGER NOT NULL CHECK (source_revision >= 1),
    split_revision INTEGER NOT NULL CHECK (split_revision >= 1),
    source_hash TEXT NOT NULL,
    mode TEXT NOT NULL CHECK (mode IN ('full_with_original_fallback', 'selected')),
    snapshot_hash TEXT NOT NULL,
    snapshot_json TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_export_snapshots_project
    ON export_snapshots(project_id, created_at, id);
"#;

const MIGRATION_13: &str = r#"
-- Model connection metadata is kept separate from the immutable model
-- parameters.  The credential reference is opaque and never contains the
-- credential value; the provider adapter owns the secret itself.
ALTER TABLE models ADD COLUMN credential_ref TEXT NOT NULL DEFAULT '';
ALTER TABLE models ADD COLUMN is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0, 1));
ALTER TABLE models ADD COLUMN config_hash TEXT NOT NULL DEFAULT '';
CREATE UNIQUE INDEX IF NOT EXISTS idx_models_single_default
    ON models(is_default) WHERE is_default = 1;
"#;

const MIGRATION_14: &str = r#"
-- Local device synchronization metadata.  Payloads are logical exports,
-- never a second SQLite database, so a peer can apply one entity atomically.
CREATE TABLE IF NOT EXISTS sync_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
INSERT OR IGNORE INTO sync_meta(key, value) VALUES ('device_id', lower(hex(randomblob(16))));
INSERT OR IGNORE INTO sync_meta(key, value) VALUES ('logical_counter', '0');

CREATE TABLE IF NOT EXISTS sync_entities (
    scope TEXT NOT NULL,
    entity_kind TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    name TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    logical_counter INTEGER NOT NULL CHECK (logical_counter >= 0),
    device_id TEXT NOT NULL,
    content_hash TEXT NOT NULL,
    byte_len INTEGER NOT NULL CHECK (byte_len >= 0),
    deleted_at_ms INTEGER,
    payload_json TEXT,
    PRIMARY KEY(scope, entity_kind, entity_id)
);
CREATE INDEX IF NOT EXISTS idx_sync_entities_scope ON sync_entities(scope, updated_at_ms, entity_id);

CREATE TABLE IF NOT EXISTS sync_devices (
    device_id TEXT PRIMARY KEY,
    display_name TEXT NOT NULL,
    public_key TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    trusted INTEGER NOT NULL DEFAULT 0 CHECK (trusted IN (0, 1)),
    revoked_at INTEGER,
    first_seen INTEGER NOT NULL,
    last_seen INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sync_links (
    peer_device_id TEXT NOT NULL,
    entity_kind TEXT NOT NULL,
    peer_entity_id TEXT NOT NULL,
    local_entity_id TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY(peer_device_id, entity_kind, peer_entity_id)
);

CREATE TABLE IF NOT EXISTS sync_transfers (
    id TEXT PRIMARY KEY,
    peer_device_id TEXT NOT NULL,
    direction TEXT NOT NULL,
    state TEXT NOT NULL,
    manifest_json TEXT NOT NULL,
    completed_chunks_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS project_templates (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE CHECK (length(trim(name)) > 0),
    revision INTEGER NOT NULL CHECK (revision >= 1),
    payload_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_project_templates_updated ON project_templates(updated_at, id);
"#;

const MIGRATION_15: &str = r#"
-- A model row is selected by its user-facing name and UUID.  Provider/model
-- identifiers describe the remote connection and may therefore repeat across
-- independent rows (for example, two gateways exposing the same model ID).
-- Rebuild the table because SQLite cannot remove the inline provider/model
-- unique constraint in place. Legacy names are disambiguated before copying.
CREATE TABLE models_v15 (
    id TEXT PRIMARY KEY,
    provider TEXT NOT NULL CHECK (length(trim(provider)) > 0),
    model_id TEXT NOT NULL CHECK (length(trim(model_id)) > 0),
    display_name TEXT NOT NULL UNIQUE CHECK (length(trim(display_name)) > 0),
    config_json TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    credential_ref TEXT NOT NULL DEFAULT '',
    is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0, 1)),
    config_hash TEXT NOT NULL DEFAULT ''
);
"#;

const MIGRATION_16: &str = r#"
-- Processing modes are now a two-value contract. Existing snapshots are
-- reclassified by the Rust migration below because the old automatic label
-- represented the user-gated flow in released clients.
CREATE TABLE project_snapshots_v16 (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL UNIQUE REFERENCES projects(id) ON DELETE CASCADE,
    source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE RESTRICT,
    source_revision INTEGER NOT NULL CHECK (source_revision >= 1),
    split_revision INTEGER NOT NULL CHECK (split_revision >= 1),
    model_id TEXT NOT NULL REFERENCES models(id) ON DELETE RESTRICT,
    model_revision INTEGER NOT NULL CHECK (model_revision >= 1),
    model_config_json TEXT NOT NULL,
    template_id TEXT NOT NULL REFERENCES templates(id) ON DELETE RESTRICT,
    template_revision INTEGER NOT NULL CHECK (template_revision >= 1),
    template_snapshot_id TEXT NOT NULL REFERENCES template_snapshots(id) ON DELETE RESTRICT,
    mode TEXT NOT NULL CHECK (mode IN ('semi_automatic', 'automatic')),
    concurrency INTEGER NOT NULL CHECK (concurrency BETWEEN 1 AND 64),
    target_characters INTEGER NOT NULL CHECK (target_characters BETWEEN 500 AND 20000),
    config_json TEXT NOT NULL,
    idempotency_key TEXT NOT NULL UNIQUE,
    created_at INTEGER NOT NULL
);
INSERT INTO project_snapshots_v16(
    id, project_id, source_id, source_revision, split_revision, model_id,
    model_revision, model_config_json, template_id, template_revision,
    template_snapshot_id, mode, concurrency, target_characters, config_json,
    idempotency_key, created_at
)
SELECT id, project_id, source_id, source_revision, split_revision, model_id,
       model_revision, model_config_json, template_id, template_revision,
       template_snapshot_id, 'semi_automatic', concurrency, target_characters,
       config_json, idempotency_key, created_at
FROM project_snapshots;
DROP TABLE project_snapshots;
ALTER TABLE project_snapshots_v16 RENAME TO project_snapshots;
CREATE INDEX IF NOT EXISTS idx_project_snapshots_source
    ON project_snapshots(source_id, source_revision, split_revision);
"#;

const MIGRATION_17: &str = r#"
ALTER TABLE rewrite_revisions
    ADD COLUMN quality_config_changed INTEGER NOT NULL DEFAULT 0
    CHECK (quality_config_changed IN (0, 1));
ALTER TABLE rewrite_revisions
    ADD COLUMN quality_config_change_reason TEXT;
"#;

const MIGRATION_18: &str = r#"
ALTER TABLE summary_runs
    ADD COLUMN process_stage TEXT NOT NULL DEFAULT 'summary'
    CHECK (process_stage IN ('summary', 'identification'));
"#;

const MIGRATION_19: &str = r#"
CREATE TABLE IF NOT EXISTS workbench_checkpoints (
    project_id TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
    source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    source_revision INTEGER NOT NULL,
    split_revision INTEGER NOT NULL,
    stage INTEGER NOT NULL CHECK (stage BETWEEN 0 AND 5),
    updated_at INTEGER NOT NULL
);
"#;

const MIGRATION_20: &str = r#"
ALTER TABLE sync_devices ADD COLUMN last_host TEXT;
ALTER TABLE sync_devices ADD COLUMN last_port INTEGER;
ALTER TABLE sync_devices ADD COLUMN endpoint_updated_at INTEGER;
ALTER TABLE sync_devices ADD COLUMN last_connected_at INTEGER;
CREATE TABLE IF NOT EXISTS sync_project_keys (
    project_id TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
    sync_key TEXT NOT NULL UNIQUE,
    created_at INTEGER NOT NULL
);
INSERT OR IGNORE INTO sync_project_keys(project_id, sync_key, created_at)
SELECT id, id, created_at FROM projects;
"#;

const MIGRATION_21: &str = r#"
-- Model rows may be referenced by immutable project snapshots.  Keep the
-- catalog row as provenance and hide it from the active model list instead of
-- violating the snapshot foreign key when a user removes a model.
ALTER TABLE models ADD COLUMN deleted_at INTEGER;
CREATE INDEX IF NOT EXISTS idx_models_deleted_at ON models(deleted_at);
"#;

const MIGRATION_22: &str = r#"
-- Project settings may use a 300-character scene target.  Rebuild the
-- snapshot table because SQLite cannot alter a CHECK constraint in place.
CREATE TABLE project_snapshots_v22 (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL UNIQUE REFERENCES projects(id) ON DELETE CASCADE,
    source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE RESTRICT,
    source_revision INTEGER NOT NULL CHECK (source_revision >= 1),
    split_revision INTEGER NOT NULL CHECK (split_revision >= 1),
    model_id TEXT NOT NULL REFERENCES models(id) ON DELETE RESTRICT,
    model_revision INTEGER NOT NULL CHECK (model_revision >= 1),
    model_config_json TEXT NOT NULL,
    template_id TEXT NOT NULL REFERENCES templates(id) ON DELETE RESTRICT,
    template_revision INTEGER NOT NULL CHECK (template_revision >= 1),
    template_snapshot_id TEXT NOT NULL REFERENCES template_snapshots(id) ON DELETE RESTRICT,
    mode TEXT NOT NULL CHECK (mode IN ('semi_automatic', 'automatic')),
    concurrency INTEGER NOT NULL CHECK (concurrency BETWEEN 1 AND 64),
    target_characters INTEGER NOT NULL CHECK (target_characters BETWEEN 300 AND 20000),
    config_json TEXT NOT NULL,
    idempotency_key TEXT NOT NULL UNIQUE,
    created_at INTEGER NOT NULL
);
INSERT INTO project_snapshots_v22(
    id, project_id, source_id, source_revision, split_revision, model_id,
    model_revision, model_config_json, template_id, template_revision,
    template_snapshot_id, mode, concurrency, target_characters, config_json,
    idempotency_key, created_at
)
SELECT id, project_id, source_id, source_revision, split_revision, model_id,
       model_revision, model_config_json, template_id, template_revision,
       template_snapshot_id, mode, concurrency, target_characters, config_json,
       idempotency_key, created_at
FROM project_snapshots;
DROP TABLE project_snapshots;
ALTER TABLE project_snapshots_v22 RENAME TO project_snapshots;
CREATE INDEX IF NOT EXISTS idx_project_snapshots_source
    ON project_snapshots(source_id, source_revision, split_revision);
"#;

const MIGRATION_23: &str = r#"
-- Durable, bounded sync progress events.  The event payload is a redacted
-- JSON object owned by the sync worker; the sequence is allocated inside the
-- same SQLite transaction as the insert so reconnecting peers can resume
-- from an event cursor without losing progress.
CREATE TABLE IF NOT EXISTS sync_transfer_events (
    transfer_id TEXT NOT NULL REFERENCES sync_transfers(id) ON DELETE CASCADE,
    seq INTEGER NOT NULL CHECK (seq >= 1),
    payload_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY(transfer_id, seq)
);
CREATE INDEX IF NOT EXISTS idx_sync_transfer_events_created
    ON sync_transfer_events(transfer_id, created_at, seq);
"#;

// Runtime rewrite checkpoints are intentionally additive to the logical
// project package schema.  They survive process and WebView restarts without
// changing the package schema version used by released desktop/Android
// clients.  A checkpoint is source-bound, but its generation context is
// metadata only: a successful scene produced by one model/template remains a
// valid input when a later retry uses another model/template.
const MIGRATION_REWRITE_CHECKPOINTS: &str = r#"
CREATE TABLE IF NOT EXISTS rewrite_checkpoints (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    source_revision INTEGER NOT NULL CHECK (source_revision >= 1),
    split_revision INTEGER NOT NULL CHECK (split_revision >= 1),
    chapter_id TEXT NOT NULL CHECK (length(trim(chapter_id)) > 0),
    window_id TEXT NOT NULL CHECK (length(trim(window_id)) > 0),
    kind TEXT NOT NULL CHECK (kind IN ('allocation', 'scene')),
    status TEXT NOT NULL CHECK (length(trim(status)) > 0),
    retry_count INTEGER NOT NULL DEFAULT 0 CHECK (retry_count >= 0),
    structural_fingerprint TEXT NOT NULL CHECK (length(trim(structural_fingerprint)) > 0),
    allocation_json TEXT,
    replacement_blob_hash TEXT REFERENCES blobs(hash),
    expected_original_hash TEXT,
    input_hash TEXT,
    response_hash TEXT,
    model_id TEXT,
    model_revision INTEGER,
    template_id TEXT,
    template_revision INTEGER,
    generation_context_json TEXT NOT NULL DEFAULT '{}',
    error_json TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE(project_id, source_id, source_revision, split_revision, chapter_id, window_id, kind)
);
CREATE INDEX IF NOT EXISTS idx_rewrite_checkpoints_scope
    ON rewrite_checkpoints(project_id, source_id, source_revision, split_revision, chapter_id, kind, window_id);
"#;

const REWRITE_CHECKPOINT_SELECT: &str = "SELECT id, project_id, source_id, source_revision, split_revision, chapter_id, window_id, kind, status, retry_count, structural_fingerprint, allocation_json, replacement_blob_hash, expected_original_hash, input_hash, response_hash, model_id, model_revision, template_id, template_revision, generation_context_json, error_json, created_at, updated_at FROM rewrite_checkpoints WHERE project_id = ?1 AND source_id = ?2 AND source_revision = ?3 AND split_revision = ?4 AND chapter_id = ?5 AND window_id = ?6 AND kind = ?7";
const REWRITE_CHECKPOINT_SCOPE_SELECT: &str = "SELECT id, project_id, source_id, source_revision, split_revision, chapter_id, window_id, kind, status, retry_count, structural_fingerprint, allocation_json, replacement_blob_hash, expected_original_hash, input_hash, response_hash, model_id, model_revision, template_id, template_revision, generation_context_json, error_json, created_at, updated_at FROM rewrite_checkpoints WHERE project_id = ?1 AND source_id = ?2 AND source_revision = ?3 AND split_revision = ?4";

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("invalid entity id: {0}")]
    InvalidId(String),
    #[error("entity not found: {entity} {id}")]
    NotFound { entity: &'static str, id: String },
    #[error("自定义名称“{0}”已存在，请使用不同名称")]
    ModelNameConflict(String),
    #[error(
        "compare-and-swap conflict for {entity}: expected revision {expected}, current revision {current}"
    )]
    CasConflict {
        entity: &'static str,
        expected: i64,
        current: i64,
    },
    #[error("blob {0} is missing from the blob store")]
    BlobMissing(String),
    #[error("blob hash mismatch: expected {expected}, got {actual}")]
    BlobHashMismatch { expected: String, actual: String },
    #[error("backup must be a directory or a .db file: {0}")]
    InvalidBackupPath(String),
    #[error("database schema version {found} is newer than supported version {supported}")]
    UnsupportedSchemaVersion { found: i64, supported: i64 },
    #[error("project {project_id} is locked by active run {run_id}")]
    ProjectRunLocked {
        project_id: EntityId,
        run_id: EntityId,
    },
    #[error(
        "project {project_id} is locked for {kind}: {reason} ({affected_chapters} affected chapters)"
    )]
    ProjectOperationLocked {
        project_id: EntityId,
        lock_id: EntityId,
        kind: String,
        reason: String,
        affected_chapters: i64,
    },
    #[error("global configuration is locked by {affected_projects} active project(s)")]
    GlobalConfigLocked { affected_projects: i64 },
    #[error("run {run_id} is not accepting this operation in state {status}")]
    InvalidRunState { run_id: EntityId, status: String },
    #[error("attempt lease is invalid or fenced")]
    LeaseFenced,
    #[error("attempt lease has expired")]
    LeaseExpired,
    #[error("pipeline configuration is invalid: {0}")]
    InvalidPipelineConfig(String),
    #[error("rewrite publication is already present: {0}")]
    DuplicatePublication(String),
    #[error(
        "rewrite source revision is stale for source {source_id}: expected current {expected}, found {current}"
    )]
    RewriteSourceStale {
        source_id: EntityId,
        expected: i64,
        current: i64,
    },
    #[error(
        "rewrite source hash does not match source revision: expected {expected}, found {actual}"
    )]
    RewriteSourceHashMismatch { expected: String, actual: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobRef {
    pub hash: String,
    pub byte_len: i64,
}

/// A model plus the non-secret connection metadata needed by the provider
/// adapter.  The credential value is intentionally absent; only an opaque
/// reference is persisted so project snapshots remain auditable without
/// copying secrets into SQLite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelRecord {
    pub model: Model,
    pub credential_ref: Option<String>,
    pub is_default: bool,
    pub config_hash: String,
}

/// Logical synchronization record.  The payload is a canonical JSON
/// document for the selected scope; large project source/result blobs are
/// referenced by their content hashes and transferred separately by the host
/// transport.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncEntityRecord {
    pub scope: SyncScope,
    pub entity_kind: String,
    pub entity_id: String,
    pub name: String,
    pub version: SyncVersion,
    pub content_hash: String,
    pub byte_len: u64,
    pub deleted: bool,
    pub payload_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncDeviceRecord {
    pub device_id: String,
    pub display_name: String,
    pub public_key: String,
    pub fingerprint: String,
    pub trusted: bool,
    pub revoked_at: Option<i64>,
    pub first_seen: i64,
    pub last_seen: i64,
    pub last_host: Option<String>,
    pub last_port: Option<u16>,
    pub endpoint_updated_at: Option<i64>,
    pub last_connected_at: Option<i64>,
}

/// Durable transfer state shared by the desktop and Android sync workers.
/// `completed_chunks_json` is intentionally opaque to storage so protocol
/// revisions can add counters without requiring another SQLite migration.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncTransferRecord {
    pub id: String,
    pub peer_device_id: String,
    pub direction: String,
    pub state: String,
    pub manifest_json: String,
    pub completed_chunks_json: String,
    pub created_at: i64,
    pub updated_at: i64,
}

/// A resumable, redacted transfer event.  The payload contains the stable
/// progress schema (stage/project/chapter/kind/status/counters/error fields)
/// while storage keeps it opaque to allow additive protocol fields.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncTransferEvent {
    pub transfer_id: String,
    pub seq: i64,
    pub payload: serde_json::Value,
    pub created_at: i64,
}

/// A durable source-bound rewrite checkpoint.  `kind = "allocation"` stores
/// the normalized per-window budgets in `allocation`; `kind = "scene"`
/// stores one validated replacement.  Generation metadata is retained for
/// auditability and is deliberately not part of the uniqueness key, so a
/// retry under a different model/template can reuse successful products.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewriteCheckpoint {
    pub id: EntityId,
    pub project_id: EntityId,
    pub source_id: EntityId,
    pub source_revision: i64,
    pub split_revision: i64,
    pub chapter_id: String,
    pub window_id: String,
    pub kind: String,
    pub status: String,
    pub retry_count: i64,
    pub structural_fingerprint: String,
    pub allocation: Option<serde_json::Value>,
    pub replacement: Option<String>,
    pub expected_original_hash: Option<String>,
    pub input_hash: Option<String>,
    pub response_hash: Option<String>,
    pub model_id: Option<String>,
    pub model_revision: Option<i64>,
    pub template_id: Option<String>,
    pub template_revision: Option<i64>,
    pub generation_context: serde_json::Value,
    pub error: Option<serde_json::Value>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Input for an idempotent checkpoint upsert.  The source and split identity
/// are checked against the current project before anything is persisted.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewriteCheckpointUpsert {
    pub project_id: EntityId,
    pub source_id: EntityId,
    pub source_revision: i64,
    pub split_revision: i64,
    pub chapter_id: String,
    pub window_id: String,
    pub kind: String,
    pub status: String,
    #[serde(default)]
    pub retry_count: i64,
    pub structural_fingerprint: String,
    #[serde(default)]
    pub allocation: Option<serde_json::Value>,
    #[serde(default)]
    pub replacement: Option<String>,
    #[serde(default)]
    pub expected_original_hash: Option<String>,
    #[serde(default)]
    pub input_hash: Option<String>,
    #[serde(default)]
    pub response_hash: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub model_revision: Option<i64>,
    #[serde(default)]
    pub template_id: Option<String>,
    #[serde(default)]
    pub template_revision: Option<i64>,
    #[serde(default)]
    pub generation_context: serde_json::Value,
    #[serde(default)]
    pub error: Option<serde_json::Value>,
}

#[derive(Debug)]
struct RewriteCheckpointRow {
    checkpoint: RewriteCheckpoint,
    allocation_json: Option<String>,
    generation_context_json: String,
    error_json: Option<String>,
    replacement_blob_hash: Option<String>,
}

/// A source-bound chapter prepared by the application summary planner.
/// Coordinates are kept outside the model response and are persisted with the
/// task so a later retry can prove it used the same chapter bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryChapterSpec {
    pub chapter_id: String,
    pub chapter_order: i64,
    pub source_hash: String,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
struct StoredSceneSet {
    scenes: Vec<renovel_domain::SceneReviewRecord>,
    reviewed: Vec<renovel_domain::SceneReviewRecord>,
    #[serde(default)]
    category_rules: Vec<SceneCategoryRuleSnapshot>,
}

#[derive(Debug, Clone)]
struct BlobStore {
    root: PathBuf,
}

struct StagedBlob<'a> {
    hash: String,
    bytes: &'a [u8],
    temporary: Option<PathBuf>,
}

impl Drop for StagedBlob<'_> {
    fn drop(&mut self) {
        if let Some(path) = &self.temporary {
            let _ = fs::remove_file(path);
        }
    }
}

impl BlobStore {
    fn new(root: impl Into<PathBuf>) -> Result<Self, StorageError> {
        let root = root.into();
        fs::create_dir_all(root.join(".staging"))?;
        Ok(Self { root })
    }

    fn path_for(&self, hash: &str) -> PathBuf {
        self.root.join(hash)
    }

    fn prepare<'a>(&self, bytes: &'a [u8]) -> Result<StagedBlob<'a>, StorageError> {
        let mut staged = StagedBlob {
            hash: digest(bytes),
            bytes,
            temporary: None,
        };
        if !self.path_for(&staged.hash).exists() {
            self.stage_bytes(&mut staged)?;
        }
        Ok(staged)
    }

    fn stage_bytes(&self, staged: &mut StagedBlob<'_>) -> Result<(), StorageError> {
        let temporary =
            self.root
                .join(".staging")
                .join(format!("{}.{}.tmp", staged.hash, Uuid::new_v4()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        staged.temporary = Some(temporary);
        file.write_all(staged.bytes)?;
        file.sync_all()?;
        Ok(())
    }

    fn publish_prepared(&self, mut staged: StagedBlob<'_>) -> Result<BlobRef, StorageError> {
        let target = self.path_for(&staged.hash);
        if !target.exists() {
            // A shared hash may have been collected before this writer acquired
            // its reservation. Republish the same bytes before binding the row.
            if staged.temporary.is_none() {
                self.stage_bytes(&mut staged)?;
            }
            fs::rename(staged.temporary.as_ref().expect("blob staged"), &target)?;
            staged.temporary = None;
        } else {
            let actual = digest_file(&target)?;
            if actual != staged.hash || fs::metadata(&target)?.len() != staged.bytes.len() as u64 {
                return Err(StorageError::BlobHashMismatch {
                    expected: staged.hash.clone(),
                    actual,
                });
            }
        }
        Ok(BlobRef {
            hash: staged.hash.clone(),
            byte_len: staged.bytes.len() as i64,
        })
    }

    fn publish(&self, bytes: &[u8]) -> Result<BlobRef, StorageError> {
        self.publish_prepared(self.prepare(bytes)?)
    }

    fn read(&self, hash: &str) -> Result<Vec<u8>, StorageError> {
        let path = self.path_for(hash);
        if !path.is_file() {
            return Err(StorageError::BlobMissing(hash.to_owned()));
        }
        let mut bytes = Vec::new();
        File::open(path)?.read_to_end(&mut bytes)?;
        let actual = digest(&bytes);
        if actual != hash {
            return Err(StorageError::BlobHashMismatch {
                expected: hash.to_owned(),
                actual,
            });
        }
        Ok(bytes)
    }

    fn copy_to(&self, destination: &Path) -> Result<(), StorageError> {
        fs::create_dir_all(destination)?;
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            if entry.file_name() == ".staging" {
                continue;
            }
            if entry.file_type()?.is_file() {
                fs::copy(entry.path(), destination.join(entry.file_name()))?;
            }
        }
        Ok(())
    }
}

pub struct Storage {
    connection: Mutex<Connection>,
    readers: Vec<Mutex<Connection>>,
    chapter_indexes:
        Mutex<std::collections::VecDeque<(String, std::sync::Arc<Vec<SplitChapterIndex>>)>>,
    blobs: BlobStore,
}

/// The read model used by the workbench project catalog.  Keeping these
/// counters in one storage query avoids the N+1 workspace/settings requests
/// that the legacy bridge used to issue for every visible project.
#[derive(Debug, Clone)]
pub struct ProjectCatalogRecord {
    pub project: Project,
    pub chapter_count: i64,
    pub rewritten_chapter_count: i64,
    pub summary_completed_count: i64,
    pub identification_completed_count: i64,
    pub latest_run_status: Option<String>,
    pub latest_process_stage: Option<String>,
    pub has_running_task: bool,
    pub checkpoint_stage: Option<i64>,
    /// Effective execution settings needed by the legacy workbench catalog.
    /// These are read in the same query so opening the project list does not
    /// fall back to one settings request per project.
    pub processing_mode: Option<String>,
    pub concurrency: Option<i64>,
    pub target_characters: Option<i64>,
    pub auto_retry_count: Option<i64>,
}

impl Storage {
    pub fn open(
        db_path: impl AsRef<Path>,
        blob_root: impl AsRef<Path>,
    ) -> Result<Self, StorageError> {
        let db_path = db_path.as_ref().to_path_buf();
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let connection = Connection::open(&db_path)?;
        configure_connection(&connection)?;
        migrate(&connection)?;
        recover_legacy_rewrite_pointers(&connection)?;
        refresh_image_model_capabilities(&connection)?;
        let mut readers = Vec::new();
        for _ in 0..4 {
            let reader =
                Connection::open_with_flags(&db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            reader.busy_timeout(Duration::from_secs(5))?;
            reader.execute_batch("PRAGMA query_only=ON; PRAGMA foreign_keys=ON;")?;
            readers.push(Mutex::new(reader));
        }
        Ok(Self {
            connection: Mutex::new(connection),
            readers,
            chapter_indexes: Mutex::new(Default::default()),
            blobs: BlobStore::new(blob_root.as_ref())?,
        })
    }

    pub fn open_in_memory(blob_root: impl AsRef<Path>) -> Result<Self, StorageError> {
        let connection = Connection::open_in_memory()?;
        configure_connection(&connection)?;
        migrate(&connection)?;
        Ok(Self {
            connection: Mutex::new(connection),
            readers: Vec::new(),
            chapter_indexes: Mutex::new(Default::default()),
            blobs: BlobStore::new(blob_root.as_ref())?,
        })
    }

    pub fn schema_version(&self) -> Result<i64, StorageError> {
        let connection = self.lock()?;
        Ok(connection.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )?)
    }

    /// Return the stable device identifier used by synchronization metadata.
    /// The identifier is deliberately not a credential and may be advertised
    /// on the local network after the user opens the sync center.
    pub fn sync_device_id(&self) -> Result<String, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT value FROM sync_meta WHERE key = 'device_id'",
                [],
                |row| row.get(0),
            )
            .map_err(StorageError::from)
    }

    /// Advance the local logical clock and return a total-orderable version.
    pub fn next_sync_version(&self) -> Result<SyncVersion, StorageError> {
        let device_id = self.sync_device_id()?;
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        let current: u64 = transaction.query_row(
            "SELECT value FROM sync_meta WHERE key = 'logical_counter'",
            [],
            |row| {
                let value: String = row.get(0)?;
                Ok(value.parse::<u64>().unwrap_or_default())
            },
        )?;
        let next = current.saturating_add(1);
        transaction.execute(
            "UPDATE sync_meta SET value = ?1 WHERE key = 'logical_counter'",
            [next.to_string()],
        )?;
        transaction.commit()?;
        Ok(SyncVersion::new(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_millis().min(i64::MAX as u128) as i64)
                .unwrap_or_default(),
            next,
            device_id,
        ))
    }

    /// Refresh current catalog entries and return both live records and
    /// durable tombstones.  The refresh is idempotent; an unchanged payload
    /// keeps its original synchronization version.
    pub fn list_sync_entities(
        &self,
        scopes: &[SyncScope],
    ) -> Result<Vec<SyncEntityRecord>, StorageError> {
        Ok(self.list_sync_entities_with_issues(scopes)?.0)
    }

    /// Refresh the synchronization catalog while isolating corrupt projects.
    /// A project whose package cannot be materialized is omitted from the
    /// executable manifest and returned as a structured issue. Healthy
    /// projects remain available for preview and transfer.
    pub fn list_sync_entities_with_issues(
        &self,
        scopes: &[SyncScope],
    ) -> Result<(Vec<SyncEntityRecord>, Vec<SyncManifestIssue>), StorageError> {
        let issues = self.refresh_sync_catalog(scopes)?;
        let requested = if scopes.is_empty() {
            [
                SyncScope::ProjectTemplates,
                SyncScope::Models,
                SyncScope::Projects,
            ]
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
        } else {
            scopes
                .iter()
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
        };
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT scope, entity_kind, entity_id, name, updated_at_ms, logical_counter, device_id, content_hash, byte_len, deleted_at_ms, payload_json FROM sync_entities ORDER BY scope, name, entity_id",
        )?;
        let rows = statement.query_map([], |row| {
            let scope = parse_sync_scope(&row.get::<_, String>(0)?)?;
            let updated_at_ms = row.get(4)?;
            let logical_counter = row.get::<_, i64>(5)?.max(0) as u64;
            let device_id = row.get::<_, String>(6)?;
            let content_hash = row.get::<_, String>(7)?;
            let payload_json = row.get::<_, Option<String>>(10)?;
            let byte_len = row.get::<_, i64>(8)?.max(0) as u64;
            Ok(SyncEntityRecord {
                scope,
                entity_kind: row.get(1)?,
                entity_id: row.get(2)?,
                name: row.get(3)?,
                version: SyncVersion::new(updated_at_ms, logical_counter, device_id),
                content_hash,
                byte_len,
                deleted: row.get::<_, Option<i64>>(9)?.is_some(),
                payload_json,
            })
        })?;
        let rows = rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)?;
        Ok((
            rows.into_iter()
                .filter(|entity| requested.contains(&entity.scope))
                .collect(),
            issues,
        ))
    }

    pub fn list_sync_devices(&self) -> Result<Vec<SyncDeviceRecord>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT device_id, display_name, public_key, fingerprint, trusted, revoked_at, first_seen, last_seen, last_host, last_port, endpoint_updated_at, last_connected_at FROM sync_devices ORDER BY trusted DESC, last_seen DESC, device_id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(SyncDeviceRecord {
                device_id: row.get(0)?,
                display_name: row.get(1)?,
                public_key: row.get(2)?,
                fingerprint: row.get(3)?,
                trusted: row.get::<_, i64>(4)? != 0,
                revoked_at: row.get(5)?,
                first_seen: row.get(6)?,
                last_seen: row.get(7)?,
                last_host: row.get(8)?,
                last_port: row
                    .get::<_, Option<i64>>(9)?
                    .and_then(|value| u16::try_from(value).ok()),
                endpoint_updated_at: row.get(10)?,
                last_connected_at: row.get(11)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn upsert_sync_device(
        &self,
        device_id: &str,
        display_name: &str,
        public_key: &str,
        fingerprint: &str,
        trusted: bool,
    ) -> Result<SyncDeviceRecord, StorageError> {
        if device_id.trim().is_empty() || public_key.trim().is_empty() {
            return Err(StorageError::InvalidId(
                "sync device identity is empty".to_owned(),
            ));
        }
        let timestamp = sync_now_seconds();
        let connection = self.lock()?;
        connection.execute(
            "INSERT INTO sync_devices(device_id, display_name, public_key, fingerprint, trusted, revoked_at, first_seen, last_seen) VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?6) ON CONFLICT(device_id) DO UPDATE SET display_name = excluded.display_name, public_key = excluded.public_key, fingerprint = excluded.fingerprint, trusted = CASE WHEN sync_devices.revoked_at IS NULL THEN excluded.trusted ELSE sync_devices.trusted END, last_seen = excluded.last_seen",
            params![device_id, display_name.trim(), public_key, fingerprint, i64::from(trusted), timestamp],
        )?;
        connection
            .query_row(
                "SELECT device_id, display_name, public_key, fingerprint, trusted, revoked_at, first_seen, last_seen, last_host, last_port, endpoint_updated_at, last_connected_at FROM sync_devices WHERE device_id = ?1",
                [device_id],
                |row| {
                    Ok(SyncDeviceRecord {
                        device_id: row.get(0)?,
                        display_name: row.get(1)?,
                        public_key: row.get(2)?,
                        fingerprint: row.get(3)?,
                        trusted: row.get::<_, i64>(4)? != 0,
                        revoked_at: row.get(5)?,
                        first_seen: row.get(6)?,
                        last_seen: row.get(7)?,
                        last_host: row.get(8)?,
                        last_port: row.get::<_, Option<i64>>(9)?.and_then(|value| u16::try_from(value).ok()),
                        endpoint_updated_at: row.get(10)?,
                        last_connected_at: row.get(11)?,
                    })
                },
            )
            .map_err(StorageError::from)
    }

    pub fn update_sync_endpoint(
        &self,
        device_id: &str,
        host: &str,
        port: u16,
    ) -> Result<(), StorageError> {
        let connection = self.lock()?;
        let changed = connection.execute(
            "UPDATE sync_devices SET last_host = ?1, last_port = ?2, endpoint_updated_at = ?3, last_connected_at = ?3, last_seen = ?3 WHERE device_id = ?4",
            params![host.trim(), i64::from(port), sync_now_seconds(), device_id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound {
                entity: "sync device",
                id: device_id.to_owned(),
            });
        }
        Ok(())
    }

    pub fn sync_listen_port(&self) -> Result<Option<u16>, StorageError> {
        let connection = self.lock()?;
        let value: Option<String> = connection
            .query_row(
                "SELECT value FROM sync_meta WHERE key = 'listen_port'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(value.and_then(|value| value.parse::<u16>().ok()))
    }

    pub fn set_sync_listen_port(&self, port: u16) -> Result<(), StorageError> {
        let connection = self.lock()?;
        connection.execute(
            "INSERT INTO sync_meta(key,value) VALUES ('listen_port',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            [port.to_string()],
        )?;
        Ok(())
    }

    pub fn get_or_create_sync_project_key(
        &self,
        project_id: EntityId,
    ) -> Result<String, StorageError> {
        let connection = self.lock()?;
        let existing: Option<String> = connection
            .query_row(
                "SELECT sync_key FROM sync_project_keys WHERE project_id = ?1",
                [project_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(key) = existing {
            return Ok(key);
        }
        let key = Uuid::new_v4().to_string();
        connection.execute(
            "INSERT INTO sync_project_keys(project_id,sync_key,created_at) VALUES (?1,?2,?3)",
            params![project_id.to_string(), key, sync_now_seconds()],
        )?;
        Ok(key)
    }

    pub fn find_project_by_sync_key(
        &self,
        sync_key: &str,
    ) -> Result<Option<EntityId>, StorageError> {
        let connection = self.lock()?;
        let id: Option<String> = connection
            .query_row(
                "SELECT project_id FROM sync_project_keys WHERE sync_key = ?1",
                [sync_key],
                |row| row.get(0),
            )
            .optional()?;
        id.map(|value| EntityId::parse_str(&value).map_err(|_| StorageError::InvalidId(value)))
            .transpose()
    }

    pub fn revoke_sync_device(&self, device_id: &str) -> Result<(), StorageError> {
        let connection = self.lock()?;
        let changed = connection.execute(
            "UPDATE sync_devices SET trusted = 0, revoked_at = ?1 WHERE device_id = ?2",
            params![sync_now_seconds(), device_id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound {
                entity: "sync device",
                id: device_id.to_owned(),
            });
        }
        Ok(())
    }

    /// Explicit pairing is allowed to restore a device that was previously
    /// revoked. Ordinary trusted-channel traffic never calls this method, so
    /// a revoked device cannot silently regain access without a fresh pairing
    /// code.
    pub fn trust_sync_device(&self, device_id: &str) -> Result<(), StorageError> {
        let connection = self.lock()?;
        let changed = connection.execute(
            "UPDATE sync_devices SET trusted = 1, revoked_at = NULL, last_seen = ?1 WHERE device_id = ?2",
            params![sync_now_seconds(), device_id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound {
                entity: "sync device",
                id: device_id.to_owned(),
            });
        }
        Ok(())
    }

    /// Persist the first unique name association between a peer entity and a
    /// local entity.  Later renames continue to use this stable mapping.
    pub fn save_sync_link(
        &self,
        peer_device_id: &str,
        entity_kind: &str,
        peer_entity_id: &str,
        local_entity_id: &str,
    ) -> Result<(), StorageError> {
        let connection = self.lock()?;
        connection.execute(
            "INSERT INTO sync_links(peer_device_id, entity_kind, peer_entity_id, local_entity_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(peer_device_id, entity_kind, peer_entity_id) DO UPDATE SET local_entity_id = excluded.local_entity_id",
            params![peer_device_id, entity_kind, peer_entity_id, local_entity_id, sync_now_seconds()],
        )?;
        Ok(())
    }

    pub fn find_sync_link(
        &self,
        peer_device_id: &str,
        entity_kind: &str,
        peer_entity_id: &str,
    ) -> Result<Option<String>, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT local_entity_id FROM sync_links WHERE peer_device_id = ?1 AND entity_kind = ?2 AND peer_entity_id = ?3",
                params![peer_device_id, entity_kind, peer_entity_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(StorageError::from)
    }

    pub fn begin_sync_transfer(
        &self,
        peer_device_id: &str,
        direction: &str,
        manifest_json: &str,
    ) -> Result<String, StorageError> {
        validate_sync_json(manifest_json)?;
        let id = Uuid::new_v4().to_string();
        let timestamp = sync_now_seconds();
        let connection = self.lock()?;
        connection.execute(
            "INSERT INTO sync_transfers(id, peer_device_id, direction, state, manifest_json, completed_chunks_json, created_at, updated_at) VALUES (?1, ?2, ?3, 'running', ?4, '{\"chunks\":[]}', ?5, ?5)",
            params![id, peer_device_id, direction, manifest_json, timestamp],
        )?;
        Ok(id)
    }

    pub fn update_sync_transfer(
        &self,
        transfer_id: &str,
        state: &str,
        completed_chunks_json: &str,
    ) -> Result<(), StorageError> {
        validate_sync_json(completed_chunks_json)?;
        let connection = self.lock()?;
        let changed = connection.execute(
            "UPDATE sync_transfers SET state = ?1, completed_chunks_json = ?2, updated_at = ?3 WHERE id = ?4",
            params![state, completed_chunks_json, sync_now_seconds(), transfer_id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound {
                entity: "sync transfer",
                id: transfer_id.to_owned(),
            });
        }
        Ok(())
    }

    /// Read one durable transfer record for status polling after a reconnect.
    pub fn get_sync_transfer(&self, transfer_id: &str) -> Result<SyncTransferRecord, StorageError> {
        let connection = self.read_lock()?;
        connection
            .query_row(
                "SELECT id, peer_device_id, direction, state, manifest_json, completed_chunks_json, created_at, updated_at FROM sync_transfers WHERE id = ?1",
                [transfer_id],
                |row| {
                    Ok(SyncTransferRecord {
                        id: row.get(0)?,
                        peer_device_id: row.get(1)?,
                        direction: row.get(2)?,
                        state: row.get(3)?,
                        manifest_json: row.get(4)?,
                        completed_chunks_json: row.get(5)?,
                        created_at: row.get(6)?,
                        updated_at: row.get(7)?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "sync transfer",
                id: transfer_id.to_owned(),
            })
    }

    /// Return the newest transfer for status surfaces.  Missing history is
    /// represented as `None` so first-run clients can render an empty state.
    pub fn latest_sync_transfer(&self) -> Result<Option<SyncTransferRecord>, StorageError> {
        let connection = self.read_lock()?;
        connection
            .query_row(
                "SELECT id, peer_device_id, direction, state, manifest_json, completed_chunks_json, created_at, updated_at FROM sync_transfers ORDER BY updated_at DESC, id DESC LIMIT 1",
                [],
                |row| {
                    Ok(SyncTransferRecord {
                        id: row.get(0)?,
                        peer_device_id: row.get(1)?,
                        direction: row.get(2)?,
                        state: row.get(3)?,
                        manifest_json: row.get(4)?,
                        completed_chunks_json: row.get(5)?,
                        created_at: row.get(6)?,
                        updated_at: row.get(7)?,
                    })
                },
            )
            .optional()
            .map_err(StorageError::from)
    }

    /// Update the opaque progress/report payload and transfer state in one
    /// write.  The existing update_sync_transfer method remains available for
    /// older callers that only track completed chunk IDs.
    pub fn update_sync_transfer_json(
        &self,
        transfer_id: &str,
        state: &str,
        payload_json: &str,
    ) -> Result<(), StorageError> {
        validate_sync_json(payload_json)?;
        let connection = self.lock()?;
        let changed = connection.execute(
            "UPDATE sync_transfers SET state = ?1, completed_chunks_json = ?2, updated_at = ?3 WHERE id = ?4",
            params![state, payload_json, sync_now_seconds(), transfer_id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound {
                entity: "sync transfer",
                id: transfer_id.to_owned(),
            });
        }
        Ok(())
    }

    /// Append one progress/error event and return its per-transfer cursor.
    /// The event payload must already be redacted by the caller; storage never
    /// accepts raw chapter text, prompts, or credentials as a special field.
    pub fn append_sync_transfer_event(
        &self,
        transfer_id: &str,
        payload_json: &str,
    ) -> Result<i64, StorageError> {
        validate_sync_json(payload_json)?;
        let payload = serde_json::from_str::<serde_json::Value>(payload_json).map_err(|error| {
            StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                error.to_string(),
            ))
        })?;
        if !payload.is_object() {
            return Err(StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "sync transfer event payload must be a JSON object",
            )));
        }
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        let exists: Option<i64> = transaction
            .query_row(
                "SELECT 1 FROM sync_transfers WHERE id = ?1",
                [transfer_id],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(StorageError::NotFound {
                entity: "sync transfer",
                id: transfer_id.to_owned(),
            });
        }
        let seq: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM sync_transfer_events WHERE transfer_id = ?1",
            [transfer_id],
            |row| row.get(0),
        )?;
        transaction.execute(
            "INSERT INTO sync_transfer_events(transfer_id, seq, payload_json, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![transfer_id, seq, payload_json, sync_now_seconds()],
        )?;
        // Keep durable history bounded while retaining a generous replay
        // window for disconnected Android clients.  The cursor remains
        // monotonic after pruning, so a stale cursor simply receives the
        // oldest retained events.
        if seq > 10_000 {
            transaction.execute(
                "DELETE FROM sync_transfer_events WHERE transfer_id = ?1 AND seq <= ?2",
                params![transfer_id, seq - 10_000],
            )?;
        }
        transaction.commit()?;
        Ok(seq)
    }

    /// Return events after an inclusive cursor boundary.  A bounded limit is
    /// enforced here so an Android client cannot request unbounded history.
    pub fn list_sync_transfer_events(
        &self,
        transfer_id: &str,
        after_seq: i64,
        limit: usize,
    ) -> Result<Vec<SyncTransferEvent>, StorageError> {
        let connection = self.read_lock()?;
        let limit = limit.clamp(1, 1_000) as i64;
        let mut statement = connection.prepare(
            "SELECT transfer_id, seq, payload_json, created_at FROM sync_transfer_events WHERE transfer_id = ?1 AND seq > ?2 ORDER BY seq LIMIT ?3",
        )?;
        let rows = statement.query_map(params![transfer_id, after_seq.max(0), limit], |row| {
            let payload_json: String = row.get(2)?;
            let payload = serde_json::from_str(&payload_json).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(
                    2,
                    rusqlite::types::Type::Text,
                    Box::new(error),
                )
            })?;
            Ok(SyncTransferEvent {
                transfer_id: row.get(0)?,
                seq: row.get(1)?,
                payload,
                created_at: row.get(3)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    /// Request cancellation without tearing down the listening socket or
    /// deleting the transfer/event history needed for diagnostics.
    pub fn cancel_sync_transfer(&self, transfer_id: &str) -> Result<(), StorageError> {
        let connection = self.lock()?;
        let changed = connection.execute(
            "UPDATE sync_transfers SET state = 'cancel_requested', updated_at = ?1 WHERE id = ?2 AND state IN ('running', 'previewing')",
            params![sync_now_seconds(), transfer_id],
        )?;
        if changed == 0 {
            let exists: Option<i64> = connection
                .query_row(
                    "SELECT 1 FROM sync_transfers WHERE id = ?1",
                    [transfer_id],
                    |row| row.get(0),
                )
                .optional()?;
            if exists.is_none() {
                return Err(StorageError::NotFound {
                    entity: "sync transfer",
                    id: transfer_id.to_owned(),
                });
            }
        }
        Ok(())
    }

    /// Persist a logical project template.  The payload is a validated JSON
    /// object owned by the caller; secrets are rejected before storage.
    pub fn save_project_template(
        &self,
        template_id: Option<EntityId>,
        expected_revision: Option<i64>,
        name: &str,
        payload_json: &str,
    ) -> Result<(EntityId, i64, i64), StorageError> {
        validate_sync_json(payload_json)?;
        let id = template_id.unwrap_or_else(Uuid::new_v4);
        let timestamp = sync_now_seconds();
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        let current: Option<(i64,)> = transaction
            .query_row(
                "SELECT revision FROM project_templates WHERE id = ?1",
                [id.to_string()],
                |row| Ok((row.get(0)?,)),
            )
            .optional()?;
        let revision = match (current, expected_revision) {
            (Some((current,)), Some(expected)) if current != expected => {
                return Err(StorageError::CasConflict {
                    entity: "project template",
                    expected,
                    current,
                });
            }
            (Some((current,)), _) => current + 1,
            (None, Some(expected)) if expected != 0 => {
                return Err(StorageError::CasConflict {
                    entity: "project template",
                    expected,
                    current: 0,
                });
            }
            (None, _) => 1,
        };
        transaction.execute(
            "INSERT INTO project_templates(id, name, revision, payload_json, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, COALESCE((SELECT created_at FROM project_templates WHERE id = ?1), ?5), ?5, NULL) ON CONFLICT(id) DO UPDATE SET name = excluded.name, revision = excluded.revision, payload_json = excluded.payload_json, updated_at = excluded.updated_at, deleted_at = NULL",
            params![id.to_string(), name.trim(), revision, payload_json, timestamp],
        )?;
        transaction.commit()?;
        Ok((id, revision, timestamp))
    }

    pub fn list_project_templates(
        &self,
        include_deleted: bool,
    ) -> Result<Vec<serde_json::Value>, StorageError> {
        let connection = self.lock()?;
        let query = if include_deleted {
            "SELECT id, name, revision, payload_json, created_at, updated_at, deleted_at FROM project_templates ORDER BY updated_at DESC, id"
        } else {
            "SELECT id, name, revision, payload_json, created_at, updated_at, deleted_at FROM project_templates WHERE deleted_at IS NULL ORDER BY updated_at DESC, id"
        };
        let mut statement = connection.prepare(query)?;
        let rows = statement.query_map([], |row| {
            let payload = row.get::<_, String>(3)?;
            let payload = serde_json::from_str::<serde_json::Value>(&payload)
                .unwrap_or_else(|_| serde_json::json!({}));
            Ok(serde_json::json!({
                "id": row.get::<_, String>(0)?,
                "name": row.get::<_, String>(1)?,
                "revision": row.get::<_, i64>(2)?,
                "payload": payload,
                "createdAt": row.get::<_, i64>(4)?,
                "updatedAt": row.get::<_, i64>(5)?,
                "deletedAt": row.get::<_, Option<i64>>(6)?,
            }))
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    /// Apply one already-reconciled logical entity. The caller compares
    /// versions before invoking this method.
    pub fn apply_sync_entity(&self, entity: &SyncEntityRecord) -> Result<(), StorageError> {
        if let Some(payload) = entity.payload_json.as_deref() {
            validate_sync_json(payload)?;
        }
        let project_deleted = matches!(
            (entity.scope, entity.entity_kind.as_str(), entity.deleted),
            (SyncScope::Projects, "project", true)
        );
        match (entity.scope, entity.entity_kind.as_str(), entity.deleted) {
            (SyncScope::ProjectTemplates, "project_template", true) => {
                let connection = self.lock()?;
                connection.execute(
                    "UPDATE project_templates SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
                    params![sync_now_seconds(), entity.entity_id],
                )?;
            }
            (SyncScope::ProjectTemplates, "project_template", false) => {
                let payload =
                    entity
                        .payload_json
                        .as_deref()
                        .ok_or_else(|| StorageError::NotFound {
                            entity: "sync payload",
                            id: entity.entity_id.clone(),
                        })?;
                let value =
                    serde_json::from_str::<serde_json::Value>(payload).map_err(|error| {
                        StorageError::Io(io::Error::new(
                            io::ErrorKind::InvalidData,
                            error.to_string(),
                        ))
                    })?;
                let template_payload = value
                    .get("payload")
                    .cloned()
                    .unwrap_or_else(|| serde_json::json!({}));
                let template_payload = serde_json::to_string(&template_payload)
                    .map_err(|error| StorageError::Io(io::Error::other(error.to_string())))?;
                let timestamp = sync_now_seconds();
                let connection = self.lock()?;
                connection.execute(
                    "INSERT INTO project_templates(id, name, revision, payload_json, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5, NULL) ON CONFLICT(id) DO UPDATE SET name = excluded.name, revision = excluded.revision, payload_json = excluded.payload_json, updated_at = excluded.updated_at, deleted_at = NULL",
                    params![entity.entity_id, entity.name, value.get("revision").and_then(serde_json::Value::as_i64).unwrap_or(1), template_payload, timestamp],
                )?;
            }
            (SyncScope::ProjectTemplates, "prompt_template", true) => {
                let connection = self.lock()?;
                connection.execute(
                    "UPDATE templates SET deleted_at = ?1 WHERE id = ?2",
                    params![sync_now_seconds(), entity.entity_id],
                )?;
            }
            (SyncScope::ProjectTemplates, "prompt_template", false) => {
                let payload =
                    entity
                        .payload_json
                        .as_deref()
                        .ok_or_else(|| StorageError::NotFound {
                            entity: "sync payload",
                            id: entity.entity_id.clone(),
                        })?;
                let value =
                    serde_json::from_str::<serde_json::Value>(payload).map_err(|error| {
                        StorageError::Io(io::Error::new(
                            io::ErrorKind::InvalidData,
                            error.to_string(),
                        ))
                    })?;
                let template: Template =
                    serde_json::from_value(value.get("template").cloned().unwrap_or_default())
                        .map_err(|error| {
                            StorageError::Io(io::Error::new(
                                io::ErrorKind::InvalidData,
                                error.to_string(),
                            ))
                        })?;
                let content = value
                    .get("contentBase64")
                    .and_then(serde_json::Value::as_str)
                    .map(|value| {
                        BASE64.decode(value).map_err(|error| {
                            StorageError::Io(io::Error::new(
                                io::ErrorKind::InvalidData,
                                error.to_string(),
                            ))
                        })
                    })
                    .transpose()?;
                let revision_id = Uuid::new_v4();
                let timestamp = now();
                let staged = content
                    .as_deref()
                    .map(|bytes| self.blobs.prepare(bytes))
                    .transpose()?;
                let mut connection = self.lock()?;
                let transaction =
                    connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
                let blob = staged
                    .map(|value| self.publish_and_register_blob(&transaction, value))
                    .transpose()?;
                transaction.execute(
                    "INSERT INTO templates(id, name, current_revision, current_revision_id, external_id, deleted_at) VALUES (?1, ?2, ?3, ?4, NULL, NULL) ON CONFLICT(id) DO UPDATE SET name = excluded.name, current_revision = excluded.current_revision, current_revision_id = excluded.current_revision_id, deleted_at = NULL",
                    params![template.id.to_string(), template.name, template.current_revision, (template.current_revision > 0).then_some(revision_id.to_string())],
                )?;
                if let Some(blob) = blob {
                    transaction.execute(
                        "INSERT INTO template_revisions(id, template_id, revision, blob_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(template_id, revision) DO UPDATE SET blob_hash = excluded.blob_hash",
                        params![revision_id.to_string(), template.id.to_string(), template.current_revision, blob.hash, timestamp],
                    )?;
                    transaction.execute(
                        "INSERT OR IGNORE INTO blobs(hash, byte_len, created_at) VALUES (?1, ?2, ?3)",
                        params![blob.hash, blob.byte_len, timestamp],
                    )?;
                }
                transaction.commit()?;
            }
            (SyncScope::Models, "model", true) => {
                let connection = self.lock()?;
                connection.execute(
                    "UPDATE models SET deleted_at = ?1, is_default = 0, display_name = display_name || ' (已删除 ' || substr(id, 1, 8) || ')' WHERE id = ?2 AND deleted_at IS NULL",
                    params![sync_now_seconds(), entity.entity_id],
                )?;
            }
            (SyncScope::Models, "model", false) => self.apply_sync_model(entity)?,
            (SyncScope::Projects, "project", true) => {
                let project_id = Uuid::parse_str(&entity.entity_id)
                    .map_err(|_| StorageError::InvalidId(entity.entity_id.clone()))?;
                // Tombstones can arrive before the peer has ever imported the
                // project. Treat that already-absent state as a successful
                // delete so replaying a full catalog remains idempotent.
                if let Err(error) = self.delete_project(project_id) {
                    if !matches!(
                        error,
                        StorageError::NotFound {
                            entity: "project" | "projects",
                            ..
                        }
                    ) {
                        return Err(error);
                    }
                }
            }
            (SyncScope::Projects, "project", false) => self.apply_sync_project(entity)?,
            _ => {
                return Err(StorageError::InvalidId(format!(
                    "unsupported sync entity {}/{}",
                    entity.scope, entity.entity_kind
                )));
            }
        }
        if project_deleted {
            // Projects are hard-deleted and are intentionally not represented
            // by durable sync tombstones. A deleted project must not reappear
            // in a later preview or be restored by a future full sync.
            Ok(())
        } else {
            self.record_imported_sync_version(entity)
        }
    }

    fn apply_sync_model(&self, entity: &SyncEntityRecord) -> Result<(), StorageError> {
        let payload = entity
            .payload_json
            .as_deref()
            .ok_or_else(|| StorageError::NotFound {
                entity: "sync payload",
                id: entity.entity_id.clone(),
            })?;
        let value = serde_json::from_str::<serde_json::Value>(payload).map_err(|error| {
            StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                error.to_string(),
            ))
        })?;
        let provider = value
            .get("provider")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("custom");
        let model_id = value
            .get("modelId")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let display_name = value
            .get("displayName")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(&entity.name);
        let config_json = value
            .get("configJson")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("{}");
        let credential_ref = value
            .get("credentialRef")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let is_default = value
            .get("isDefault")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        validate_model_fields(provider, model_id, display_name)?;
        validate_model_config(config_json)?;
        let normalized = model_config_with_image_capability(provider, model_id, config_json)?;
        let config_json = normalized.as_ref();
        let config_hash = digest(config_json.as_bytes());
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        transaction.execute(
            "INSERT INTO models(id, provider, model_id, display_name, config_json, revision, credential_ref, is_default, config_hash, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL) ON CONFLICT(id) DO UPDATE SET provider = excluded.provider, model_id = excluded.model_id, display_name = excluded.display_name, config_json = excluded.config_json, revision = excluded.revision, credential_ref = excluded.credential_ref, is_default = excluded.is_default, config_hash = excluded.config_hash, deleted_at = NULL",
            params![entity.entity_id, provider, model_id, display_name, config_json, value.get("revision").and_then(serde_json::Value::as_i64).unwrap_or(1), credential_ref, i64::from(is_default), config_hash],
        )?;
        if is_default {
            transaction.execute(
                "UPDATE models SET is_default = 0 WHERE id <> ?1",
                [entity.entity_id.as_str()],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    fn apply_sync_project(&self, entity: &SyncEntityRecord) -> Result<(), StorageError> {
        if entity
            .payload_json
            .as_deref()
            .is_some_and(|payload| payload.contains("\"packageVersion\""))
        {
            return self.import_sync_project_package(entity);
        }
        let payload = entity
            .payload_json
            .as_deref()
            .ok_or_else(|| StorageError::NotFound {
                entity: "sync payload",
                id: entity.entity_id.clone(),
            })?;
        let value = serde_json::from_str::<serde_json::Value>(payload).map_err(|error| {
            StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                error.to_string(),
            ))
        })?;
        let project: Project = serde_json::from_value(
            value.get("project").cloned().unwrap_or_default(),
        )
        .map_err(|error| {
            StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                error.to_string(),
            ))
        })?;
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        transaction.execute(
            "INSERT INTO projects(id, name, created_at, updated_at, revision) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(id) DO UPDATE SET name = excluded.name, updated_at = excluded.updated_at, revision = excluded.revision",
            params![project.id.to_string(), project.name, project.created_at, project.updated_at, project.revision],
        )?;
        if let Some(source_value) = value.get("source") {
            let source: Source =
                serde_json::from_value(source_value.get("record").cloned().unwrap_or_default())
                    .map_err(|error| {
                        StorageError::Io(io::Error::new(
                            io::ErrorKind::InvalidData,
                            error.to_string(),
                        ))
                    })?;
            transaction.execute(
                "INSERT INTO sources(id, project_id, current_revision, current_split_revision) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(id) DO UPDATE SET project_id = excluded.project_id, current_revision = excluded.current_revision, current_split_revision = excluded.current_split_revision",
                params![source.id.to_string(), project.id.to_string(), source.current_revision, source.current_split_revision],
            )?;
            if let Some(text) = source_value
                .get("text")
                .and_then(serde_json::Value::as_str)
                .filter(|text| !text.is_empty())
            {
                let raw_blob = self.blobs.publish(text.as_bytes())?;
                let timestamp = sync_now_seconds();
                transaction.execute(
                    "INSERT OR IGNORE INTO blobs(hash, byte_len, created_at) VALUES (?1, ?2, ?3)",
                    params![raw_blob.hash, raw_blob.byte_len, timestamp],
                )?;
                transaction.execute(
                    "INSERT OR IGNORE INTO source_revisions(id, source_id, project_id, revision, blob_hash, byte_len, encoding, created_at, working_blob_hash, working_byte_len) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'UTF-8', ?7, ?5, ?6)",
                    params![Uuid::new_v4().to_string(), source.id.to_string(), project.id.to_string(), source.current_revision.max(1), raw_blob.hash, raw_blob.byte_len, timestamp],
                )?;
            }
        }
        if let Some(settings) = value.get("settings").filter(|value| !value.is_null()) {
            let project_settings: ProjectSettings = serde_json::from_value(settings.clone())
                .map_err(|error| {
                    StorageError::Io(io::Error::new(
                        io::ErrorKind::InvalidData,
                        error.to_string(),
                    ))
                })?;
            transaction.execute(
                "INSERT INTO project_settings(id, project_id, revision, base_json, ai_json, strategy_json, config_json, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) ON CONFLICT(project_id) DO UPDATE SET revision = excluded.revision, base_json = excluded.base_json, ai_json = excluded.ai_json, strategy_json = excluded.strategy_json, config_json = excluded.config_json, updated_at = excluded.updated_at",
                params![project_settings.id.to_string(), project.id.to_string(), project_settings.revision, project_settings.base_json, project_settings.ai_json, project_settings.strategy_json, project_settings.config_json, project_settings.created_at, project_settings.updated_at],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    fn record_imported_sync_version(&self, entity: &SyncEntityRecord) -> Result<(), StorageError> {
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        let current_counter: u64 = transaction.query_row(
            "SELECT value FROM sync_meta WHERE key = 'logical_counter'",
            [],
            |row| {
                let value: String = row.get(0)?;
                Ok(value.parse::<u64>().unwrap_or_default())
            },
        )?;
        if entity.version.logical_counter > current_counter {
            transaction.execute(
                "UPDATE sync_meta SET value = ?1 WHERE key = 'logical_counter'",
                [entity.version.logical_counter.to_string()],
            )?;
        }
        transaction.execute(
            "INSERT INTO sync_entities(scope, entity_kind, entity_id, name, updated_at_ms, logical_counter, device_id, content_hash, byte_len, deleted_at_ms, payload_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11) ON CONFLICT(scope, entity_kind, entity_id) DO UPDATE SET name = excluded.name, updated_at_ms = excluded.updated_at_ms, logical_counter = excluded.logical_counter, device_id = excluded.device_id, content_hash = excluded.content_hash, byte_len = excluded.byte_len, deleted_at_ms = excluded.deleted_at_ms, payload_json = excluded.payload_json",
            params![entity.scope.as_str(), entity.entity_kind, entity.entity_id, entity.name, entity.version.updated_at_ms, entity.version.logical_counter as i64, entity.version.device_id, entity.content_hash, entity.byte_len as i64, entity.deleted.then_some(entity.version.updated_at_ms), entity.payload_json],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub fn put_blob(&self, bytes: &[u8]) -> Result<BlobRef, StorageError> {
        let staged = self.blobs.prepare(bytes)?;
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let blob = self.publish_and_register_blob(&transaction, staged)?;
        transaction.commit()?;
        Ok(blob)
    }

    pub fn read_blob(&self, hash: &str) -> Result<Vec<u8>, StorageError> {
        let connection = self.read_lock()?;
        let exists = connection
            .query_row("SELECT 1 FROM blobs WHERE hash = ?1", [hash], |row| {
                row.get::<_, i64>(0)
            })
            .optional()?;
        drop(connection);
        if exists.is_none() {
            return Err(StorageError::NotFound {
                entity: "blob",
                id: hash.to_owned(),
            });
        }
        self.blobs.read(hash)
    }

    /// Verify every database blob row has a matching immutable file.
    pub fn verify_blob_integrity(&self) -> Result<(), StorageError> {
        let hashes = {
            let connection = self.lock()?;
            let mut statement = connection.prepare("SELECT hash FROM blobs ORDER BY hash")?;
            let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        for hash in hashes {
            self.blobs.read(&hash)?;
        }
        Ok(())
    }

    pub fn create_project(&self, name: &str) -> Result<Project, StorageError> {
        let id = Uuid::new_v4();
        let timestamp = now();
        let connection = self.lock()?;
        connection.execute(
            "INSERT INTO projects(id, name, created_at, updated_at, revision) VALUES (?1, ?2, ?3, ?3, 1)",
            params![id.to_string(), name, timestamp],
        )?;
        Ok(Project {
            id,
            name: name.to_owned(),
            created_at: timestamp,
            updated_at: timestamp,
            revision: 1,
        })
    }

    pub fn get_project(&self, project_id: EntityId) -> Result<Project, StorageError> {
        let connection = self.read_lock()?;
        connection
            .query_row(
                "SELECT id, name, created_at, updated_at, revision FROM projects WHERE id = ?1",
                [project_id.to_string()],
                project_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "project",
                id: project_id.to_string(),
            })
    }

    /// Return the current mutable settings, creating an isolated copy from the
    /// immutable wizard snapshot on first access. Projects created by older
    /// migrations receive empty JSON groups and can be edited normally.
    /// Delete a project and all rows owned by it. Foreign-key cascades remove
    /// source revisions, runs, summaries, and export snapshots atomically.
    pub fn delete_project(&self, project_id: EntityId) -> Result<(), StorageError> {
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let project_key = project_id.to_string();
        ensure_exists(&transaction, "projects", project_id)?;
        let (image_jobs, prompt_tasks): (i64, i64) = transaction.query_row(
            "SELECT
                (SELECT COUNT(*) FROM image_generation_jobs WHERE project_id=?1 AND status IN ('queued','sent','running','unknown')),
                (SELECT COUNT(*) FROM illustration_prompt_tasks WHERE project_id=?1 AND status IN ('queued','running'))",
            [&project_key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if image_jobs > 0 || prompt_tasks > 0 {
            return Err(StorageError::InvalidPipelineConfig(format!(
                "ILLUSTRATION_PROJECT_BUSY: {image_jobs} image job(s) and {prompt_tasks} prompt task(s) must finish or be cancelled before project deletion; explicitly abandon unknown image outcomes"
            )));
        }
        let active_merges: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM character_merge_analyses WHERE project_id=?1 AND status='running')", [&project_key], |row|row.get(0))?;
        if active_merges {
            return Err(StorageError::InvalidPipelineConfig(
                "ILLUSTRATION_PROJECT_BUSY: 请先取消角色合并分析再删除项目".into(),
            ));
        }
        let active_video: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM video_jobs WHERE project_id=?1 AND status NOT IN ('succeeded','failed','cancelled'))",
            [&project_key], |row| row.get(0),
        )?;
        if active_video {
            return Err(StorageError::InvalidPipelineConfig(
                "VIDEO_PROJECT_BUSY: 请先结束项目的在途视频任务再删除项目。".into(),
            ));
        }
        blob_cleanup::queue_project_blobs(&transaction, &project_key)?;
        let wizard_draft_id: Option<String> = transaction
            .query_row(
                "SELECT draft_id FROM wizard_sources WHERE project_id = ?1",
                [&project_key],
                |row| row.get(0),
            )
            .optional()?;

        // Several append-only tables deliberately use RESTRICT references to
        // preserve source-bound history.  Remove only the rows owned by this
        // project in dependency order, then let the project/source cascades
        // remove the remaining project-owned rows atomically.
        transaction.execute(
            "DELETE FROM project_cover_images WHERE project_id = ?1",
            [&project_key],
        )?;
        transaction.execute(
            "DELETE FROM illustration_placements WHERE project_id = ?1",
            [&project_key],
        )?;
        transaction.execute(
            "DELETE FROM image_generation_jobs WHERE project_id = ?1",
            [&project_key],
        )?;
        transaction.execute(
            "DELETE FROM illustration_prompt_tasks WHERE project_id = ?1",
            [&project_key],
        )?;
        transaction.execute(
            "DELETE FROM illustration_primary_portraits WHERE project_id = ?1",
            [&project_key],
        )?;
        transaction.execute(
            "DELETE FROM illustration_character_redirects WHERE project_id = ?1",
            [&project_key],
        )?;
        for table in [
            "illustration_character_manual_merges",
            "illustration_asset_character_origins",
            "illustration_identity_recovery",
        ] {
            transaction.execute(
                &format!("DELETE FROM {table} WHERE project_id = ?1"),
                [&project_key],
            )?;
        }
        transaction.execute(
            "DELETE FROM image_assets WHERE project_id = ?1",
            [&project_key],
        )?;
        transaction.execute(
            "DELETE FROM approved_scene_set_chapters WHERE set_id IN (SELECT id FROM approved_scene_sets WHERE project_id = ?1)",
            [&project_key],
        )?;
        transaction.execute(
            "DELETE FROM approved_scene_sets WHERE project_id = ?1",
            [&project_key],
        )?;
        transaction.execute(
            "DELETE FROM rewrite_current WHERE source_id IN (SELECT id FROM sources WHERE project_id = ?1)",
            [&project_key],
        )?;
        transaction.execute(
            "DELETE FROM rewrite_window_cache WHERE project_id = ?1",
            [&project_key],
        )?;
        transaction.execute(
            "DELETE FROM rewrite_revisions WHERE project_id = ?1",
            [&project_key],
        )?;
        transaction.execute(
            "DELETE FROM pipeline_results WHERE run_id IN (SELECT id FROM pipeline_runs WHERE project_id = ?1)",
            [&project_key],
        )?;
        transaction.execute(
            "DELETE FROM pipeline_runs WHERE project_id = ?1",
            [&project_key],
        )?;
        transaction.execute(
            "DELETE FROM summary_runs WHERE project_id = ?1",
            [&project_key],
        )?;
        transaction.execute(
            "DELETE FROM export_snapshots WHERE project_id = ?1",
            [&project_key],
        )?;
        transaction.execute(
            "DELETE FROM project_snapshots WHERE project_id = ?1",
            [&project_key],
        )?;
        transaction.execute("DELETE FROM projects WHERE id = ?1", [&project_key])?;
        if let Some(draft_id) = wizard_draft_id {
            // The staging project is hidden from the workbench, but a
            // cancelled wizard can still leave its draft row behind.  A
            // direct project deletion must remove that draft in the same
            // transaction so the database does not accumulate ghost rows.
            transaction.execute("DELETE FROM wizard_drafts WHERE id = ?1", [draft_id])?;
        }
        // Project deletion is final for LAN sync as well. Remove any catalog
        // row (including legacy tombstones) so a later preview only sees
        // projects that still exist locally.
        transaction.execute(
            "DELETE FROM sync_entities WHERE scope = ?1 AND entity_kind = 'project' AND entity_id = ?2",
            params![SyncScope::Projects.as_str(), project_key],
        )?;
        transaction.execute(
            "DELETE FROM sync_links WHERE entity_kind = 'project' AND local_entity_id = ?1",
            [&project_key],
        )?;
        transaction.commit()?;
        Ok(())
    }
    pub fn get_or_create_project_settings(
        &self,
        project_id: EntityId,
    ) -> Result<ProjectSettings, StorageError> {
        if let Ok(settings) = self.get_project_settings(project_id) {
            return Ok(settings);
        }
        let snapshot = self.get_project_snapshot(project_id).ok();
        let (base_json, ai_json, strategy_json, config_json) = snapshot
            .map(|snapshot| {
                let config = serde_json::from_str::<serde_json::Value>(&snapshot.config_json)
                    .unwrap_or_else(|_| serde_json::json!({}));
                let config_string = |key: &str, fallback: serde_json::Value| {
                    config.get(key).cloned().unwrap_or(fallback)
                };
                (
                    serde_json::json!({
                        "sourceId": snapshot.source_id,
                        "sourceRevision": snapshot.source_revision,
                        "splitRevision": snapshot.split_revision,
                        "templateId": snapshot.template_id,
                        "templateRevision": snapshot.template_revision,
                        "rewriteTemplateId": config_string("rewriteTemplateId", serde_json::json!(snapshot.template_id)),
                        "rewriteTemplateRevision": config_string("rewriteTemplateRevision", serde_json::json!(snapshot.template_revision)),
                        "summaryTemplateId": config_string("summaryTemplateId", serde_json::json!(snapshot.template_id)),
                        "summaryTemplateRevision": config_string("summaryTemplateRevision", serde_json::json!(snapshot.template_revision)),
                    })
                    .to_string(),
                    {
                        let mut ai = serde_json::Map::new();
                        ai.insert("modelId".to_owned(), serde_json::json!(snapshot.model_id));
                        ai.insert(
                            "modelRevision".to_owned(),
                            serde_json::json!(snapshot.model_revision),
                        );
                        ai.insert(
                            "modelConfig".to_owned(),
                            serde_json::from_str::<serde_json::Value>(&snapshot.model_config_json)
                                .unwrap_or(serde_json::Value::Null),
                        );
                        for key in [
                            "rewriteModelId",
                            "rewriteModelRevision",
                            "rewriteModelConfig",
                            "summaryModelId",
                            "summaryModelRevision",
                            "summaryModelConfig",
                        ] {
                            if let Some(value) = config.get(key) {
                                ai.insert(key.to_owned(), value.clone());
                            }
                        }
                        serde_json::Value::Object(ai).to_string()
                    },
                    {
                        let mut strategy = serde_json::json!({
                            "mode": snapshot.mode,
                            "concurrency": snapshot.concurrency,
                            "targetCharacters": snapshot.target_characters,
                            "autoRetryCount": config_string("autoRetryCount", serde_json::json!(3)),
                        });
                        if let Some(document) = config.get("summaryTemplateDocument") {
                            strategy["summaryTemplateDocument"] = document.clone();
                        }
                        if let Some(document) = config.get("rewriteTemplateDocument") {
                            strategy["rewriteTemplateDocument"] = document.clone();
                            strategy["templateDocument"] = document.clone();
                        }
                        strategy.to_string()
                    },
                    snapshot.config_json,
                )
            })
            .unwrap_or_else(|| {
                (
                    "{}".to_owned(),
                    "{}".to_owned(),
                    "{}".to_owned(),
                    "{}".to_owned(),
                )
            });
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        ensure_exists(&transaction, "projects", project_id)?;
        if let Some(settings) = transaction
            .query_row(
                "SELECT id, project_id, revision, base_json, ai_json, strategy_json, config_json, created_at, updated_at FROM project_settings WHERE project_id = ?1",
                [project_id.to_string()],
                project_settings_from_row,
            )
            .optional()?
        {
            transaction.commit()?;
            return Ok(settings);
        }
        let id = Uuid::new_v4();
        let revision = 1_i64;
        let timestamp = now();
        transaction.execute(
            "INSERT INTO project_settings(id, project_id, revision, base_json, ai_json, strategy_json, config_json, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
            params![id.to_string(), project_id.to_string(), revision, base_json, ai_json, strategy_json, config_json, timestamp],
        )?;
        transaction.execute(
            "INSERT INTO project_settings_revisions(id, project_id, revision, base_json, ai_json, strategy_json, config_json, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![id.to_string(), project_id.to_string(), revision, base_json, ai_json, strategy_json, config_json, timestamp],
        )?;
        transaction.commit()?;
        Ok(ProjectSettings {
            id,
            project_id,
            revision,
            base_json,
            ai_json,
            strategy_json,
            config_json,
            created_at: timestamp,
            updated_at: timestamp,
        })
    }

    pub fn get_project_settings(
        &self,
        project_id: EntityId,
    ) -> Result<ProjectSettings, StorageError> {
        let connection = self.read_lock()?;
        connection
            .query_row(
                "SELECT id, project_id, revision, base_json, ai_json, strategy_json, config_json, created_at, updated_at FROM project_settings WHERE project_id = ?1",
                [project_id.to_string()],
                project_settings_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound { entity: "project settings", id: project_id.to_string() })
    }

    pub fn list_project_settings_revisions(
        &self,
        project_id: EntityId,
    ) -> Result<Vec<ProjectSettingsRevision>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, project_id, revision, base_json, ai_json, strategy_json, config_json, created_at FROM project_settings_revisions WHERE project_id = ?1 ORDER BY revision, id",
        )?;
        let rows =
            statement.query_map([project_id.to_string()], project_settings_revision_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    /// Append a settings revision using a compare-and-swap on the caller's
    /// revision. Invalidation rows are written in the same transaction, so a
    /// failed save cannot leave a partially stale project.
    #[allow(clippy::too_many_arguments)]
    pub fn save_project_settings(
        &self,
        project_id: EntityId,
        expected_revision: i64,
        base_json: &str,
        ai_json: &str,
        strategy_json: &str,
        config_json: &str,
        invalidations: &[(String, Option<String>, String)],
    ) -> Result<ProjectSettings, StorageError> {
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        ensure_exists(&transaction, "projects", project_id)?;
        ensure_project_settings_unlocked_tx(&transaction, project_id)?;
        let current = transaction
            .query_row(
                "SELECT revision FROM project_settings WHERE project_id = ?1",
                [project_id.to_string()],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        let current = if let Some(current) = current {
            current
        } else {
            return Err(StorageError::NotFound {
                entity: "project settings",
                id: project_id.to_string(),
            });
        };
        if current != expected_revision {
            return Err(StorageError::CasConflict {
                entity: "project settings",
                expected: expected_revision,
                current,
            });
        }
        let next_revision = current + 1;
        let timestamp = now();
        let revision_id = Uuid::new_v4();
        transaction.execute(
            "INSERT INTO project_settings_revisions(id, project_id, revision, base_json, ai_json, strategy_json, config_json, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![revision_id.to_string(), project_id.to_string(), next_revision, base_json, ai_json, strategy_json, config_json, timestamp],
        )?;
        let changed = transaction.execute(
            "UPDATE project_settings SET revision = ?1, base_json = ?2, ai_json = ?3, strategy_json = ?4, config_json = ?5, updated_at = ?6 WHERE project_id = ?7 AND revision = ?8",
            params![next_revision, base_json, ai_json, strategy_json, config_json, timestamp, project_id.to_string(), expected_revision],
        )?;
        if changed != 1 {
            return Err(StorageError::CasConflict {
                entity: "project settings",
                expected: expected_revision,
                current: next_revision,
            });
        }
        for (kind, chapter_id, reason) in invalidations {
            transaction.execute(
                "INSERT INTO derived_invalidations(id, project_id, kind, chapter_id, reason, settings_revision, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![Uuid::new_v4().to_string(), project_id.to_string(), kind, chapter_id, reason, next_revision, timestamp],
            )?;
            // Settings affect future work, not the ownership or measured
            // quality of an already published chapter revision. Keep its
            // current pointer, text and historical quality result readable;
            // record configuration freshness separately.
            if kind == "quality" {
                if let Some(chapter_id) = chapter_id {
                    transaction.execute(
                        "UPDATE rewrite_revisions SET quality_config_changed = 1, quality_config_change_reason = ?3 WHERE project_id = ?1 AND chapter_id = ?2 AND status = 'current'",
                        params![project_id.to_string(), chapter_id, reason],
                    )?;
                } else {
                    transaction.execute(
                        "UPDATE rewrite_revisions SET quality_config_changed = 1, quality_config_change_reason = ?2 WHERE project_id = ?1 AND status = 'current'",
                        params![project_id.to_string(), reason],
                    )?;
                }
            }
            if kind == "scenes" {
                transaction.execute(
                    "UPDATE approved_scene_sets SET status = 'stale' WHERE project_id = ?1 AND status = 'current'",
                    [project_id.to_string()],
                )?;
            }
        }
        transaction.commit()?;
        drop(connection);
        self.get_project_settings(project_id)
    }

    pub fn list_derived_invalidations(
        &self,
        project_id: EntityId,
    ) -> Result<Vec<DerivedInvalidation>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, project_id, kind, chapter_id, reason, settings_revision, created_at FROM derived_invalidations WHERE project_id = ?1 ORDER BY created_at, id",
        )?;
        let rows = statement.query_map([project_id.to_string()], derived_invalidation_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn clear_derived_invalidations(
        &self,
        project_id: EntityId,
        kinds: &[&str],
    ) -> Result<(), StorageError> {
        if kinds.is_empty() {
            return Ok(());
        }
        let connection = self.lock()?;
        let placeholders = std::iter::repeat_n("?", kinds.len())
            .collect::<Vec<_>>()
            .join(",");
        let query = format!(
            "DELETE FROM derived_invalidations WHERE project_id = ?1 AND kind IN ({placeholders})"
        );
        let mut values = Vec::<rusqlite::types::Value>::with_capacity(kinds.len() + 1);
        values.push(project_id.to_string().into());
        values.extend(kinds.iter().map(|kind| (*kind).to_owned().into()));
        connection.execute(&query, rusqlite::params_from_iter(values))?;
        Ok(())
    }

    pub fn acquire_project_operation_lock(
        &self,
        project_id: EntityId,
        kind: &str,
        reason: &str,
        affected_chapters: i64,
    ) -> Result<ProjectOperationLock, StorageError> {
        if kind.trim().is_empty() || reason.trim().is_empty() || affected_chapters < 0 {
            return Err(StorageError::InvalidPipelineConfig(
                "operation lock metadata is invalid".to_owned(),
            ));
        }
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        ensure_exists(&transaction, "projects", project_id)?;
        if let Some((lock_id, existing_kind, existing_reason, existing_count)) = transaction
            .query_row(
                "SELECT lock_id, kind, reason, affected_chapters FROM project_operation_locks WHERE project_id = ?1",
                [project_id.to_string()],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?, row.get::<_, i64>(3)?)),
            )
            .optional()?
        {
            return Err(StorageError::ProjectOperationLocked {
                project_id,
                lock_id: parse_id(&lock_id)?,
                kind: existing_kind,
                reason: existing_reason,
                affected_chapters: existing_count,
            });
        }
        if let Some(run_id) = transaction
            .query_row(
                "SELECT run_id FROM pipeline_project_locks WHERE project_id = ?1",
                [project_id.to_string()],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        {
            return Err(StorageError::ProjectRunLocked {
                project_id,
                run_id: parse_id(&run_id)?,
            });
        }
        let lock = ProjectOperationLock {
            project_id,
            lock_id: Uuid::new_v4(),
            kind: kind.to_owned(),
            reason: reason.to_owned(),
            affected_chapters,
            acquired_at: now(),
        };
        transaction.execute(
            "INSERT INTO project_operation_locks(project_id, lock_id, kind, reason, affected_chapters, acquired_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![project_id.to_string(), lock.lock_id.to_string(), lock.kind, lock.reason, lock.affected_chapters, lock.acquired_at],
        )?;
        transaction.commit()?;
        Ok(lock)
    }

    pub fn release_project_operation_lock(
        &self,
        project_id: EntityId,
        lock_id: EntityId,
    ) -> Result<(), StorageError> {
        let connection = self.lock()?;
        connection.execute(
            "DELETE FROM project_operation_locks WHERE project_id = ?1 AND lock_id = ?2",
            params![project_id.to_string(), lock_id.to_string()],
        )?;
        Ok(())
    }

    pub fn project_operation_lock(
        &self,
        project_id: EntityId,
    ) -> Result<Option<ProjectOperationLock>, StorageError> {
        let connection = self.lock()?;
        let explicit = connection
            .query_row(
                "SELECT project_id, lock_id, kind, reason, affected_chapters, acquired_at FROM project_operation_locks WHERE project_id = ?1",
                [project_id.to_string()],
                project_operation_lock_from_row,
            )
            .optional()
            .map_err(StorageError::from)?;
        if explicit.is_some() {
            return Ok(explicit);
        }
        connection
            .query_row(
                "SELECT r.id, COUNT(c.id), r.updated_at FROM summary_runs r LEFT JOIN summary_chapters c ON c.run_id = r.id WHERE r.project_id = ?1 AND r.status IN ('running', 'stopping') GROUP BY r.id ORDER BY r.updated_at DESC, r.id DESC LIMIT 1",
                [project_id.to_string()],
                |row| {
                    Ok(ProjectOperationLock {
                        project_id,
                        lock_id: parse_id_value(row.get::<_, String>(0)?)?,
                        kind: "summary".to_owned(),
                        reason: "summary and scene identification are running".to_owned(),
                        affected_chapters: row.get(1)?,
                        acquired_at: row.get(2)?,
                    })
                },
            )
            .optional()
            .map_err(StorageError::from)
    }

    pub fn count_project_chapters(&self, project_id: EntityId) -> Result<i64, StorageError> {
        let connection = self.lock()?;
        Ok(connection.query_row(
            "SELECT COALESCE((SELECT chapter_count FROM split_revisions sr JOIN sources s ON s.id = sr.source_id WHERE s.project_id = ?1 AND sr.revision = s.current_split_revision), 0)",
            [project_id.to_string()],
            |row| row.get(0),
        )?)
    }

    pub fn chapters_using_categories(
        &self,
        project_id: EntityId,
        _category_ids: &[String],
    ) -> Result<Vec<String>, StorageError> {
        // Category usage is stored with the reviewed scene JSON. Keep the
        // query source-bound and conservative when old rows have no category
        // index: every chapter in the current summary is affected.
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT DISTINCT c.chapter_id FROM summary_chapters c JOIN summary_runs r ON r.id = c.run_id WHERE r.project_id = ?1 ORDER BY c.chapter_order, c.chapter_id",
        )?;
        let rows = statement.query_map([project_id.to_string()], |row| row.get::<_, String>(0))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn count_project_derived_results(
        &self,
        project_id: EntityId,
        kind: &str,
    ) -> Result<i64, StorageError> {
        let connection = self.lock()?;
        let count = match kind {
            "summary" | "identification" | "scenes" => connection.query_row(
                "SELECT COUNT(*) FROM summary_revisions r JOIN summary_runs run ON run.id = r.run_id WHERE run.project_id = ?1",
                [project_id.to_string()],
                |row| row.get(0),
            )?,
            "rewrite_plan" | "rewrite_output" | "quality" => connection.query_row(
                "SELECT COUNT(*) FROM rewrite_revisions WHERE project_id = ?1",
                [project_id.to_string()],
                |row| row.get(0),
            )?,
            _ => 0,
        };
        Ok(count)
    }

    pub fn get_global_config(&self) -> Result<GlobalConfig, StorageError> {
        let connection = self.lock()?;
        connection.query_row(
            "SELECT revision, provider_json, credential_refs_json, updated_at FROM global_config WHERE id = 1",
            [],
            |row| Ok(GlobalConfig { revision: row.get(0)?, provider_json: row.get(1)?, credential_refs_json: row.get(2)?, updated_at: row.get(3)? }),
        ).map_err(StorageError::from)
    }

    pub fn save_global_config(
        &self,
        expected_revision: i64,
        provider_json: &str,
        credential_refs_json: &str,
    ) -> Result<GlobalConfig, StorageError> {
        let provider_value =
            serde_json::from_str::<serde_json::Value>(provider_json).map_err(|error| {
                StorageError::InvalidPipelineConfig(format!(
                    "provider config JSON is invalid: {error}"
                ))
            })?;
        let credential_refs_value = serde_json::from_str::<serde_json::Value>(credential_refs_json)
            .map_err(|error| {
                StorageError::InvalidPipelineConfig(format!(
                    "credential references JSON is invalid: {error}"
                ))
            })?;
        if contains_secret_key_value(&provider_value)
            || contains_secret_key_value(&credential_refs_value)
        {
            return Err(StorageError::InvalidPipelineConfig(
                "global config accepts credential references, never raw credentials".to_owned(),
            ));
        }
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let locked_projects: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM (SELECT project_id FROM project_operation_locks UNION SELECT project_id FROM pipeline_project_locks UNION SELECT project_id FROM summary_runs WHERE status IN ('running', 'stopping'))",
            [],
            |row| row.get(0),
        )?;
        if locked_projects > 0 {
            return Err(StorageError::GlobalConfigLocked {
                affected_projects: locked_projects,
            });
        }
        let current: i64 = transaction.query_row(
            "SELECT revision FROM global_config WHERE id = 1",
            [],
            |row| row.get(0),
        )?;
        if current != expected_revision {
            return Err(StorageError::CasConflict {
                entity: "global config",
                expected: expected_revision,
                current,
            });
        }
        let revision = current + 1;
        let timestamp = now();
        transaction.execute(
            "UPDATE global_config SET revision = ?1, provider_json = ?2, credential_refs_json = ?3, updated_at = ?4 WHERE id = 1 AND revision = ?5",
            params![revision, provider_json, credential_refs_json, timestamp, expected_revision],
        )?;
        transaction.commit()?;
        Ok(GlobalConfig {
            revision,
            provider_json: provider_json.to_owned(),
            credential_refs_json: credential_refs_json.to_owned(),
            updated_at: timestamp,
        })
    }

    pub fn list_projects(&self) -> Result<Vec<Project>, StorageError> {
        let connection = self.read_lock()?;
        let mut statement = connection.prepare(
            "SELECT id, name, created_at, updated_at, revision FROM projects WHERE id NOT IN (SELECT project_id FROM wizard_sources) ORDER BY updated_at DESC, id",
        )?;
        let rows = statement.query_map([], project_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    /// Return the compact read model needed to paint the project catalog.
    /// All progress counters are computed in one SQLite statement so opening
    /// the workbench does not fan out into one workspace query per project.
    pub fn list_project_catalog(&self) -> Result<Vec<ProjectCatalogRecord>, StorageError> {
        let connection = self.read_lock()?;
        let mut statement = connection.prepare(
            r#"WITH visible AS (
                SELECT p.id, p.name, p.created_at, p.updated_at, p.revision,
                       s.id AS source_id, s.current_revision, s.current_split_revision,
                       ps.mode AS snapshot_mode,
                       ps.concurrency AS snapshot_concurrency,
                       ps.target_characters AS snapshot_target_characters,
                       ps.config_json AS snapshot_config_json,
                       settings.strategy_json AS settings_strategy_json
                FROM projects p
                LEFT JOIN sources s ON s.project_id = p.id
                LEFT JOIN project_snapshots ps ON ps.project_id = p.id
                LEFT JOIN project_settings settings ON settings.project_id = p.id
                WHERE p.id NOT IN (SELECT project_id FROM wizard_sources)
            ), latest_runs AS (
                SELECT id, project_id, status, process_stage,
                       ROW_NUMBER() OVER (PARTITION BY project_id ORDER BY updated_at DESC, id DESC) AS rn
                FROM summary_runs r WHERE EXISTS (SELECT 1 FROM visible v WHERE v.id=r.project_id AND v.source_id=r.source_id AND v.current_revision=r.source_revision AND v.current_split_revision=r.split_revision)
            ), summary_counts AS (
                SELECT sc.run_id,
                       SUM(CASE WHEN sc.summary_status IN ('succeeded', 'completed') THEN 1 ELSE 0 END) AS summary_done,
                       SUM(CASE WHEN sc.identification_status IN ('succeeded', 'completed') THEN 1 ELSE 0 END) AS identification_done
                FROM summary_chapters sc JOIN latest_runs lr ON lr.id=sc.run_id AND lr.rn=1
                GROUP BY sc.run_id
            ), rewrite_counts AS (
                SELECT r.source_id, r.source_revision, COUNT(*) AS rewritten
                FROM rewrite_current c
                JOIN rewrite_revisions r ON r.id = c.revision_id AND r.status = 'current'
                JOIN visible v ON v.source_id=r.source_id AND v.current_revision=r.source_revision AND v.current_split_revision=r.split_revision
                GROUP BY r.source_id, r.source_revision
            )
            SELECT v.id, v.name, v.created_at, v.updated_at, v.revision,
                   COALESCE(sr.chapter_count, 0),
                   COALESCE(rc.rewritten, 0),
                   COALESCE(sc.summary_done, 0),
                   COALESCE(sc.identification_done, 0),
                   lr.status, lr.process_stage,
                   CASE WHEN lr.status IN ('queued', 'running', 'stopping') OR EXISTS (SELECT 1 FROM pipeline_project_locks pl WHERE pl.project_id=v.id) OR EXISTS (SELECT 1 FROM project_operation_locks ol WHERE ol.project_id=v.id) THEN 1 ELSE 0 END,
                   wc.stage,
                   v.snapshot_mode, v.snapshot_concurrency,
                   v.snapshot_target_characters, v.snapshot_config_json,
                   v.settings_strategy_json
            FROM visible v
            LEFT JOIN split_revisions sr
              ON sr.source_id = v.source_id AND sr.revision = v.current_split_revision
            LEFT JOIN rewrite_counts rc
              ON rc.source_id = v.source_id AND rc.source_revision = v.current_revision
            LEFT JOIN latest_runs lr ON lr.project_id = v.id AND lr.rn = 1
            LEFT JOIN summary_counts sc ON sc.run_id = lr.id
            LEFT JOIN workbench_checkpoints wc ON wc.project_id = v.id AND wc.source_id = v.source_id AND wc.source_revision = v.current_revision AND wc.split_revision = v.current_split_revision
            ORDER BY v.updated_at DESC, v.id"#,
        )?;
        let rows = statement.query_map([], |row| {
            let snapshot_mode = row.get::<_, Option<String>>(13)?;
            let snapshot_concurrency = row.get::<_, Option<i64>>(14)?;
            let snapshot_target_characters = row.get::<_, Option<i64>>(15)?;
            let snapshot_config_json = row.get::<_, Option<String>>(16)?;
            let settings_strategy_json = row.get::<_, Option<String>>(17)?;
            let strategy = settings_strategy_json
                .as_deref()
                .and_then(|value| serde_json::from_str::<serde_json::Value>(value).ok())
                .unwrap_or_else(|| serde_json::json!({}));
            let strategy_value =
                |keys: &[&str]| keys.iter().find_map(|key| strategy.get(*key).cloned());
            let snapshot_config = snapshot_config_json
                .as_deref()
                .and_then(|value| serde_json::from_str::<serde_json::Value>(value).ok())
                .unwrap_or_else(|| serde_json::json!({}));
            let processing_mode = strategy_value(&["processingMode", "processing_mode"])
                .and_then(|value| value.as_str().map(str::to_owned))
                .or(snapshot_mode)
                .or_else(|| {
                    strategy_value(&["mode"]).and_then(|value| value.as_str().map(str::to_owned))
                });
            let concurrency = snapshot_concurrency.or_else(|| {
                strategy_value(&["concurrency", "maxConcurrency", "max_concurrency"])
                    .and_then(|value| value.as_i64())
            });
            let target_characters = snapshot_target_characters.or_else(|| {
                strategy_value(&["targetCharacters", "target_characters"])
                    .and_then(|value| value.as_i64())
            });
            let auto_retry_count = strategy_value(&["autoRetryCount", "auto_retry_count"])
                .and_then(|value| value.as_i64())
                .or_else(|| {
                    snapshot_config
                        .get("autoRetryCount")
                        .and_then(|value| value.as_i64())
                });
            Ok(ProjectCatalogRecord {
                project: Project {
                    id: parse_id_value(row.get::<_, String>(0)?)?,
                    name: row.get(1)?,
                    created_at: row.get(2)?,
                    updated_at: row.get(3)?,
                    revision: row.get(4)?,
                },
                chapter_count: row.get(5)?,
                rewritten_chapter_count: row.get(6)?,
                summary_completed_count: row.get(7)?,
                identification_completed_count: row.get(8)?,
                latest_run_status: row.get(9)?,
                latest_process_stage: row.get(10)?,
                has_running_task: row.get::<_, i64>(11)? != 0,
                checkpoint_stage: row.get(12)?,
                processing_mode,
                concurrency,
                target_characters,
                auto_retry_count,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn create_source(&self, project_id: EntityId) -> Result<Source, StorageError> {
        let id = Uuid::new_v4();
        let connection = self.lock()?;
        ensure_exists(&connection, "projects", project_id)?;
        connection.execute(
            "INSERT INTO sources(id, project_id, current_revision) VALUES (?1, ?2, 0)",
            params![id.to_string(), project_id.to_string()],
        )?;
        Ok(Source {
            id,
            project_id,
            current_revision: 0,
            current_split_revision: 0,
        })
    }

    pub fn append_source_revision(
        &self,
        source_id: EntityId,
        expected_revision: i64,
        bytes: &[u8],
        encoding: &str,
    ) -> Result<SourceRevision, StorageError> {
        // Keep this compatibility method for callers from PR-03. New imports
        // should pass the decoded working text explicitly so raw bytes and
        // UTF-8 coordinates remain separate immutable blobs.
        let working_text = String::from_utf8(bytes.to_vec()).map_err(|error| {
            StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("source working text is not UTF-8: {error}"),
            ))
        })?;
        self.append_source_revision_with_working_text(
            source_id,
            expected_revision,
            bytes,
            &working_text,
            encoding,
        )
    }

    pub fn append_source_revision_with_working_text(
        &self,
        source_id: EntityId,
        expected_revision: i64,
        raw_bytes: &[u8],
        working_text: &str,
        encoding: &str,
    ) -> Result<SourceRevision, StorageError> {
        let raw = self.blobs.prepare(raw_bytes)?;
        let working = self.blobs.prepare(working_text.as_bytes())?;
        let (raw_hash, working_hash) = (raw.hash.clone(), working.hash.clone());
        let result = (|| -> Result<SourceRevision, StorageError> {
            let connection = self.lock()?;
            let transaction =
                rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
            let source = transaction
                .query_row(
                    "SELECT project_id, current_revision FROM sources WHERE id = ?1",
                    [source_id.to_string()],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
                )
                .optional()?;
            let Some((project_id, current_revision)) = source else {
                return Err(StorageError::NotFound {
                    entity: "source",
                    id: source_id.to_string(),
                });
            };
            ensure_project_unlocked_tx(&transaction, parse_id(&project_id)?)?;
            if current_revision != expected_revision {
                return Err(StorageError::CasConflict {
                    entity: "source",
                    expected: expected_revision,
                    current: current_revision,
                });
            }
            let revision = current_revision + 1;
            let id = Uuid::new_v4();
            let timestamp = now();
            let raw_blob = self.publish_and_register_blob(&transaction, raw)?;
            let working_blob = self.publish_and_register_blob(&transaction, working)?;
            transaction.execute(
                "INSERT INTO source_revisions(id, source_id, project_id, revision, blob_hash, byte_len, working_blob_hash, working_byte_len, encoding, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![id.to_string(), source_id.to_string(), project_id, revision, raw_blob.hash, raw_blob.byte_len, working_blob.hash, working_blob.byte_len, encoding, timestamp],
            )?;
            let changed = transaction.execute(
                "UPDATE sources SET current_revision = ?1, current_revision_id = ?2 WHERE id = ?3 AND current_revision = ?4",
                params![revision, id.to_string(), source_id.to_string(), expected_revision],
            )?;
            if changed != 1 {
                return Err(StorageError::CasConflict {
                    entity: "source",
                    expected: expected_revision,
                    current: current_revision,
                });
            }
            transaction.execute(
                "UPDATE source_dependents SET status = 'stale' WHERE source_id = ?1 AND source_revision < ?2 AND status = 'current'",
                params![source_id.to_string(), revision],
            )?;
            transaction.execute(
                "UPDATE approved_scene_sets SET status = 'stale' WHERE source_id = ?1 AND status = 'current'",
                [source_id.to_string()],
            )?;
            transaction.execute(
                "UPDATE sources SET current_split_revision = 0, current_split_revision_id = NULL WHERE id = ?1",
                [source_id.to_string()],
            )?;
            transaction.commit()?;
            Ok(SourceRevision {
                id,
                source_id,
                project_id: parse_id(&project_id)?,
                revision,
                blob_hash: raw_blob.hash.clone(),
                byte_len: raw_blob.byte_len,
                working_blob_hash: working_blob.hash.clone(),
                working_byte_len: working_blob.byte_len,
                encoding: encoding.to_owned(),
                created_at: timestamp,
            })
        })();
        if result.is_err() {
            self.cleanup_unreferenced_blob(&raw_hash);
            self.cleanup_unreferenced_blob(&working_hash);
        }
        result
    }

    pub fn get_source(&self, source_id: EntityId) -> Result<Source, StorageError> {
        let connection = self.read_lock()?;
        connection
            .query_row(
                "SELECT id, project_id, current_revision, current_split_revision FROM sources WHERE id = ?1",
                [source_id.to_string()],
                source_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "source",
                id: source_id.to_string(),
            })
    }

    pub fn get_source_for_project(&self, project_id: EntityId) -> Result<Source, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, project_id, current_revision, current_split_revision FROM sources WHERE project_id = ?1",
                [project_id.to_string()],
                source_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "source",
                id: project_id.to_string(),
            })
    }

    pub fn get_source_revision(
        &self,
        source_id: EntityId,
        revision: i64,
    ) -> Result<SourceRevision, StorageError> {
        let connection = self.read_lock()?;
        connection
            .query_row(
                "SELECT id, source_id, project_id, revision, blob_hash, byte_len, working_blob_hash, working_byte_len, encoding, created_at FROM source_revisions WHERE source_id = ?1 AND revision = ?2",
                params![source_id.to_string(), revision],
                source_revision_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "source revision",
                id: format!("{source_id}:{revision}"),
            })
    }

    pub fn read_source_revision_text(
        &self,
        source_id: EntityId,
        revision: i64,
    ) -> Result<String, StorageError> {
        let source_revision = self.get_source_revision(source_id, revision)?;
        let bytes = self.read_blob(&source_revision.working_blob_hash)?;
        String::from_utf8(bytes).map_err(|error| {
            StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("source working blob is not UTF-8: {error}"),
            ))
        })
    }

    /// Atomically append a complete chapter candidate and move the chapter's
    /// current pointer.  The source revision is checked inside the transaction
    /// so a late response from an older run cannot publish over a newer source.
    #[allow(clippy::too_many_arguments)]
    pub fn append_rewrite_revision(
        &self,
        project_id: EntityId,
        source_id: EntityId,
        source_revision: i64,
        split_revision: i64,
        chapter_id: &str,
        source_hash: &str,
        plan_id: &str,
        input_hash: &str,
        publication_key: &str,
        patch_set: &PatchSet,
        result_text: &str,
        quality_status: &str,
    ) -> Result<RewriteRevision, StorageError> {
        if chapter_id.trim().is_empty()
            || source_hash.trim().is_empty()
            || plan_id.trim().is_empty()
            || input_hash.trim().is_empty()
            || publication_key.trim().is_empty()
            || quality_status.trim().is_empty()
            || patch_set.chapter_id != chapter_id
        {
            return Err(StorageError::InvalidPipelineConfig(
                "rewrite publication requires source, plan, chapter and quality metadata"
                    .to_owned(),
            ));
        }
        let patch_set_json = serde_json::to_string(patch_set).map_err(|error| {
            StorageError::InvalidPipelineConfig(format!("patch set serialization failed: {error}"))
        })?;
        let staged = self.blobs.prepare(result_text.as_bytes())?;
        let result_hash = staged.hash.clone();
        if patch_set.source_hash != source_hash
            || patch_set.plan_id != plan_id
            || patch_set.result_hash != result_hash
            || patch_set.quality_status != quality_status
        {
            return Err(StorageError::InvalidPipelineConfig(
                "rewrite patch set metadata does not match its publication".to_owned(),
            ));
        }
        let created_at = now();
        let result = (|| -> Result<RewriteRevision, StorageError> {
            let connection = self.lock()?;
            let transaction =
                rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
            if transaction
                .query_row(
                    "SELECT 1 FROM rewrite_revisions WHERE publication_key = ?1",
                    [publication_key],
                    |row| row.get::<_, i64>(0),
                )
                .optional()?
                .is_some()
            {
                return Err(StorageError::DuplicatePublication(
                    publication_key.to_owned(),
                ));
            }
            let owner = transaction
                .query_row(
                    "SELECT project_id, current_revision, current_split_revision FROM sources WHERE id = ?1",
                    [source_id.to_string()],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?)),
                )
                .optional()?;
            let Some((owner, current_revision, current_split_revision)) = owner else {
                return Err(StorageError::NotFound {
                    entity: "source",
                    id: source_id.to_string(),
                });
            };
            if parse_id(&owner)? != project_id {
                return Err(StorageError::InvalidPipelineConfig(
                    "rewrite source does not belong to project".to_owned(),
                ));
            }
            if current_revision != source_revision {
                return Err(StorageError::RewriteSourceStale {
                    source_id,
                    expected: source_revision,
                    current: current_revision,
                });
            }
            if current_split_revision != split_revision {
                return Err(StorageError::CasConflict {
                    entity: "rewrite split",
                    expected: split_revision,
                    current: current_split_revision,
                });
            }
            let working_blob_hash: String = transaction
                .query_row(
                    "SELECT working_blob_hash FROM source_revisions WHERE source_id = ?1 AND revision = ?2",
                    params![source_id.to_string(), source_revision],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or_else(|| StorageError::NotFound {
                    entity: "source revision",
                    id: format!("{source_id}:{source_revision}"),
                })?;
            if working_blob_hash != source_hash {
                return Err(StorageError::RewriteSourceHashMismatch {
                    expected: source_hash.to_owned(),
                    actual: working_blob_hash,
                });
            }
            transaction
                .query_row(
                    "SELECT 1 FROM split_revisions WHERE source_id = ?1 AND revision = ?2 AND source_revision = ?3",
                    params![source_id.to_string(), split_revision, source_revision],
                    |row| row.get::<_, i64>(0),
                )
                .optional()?
                .ok_or_else(|| StorageError::NotFound {
                    entity: "split revision",
                    id: format!("{source_id}:{split_revision}"),
                })?;

            let result_blob = self.publish_and_register_blob(&transaction, staged)?;
            let revision = RewriteRevision {
                id: Uuid::new_v4(),
                project_id,
                source_id,
                source_revision,
                split_revision,
                chapter_id: chapter_id.to_owned(),
                source_hash: source_hash.to_owned(),
                plan_id: plan_id.to_owned(),
                input_hash: input_hash.to_owned(),
                publication_key: publication_key.to_owned(),
                patch_set_json,
                result_blob_hash: result_blob.hash.clone(),
                result_hash: result_hash.clone(),
                status: "current".to_owned(),
                quality_status: quality_status.to_owned(),
                quality_config_changed: false,
                quality_config_change_reason: None,
                budget_snapshot_json: patch_set
                    .budget
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()
                    .map_err(|error| StorageError::InvalidPipelineConfig(error.to_string()))?,
                created_at,
            };
            transaction.execute(
                "UPDATE rewrite_revisions SET status = 'historical' WHERE id = (SELECT revision_id FROM rewrite_current WHERE source_id = ?1 AND source_revision = ?2 AND chapter_id = ?3)",
                params![source_id.to_string(), source_revision, chapter_id],
            )?;
            transaction.execute(
                "INSERT INTO rewrite_revisions(id, project_id, source_id, source_revision, split_revision, chapter_id, source_hash, plan_id, input_hash, publication_key, patch_set_json, result_blob_hash, result_hash, status, quality_status, quality_config_changed, quality_config_change_reason, created_at, budget_snapshot_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
                params![revision.id.to_string(), revision.project_id.to_string(), revision.source_id.to_string(), revision.source_revision, revision.split_revision, revision.chapter_id, revision.source_hash, revision.plan_id, revision.input_hash, revision.publication_key, revision.patch_set_json, revision.result_blob_hash, revision.result_hash, revision.status, revision.quality_status, revision.quality_config_changed as i64, revision.quality_config_change_reason, revision.created_at, revision.budget_snapshot_json],
            )?;
            transaction.execute(
                "INSERT INTO rewrite_current(source_id, source_revision, chapter_id, revision_id) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(source_id, source_revision, chapter_id) DO UPDATE SET revision_id = excluded.revision_id",
                params![source_id.to_string(), source_revision, chapter_id, revision.id.to_string()],
            )?;
            transaction.commit()?;
            Ok(revision)
        })();
        if result.is_err() {
            self.cleanup_unreferenced_blob(&result_hash);
        }
        result
    }

    pub fn list_rewrite_revisions(
        &self,
        source_id: EntityId,
        source_revision: i64,
        chapter_id: &str,
    ) -> Result<Vec<RewriteRevision>, StorageError> {
        let connection = self.read_lock()?;
        let mut statement = connection.prepare(
            "SELECT id, project_id, source_id, source_revision, split_revision, chapter_id, source_hash, plan_id, input_hash, publication_key, patch_set_json, result_blob_hash, result_hash, status, quality_status, quality_config_changed, quality_config_change_reason, created_at, budget_snapshot_json FROM rewrite_revisions WHERE source_id = ?1 AND source_revision = ?2 AND chapter_id = ?3 ORDER BY created_at, id",
        )?;
        let rows = statement.query_map(
            params![source_id.to_string(), source_revision, chapter_id],
            rewrite_revision_from_row,
        )?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    /// Read all current rewrite pointers for a source revision in one query.
    /// The workspace builder can then look up chapters in memory rather than
    /// taking the storage mutex once per chapter.
    pub fn list_current_rewrite_revisions(
        &self,
        source_id: EntityId,
        source_revision: i64,
    ) -> Result<Vec<RewriteRevision>, StorageError> {
        let connection = self.read_lock()?;
        let mut statement = connection.prepare(
            "SELECT r.id, r.project_id, r.source_id, r.source_revision, r.split_revision, r.chapter_id, r.source_hash, r.plan_id, r.input_hash, r.publication_key, '' AS patch_set_json, r.result_blob_hash, r.result_hash, r.status, r.quality_status, r.quality_config_changed, r.quality_config_change_reason, r.created_at, r.budget_snapshot_json FROM rewrite_current c JOIN rewrite_revisions r ON r.id = c.revision_id WHERE c.source_id = ?1 AND c.source_revision = ?2 AND r.status = 'current' ORDER BY r.chapter_id",
        )?;
        let rows = statement.query_map(
            params![source_id.to_string(), source_revision],
            rewrite_revision_from_row,
        )?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn current_rewrite_revision(
        &self,
        source_id: EntityId,
        source_revision: i64,
        chapter_id: &str,
    ) -> Result<Option<RewriteRevision>, StorageError> {
        let connection = self.read_lock()?;
        connection
            .query_row(
                "SELECT r.id, r.project_id, r.source_id, r.source_revision, r.split_revision, r.chapter_id, r.source_hash, r.plan_id, r.input_hash, r.publication_key, r.patch_set_json, r.result_blob_hash, r.result_hash, r.status, r.quality_status, r.quality_config_changed, r.quality_config_change_reason, r.created_at, r.budget_snapshot_json FROM rewrite_current c JOIN rewrite_revisions r ON r.id = c.revision_id WHERE c.source_id = ?1 AND c.source_revision = ?2 AND c.chapter_id = ?3 AND r.status = 'current'",
                params![source_id.to_string(), source_revision, chapter_id],
                rewrite_revision_from_row,
            )
            .optional()
            .map_err(StorageError::from)
    }

    pub fn read_rewrite_revision_text(
        &self,
        revision_id: EntityId,
    ) -> Result<String, StorageError> {
        let connection = self.read_lock()?;
        let hash = connection
            .query_row(
                "SELECT result_blob_hash FROM rewrite_revisions WHERE id = ?1",
                [revision_id.to_string()],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "rewrite revision",
                id: revision_id.to_string(),
            })?;
        drop(connection);
        let bytes = self.read_blob(&hash)?;
        String::from_utf8(bytes).map_err(|error| {
            StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("rewrite result blob is not UTF-8: {error}"),
            ))
        })
    }

    /// Explicitly restore an older valid candidate without touching the source
    /// revision.  This is the rollback path for a failed or rejected rerun.
    pub fn restore_rewrite_revision(
        &self,
        source_id: EntityId,
        source_revision: i64,
        chapter_id: &str,
        revision_id: EntityId,
    ) -> Result<RewriteRevision, StorageError> {
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let revision = transaction
            .query_row(
                "SELECT id, project_id, source_id, source_revision, split_revision, chapter_id, source_hash, plan_id, input_hash, publication_key, patch_set_json, result_blob_hash, result_hash, status, quality_status, quality_config_changed, quality_config_change_reason, created_at, budget_snapshot_json FROM rewrite_revisions WHERE id = ?1 AND source_id = ?2 AND source_revision = ?3 AND chapter_id = ?4",
                params![revision_id.to_string(), source_id.to_string(), source_revision, chapter_id],
                rewrite_revision_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "rewrite revision",
                id: revision_id.to_string(),
            })?;
        transaction.execute(
            "UPDATE rewrite_revisions SET status = CASE WHEN id = ?1 THEN 'current' ELSE 'historical' END WHERE source_id = ?2 AND source_revision = ?3 AND chapter_id = ?4",
            params![revision_id.to_string(), source_id.to_string(), source_revision, chapter_id],
        )?;
        transaction.execute(
            "INSERT INTO rewrite_current(source_id, source_revision, chapter_id, revision_id) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(source_id, source_revision, chapter_id) DO UPDATE SET revision_id = excluded.revision_id",
            params![source_id.to_string(), source_revision, chapter_id, revision_id.to_string()],
        )?;
        transaction.commit()?;
        Ok(RewriteRevision {
            status: "current".to_owned(),
            ..revision
        })
    }

    /// Insert or update one source-bound rewrite checkpoint.  The uniqueness
    /// key is the complete project/source/split/chapter/window/kind tuple, so
    /// repeating a request is safe after a process restart. A successful
    /// checkpoint is immutable through this method: a later failed/running
    /// update is ignored and must be preceded by an explicit checkpoint
    /// deletion (the user-facing regeneration operation).
    pub fn upsert_rewrite_checkpoint(
        &self,
        input: &RewriteCheckpointUpsert,
    ) -> Result<RewriteCheckpoint, StorageError> {
        validate_rewrite_checkpoint_input(input)?;
        let allocation_json = input
            .allocation
            .as_ref()
            .map(|value| serde_json::to_string(value))
            .transpose()
            .map_err(|error| StorageError::Io(io::Error::other(error.to_string())))?;
        let generation_context_json = serde_json::to_string(&input.generation_context)
            .map_err(|error| StorageError::Io(io::Error::other(error.to_string())))?;
        let error_json = input
            .error
            .as_ref()
            .map(|value| serde_json::to_string(value))
            .transpose()
            .map_err(|error| StorageError::Io(io::Error::other(error.to_string())))?;
        let replacement_blob = input
            .replacement
            .as_deref()
            .filter(|replacement| !replacement.is_empty())
            .map(|replacement| self.blobs.prepare(replacement.as_bytes()))
            .transpose()?;
        let replacement_hash = replacement_blob.as_ref().map(|blob| blob.hash.clone());
        let result = (|| -> Result<(RewriteCheckpointRow, Option<String>, bool), StorageError> {
            let connection = self.lock()?;
            let transaction =
                rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
            let owner = transaction
                .query_row(
                    "SELECT project_id, current_revision, current_split_revision FROM sources WHERE id = ?1",
                    [input.source_id.to_string()],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, i64>(1)?,
                            row.get::<_, i64>(2)?,
                        ))
                    },
                )
                .optional()?;
            let Some((owner, current_revision, current_split_revision)) = owner else {
                return Err(StorageError::NotFound {
                    entity: "source",
                    id: input.source_id.to_string(),
                });
            };
            if parse_id(&owner)? != input.project_id {
                return Err(StorageError::InvalidPipelineConfig(
                    "rewrite checkpoint source does not belong to project".to_owned(),
                ));
            }
            if current_revision != input.source_revision {
                return Err(StorageError::RewriteSourceStale {
                    source_id: input.source_id,
                    expected: input.source_revision,
                    current: current_revision,
                });
            }
            if current_split_revision != input.split_revision {
                return Err(StorageError::CasConflict {
                    entity: "rewrite split",
                    expected: input.split_revision,
                    current: current_split_revision,
                });
            }
            transaction
                .query_row(
                    "SELECT 1 FROM split_revisions WHERE source_id = ?1 AND source_revision = ?2 AND revision = ?3",
                    params![input.source_id.to_string(), input.source_revision, input.split_revision],
                    |row| row.get::<_, i64>(0),
                )
                .optional()?
                .ok_or_else(|| StorageError::NotFound {
                    entity: "split revision",
                    id: format!("{}:{}", input.source_id, input.split_revision),
                })?;

            let existing = transaction
                .query_row(
                    "SELECT id, status, replacement_blob_hash FROM rewrite_checkpoints WHERE project_id = ?1 AND source_id = ?2 AND source_revision = ?3 AND split_revision = ?4 AND chapter_id = ?5 AND window_id = ?6 AND kind = ?7",
                    params![
                        input.project_id.to_string(),
                        input.source_id.to_string(),
                        input.source_revision,
                        input.split_revision,
                        input.chapter_id,
                        input.window_id,
                        input.kind,
                    ],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, Option<String>>(2)?,
                        ))
                    },
                )
                .optional()?;
            if let Some((_, status, old_hash)) = &existing {
                if rewrite_checkpoint_status_is_success(status) {
                    let row = transaction.query_row(
                        REWRITE_CHECKPOINT_SELECT,
                        params![
                            input.project_id.to_string(),
                            input.source_id.to_string(),
                            input.source_revision,
                            input.split_revision,
                            input.chapter_id,
                            input.window_id,
                            input.kind,
                        ],
                        rewrite_checkpoint_row_from_row,
                    )?;
                    transaction.commit()?;
                    return Ok((row, old_hash.clone(), false));
                }
            }

            let checkpoint_id = existing
                .as_ref()
                .map(|(id, _, _)| id.clone())
                .unwrap_or_else(|| Uuid::new_v4().to_string());
            let created_at = existing.as_ref().map(|_| now());
            let updated_at = now();
            if let Some(staged) = replacement_blob {
                self.publish_and_register_blob(&transaction, staged)?;
            }
            transaction.execute(
                "INSERT INTO rewrite_checkpoints(id, project_id, source_id, source_revision, split_revision, chapter_id, window_id, kind, status, retry_count, structural_fingerprint, allocation_json, replacement_blob_hash, expected_original_hash, input_hash, response_hash, model_id, model_revision, template_id, template_revision, generation_context_json, error_json, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, COALESCE(?23, ?24), ?24) ON CONFLICT(project_id, source_id, source_revision, split_revision, chapter_id, window_id, kind) DO UPDATE SET status = excluded.status, retry_count = excluded.retry_count, structural_fingerprint = excluded.structural_fingerprint, allocation_json = excluded.allocation_json, replacement_blob_hash = excluded.replacement_blob_hash, expected_original_hash = excluded.expected_original_hash, input_hash = excluded.input_hash, response_hash = excluded.response_hash, model_id = excluded.model_id, model_revision = excluded.model_revision, template_id = excluded.template_id, template_revision = excluded.template_revision, generation_context_json = excluded.generation_context_json, error_json = excluded.error_json, updated_at = excluded.updated_at",
                params![
                    checkpoint_id,
                    input.project_id.to_string(),
                    input.source_id.to_string(),
                    input.source_revision,
                    input.split_revision,
                    input.chapter_id,
                    input.window_id,
                    input.kind,
                    input.status,
                    input.retry_count,
                    input.structural_fingerprint,
                    allocation_json,
                    replacement_hash,
                    input.expected_original_hash,
                    input.input_hash,
                    input.response_hash,
                    input.model_id,
                    input.model_revision,
                    input.template_id,
                    input.template_revision,
                    generation_context_json,
                    error_json,
                    created_at,
                    updated_at,
                ],
            )?;
            let row = transaction.query_row(
                REWRITE_CHECKPOINT_SELECT,
                params![
                    input.project_id.to_string(),
                    input.source_id.to_string(),
                    input.source_revision,
                    input.split_revision,
                    input.chapter_id,
                    input.window_id,
                    input.kind,
                ],
                rewrite_checkpoint_row_from_row,
            )?;
            let old_hash = existing.and_then(|(_, _, hash)| hash);
            transaction.commit()?;
            Ok((row, old_hash, true))
        })();
        match result {
            Ok((row, old_hash, keep_new_blob)) => {
                let checkpoint = hydrate_rewrite_checkpoint(self, row)?;
                if let Some(new_hash) = replacement_hash.as_deref() {
                    if !keep_new_blob {
                        self.cleanup_unreferenced_blob(new_hash);
                    }
                }
                if keep_new_blob {
                    if let Some(old_hash) = old_hash.as_deref() {
                        if replacement_hash.as_deref() != Some(old_hash) {
                            self.cleanup_unreferenced_blob(old_hash);
                        }
                    }
                }
                Ok(checkpoint)
            }
            Err(error) => {
                if let Some(new_hash) = replacement_hash.as_deref() {
                    self.cleanup_unreferenced_blob(new_hash);
                }
                Err(error)
            }
        }
    }

    /// List durable checkpoints for one source/split. Optional filters make
    /// the same endpoint useful for project-wide resume and selected chapters.
    pub fn list_rewrite_checkpoints(
        &self,
        project_id: EntityId,
        source_id: EntityId,
        source_revision: i64,
        split_revision: i64,
        chapter_id: Option<&str>,
        window_id: Option<&str>,
        kind: Option<&str>,
    ) -> Result<Vec<RewriteCheckpoint>, StorageError> {
        validate_rewrite_checkpoint_scope(
            project_id,
            source_id,
            source_revision,
            split_revision,
            chapter_id,
            window_id,
            kind,
        )?;
        let rows = {
            let connection = self.read_lock()?;
            let mut statement = connection.prepare(&format!(
                "{REWRITE_CHECKPOINT_SCOPE_SELECT} AND (?5 IS NULL OR chapter_id = ?5) AND (?6 IS NULL OR window_id = ?6) AND (?7 IS NULL OR kind = ?7) ORDER BY chapter_id, kind, window_id"
            ))?;
            let rows = statement.query_map(
                params![
                    project_id.to_string(),
                    source_id.to_string(),
                    source_revision,
                    split_revision,
                    chapter_id,
                    window_id,
                    kind,
                ],
                rewrite_checkpoint_row_from_row,
            )?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        rows.into_iter()
            .map(|row| hydrate_rewrite_checkpoint(self, row))
            .collect()
    }

    /// Delete checkpoints explicitly. This is the destructive regeneration
    /// path; ordinary Start/retry calls should leave successful rows intact.
    pub fn delete_rewrite_checkpoints(
        &self,
        project_id: EntityId,
        source_id: EntityId,
        source_revision: i64,
        split_revision: i64,
        chapter_id: Option<&str>,
        window_id: Option<&str>,
        kind: Option<&str>,
    ) -> Result<usize, StorageError> {
        validate_rewrite_checkpoint_scope(
            project_id,
            source_id,
            source_revision,
            split_revision,
            chapter_id,
            window_id,
            kind,
        )?;
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let hashes = {
            let mut statement = transaction.prepare(
                "SELECT replacement_blob_hash FROM rewrite_checkpoints WHERE project_id = ?1 AND source_id = ?2 AND source_revision = ?3 AND split_revision = ?4 AND (?5 IS NULL OR chapter_id = ?5) AND (?6 IS NULL OR window_id = ?6) AND (?7 IS NULL OR kind = ?7)",
            )?;
            let rows = statement.query_map(
                params![
                    project_id.to_string(),
                    source_id.to_string(),
                    source_revision,
                    split_revision,
                    chapter_id,
                    window_id,
                    kind,
                ],
                |row| row.get::<_, Option<String>>(0),
            )?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let deleted = transaction.execute(
            "DELETE FROM rewrite_checkpoints WHERE project_id = ?1 AND source_id = ?2 AND source_revision = ?3 AND split_revision = ?4 AND (?5 IS NULL OR chapter_id = ?5) AND (?6 IS NULL OR window_id = ?6) AND (?7 IS NULL OR kind = ?7)",
            params![
                project_id.to_string(),
                source_id.to_string(),
                source_revision,
                split_revision,
                chapter_id,
                window_id,
                kind,
            ],
        )?;
        transaction.commit()?;
        drop(connection);
        for hash in hashes.into_iter().flatten() {
            self.cleanup_unreferenced_blob(&hash);
        }
        Ok(deleted)
    }

    /// Cache one validated replacement independently of chapter publication.
    /// A repeated response is idempotent at the cache layer and returns the
    /// original cache row instead of creating another candidate.
    #[allow(clippy::too_many_arguments)]
    pub fn cache_rewrite_window(
        &self,
        project_id: EntityId,
        source_id: EntityId,
        source_revision: i64,
        split_revision: i64,
        chapter_id: &str,
        plan_id: &str,
        window_id: &str,
        expected_original_hash: &str,
        input_hash: &str,
        response_hash: &str,
        replacement: &str,
    ) -> Result<RewriteWindowCacheEntry, StorageError> {
        if chapter_id.trim().is_empty()
            || plan_id.trim().is_empty()
            || window_id.trim().is_empty()
            || expected_original_hash.trim().is_empty()
            || input_hash.trim().is_empty()
            || response_hash.trim().is_empty()
            || replacement.trim().is_empty()
        {
            return Err(StorageError::InvalidPipelineConfig(
                "rewrite window cache requires source-bound metadata".to_owned(),
            ));
        }
        let staged = self.blobs.prepare(replacement.as_bytes())?;
        let replacement_hash = staged.hash.clone();
        let result = (|| -> Result<(RewriteWindowCacheEntry, bool), StorageError> {
            let connection = self.lock()?;
            let transaction =
                rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
            let owner = transaction
                .query_row(
                    "SELECT project_id, current_revision, current_split_revision FROM sources WHERE id = ?1",
                    [source_id.to_string()],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?)),
                )
                .optional()?;
            let Some((owner, current_revision, current_split_revision)) = owner else {
                return Err(StorageError::NotFound {
                    entity: "source",
                    id: source_id.to_string(),
                });
            };
            if parse_id(&owner)? != project_id {
                return Err(StorageError::InvalidPipelineConfig(
                    "rewrite window cache source does not belong to project".to_owned(),
                ));
            }
            if current_revision != source_revision {
                return Err(StorageError::RewriteSourceStale {
                    source_id,
                    expected: source_revision,
                    current: current_revision,
                });
            }
            if current_split_revision != split_revision {
                return Err(StorageError::CasConflict {
                    entity: "rewrite split",
                    expected: split_revision,
                    current: current_split_revision,
                });
            }
            transaction
                .query_row(
                    "SELECT 1 FROM split_revisions WHERE source_id = ?1 AND source_revision = ?2 AND revision = ?3",
                    params![source_id.to_string(), source_revision, split_revision],
                    |row| row.get::<_, i64>(0),
                )
                .optional()?
                .ok_or_else(|| StorageError::NotFound {
                    entity: "split revision",
                    id: format!("{source_id}:{split_revision}"),
                })?;
            if let Some(existing) = transaction
                .query_row(
                    "SELECT id, project_id, source_id, source_revision, split_revision, chapter_id, plan_id, window_id, expected_original_hash, input_hash, replacement_blob_hash, response_hash, status, created_at FROM rewrite_window_cache WHERE source_id = ?1 AND source_revision = ?2 AND chapter_id = ?3 AND plan_id = ?4 AND window_id = ?5 AND response_hash = ?6",
                    params![source_id.to_string(), source_revision, chapter_id, plan_id, window_id, response_hash],
                    rewrite_window_cache_from_row,
                )
                .optional()? {
                transaction.commit()?;
                return Ok((existing, false));
            }
            let replacement_blob = self.publish_and_register_blob(&transaction, staged)?;
            let entry = RewriteWindowCacheEntry {
                id: Uuid::new_v4(),
                project_id,
                source_id,
                source_revision,
                split_revision,
                chapter_id: chapter_id.to_owned(),
                plan_id: plan_id.to_owned(),
                window_id: window_id.to_owned(),
                expected_original_hash: expected_original_hash.to_owned(),
                input_hash: input_hash.to_owned(),
                replacement_blob_hash: replacement_blob.hash.clone(),
                response_hash: response_hash.to_owned(),
                status: "valid".to_owned(),
                created_at: now(),
            };
            transaction.execute(
                "INSERT INTO rewrite_window_cache(id, project_id, source_id, source_revision, split_revision, chapter_id, plan_id, window_id, expected_original_hash, input_hash, replacement_blob_hash, response_hash, status, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![entry.id.to_string(), entry.project_id.to_string(), entry.source_id.to_string(), entry.source_revision, entry.split_revision, entry.chapter_id, entry.plan_id, entry.window_id, entry.expected_original_hash, entry.input_hash, entry.replacement_blob_hash, entry.response_hash, entry.status, entry.created_at],
            )?;
            transaction.commit()?;
            Ok((entry, true))
        })();
        if result
            .as_ref()
            .map(|(_, inserted)| !inserted)
            .unwrap_or(true)
        {
            self.cleanup_unreferenced_blob(&replacement_hash);
        }
        result.map(|(entry, _)| entry)
    }

    pub fn list_rewrite_window_cache(
        &self,
        source_id: EntityId,
        source_revision: i64,
        chapter_id: &str,
        plan_id: &str,
    ) -> Result<Vec<RewriteWindowCacheEntry>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, project_id, source_id, source_revision, split_revision, chapter_id, plan_id, window_id, expected_original_hash, input_hash, replacement_blob_hash, response_hash, status, created_at FROM rewrite_window_cache WHERE source_id = ?1 AND source_revision = ?2 AND chapter_id = ?3 AND plan_id = ?4 ORDER BY created_at, id",
        )?;
        let rows = statement.query_map(
            params![source_id.to_string(), source_revision, chapter_id, plan_id],
            rewrite_window_cache_from_row,
        )?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn read_rewrite_window_replacement(
        &self,
        entry_id: EntityId,
    ) -> Result<String, StorageError> {
        let connection = self.lock()?;
        let hash = connection
            .query_row(
                "SELECT replacement_blob_hash FROM rewrite_window_cache WHERE id = ?1",
                [entry_id.to_string()],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "rewrite window cache",
                id: entry_id.to_string(),
            })?;
        drop(connection);
        let bytes = self.read_blob(&hash)?;
        String::from_utf8(bytes).map_err(|error| {
            StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("rewrite replacement blob is not UTF-8: {error}"),
            ))
        })
    }

    /// Create an append-only summary run and one independent chapter task for
    /// every planned chapter.  Reusing an idempotency key returns the existing
    /// run without duplicating tasks or charging a second generation.
    #[allow(clippy::too_many_arguments)]
    pub fn start_summary_run(
        &self,
        project_id: EntityId,
        source_id: EntityId,
        source_revision: i64,
        split_revision: i64,
        source_hash: &str,
        snapshot_hash: &str,
        snapshot_json: &str,
        idempotency_key: &str,
        chapters: &[SummaryChapterSpec],
    ) -> Result<SummaryRun, StorageError> {
        if idempotency_key.trim().is_empty()
            || source_hash.trim().is_empty()
            || snapshot_hash.trim().is_empty()
            || chapters.is_empty()
        {
            return Err(StorageError::InvalidPipelineConfig(
                "summary run requires a source, snapshot and at least one chapter".to_owned(),
            ));
        }
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        if let Some(existing) = transaction
            .query_row(
                "SELECT id, project_id, source_id, source_revision, split_revision, source_hash, snapshot_hash, snapshot_json, process_stage, status, idempotency_key, stop_requested, created_at, updated_at, revision FROM summary_runs WHERE idempotency_key = ?1",
                [idempotency_key],
                summary_run_from_row,
            )
            .optional()?
        {
            transaction.commit()?;
            return Ok(existing);
        }
        let project: Option<String> = transaction
            .query_row(
                "SELECT project_id FROM sources WHERE id = ?1",
                [source_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        let Some(owner) = project else {
            return Err(StorageError::NotFound {
                entity: "source",
                id: source_id.to_string(),
            });
        };
        if parse_id(&owner)? != project_id {
            return Err(StorageError::InvalidPipelineConfig(
                "summary source does not belong to project".to_owned(),
            ));
        }
        ensure_project_unlocked_tx(&transaction, project_id)?;
        transaction
            .query_row(
                "SELECT 1 FROM source_revisions WHERE source_id = ?1 AND revision = ?2",
                params![source_id.to_string(), source_revision],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "source revision",
                id: format!("{source_id}:{source_revision}"),
            })?;
        transaction
            .query_row(
                "SELECT 1 FROM split_revisions WHERE source_id = ?1 AND revision = ?2 AND source_revision = ?3",
                params![source_id.to_string(), split_revision, source_revision],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "split revision",
                id: format!("{source_id}:{split_revision}"),
            })?;
        let id = Uuid::new_v4();
        let timestamp = now();
        transaction.execute(
            "INSERT INTO summary_runs(id, project_id, source_id, source_revision, split_revision, source_hash, snapshot_hash, snapshot_json, process_stage, status, idempotency_key, stop_requested, created_at, updated_at, revision) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'summary', 'running', ?9, 0, ?10, ?10, 1)",
            params![id.to_string(), project_id.to_string(), source_id.to_string(), source_revision, split_revision, source_hash, snapshot_hash, snapshot_json, idempotency_key, timestamp],
        )?;
        for chapter in chapters {
            if chapter.chapter_id.trim().is_empty() || chapter.source_hash.trim().is_empty() {
                return Err(StorageError::InvalidPipelineConfig(
                    "summary chapter id and source hash are required".to_owned(),
                ));
            }
            transaction.execute(
                "INSERT INTO summary_chapters(id, run_id, chapter_id, chapter_order, source_hash, snapshot_hash, summary_status, identification_status, status, current_revision_id, error_kind, error_message, revision, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'queued', 'queued', 'queued', NULL, NULL, NULL, 1, ?7, ?7)",
                params![Uuid::new_v4().to_string(), id.to_string(), chapter.chapter_id, chapter.chapter_order, chapter.source_hash, snapshot_hash, timestamp],
            )?;
        }
        transaction.commit()?;
        drop(connection);
        self.get_summary_run(id)
    }

    pub fn get_summary_run(&self, run_id: EntityId) -> Result<SummaryRun, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, project_id, source_id, source_revision, split_revision, source_hash, snapshot_hash, snapshot_json, process_stage, status, idempotency_key, stop_requested, created_at, updated_at, revision FROM summary_runs WHERE id = ?1",
                [run_id.to_string()],
                summary_run_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "summary run",
                id: run_id.to_string(),
            })
    }

    pub fn list_summary_runs(&self, project_id: EntityId) -> Result<Vec<SummaryRun>, StorageError> {
        let connection = self.read_lock()?;
        let mut statement = connection.prepare(
            "SELECT id, project_id, source_id, source_revision, split_revision, source_hash, snapshot_hash, snapshot_json, process_stage, status, idempotency_key, stop_requested, created_at, updated_at, revision FROM summary_runs WHERE project_id = ?1 ORDER BY created_at, id",
        )?;
        let rows = statement.query_map([project_id.to_string()], summary_run_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn list_summary_chapters(
        &self,
        run_id: EntityId,
    ) -> Result<Vec<SummaryChapterTask>, StorageError> {
        let connection = self.read_lock()?;
        let mut statement = connection.prepare(
            "SELECT id, run_id, chapter_id, chapter_order, source_hash, snapshot_hash, summary_status, identification_status, status, current_revision_id, error_kind, error_message, revision, created_at, updated_at FROM summary_chapters WHERE run_id = ?1 ORDER BY chapter_order, id",
        )?;
        let rows = statement.query_map([run_id.to_string()], summary_chapter_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn summary_payload_availability(
        &self,
        run_id: EntityId,
    ) -> Result<std::collections::HashMap<EntityId, (bool, bool, bool)>, StorageError> {
        let connection = self.read_lock()?;
        let mut statement = connection.prepare("SELECT c.id, r.summary_json IS NOT NULL, r.identification_json IS NOT NULL, CASE WHEN json_valid(r.identification_json) THEN COALESCE(json_array_length(r.identification_json, '$.scenes'), 0) > 0 ELSE 0 END FROM summary_chapters c LEFT JOIN summary_revisions r ON r.id = c.current_revision_id WHERE c.run_id = ?1")?;
        let rows = statement.query_map([run_id.to_string()], |row| {
            Ok((
                parse_id_value(row.get(0)?)?,
                (row.get(1)?, row.get(2)?, row.get(3)?),
            ))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Count only each chapter's current identification revision, without
    /// returning scene evidence or loading chapter bodies into the index.
    pub fn summary_scene_category_counts(
        &self,
        run_id: EntityId,
    ) -> Result<std::collections::HashMap<EntityId, Vec<serde_json::Value>>, StorageError> {
        let connection = self.read_lock()?;
        let mut statement = connection.prepare(
            "SELECT c.id,
                COALESCE(json_extract(s.value, '$.source.categoryId'), json_extract(s.value, '$.source.category_id'), json_extract(s.value, '$.categoryId'), json_extract(s.value, '$.category_id'), '') AS category_id,
                COALESCE(json_extract(s.value, '$.categoryName'), json_extract(s.value, '$.category_name'), '') AS category_name,
                COUNT(*)
             FROM summary_chapters c JOIN summary_revisions r ON r.id = c.current_revision_id,
                json_each(CASE WHEN json_valid(r.identification_json) THEN r.identification_json ELSE '{}' END, '$.scenes') s
             WHERE c.run_id = ?1 AND s.type = 'object'
             GROUP BY c.id, category_id, category_name",
        )?;
        let rows = statement.query_map([run_id.to_string()], |row| {
            Ok((
                parse_id_value(row.get(0)?)?,
                serde_json::json!({
                    "categoryId": row.get::<_, String>(1)?,
                    "categoryName": row.get::<_, String>(2)?,
                    "count": row.get::<_, i64>(3)?,
                }),
            ))
        })?;
        let mut counts = std::collections::HashMap::<EntityId, Vec<serde_json::Value>>::new();
        for row in rows {
            let (chapter, count) = row?;
            counts.entry(chapter).or_default().push(count);
        }
        Ok(counts)
    }

    pub fn get_summary_chapter(
        &self,
        task_id: EntityId,
    ) -> Result<SummaryChapterTask, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, run_id, chapter_id, chapter_order, source_hash, snapshot_hash, summary_status, identification_status, status, current_revision_id, error_kind, error_message, revision, created_at, updated_at FROM summary_chapters WHERE id = ?1",
                [task_id.to_string()],
                summary_chapter_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "summary chapter",
                id: task_id.to_string(),
            })
    }

    pub fn get_summary_chapter_by_id(
        &self,
        run_id: EntityId,
        chapter_id: &str,
    ) -> Result<SummaryChapterTask, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, run_id, chapter_id, chapter_order, source_hash, snapshot_hash, summary_status, identification_status, status, current_revision_id, error_kind, error_message, revision, created_at, updated_at FROM summary_chapters WHERE run_id = ?1 AND chapter_id = ?2",
                params![run_id.to_string(), chapter_id],
                summary_chapter_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "summary chapter",
                id: format!("{run_id}:{chapter_id}"),
            })
    }

    pub fn record_summary_attempt(
        &self,
        task_id: EntityId,
        stage: &str,
        status: &str,
        error_kind: Option<&str>,
    ) -> Result<SummaryAttempt, StorageError> {
        let connection = self.lock()?;
        let attempt_no: i64 = connection.query_row(
            "SELECT COALESCE(MAX(attempt_no), 0) + 1 FROM summary_attempts WHERE task_id = ?1 AND stage = ?2",
            params![task_id.to_string(), stage],
            |row| row.get(0),
        )?;
        let attempt = SummaryAttempt {
            id: Uuid::new_v4(),
            task_id,
            stage: stage.to_owned(),
            attempt_no,
            status: status.to_owned(),
            error_kind: error_kind.map(str::to_owned),
            created_at: now(),
        };
        connection.execute(
            "INSERT INTO summary_attempts(id, task_id, stage, attempt_no, status, error_kind, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![attempt.id.to_string(), task_id.to_string(), stage, attempt_no, status, error_kind, attempt.created_at],
        )?;
        Ok(attempt)
    }

    /// Reopen a completed summary batch for a new phase. Queue its selected
    /// tasks atomically so polling cannot immediately reconcile the batch back
    /// to completed before the workers have started, and Stop remains durable.
    pub fn begin_summary_processing(
        &self,
        run_id: EntityId,
        task_ids: &[EntityId],
    ) -> Result<(), StorageError> {
        if task_ids.is_empty() {
            return Ok(());
        }
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let (status, stop_requested): (String, bool) = transaction.query_row(
            "SELECT status, stop_requested FROM summary_runs WHERE id = ?1",
            [run_id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if stop_requested || matches!(status.as_str(), "paused" | "stopping" | "cancelled") {
            return Err(StorageError::InvalidRunState { run_id, status });
        }
        let timestamp = now();
        for task_id in task_ids {
            transaction.execute(
                "UPDATE summary_chapters SET status = 'queued', updated_at = ?1 WHERE id = ?2 AND run_id = ?3",
                params![timestamp, task_id.to_string(), run_id.to_string()],
            )?;
        }
        transaction.execute(
            "UPDATE summary_runs SET status = 'running', revision = revision + 1, updated_at = ?1 WHERE id = ?2",
            params![timestamp, run_id.to_string()],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// Persist the phase that was explicitly started by the workbench.  The
    /// phase is written before the first provider call so a process restart
    /// can distinguish "summary finished, waiting for Continue" from an
    /// identification run that was already entered by the user.
    pub fn mark_summary_run_stage(
        &self,
        run_id: EntityId,
        stage: &str,
    ) -> Result<(), StorageError> {
        if !matches!(stage, "summary" | "identification") {
            return Err(StorageError::InvalidPipelineConfig(
                "summary stage must be summary or identification".to_owned(),
            ));
        }
        let connection = self.lock()?;
        connection.execute(
            "UPDATE summary_runs
             SET process_stage = ?1, updated_at = ?2, revision = revision + 1
             WHERE id = ?3",
            params![stage, now(), run_id.to_string()],
        )?;
        Ok(())
    }

    /// Mark the currently executing summary stage before calling the model.
    /// The durable status is intentionally written ahead of the provider
    /// request so readers can show active chapters while the request is in
    /// flight and the worker pool can refill itself as tasks finish.
    pub fn mark_summary_chapter_processing(
        &self,
        task_id: EntityId,
        stage: &str,
    ) -> Result<(), StorageError> {
        if !matches!(stage, "summary" | "identification") {
            return Err(StorageError::InvalidPipelineConfig(
                "summary stage must be summary or identification".to_owned(),
            ));
        }
        let connection = self.lock()?;
        connection.execute(
            "UPDATE summary_chapters SET
                summary_status = CASE
                    WHEN ?1 = 'summary' AND summary_status NOT IN ('succeeded', 'succeeded_with_review') THEN 'processing'
                    ELSE summary_status
                END,
                identification_status = CASE
                    WHEN ?1 = 'identification' AND identification_status NOT IN ('succeeded', 'succeeded_with_review') THEN 'processing'
                    ELSE identification_status
                END,
                status = 'processing',
                error_kind = NULL,
                error_message = NULL,
                updated_at = ?2
             WHERE id = ?3",
            params![stage, now(), task_id.to_string()],
        )?;
        Ok(())
    }

    pub fn list_summary_attempts(
        &self,
        task_id: EntityId,
    ) -> Result<Vec<SummaryAttempt>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, task_id, stage, attempt_no, status, error_kind, created_at FROM summary_attempts WHERE task_id = ?1 ORDER BY created_at, id",
        )?;
        let rows = statement.query_map([task_id.to_string()], summary_attempt_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn append_summary_revision(
        &self,
        task_id: EntityId,
        summary_status: &str,
        identification_status: &str,
        status: &str,
        summary_json: Option<&str>,
        identification_json: Option<&str>,
        error_kind: Option<&str>,
        error_message: Option<&str>,
        activate: bool,
    ) -> Result<SummaryRevision, StorageError> {
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let task = transaction
            .query_row(
                "SELECT run_id, chapter_id, source_hash, snapshot_hash FROM summary_chapters WHERE id = ?1",
                [task_id.to_string()],
                |row| {
                    Ok((
                        parse_id_value(row.get::<_, String>(0)?)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "summary chapter",
                id: task_id.to_string(),
            })?;
        let revision = SummaryRevision {
            id: Uuid::new_v4(),
            task_id,
            run_id: task.0,
            chapter_id: task.1,
            source_hash: task.2,
            snapshot_hash: task.3,
            summary_status: summary_status.to_owned(),
            identification_status: identification_status.to_owned(),
            status: status.to_owned(),
            summary_json: summary_json.map(str::to_owned),
            identification_json: identification_json.map(str::to_owned),
            error_kind: error_kind.map(str::to_owned),
            error_message: error_message.map(str::to_owned),
            created_at: now(),
        };
        transaction.execute(
            "INSERT INTO summary_revisions(id, task_id, run_id, chapter_id, source_hash, snapshot_hash, summary_status, identification_status, status, summary_json, identification_json, error_kind, error_message, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![revision.id.to_string(), task_id.to_string(), revision.run_id.to_string(), revision.chapter_id, revision.source_hash, revision.snapshot_hash, summary_status, identification_status, status, summary_json, identification_json, error_kind, error_message, revision.created_at],
        )?;
        transaction.execute(
            "UPDATE summary_chapters SET summary_status = ?1, identification_status = ?2, status = ?3, error_kind = ?4, error_message = ?5, current_revision_id = CASE WHEN ?6 THEN ?7 ELSE current_revision_id END, revision = revision + 1, updated_at = ?8 WHERE id = ?9",
            params![summary_status, identification_status, status, error_kind, error_message, activate as i64, revision.id.to_string(), revision.created_at, task_id.to_string()],
        )?;
        transaction.commit()?;
        Ok(revision)
    }

    pub fn list_summary_revisions(
        &self,
        task_id: EntityId,
    ) -> Result<Vec<SummaryRevision>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, task_id, run_id, chapter_id, source_hash, snapshot_hash, summary_status, identification_status, status, summary_json, identification_json, error_kind, error_message, created_at FROM summary_revisions WHERE task_id = ?1 ORDER BY created_at, id",
        )?;
        let rows = statement.query_map([task_id.to_string()], summary_revision_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn current_summary_revision(
        &self,
        task_id: EntityId,
    ) -> Result<Option<SummaryRevision>, StorageError> {
        let connection = self.read_lock()?;
        connection
            .query_row(
                "SELECT r.id, r.task_id, r.run_id, r.chapter_id, r.source_hash, r.snapshot_hash, r.summary_status, r.identification_status, r.status, r.summary_json, r.identification_json, r.error_kind, r.error_message, r.created_at FROM summary_chapters c JOIN summary_revisions r ON r.id = c.current_revision_id WHERE c.id = ?1",
                [task_id.to_string()],
                summary_revision_from_row,
            )
            .optional()
            .map_err(StorageError::from)
    }

    /// Append a source-bound reviewed scene set.  The set and its chapter
    /// revision joins are written in one transaction so a reproducible set
    /// can never point at a missing summary revision.
    #[allow(clippy::too_many_arguments)]
    pub fn append_approved_scene_set(
        &self,
        project_id: EntityId,
        source_id: EntityId,
        source_revision: i64,
        split_revision: i64,
        summary_run_id: EntityId,
        source_hash: &str,
        scenes_json: &str,
        summary_revision_ids_json: &str,
        chapter_revisions: &[(String, EntityId)],
    ) -> Result<ApprovedSceneSet, StorageError> {
        if source_hash.trim().is_empty()
            || scenes_json.trim().is_empty()
            || summary_revision_ids_json.trim().is_empty()
            || chapter_revisions.is_empty()
        {
            return Err(StorageError::InvalidPipelineConfig(
                "approved scene set requires source, scenes and summary revisions".to_owned(),
            ));
        }
        let stored: StoredSceneSet = serde_json::from_str(scenes_json).map_err(|error| {
            StorageError::InvalidPipelineConfig(format!("approved scenes are invalid: {error}"))
        })?;
        let summary_revision_ids: Vec<EntityId> = serde_json::from_str(summary_revision_ids_json)
            .map_err(|error| {
            StorageError::InvalidPipelineConfig(format!("summary revisions are invalid: {error}"))
        })?;
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let owner: String = transaction
            .query_row(
                "SELECT project_id FROM sources WHERE id = ?1",
                [source_id.to_string()],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "source",
                id: source_id.to_string(),
            })?;
        if parse_id(&owner)? != project_id {
            return Err(StorageError::InvalidPipelineConfig(
                "approved scene source does not belong to project".to_owned(),
            ));
        }
        let (current_source, current_split): (i64, i64) = transaction.query_row(
            "SELECT current_revision, current_split_revision FROM sources WHERE id = ?1",
            [source_id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if current_source != source_revision {
            return Err(StorageError::CasConflict {
                entity: "source",
                expected: source_revision,
                current: current_source,
            });
        }
        if current_split != split_revision {
            return Err(StorageError::CasConflict {
                entity: "split revision",
                expected: split_revision,
                current: current_split,
            });
        }
        transaction
            .query_row(
                "SELECT 1 FROM source_revisions WHERE source_id = ?1 AND revision = ?2",
                params![source_id.to_string(), source_revision],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "source revision",
                id: format!("{source_id}:{source_revision}"),
            })?;
        transaction
            .query_row(
                "SELECT 1 FROM split_revisions WHERE source_id = ?1 AND revision = ?2 AND source_revision = ?3",
                params![source_id.to_string(), split_revision, source_revision],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "split revision",
                id: format!("{source_id}:{split_revision}"),
            })?;
        let run: (EntityId, EntityId, i64, i64, String) = transaction
            .query_row(
                "SELECT project_id, source_id, source_revision, split_revision, source_hash FROM summary_runs WHERE id = ?1",
                [summary_run_id.to_string()],
                |row| {
                    Ok((
                        parse_id_value(row.get::<_, String>(0)?)?,
                        parse_id_value(row.get::<_, String>(1)?)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "summary run",
                id: summary_run_id.to_string(),
            })?;
        if run.0 != project_id
            || run.1 != source_id
            || run.2 != source_revision
            || run.3 != split_revision
            || run.4 != source_hash
        {
            return Err(StorageError::InvalidPipelineConfig(
                "approved scene set is not bound to the current summary source".to_owned(),
            ));
        }
        if summary_revision_ids.len() != chapter_revisions.len()
            || chapter_revisions
                .iter()
                .map(|(_, revision_id)| *revision_id)
                .collect::<std::collections::HashSet<_>>()
                .len()
                != chapter_revisions.len()
            || summary_revision_ids
                .iter()
                .any(|revision_id| !chapter_revisions.iter().any(|(_, id)| id == revision_id))
        {
            return Err(StorageError::InvalidPipelineConfig(
                "approved scene revisions do not match chapter bindings".to_owned(),
            ));
        }
        let mut chapter_ids = std::collections::HashSet::new();
        for (chapter_id, revision_id) in chapter_revisions {
            if !chapter_ids.insert(chapter_id) {
                return Err(StorageError::InvalidPipelineConfig(
                    "approved scene set contains duplicate chapter bindings".to_owned(),
                ));
            }
            let matches: Option<i64> = transaction
                .query_row(
                    "SELECT 1 FROM summary_revisions r JOIN summary_chapters c ON c.id = r.task_id AND c.current_revision_id = r.id WHERE r.id = ?1 AND r.run_id = ?2 AND r.chapter_id = ?3 AND r.identification_status IN ('succeeded', 'succeeded_with_review')",
                    params![revision_id.to_string(), summary_run_id.to_string(), chapter_id],
                    |row| row.get(0),
                )
                .optional()?;
            if matches.is_none() {
                return Err(StorageError::InvalidPipelineConfig(format!(
                    "summary revision is not current and reviewable for chapter {chapter_id}"
                )));
            }
        }
        let revision: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(revision), 0) + 1 FROM approved_scene_sets WHERE summary_run_id = ?1",
            [summary_run_id.to_string()],
            |row| row.get(0),
        )?;
        transaction.execute(
            "UPDATE approved_scene_sets SET status = 'superseded' WHERE summary_run_id = ?1 AND status = 'current'",
            [summary_run_id.to_string()],
        )?;
        let id = Uuid::new_v4();
        let created_at = now();
        transaction.execute(
            "INSERT INTO approved_scene_sets(id, project_id, source_id, source_revision, split_revision, summary_run_id, source_hash, revision, status, scenes_json, summary_revision_ids_json, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'current', ?9, ?10, ?11)",
            params![id.to_string(), project_id.to_string(), source_id.to_string(), source_revision, split_revision, summary_run_id.to_string(), source_hash, revision, scenes_json, summary_revision_ids_json, created_at],
        )?;
        for (chapter_id, revision_id) in chapter_revisions {
            transaction.execute(
                "INSERT INTO approved_scene_set_chapters(set_id, chapter_id, summary_revision_id) VALUES (?1, ?2, ?3)",
                params![id.to_string(), chapter_id, revision_id.to_string()],
            )?;
        }
        transaction.commit()?;
        Ok(ApprovedSceneSet {
            id,
            project_id,
            source_id,
            source_revision,
            split_revision,
            summary_run_id,
            source_hash: source_hash.to_owned(),
            revision,
            status: "current".to_owned(),
            scenes: stored.scenes,
            reviewed: stored.reviewed,
            category_rules: stored.category_rules,
            summary_revision_ids,
            created_at,
        })
    }

    pub fn get_approved_scene_set(
        &self,
        set_id: EntityId,
    ) -> Result<ApprovedSceneSet, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, project_id, source_id, source_revision, split_revision, summary_run_id, source_hash, revision, status, scenes_json, summary_revision_ids_json, created_at FROM approved_scene_sets WHERE id = ?1",
                [set_id.to_string()],
                approved_scene_set_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "approved scene set",
                id: set_id.to_string(),
            })
    }

    pub fn list_approved_scene_sets(
        &self,
        summary_run_id: EntityId,
    ) -> Result<Vec<ApprovedSceneSet>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, project_id, source_id, source_revision, split_revision, summary_run_id, source_hash, revision, status, scenes_json, summary_revision_ids_json, created_at FROM approved_scene_sets WHERE summary_run_id = ?1 ORDER BY revision, id",
        )?;
        let rows =
            statement.query_map([summary_run_id.to_string()], approved_scene_set_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn current_approved_scene_set(
        &self,
        summary_run_id: EntityId,
    ) -> Result<Option<ApprovedSceneSet>, StorageError> {
        let connection = self.read_lock()?;
        connection
            .query_row(
                "SELECT id, project_id, source_id, source_revision, split_revision, summary_run_id, source_hash, revision, status, scenes_json, summary_revision_ids_json, created_at FROM approved_scene_sets WHERE summary_run_id = ?1 AND status = 'current' ORDER BY revision DESC, id DESC LIMIT 1",
                [summary_run_id.to_string()],
                approved_scene_set_from_row,
            )
            .optional()
            .map_err(StorageError::from)
    }

    pub fn invalidate_approved_scene_sets_for_chapter(
        &self,
        summary_run_id: EntityId,
        chapter_id: &str,
    ) -> Result<(), StorageError> {
        let connection = self.lock()?;
        connection.execute(
            "UPDATE approved_scene_sets SET status = 'stale' WHERE id IN (SELECT set_id FROM approved_scene_set_chapters WHERE chapter_id = ?1) AND summary_run_id = ?2 AND status = 'current'",
            params![chapter_id, summary_run_id.to_string()],
        )?;
        Ok(())
    }

    pub fn request_summary_stop(&self, run_id: EntityId) -> Result<SummaryRun, StorageError> {
        let connection = self.lock()?;
        connection.execute(
            "UPDATE summary_runs SET status = CASE WHEN status IN ('queued', 'running') THEN 'stopping' ELSE status END, stop_requested = CASE WHEN status IN ('queued', 'running', 'stopping') THEN 1 ELSE stop_requested END, revision = revision + 1, updated_at = ?1 WHERE id = ?2",
            params![now(), run_id.to_string()],
        )?;
        drop(connection);
        self.get_summary_run(run_id)
    }

    /// Called only after the summary worker pool has drained. Preserve
    /// published stages and put interrupted stages back in the retry queue.
    pub fn settle_summary_stop(&self, run_id: EntityId) -> Result<SummaryRun, StorageError> {
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let timestamp = now();
        transaction.execute(
            "UPDATE summary_chapters SET
                summary_status = CASE WHEN summary_status IN ('processing', 'running') THEN 'queued' ELSE summary_status END,
                identification_status = CASE WHEN identification_status IN ('processing', 'running') THEN 'queued' ELSE identification_status END,
                status = CASE WHEN status IN ('processing', 'running') THEN 'queued' ELSE status END,
                updated_at = ?1
             WHERE run_id = ?2 AND EXISTS (SELECT 1 FROM summary_runs WHERE id = ?2 AND stop_requested = 1)",
            params![timestamp, run_id.to_string()],
        )?;
        transaction.execute(
            "UPDATE summary_runs SET status = 'paused', updated_at = ?1, revision = revision + 1 WHERE id = ?2 AND stop_requested = 1",
            params![timestamp, run_id.to_string()],
        )?;
        transaction.commit()?;
        drop(connection);
        self.get_summary_run(run_id)
    }

    pub fn continue_summary_run(&self, run_id: EntityId) -> Result<SummaryRun, StorageError> {
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let (project_id, status): (EntityId, String) = transaction
            .query_row(
                "SELECT project_id, status FROM summary_runs WHERE id = ?1",
                [run_id.to_string()],
                |row| Ok((parse_id_value(row.get::<_, String>(0)?)?, row.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "summary run",
                id: run_id.to_string(),
            })?;
        if !matches!(status.as_str(), "paused" | "stopping") {
            return Err(StorageError::InvalidRunState { run_id, status });
        }
        // A force-closed client can leave a summary operation lock behind
        // after the summary run was already persisted as paused. There is no
        // summary worker left to own summary-* markers, so remove those before
        // Continue re-acquires the lock through the normal worker path. Keep
        // locks owned by another stage (for example rewrite publication): a
        // paused summary does not prove that a different stage is stale, and
        // deleting that lock here would permit two writers to run together.
        if status == "paused" {
            transaction.execute(
                "DELETE FROM project_operation_locks
                 WHERE project_id = ?1 AND kind LIKE 'summary%'",
                [project_id.to_string()],
            )?;
        }
        ensure_project_unlocked_tx(&transaction, project_id)?;
        let timestamp = now();
        // Older clients could persist `paused` after Stop without draining
        // the chapter rows that were in flight. Normalize those rows here as
        // well as in the worker's normal stop path so Continue always starts
        // from durable checkpoints and never treats an abandoned provider
        // call as still running.
        transaction.execute(
            "UPDATE summary_chapters SET
                summary_status = CASE WHEN summary_status IN ('processing', 'running') THEN 'queued' ELSE summary_status END,
                identification_status = CASE WHEN identification_status IN ('processing', 'running') THEN 'queued' ELSE identification_status END,
                status = CASE
                    WHEN status IN ('processing', 'running')
                      OR summary_status IN ('processing', 'running')
                      OR identification_status IN ('processing', 'running')
                    THEN 'queued' ELSE status END,
                error_kind = CASE
                    WHEN status IN ('processing', 'running')
                      OR summary_status IN ('processing', 'running')
                      OR identification_status IN ('processing', 'running')
                    THEN NULL ELSE error_kind END,
                error_message = CASE
                    WHEN status IN ('processing', 'running')
                      OR summary_status IN ('processing', 'running')
                      OR identification_status IN ('processing', 'running')
                    THEN NULL ELSE error_message END,
                updated_at = ?1
             WHERE run_id = ?2",
            params![timestamp, run_id.to_string()],
        )?;
        transaction.execute(
            "UPDATE summary_runs SET status = 'running', stop_requested = 0, revision = revision + 1, updated_at = ?1 WHERE id = ?2",
            params![timestamp, run_id.to_string()],
        )?;
        transaction.commit()?;
        drop(connection);
        self.get_summary_run(run_id)
    }

    pub fn reconcile_summary_run(&self, run_id: EntityId) -> Result<SummaryRun, StorageError> {
        let connection = self.lock()?;
        let (project_id, current_status, stop_requested, total, terminal, failures):
            (EntityId, String, i64, i64, i64, i64) = connection
            .query_row(
                "SELECT r.project_id, r.status, r.stop_requested, COUNT(c.id), COALESCE(SUM(CASE WHEN c.status IN ('succeeded', 'succeeded_with_review', 'failed', 'skipped') THEN 1 ELSE 0 END), 0), COALESCE(SUM(CASE WHEN c.status IN ('failed', 'succeeded_with_review') OR c.summary_status IN ('failed', 'refused', 'truncated', 'empty', 'json_error', 'schema_error', 'context_budget_exceeded', 'provider_error') OR c.identification_status IN ('failed', 'refused', 'truncated', 'empty', 'json_error', 'schema_error', 'context_budget_exceeded', 'provider_error') THEN 1 ELSE 0 END), 0) FROM summary_runs r LEFT JOIN summary_chapters c ON c.run_id = r.id WHERE r.id = ?1 GROUP BY r.id, r.project_id, r.status, r.stop_requested",
                [run_id.to_string()],
                |row| Ok((parse_id_value(row.get::<_, String>(0)?)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "summary run",
                id: run_id.to_string(),
            })?;
        let active_operation_lock = connection
            .query_row(
                "SELECT 1 FROM project_operation_locks WHERE project_id = ?1",
                [project_id.to_string()],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
            .is_some();
        // A stop request is durable immediately, but an in-flight summary
        // worker still owns the project operation lock until its current model
        // call returns. Keep the read model in `stopping` during that window;
        // otherwise the UI can enable settings while the worker may still
        // publish a late revision. `SummaryService::run` calls
        // `settle_summary_stop` after the worker pool drains.
        let status = if stop_requested != 0 && active_operation_lock && current_status != "paused" {
            "stopping"
        } else if stop_requested != 0 {
            "paused"
        } else if total > 0 && terminal == total {
            if failures > 0 {
                "completed_with_issues"
            } else {
                "completed"
            }
        } else {
            "running"
        };
        connection.execute(
            "UPDATE summary_runs SET status = ?1, updated_at = ?2, revision = revision + 1 WHERE id = ?3",
            params![status, now(), run_id.to_string()],
        )?;
        if matches!(
            status,
            "paused" | "completed" | "completed_with_issues" | "cancelled"
        ) {
            connection.execute(
                "DELETE FROM project_operation_locks WHERE lock_id = ?1",
                [run_id.to_string()],
            )?;
        }
        drop(connection);
        self.get_summary_run(run_id)
    }

    /// Publish a confirmed split snapshot for the current source revision.
    /// The snapshot blob is written before the transaction and is cleaned up
    /// when the compare-and-swap or database write fails.  Earlier split
    /// revisions remain available for rollback and audit.
    #[allow(clippy::too_many_arguments)]
    pub fn append_split_revision(
        &self,
        source_id: EntityId,
        source_revision: i64,
        input_hash: &str,
        config_json: &str,
        nodes_json: &[u8],
        node_count: i64,
        chapter_count: i64,
    ) -> Result<SplitRevision, StorageError> {
        if node_count < 1 || chapter_count < 0 {
            return Err(StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                "split node and chapter counts are out of range",
            )));
        }
        let staged = self.blobs.prepare(nodes_json)?;
        let node_hash = staged.hash.clone();
        let result = (|| -> Result<SplitRevision, StorageError> {
            let connection = self.lock()?;
            let transaction =
                rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
            let (project_id, current): (String, i64) = transaction
                .query_row(
                    "SELECT project_id, current_revision FROM sources WHERE id = ?1",
                    [source_id.to_string()],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?
                .ok_or_else(|| StorageError::NotFound {
                    entity: "source",
                    id: source_id.to_string(),
                })?;
            ensure_project_unlocked_tx(&transaction, parse_id(&project_id)?)?;
            if current != source_revision {
                return Err(StorageError::CasConflict {
                    entity: "source",
                    expected: source_revision,
                    current,
                });
            }
            let existing = transaction
                .query_row(
                    "SELECT id, source_id, source_revision, revision, input_hash, node_blob_hash, node_count, chapter_count, config_json, created_at FROM split_revisions WHERE source_id = ?1 AND source_revision = ?2 AND input_hash = ?3",
                    params![source_id.to_string(), source_revision, input_hash],
                    split_revision_from_row,
                )
                .optional()?;
            let split = if let Some(existing) = existing {
                existing
            } else {
                let revision: i64 = transaction.query_row(
                    "SELECT COALESCE(MAX(revision), 0) + 1 FROM split_revisions WHERE source_id = ?1",
                    [source_id.to_string()],
                    |row| row.get(0),
                )?;
                let id = Uuid::new_v4();
                let node_blob = self.publish_and_register_blob(&transaction, staged)?;
                let timestamp = now();
                transaction.execute(
                    "INSERT INTO split_revisions(id, source_id, source_revision, revision, input_hash, node_blob_hash, node_count, chapter_count, config_json, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![id.to_string(), source_id.to_string(), source_revision, revision, input_hash, node_blob.hash, node_count, chapter_count, config_json, timestamp],
                )?;
                SplitRevision {
                    id,
                    source_id,
                    source_revision,
                    revision,
                    input_hash: input_hash.to_owned(),
                    node_blob_hash: node_blob.hash.clone(),
                    node_count,
                    chapter_count,
                    config_json: config_json.to_owned(),
                    created_at: timestamp,
                }
            };
            transaction.execute(
                "UPDATE sources SET current_split_revision = ?1, current_split_revision_id = ?2 WHERE id = ?3 AND current_revision = ?4",
                params![split.revision, split.id.to_string(), source_id.to_string(), source_revision],
            )?;
            transaction.execute(
                "UPDATE approved_scene_sets SET status = 'stale' WHERE source_id = ?1 AND status = 'current'",
                [source_id.to_string()],
            )?;
            transaction.commit()?;
            Ok(split)
        })();
        if result.is_err() {
            self.cleanup_unreferenced_blob(&node_hash);
        }
        result
    }

    pub fn get_split_revision(
        &self,
        source_id: EntityId,
        revision: i64,
    ) -> Result<SplitRevision, StorageError> {
        let connection = self.read_lock()?;
        connection
            .query_row(
                "SELECT id, source_id, source_revision, revision, input_hash, node_blob_hash, node_count, chapter_count, config_json, created_at FROM split_revisions WHERE source_id = ?1 AND revision = ?2",
                params![source_id.to_string(), revision],
                split_revision_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "split revision",
                id: format!("{source_id}:{revision}"),
            })
    }

    pub fn current_split_revision(
        &self,
        source_id: EntityId,
    ) -> Result<Option<SplitRevision>, StorageError> {
        let connection = self.lock()?;
        let id = connection
            .query_row(
                "SELECT current_split_revision_id FROM sources WHERE id = ?1",
                [source_id.to_string()],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "source",
                id: source_id.to_string(),
            })?;
        let Some(id) = id else {
            return Ok(None);
        };
        connection
            .query_row(
                "SELECT id, source_id, source_revision, revision, input_hash, node_blob_hash, node_count, chapter_count, config_json, created_at FROM split_revisions WHERE id = ?1",
                [id],
                split_revision_from_row,
            )
            .optional()
            .map_err(StorageError::from)
    }

    pub fn read_split_revision(
        &self,
        source_id: EntityId,
        revision: i64,
    ) -> Result<Vec<u8>, StorageError> {
        let split = self.get_split_revision(source_id, revision)?;
        self.read_blob(&split.node_blob_hash)
    }

    pub fn list_split_revisions(
        &self,
        source_id: EntityId,
    ) -> Result<Vec<SplitRevision>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, source_id, source_revision, revision, input_hash, node_blob_hash, node_count, chapter_count, config_json, created_at FROM split_revisions WHERE source_id = ?1 ORDER BY revision",
        )?;
        let rows = statement.query_map([source_id.to_string()], split_revision_from_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Persist an immutable export selection after validating that its source
    /// and split revisions still belong to the project.  Rendering can safely
    /// continue from the returned JSON even when later tasks publish results.
    pub fn append_export_snapshot(
        &self,
        snapshot: &ExportSnapshot,
        snapshot_json: &str,
    ) -> Result<ExportSnapshotRecord, StorageError> {
        if snapshot_json.trim().is_empty()
            || snapshot.source_hash.trim().is_empty()
            || snapshot.snapshot_hash.trim().is_empty()
            || snapshot.mode != "selected" && snapshot.mode != "full_with_original_fallback"
        {
            return Err(StorageError::InvalidPipelineConfig(
                "export snapshot metadata is incomplete".to_owned(),
            ));
        }
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let owner: Option<(String, i64, i64)> = transaction
            .query_row(
                "SELECT project_id, current_revision, current_split_revision FROM sources WHERE id = ?1",
                [snapshot.source_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let Some((project_id, current_source, current_split)) = owner else {
            return Err(StorageError::NotFound {
                entity: "source",
                id: snapshot.source_id.to_string(),
            });
        };
        if parse_id(&project_id)? != snapshot.project_id {
            return Err(StorageError::InvalidPipelineConfig(
                "export source does not belong to project".to_owned(),
            ));
        }
        if current_source != snapshot.source_revision {
            return Err(StorageError::CasConflict {
                entity: "source",
                expected: snapshot.source_revision,
                current: current_source,
            });
        }
        if current_split != snapshot.split_revision {
            return Err(StorageError::CasConflict {
                entity: "split revision",
                expected: snapshot.split_revision,
                current: current_split,
            });
        }
        transaction
            .query_row(
                "SELECT 1 FROM split_revisions WHERE source_id = ?1 AND source_revision = ?2 AND revision = ?3",
                params![snapshot.source_id.to_string(), snapshot.source_revision, snapshot.split_revision],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "split revision",
                id: format!("{}:{}", snapshot.source_id, snapshot.split_revision),
            })?;
        transaction.execute(
            "INSERT INTO export_snapshots(id, project_id, source_id, source_revision, split_revision, source_hash, mode, snapshot_hash, snapshot_json, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                snapshot.id.to_string(),
                snapshot.project_id.to_string(),
                snapshot.source_id.to_string(),
                snapshot.source_revision,
                snapshot.split_revision,
                snapshot.source_hash,
                snapshot.mode,
                snapshot.snapshot_hash,
                snapshot_json,
                snapshot.created_at,
            ],
        )?;
        for asset in snapshot
            .images
            .iter()
            .map(|image| &image.asset)
            .chain(snapshot.cover.iter())
        {
            if asset.project_id != snapshot.project_id {
                return Err(StorageError::InvalidPipelineConfig(
                    "export image belongs to another project".into(),
                ));
            }
            transaction.execute("INSERT OR IGNORE INTO export_snapshot_images(snapshot_id,image_key,blob_hash,payload_json) VALUES(?1,?2,?3,?4)",params![snapshot.id.to_string(),asset.id.to_string(),asset.blob_hash,serde_json::to_string(asset).map_err(|e|StorageError::Io(io::Error::other(e.to_string())))?])?;
        }
        transaction.commit()?;
        Ok(ExportSnapshotRecord {
            id: snapshot.id,
            project_id: snapshot.project_id,
            source_id: snapshot.source_id,
            source_revision: snapshot.source_revision,
            split_revision: snapshot.split_revision,
            source_hash: snapshot.source_hash.clone(),
            mode: snapshot.mode.clone(),
            snapshot_hash: snapshot.snapshot_hash.clone(),
            snapshot_json: snapshot_json.to_owned(),
            created_at: snapshot.created_at,
        })
    }

    pub fn get_export_snapshot(
        &self,
        snapshot_id: EntityId,
    ) -> Result<ExportSnapshotRecord, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, project_id, source_id, source_revision, split_revision, source_hash, mode, snapshot_hash, snapshot_json, created_at FROM export_snapshots WHERE id = ?1",
                [snapshot_id.to_string()],
                export_snapshot_record_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "export snapshot",
                id: snapshot_id.to_string(),
            })
    }

    pub fn list_export_snapshots(
        &self,
        project_id: EntityId,
    ) -> Result<Vec<ExportSnapshotRecord>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, project_id, source_id, source_revision, split_revision, source_hash, mode, snapshot_hash, snapshot_json, created_at FROM export_snapshots WHERE project_id = ?1 ORDER BY created_at, id",
        )?;
        let rows =
            statement.query_map([project_id.to_string()], export_snapshot_record_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn register_source_dependent(
        &self,
        source_id: EntityId,
        source_revision: i64,
        kind: &str,
        input_hash: &str,
    ) -> Result<SourceDependent, StorageError> {
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        let (project_id, current): (EntityId, i64) = transaction
            .query_row(
                "SELECT project_id, current_revision FROM sources WHERE id = ?1",
                [source_id.to_string()],
                |row| Ok((parse_id_value(row.get::<_, String>(0)?)?, row.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "source",
                id: source_id.to_string(),
            })?;
        ensure_project_unlocked_tx(&transaction, project_id)?;
        if current != source_revision {
            return Err(StorageError::CasConflict {
                entity: "source",
                expected: source_revision,
                current,
            });
        }
        let id = Uuid::new_v4();
        let created_at = now();
        transaction.execute(
            "INSERT INTO source_dependents(id, source_id, source_revision, kind, input_hash, status, created_at) VALUES (?1, ?2, ?3, ?4, ?5, 'current', ?6) ON CONFLICT(source_id, source_revision, kind, input_hash) DO UPDATE SET status = 'current'",
            params![id.to_string(), source_id.to_string(), source_revision, kind, input_hash, created_at],
        )?;
        let dependent = transaction
            .query_row(
                "SELECT id, source_id, source_revision, kind, input_hash, status, created_at FROM source_dependents WHERE source_id = ?1 AND source_revision = ?2 AND kind = ?3 AND input_hash = ?4",
                params![source_id.to_string(), source_revision, kind, input_hash],
                source_dependent_from_row,
            )?;
        transaction.commit()?;
        Ok(dependent)
    }

    pub fn list_source_dependents(
        &self,
        source_id: EntityId,
    ) -> Result<Vec<SourceDependent>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, source_id, source_revision, kind, input_hash, status, created_at FROM source_dependents WHERE source_id = ?1 ORDER BY source_revision, created_at, id",
        )?;
        let rows = statement.query_map([source_id.to_string()], source_dependent_from_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn create_template(&self, name: &str) -> Result<Template, StorageError> {
        self.create_template_with_external_id(name, None)
    }

    /// Create a template and optionally retain the stable ID from an imported
    /// portable document.  The UUID remains the database identity; the
    /// external ID is used for V2 import conflict matching.
    pub fn create_template_with_external_id(
        &self,
        name: &str,
        external_id: Option<&str>,
    ) -> Result<Template, StorageError> {
        let id = Uuid::new_v4();
        let connection = self.lock()?;
        connection.execute(
            "INSERT INTO templates(id, name, current_revision, external_id, deleted_at) VALUES (?1, ?2, 0, ?3, NULL)",
            params![id.to_string(), name, external_id],
        )?;
        Ok(Template {
            id,
            name: name.to_owned(),
            current_revision: 0,
        })
    }

    /// Create the template row and its first immutable revision atomically.
    /// Blob publication happens before the transaction; an unreferenced blob
    /// can be collected later, while a failed database transaction cannot
    /// leave a visible zero-revision template behind.
    pub fn create_template_with_revision(
        &self,
        name: &str,
        external_id: Option<&str>,
        content: &[u8],
    ) -> Result<(Template, TemplateRevision), StorageError> {
        let staged = self.blobs.prepare(content)?;
        let id = Uuid::new_v4();
        let revision_id = Uuid::new_v4();
        let timestamp = now();
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let blob = self.publish_and_register_blob(&transaction, staged)?;
        transaction.execute(
            "INSERT INTO templates(id, name, current_revision, current_revision_id, external_id, deleted_at) VALUES (?1, ?2, 1, ?3, ?4, NULL)",
            params![id.to_string(), name, revision_id.to_string(), external_id],
        )?;
        transaction.execute(
            "INSERT INTO template_revisions(id, template_id, revision, blob_hash, created_at) VALUES (?1, ?2, 1, ?3, ?4)",
            params![revision_id.to_string(), id.to_string(), blob.hash, timestamp],
        )?;
        transaction.commit()?;
        Ok((
            Template {
                id,
                name: name.to_owned(),
                current_revision: 1,
            },
            TemplateRevision {
                id: revision_id,
                template_id: id,
                revision: 1,
                blob_hash: blob.hash,
                created_at: timestamp,
            },
        ))
    }

    pub fn get_template(&self, template_id: EntityId) -> Result<Template, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, name, current_revision FROM templates WHERE id = ?1",
                [template_id.to_string()],
                template_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "template",
                id: template_id.to_string(),
            })
    }

    pub fn list_templates(&self, include_deleted: bool) -> Result<Vec<Template>, StorageError> {
        let connection = self.lock()?;
        let query = if include_deleted {
            "SELECT id, name, current_revision FROM templates ORDER BY name, id"
        } else {
            "SELECT id, name, current_revision FROM templates WHERE deleted_at IS NULL ORDER BY name, id"
        };
        let mut statement = connection.prepare(query)?;
        let rows = statement.query_map([], template_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn find_template_by_name(&self, name: &str) -> Result<Option<Template>, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, name, current_revision FROM templates WHERE lower(trim(name)) = lower(trim(?1)) AND deleted_at IS NULL ORDER BY id LIMIT 1",
                [name],
                template_from_row,
            )
            .optional()
            .map_err(StorageError::from)
    }

    /// Find a template by name regardless of whether it was soft deleted.
    ///
    /// The active catalog intentionally hides deleted templates, but import
    /// conflict handling must still see those rows because `templates.name`
    /// remains globally unique while a row is soft deleted.
    pub fn find_template_by_name_including_deleted(
        &self,
        name: &str,
    ) -> Result<Option<Template>, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, name, current_revision FROM templates WHERE lower(trim(name)) = lower(trim(?1)) ORDER BY id LIMIT 1",
                [name],
                template_from_row,
            )
            .optional()
            .map_err(StorageError::from)
    }

    pub fn find_template_by_external_id(
        &self,
        external_id: &str,
    ) -> Result<Option<Template>, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, name, current_revision FROM templates WHERE external_id = ?1 AND deleted_at IS NULL",
                [external_id],
                template_from_row,
            )
            .optional()
            .map_err(StorageError::from)
    }

    /// Find a template by stable external ID regardless of soft deletion.
    ///
    /// Import uses this method after the active lookup misses so re-importing
    /// a previously deleted template can choose rename/overwrite semantics
    /// instead of failing on the unique external-ID index.
    pub fn find_template_by_external_id_including_deleted(
        &self,
        external_id: &str,
    ) -> Result<Option<Template>, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, name, current_revision FROM templates WHERE external_id = ?1 ORDER BY id LIMIT 1",
                [external_id],
                template_from_row,
            )
            .optional()
            .map_err(StorageError::from)
    }

    /// Return whether a template row is soft deleted.
    pub fn template_is_deleted(&self, template_id: EntityId) -> Result<bool, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT deleted_at IS NOT NULL FROM templates WHERE id = ?1",
                [template_id.to_string()],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "template",
                id: template_id.to_string(),
            })
    }

    pub fn template_external_id(
        &self,
        template_id: EntityId,
    ) -> Result<Option<String>, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT external_id FROM templates WHERE id = ?1",
                [template_id.to_string()],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "template",
                id: template_id.to_string(),
            })
    }

    pub fn rename_template(
        &self,
        template_id: EntityId,
        expected_revision: i64,
        name: &str,
    ) -> Result<Template, StorageError> {
        let changed = {
            let connection = self.lock()?;
            connection.execute(
                "UPDATE templates SET name = ?1 WHERE id = ?2 AND current_revision = ?3 AND deleted_at IS NULL",
                params![name, template_id.to_string(), expected_revision],
            )?
        };
        if changed != 1 {
            let current = self.get_template(template_id)?.current_revision;
            return Err(StorageError::CasConflict {
                entity: "template",
                expected: expected_revision,
                current,
            });
        }
        self.get_template(template_id)
    }

    /// Soft delete keeps all revisions and project snapshots intact.
    pub fn soft_delete_template(
        &self,
        template_id: EntityId,
        expected_revision: i64,
    ) -> Result<(), StorageError> {
        let changed = {
            let connection = self.lock()?;
            connection.execute(
                "UPDATE templates SET deleted_at = ?1 WHERE id = ?2 AND current_revision = ?3 AND deleted_at IS NULL",
                params![now(), template_id.to_string(), expected_revision],
            )?
        };
        if changed == 1 {
            let template = self.get_template(template_id)?;
            self.mark_sync_deleted(
                SyncScope::ProjectTemplates,
                "prompt_template",
                &template_id.to_string(),
                &template.name,
            )?;
            return Ok(());
        }
        let current = self.get_template(template_id)?.current_revision;
        Err(StorageError::CasConflict {
            entity: "template",
            expected: expected_revision,
            current,
        })
    }

    pub fn restore_deleted_template(
        &self,
        template_id: EntityId,
        expected_revision: i64,
    ) -> Result<Template, StorageError> {
        let changed = {
            let connection = self.lock()?;
            connection.execute(
                "UPDATE templates SET deleted_at = NULL WHERE id = ?1 AND current_revision = ?2",
                params![template_id.to_string(), expected_revision],
            )?
        };
        if changed != 1 {
            let current = self.get_template(template_id)?.current_revision;
            return Err(StorageError::CasConflict {
                entity: "template",
                expected: expected_revision,
                current,
            });
        }
        self.get_template(template_id)
    }

    /// Restore a deleted template while importing a new immutable revision.
    /// The stable row is reused so a delete followed by re-import does not
    /// create a visible `(1)` copy or leave duplicate catalog history.
    pub fn restore_deleted_template_with_revision(
        &self,
        template_id: EntityId,
        expected_revision: i64,
        name: &str,
        external_id: Option<&str>,
        content: &[u8],
    ) -> Result<TemplateRevision, StorageError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                "template name is required",
            )));
        }
        let staged = self.blobs.prepare(content)?;
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let blob = self.publish_and_register_blob(&transaction, staged)?;
        let current = transaction
            .query_row(
                "SELECT current_revision, deleted_at FROM templates WHERE id = ?1",
                [template_id.to_string()],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?)),
            )
            .optional()?;
        let Some((current, deleted_at)) = current else {
            return Err(StorageError::NotFound {
                entity: "template",
                id: template_id.to_string(),
            });
        };
        if deleted_at.is_none() {
            return Err(StorageError::NotFound {
                entity: "template",
                id: template_id.to_string(),
            });
        }
        if current != expected_revision {
            return Err(StorageError::CasConflict {
                entity: "template",
                expected: expected_revision,
                current,
            });
        }
        let history_max: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(revision), 0) FROM template_revisions WHERE template_id = ?1",
            [template_id.to_string()],
            |row| row.get(0),
        )?;
        let revision = current.max(history_max) + 1;
        let revision_id = Uuid::new_v4();
        let timestamp = now();
        transaction.execute(
            "INSERT INTO template_revisions(id, template_id, revision, blob_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![revision_id.to_string(), template_id.to_string(), revision, blob.hash, timestamp],
        )?;
        let changed = transaction.execute(
            "UPDATE templates SET name = ?1, current_revision = ?2, current_revision_id = ?3, external_id = COALESCE(?4, external_id), deleted_at = NULL WHERE id = ?5 AND current_revision = ?6 AND deleted_at IS NOT NULL",
            params![name, revision, revision_id.to_string(), external_id, template_id.to_string(), expected_revision],
        )?;
        if changed != 1 {
            return Err(StorageError::CasConflict {
                entity: "template",
                expected: expected_revision,
                current,
            });
        }
        transaction.commit()?;
        Ok(TemplateRevision {
            id: revision_id,
            template_id,
            revision,
            blob_hash: blob.hash,
            created_at: timestamp,
        })
    }

    pub fn append_template_revision(
        &self,
        template_id: EntityId,
        expected_revision: i64,
        content: &[u8],
    ) -> Result<TemplateRevision, StorageError> {
        let staged = self.blobs.prepare(content)?;
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let blob = self.publish_and_register_blob(&transaction, staged)?;
        let current = transaction
            .query_row(
                "SELECT current_revision, deleted_at FROM templates WHERE id = ?1",
                [template_id.to_string()],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?)),
            )
            .optional()?;
        let Some((current, deleted_at)) = current else {
            return Err(StorageError::NotFound {
                entity: "template",
                id: template_id.to_string(),
            });
        };
        if deleted_at.is_some() {
            return Err(StorageError::NotFound {
                entity: "template",
                id: template_id.to_string(),
            });
        }
        if current != expected_revision {
            return Err(StorageError::CasConflict {
                entity: "template",
                expected: expected_revision,
                current,
            });
        }
        let history_max: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(revision), 0) FROM template_revisions WHERE template_id = ?1",
            [template_id.to_string()],
            |row| row.get(0),
        )?;
        let revision = current.max(history_max) + 1;
        let id = Uuid::new_v4();
        let timestamp = now();
        transaction.execute(
            "INSERT INTO template_revisions(id, template_id, revision, blob_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id.to_string(), template_id.to_string(), revision, blob.hash, timestamp],
        )?;
        let changed = transaction.execute(
            "UPDATE templates SET current_revision = ?1, current_revision_id = ?2 WHERE id = ?3 AND current_revision = ?4",
            params![revision, id.to_string(), template_id.to_string(), expected_revision],
        )?;
        if changed != 1 {
            return Err(StorageError::CasConflict {
                entity: "template",
                expected: expected_revision,
                current,
            });
        }
        transaction.commit()?;
        Ok(TemplateRevision {
            id,
            template_id,
            revision,
            blob_hash: blob.hash,
            created_at: timestamp,
        })
    }

    /// Append a revision and update the display name in the same transaction.
    /// A name uniqueness error therefore cannot leave a new content revision
    /// without the requested metadata change.
    pub fn append_template_revision_with_name(
        &self,
        template_id: EntityId,
        expected_revision: i64,
        name: &str,
        content: &[u8],
    ) -> Result<TemplateRevision, StorageError> {
        let staged = self.blobs.prepare(content)?;
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let blob = self.publish_and_register_blob(&transaction, staged)?;
        let current = transaction
            .query_row(
                "SELECT current_revision, deleted_at FROM templates WHERE id = ?1",
                [template_id.to_string()],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?)),
            )
            .optional()?;
        let Some((current, deleted_at)) = current else {
            return Err(StorageError::NotFound {
                entity: "template",
                id: template_id.to_string(),
            });
        };
        if deleted_at.is_some() {
            return Err(StorageError::NotFound {
                entity: "template",
                id: template_id.to_string(),
            });
        }
        if current != expected_revision {
            return Err(StorageError::CasConflict {
                entity: "template",
                expected: expected_revision,
                current,
            });
        }
        let history_max: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(revision), 0) FROM template_revisions WHERE template_id = ?1",
            [template_id.to_string()],
            |row| row.get(0),
        )?;
        let revision = current.max(history_max) + 1;
        let id = Uuid::new_v4();
        let timestamp = now();
        transaction.execute(
            "INSERT INTO template_revisions(id, template_id, revision, blob_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id.to_string(), template_id.to_string(), revision, blob.hash, timestamp],
        )?;
        let changed = transaction.execute(
            "UPDATE templates SET name = ?1, current_revision = ?2, current_revision_id = ?3 WHERE id = ?4 AND current_revision = ?5",
            params![name, revision, id.to_string(), template_id.to_string(), expected_revision],
        )?;
        if changed != 1 {
            return Err(StorageError::CasConflict {
                entity: "template",
                expected: expected_revision,
                current,
            });
        }
        transaction.commit()?;
        Ok(TemplateRevision {
            id,
            template_id,
            revision,
            blob_hash: blob.hash,
            created_at: timestamp,
        })
    }

    pub fn read_template_revision(
        &self,
        template_id: EntityId,
        revision: i64,
    ) -> Result<Vec<u8>, StorageError> {
        let blob_hash = {
            let connection = self.lock()?;
            connection
                .query_row(
                    "SELECT blob_hash FROM template_revisions WHERE template_id = ?1 AND revision = ?2",
                    params![template_id.to_string(), revision],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
                .ok_or_else(|| StorageError::NotFound {
                    entity: "template revision",
                    id: format!("{template_id}:{revision}"),
                })?
        };
        self.read_blob(&blob_hash)
    }

    pub fn restore_template_revision(
        &self,
        template_id: EntityId,
        expected_revision: i64,
        source_revision: i64,
    ) -> Result<TemplateRevision, StorageError> {
        let bytes = self.read_template_revision(template_id, source_revision)?;
        self.append_template_revision(template_id, expected_revision, &bytes)
    }

    pub fn create_template_snapshot(
        &self,
        project_id: EntityId,
        template_id: EntityId,
        template_revision: i64,
    ) -> Result<TemplateSnapshot, StorageError> {
        let blob_hash = {
            let connection = self.lock()?;
            ensure_exists(&connection, "projects", project_id)?;
            connection
                .query_row(
                    "SELECT blob_hash FROM template_revisions WHERE template_id = ?1 AND revision = ?2",
                    params![template_id.to_string(), template_revision],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
                .ok_or_else(|| StorageError::NotFound {
                    entity: "template revision",
                    id: format!("{template_id}:{template_revision}"),
                })?
        };
        let connection = self.lock()?;
        if let Some(snapshot) = connection
            .query_row(
                "SELECT id, project_id, template_id, template_revision, blob_hash, created_at FROM template_snapshots WHERE project_id = ?1 AND template_id = ?2 AND template_revision = ?3",
                params![project_id.to_string(), template_id.to_string(), template_revision],
                template_snapshot_from_row,
            )
            .optional()?
        {
            return Ok(snapshot);
        }
        let id = Uuid::new_v4();
        let created_at = now();
        connection.execute(
            "INSERT INTO template_snapshots(id, project_id, template_id, template_revision, blob_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id.to_string(), project_id.to_string(), template_id.to_string(), template_revision, blob_hash, created_at],
        )?;
        Ok(TemplateSnapshot {
            id,
            project_id,
            template_id,
            template_revision,
            blob_hash,
            created_at,
        })
    }

    pub fn read_template_snapshot(&self, snapshot_id: EntityId) -> Result<Vec<u8>, StorageError> {
        let blob_hash = {
            let connection = self.lock()?;
            connection
                .query_row(
                    "SELECT blob_hash FROM template_snapshots WHERE id = ?1",
                    [snapshot_id.to_string()],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
                .ok_or_else(|| StorageError::NotFound {
                    entity: "template snapshot",
                    id: snapshot_id.to_string(),
                })?
        };
        self.read_blob(&blob_hash)
    }

    pub fn get_template_snapshot(
        &self,
        project_id: EntityId,
        template_id: EntityId,
        template_revision: i64,
    ) -> Result<TemplateSnapshot, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, project_id, template_id, template_revision, blob_hash, created_at FROM template_snapshots WHERE project_id = ?1 AND template_id = ?2 AND template_revision = ?3",
                params![project_id.to_string(), template_id.to_string(), template_revision],
                template_snapshot_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "template snapshot",
                id: format!("{project_id}:{template_id}:{template_revision}"),
            })
    }

    pub fn list_template_snapshots(
        &self,
        project_id: EntityId,
    ) -> Result<Vec<TemplateSnapshot>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, project_id, template_id, template_revision, blob_hash, created_at FROM template_snapshots WHERE project_id = ?1 ORDER BY created_at, id",
        )?;
        let rows = statement.query_map([project_id.to_string()], template_snapshot_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn save_wizard_draft(
        &self,
        draft: &ProjectWizardDraft,
    ) -> Result<ProjectWizardDraft, StorageError> {
        let payload = serde_json::to_string(draft).map_err(|error| {
            StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                error.to_string(),
            ))
        })?;
        let connection = self.lock()?;
        let timestamp = now();
        connection.execute(
            "INSERT INTO wizard_drafts(id, step, payload_json, created_at, updated_at, revision) VALUES (?1, ?2, ?3, ?4, ?4, 1) ON CONFLICT(id) DO UPDATE SET step = excluded.step, payload_json = excluded.payload_json, updated_at = excluded.updated_at, revision = wizard_drafts.revision + 1",
            params![draft.id.to_string(), draft.step, payload, timestamp],
        )?;
        let revision: i64 = connection.query_row(
            "SELECT revision FROM wizard_drafts WHERE id = ?1",
            [draft.id.to_string()],
            |row| row.get(0),
        )?;
        let mut saved = draft.clone();
        saved.created_at = connection.query_row(
            "SELECT created_at FROM wizard_drafts WHERE id = ?1",
            [draft.id.to_string()],
            |row| row.get(0),
        )?;
        saved.updated_at = timestamp;
        saved.revision = revision;
        Ok(saved)
    }

    pub fn get_wizard_draft(
        &self,
        draft_id: EntityId,
    ) -> Result<Option<ProjectWizardDraft>, StorageError> {
        let connection = self.lock()?;
        let payload = connection
            .query_row(
                "SELECT payload_json, created_at, updated_at, revision FROM wizard_drafts WHERE id = ?1",
                [draft_id.to_string()],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?, row.get::<_, i64>(3)?)),
            )
            .optional()?;
        payload
            .map(|(value, created_at, updated_at, revision)| {
                let mut draft: ProjectWizardDraft =
                    serde_json::from_str(&value).map_err(|error| {
                        StorageError::Io(io::Error::new(
                            io::ErrorKind::InvalidData,
                            error.to_string(),
                        ))
                    })?;
                draft.created_at = created_at;
                draft.updated_at = updated_at;
                draft.revision = revision;
                Ok(draft)
            })
            .transpose()
    }

    /// A source belongs to a hidden draft project until creation promotes it.
    /// This keeps the source revision contracts intact without exposing empty
    /// projects or leaving detached source rows behind.
    pub fn ensure_wizard_source(&self, draft_id: EntityId) -> Result<Source, StorageError> {
        let source_id = {
            let connection = self.lock()?;
            let transaction = connection.unchecked_transaction()?;
            let draft_exists: Option<i64> = transaction
                .query_row(
                    "SELECT 1 FROM wizard_drafts WHERE id = ?1",
                    [draft_id.to_string()],
                    |row| row.get(0),
                )
                .optional()?;
            if draft_exists.is_none() {
                let timestamp = now();
                let payload = serde_json::json!({
                    "id": draft_id,
                    "step": 1,
                    "projectName": "",
                    "sourceId": null,
                    "sourceRevision": null,
                    "splitRevision": null,
                    "modelId": null,
                    "summaryModelId": null,
                    "rewriteModelId": null,
                    "summaryTemplateId": null,
                    "summaryTemplateRevision": null,
                    "rewriteTemplateId": null,
                    "rewriteTemplateRevision": null,
                    "templateId": null,
                    "templateRevision": null,
                    "mode": "semi_automatic",
                    "processingMode": "semi_automatic",
                    "autoRetryCount": 3,
                    "concurrency": 4,
                    "targetCharacters": 5000,
                    "idempotencyKey": "",
                    "createdAt": timestamp,
                    "updatedAt": timestamp,
                    "revision": 1
                })
                .to_string();
                transaction.execute(
                    "INSERT INTO wizard_drafts(id, step, payload_json, created_at, updated_at, revision) VALUES (?1, 1, ?2, ?3, ?3, 1)",
                    params![draft_id.to_string(), payload, timestamp],
                )?;
            }
            if let Some(source_id) = transaction
                .query_row(
                    "SELECT source_id FROM wizard_sources WHERE draft_id = ?1",
                    [draft_id.to_string()],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
            {
                parse_id(&source_id)?
            } else {
                let project_id = Uuid::new_v4();
                let source_id = Uuid::new_v4();
                let timestamp = now();
                transaction.execute(
                    "INSERT INTO projects(id, name, created_at, updated_at, revision) VALUES (?1, ?2, ?3, ?3, 1)",
                    params![project_id.to_string(), format!("__wizard_{draft_id}"), timestamp],
                )?;
                transaction.execute(
                    "INSERT INTO sources(id, project_id, current_revision) VALUES (?1, ?2, 0)",
                    params![source_id.to_string(), project_id.to_string()],
                )?;
                transaction.execute(
                    "INSERT INTO wizard_sources(draft_id, project_id, source_id) VALUES (?1, ?2, ?3)",
                    params![draft_id.to_string(), project_id.to_string(), source_id.to_string()],
                )?;
                transaction.commit()?;
                source_id
            }
        };
        self.get_source(source_id)
    }

    pub fn delete_wizard_draft(&self, draft_id: EntityId) -> Result<(), StorageError> {
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        let project_id: Option<String> = transaction
            .query_row(
                "SELECT project_id FROM wizard_sources WHERE draft_id = ?1",
                [draft_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        transaction.execute(
            "DELETE FROM wizard_drafts WHERE id = ?1",
            [draft_id.to_string()],
        )?;
        if let Some(project_id) = project_id {
            blob_cleanup::queue_project_blobs(&transaction, &project_id)?;
            transaction.execute("DELETE FROM projects WHERE id = ?1", [project_id])?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Atomically creates a project configuration snapshot.  It validates all
    /// referenced immutable revisions inside the same SQLite transaction and
    /// uses a unique idempotency key so retries return the original snapshot.
    pub fn create_project_snapshot(
        &self,
        request: &ProjectCreationRequest,
    ) -> Result<ProjectSnapshot, StorageError> {
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        if let Some(existing) = transaction
            .query_row(
                "SELECT id, project_id, source_id, source_revision, split_revision, model_id, model_revision, model_config_json, template_id, template_revision, template_snapshot_id, mode, concurrency, target_characters, config_json, idempotency_key, created_at FROM project_snapshots WHERE idempotency_key = ?1",
                [&request.idempotency_key],
                project_snapshot_from_row,
            )
            .optional()?
        {
            transaction.commit()?;
            return Ok(existing);
        }
        let mode = match request.mode.trim().to_ascii_lowercase().as_str() {
            "automatic" | "auto" => "automatic",
            "semi_automatic" | "semi-automatic" | "semi-auto" | "semiautomatic" => "semi_automatic",
            _ => "",
        };
        if mode.is_empty()
            || !(1..=64).contains(&request.concurrency)
            || !(300..=20_000).contains(&request.target_characters)
        {
            return Err(StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                "processing mode must be semi_automatic or automatic; concurrency must be 1..64 and target characters 300..20000",
            )));
        }
        let source_state = transaction
            .query_row(
                "SELECT current_revision, current_split_revision FROM sources WHERE id = ?1",
                [request.source_id.to_string()],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "source",
                id: request.source_id.to_string(),
            })?;
        if source_state.0 != request.source_revision {
            return Err(StorageError::CasConflict {
                entity: "source",
                expected: request.source_revision,
                current: source_state.0,
            });
        }
        if source_state.1 != request.split_revision {
            return Err(StorageError::CasConflict {
                entity: "split revision",
                expected: request.split_revision,
                current: source_state.1,
            });
        }
        let split_source_revision: i64 = transaction.query_row(
            "SELECT source_revision FROM split_revisions WHERE source_id = ?1 AND revision = ?2",
            params![request.source_id.to_string(), request.split_revision],
            |row| row.get(0),
        ).optional()?.ok_or_else(|| StorageError::NotFound {
            entity: "split revision",
            id: format!("{}:{}", request.source_id, request.split_revision),
        })?;
        if split_source_revision != request.source_revision {
            return Err(StorageError::CasConflict {
                entity: "split revision",
                expected: request.source_revision,
                current: split_source_revision,
            });
        }
        let (model_revision, model_config_json): (i64, String) = transaction
            .query_row(
                "SELECT revision, config_json FROM models WHERE id = ?1",
                [request.model_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "model",
                id: request.model_id.to_string(),
            })?;
        // `model_id` remains the legacy/rewrite binding.  New clients may
        // carry an independent summaryModelId in config_json; keep both role
        // bindings in the immutable snapshot without adding database columns.
        let mut snapshot_config = serde_json::from_str::<serde_json::Value>(&request.config_json)
            .map_err(|error| {
            StorageError::InvalidPipelineConfig(format!(
                "project config snapshot JSON is invalid: {error}"
            ))
        })?;
        if ["summaryTemplateDocument", "rewriteTemplateDocument"]
            .iter()
            .filter_map(|key| snapshot_config.get(key))
            .any(contains_secret_key_value)
        {
            return Err(StorageError::InvalidPipelineConfig(
                "project prompt documents must not contain raw credentials".to_owned(),
            ));
        }
        let Some(snapshot_object) = snapshot_config.as_object_mut() else {
            return Err(StorageError::InvalidPipelineConfig(
                "project config snapshot must be a JSON object".to_owned(),
            ));
        };
        let auto_retry_count = snapshot_object
            .get("autoRetryCount")
            .or_else(|| snapshot_object.get("auto_retry_count"))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(renovel_domain::DEFAULT_AUTO_RETRY_COUNT);
        if !(0..=10).contains(&auto_retry_count) {
            return Err(StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                "automatic retry count must be between 0 and 10",
            )));
        }
        snapshot_object.insert(
            "mode".to_owned(),
            serde_json::Value::String(mode.to_owned()),
        );
        snapshot_object.insert(
            "processingMode".to_owned(),
            serde_json::Value::String(mode.to_owned()),
        );
        snapshot_object.insert(
            "autoRetryCount".to_owned(),
            serde_json::Value::from(auto_retry_count),
        );
        let rewrite_model_id_value = snapshot_object
            .get("rewriteModelId")
            .or_else(|| snapshot_object.get("rewrite_model_id"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let rewrite_model_id = match rewrite_model_id_value {
            Some(value) => Uuid::parse_str(&value).map_err(|_| {
                StorageError::InvalidPipelineConfig(
                    "rewriteModelId must be a valid model ID".to_owned(),
                )
            })?,
            None => request.model_id,
        };
        if rewrite_model_id != request.model_id {
            return Err(StorageError::InvalidPipelineConfig(
                "rewriteModelId must match modelId".to_owned(),
            ));
        }
        let summary_model_id_value = snapshot_object
            .get("summaryModelId")
            .or_else(|| snapshot_object.get("summary_model_id"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let summary_model_id = match summary_model_id_value {
            Some(value) => Uuid::parse_str(&value).map_err(|_| {
                StorageError::InvalidPipelineConfig(
                    "summaryModelId must be a valid model ID".to_owned(),
                )
            })?,
            None => request.model_id,
        };
        let (summary_model_revision, summary_model_config_json): (i64, String) = transaction
            .query_row(
                "SELECT revision, config_json FROM models WHERE id = ?1",
                [summary_model_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "summary model",
                id: summary_model_id.to_string(),
            })?;
        snapshot_object.insert(
            "modelId".to_owned(),
            serde_json::Value::String(request.model_id.to_string()),
        );
        snapshot_object.insert(
            "rewriteModelId".to_owned(),
            serde_json::Value::String(request.model_id.to_string()),
        );
        snapshot_object.insert(
            "rewriteModelRevision".to_owned(),
            serde_json::Value::from(model_revision),
        );
        snapshot_object.insert(
            "rewriteModelConfig".to_owned(),
            serde_json::from_str(&model_config_json).unwrap_or(serde_json::Value::Null),
        );
        snapshot_object.insert(
            "summaryModelId".to_owned(),
            serde_json::Value::String(summary_model_id.to_string()),
        );
        snapshot_object.insert(
            "summaryModelRevision".to_owned(),
            serde_json::Value::from(summary_model_revision),
        );
        snapshot_object.insert(
            "summaryModelConfig".to_owned(),
            serde_json::from_str(&summary_model_config_json).unwrap_or(serde_json::Value::Null),
        );
        let template_snapshot_config = snapshot_config.clone();
        let snapshot_object = template_snapshot_config.as_object().ok_or_else(|| {
            StorageError::InvalidPipelineConfig(
                "project config snapshot must be a JSON object".to_owned(),
            )
        })?;
        let read_template_binding = |role: &str,
                                     fallback_id: EntityId,
                                     fallback_revision: i64|
         -> Result<(EntityId, i64), StorageError> {
            let (id_key, legacy_id_key, revision_key, legacy_revision_key) = if role == "summary" {
                (
                    "summaryTemplateId",
                    "summary_template_id",
                    "summaryTemplateRevision",
                    "summary_template_revision",
                )
            } else {
                (
                    "rewriteTemplateId",
                    "rewrite_template_id",
                    "rewriteTemplateRevision",
                    "rewrite_template_revision",
                )
            };
            let id_value = snapshot_object
                .get(id_key)
                .or_else(|| snapshot_object.get(legacy_id_key))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let revision_value = snapshot_object
                .get(revision_key)
                .or_else(|| snapshot_object.get(legacy_revision_key))
                .and_then(serde_json::Value::as_i64);
            match (id_value, revision_value) {
                (None, None) => Ok((fallback_id, fallback_revision)),
                (Some(id), Some(revision)) if revision >= 1 => Uuid::parse_str(id)
                    .map(|template_id| (template_id, revision))
                    .map_err(|_| {
                        StorageError::InvalidPipelineConfig(format!(
                            "{role}TemplateId must be a valid template ID"
                        ))
                    }),
                _ => Err(StorageError::InvalidPipelineConfig(format!(
                    "{role}TemplateId and {role}TemplateRevision must be provided together"
                ))),
            }
        };
        let (rewrite_template_id, rewrite_template_revision) =
            read_template_binding("rewrite", request.template_id, request.template_revision)?;
        if rewrite_template_id != request.template_id
            || rewrite_template_revision != request.template_revision
        {
            return Err(StorageError::InvalidPipelineConfig(
                "rewrite template must match templateId/templateRevision".to_owned(),
            ));
        }
        let (summary_template_id, summary_template_revision) =
            read_template_binding("summary", rewrite_template_id, rewrite_template_revision)?;
        let rewrite_template_blob_hash: String = transaction
            .query_row(
                "SELECT blob_hash FROM template_revisions WHERE template_id = ?1 AND revision = ?2",
                params![rewrite_template_id.to_string(), rewrite_template_revision],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "template revision",
                id: format!("{}:{}", rewrite_template_id, rewrite_template_revision),
            })?;
        let summary_template_blob_hash: String = transaction
            .query_row(
                "SELECT blob_hash FROM template_revisions WHERE template_id = ?1 AND revision = ?2",
                params![summary_template_id.to_string(), summary_template_revision],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "summary template revision",
                id: format!("{}:{}", summary_template_id, summary_template_revision),
            })?;
        let project_id = Uuid::new_v4();
        let snapshot_id = Uuid::new_v4();
        let template_snapshot_id = Uuid::new_v4();
        let summary_template_snapshot_id = if summary_template_id == rewrite_template_id
            && summary_template_revision == rewrite_template_revision
        {
            template_snapshot_id
        } else {
            Uuid::new_v4()
        };
        let snapshot_object = snapshot_config.as_object_mut().ok_or_else(|| {
            StorageError::InvalidPipelineConfig(
                "project config snapshot must be a JSON object".to_owned(),
            )
        })?;
        snapshot_object.insert(
            "templateId".to_owned(),
            serde_json::Value::String(rewrite_template_id.to_string()),
        );
        snapshot_object.insert(
            "templateRevision".to_owned(),
            serde_json::Value::from(rewrite_template_revision),
        );
        snapshot_object.insert(
            "rewriteTemplateId".to_owned(),
            serde_json::Value::String(rewrite_template_id.to_string()),
        );
        snapshot_object.insert(
            "rewriteTemplateRevision".to_owned(),
            serde_json::Value::from(rewrite_template_revision),
        );
        snapshot_object.insert(
            "rewriteTemplateSnapshotId".to_owned(),
            serde_json::Value::String(template_snapshot_id.to_string()),
        );
        snapshot_object.insert(
            "summaryTemplateId".to_owned(),
            serde_json::Value::String(summary_template_id.to_string()),
        );
        snapshot_object.insert(
            "summaryTemplateRevision".to_owned(),
            serde_json::Value::from(summary_template_revision),
        );
        snapshot_object.insert(
            "summaryTemplateSnapshotId".to_owned(),
            serde_json::Value::String(summary_template_snapshot_id.to_string()),
        );
        let snapshot_config_json = serde_json::to_string(&snapshot_config).map_err(|error| {
            StorageError::InvalidPipelineConfig(format!(
                "project config snapshot is invalid: {error}"
            ))
        })?;
        let timestamp = now();
        transaction.execute(
            "INSERT INTO projects(id, name, created_at, updated_at, revision) VALUES (?1, ?2, ?3, ?3, 1)",
            params![project_id.to_string(), request.project_name.trim(), timestamp],
        )?;
        let staging_source = transaction
            .query_row(
                "SELECT draft_id, project_id FROM wizard_sources WHERE source_id = ?1",
                [request.source_id.to_string()],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?;
        let promoted_draft_id = staging_source
            .as_ref()
            .map(|(draft_id, _)| draft_id.clone());
        if let Some((draft_id, staging_project_id)) = staging_source {
            transaction.execute(
                "UPDATE sources SET project_id = ?1 WHERE id = ?2",
                params![project_id.to_string(), request.source_id.to_string()],
            )?;
            // Source revisions carry the staging project as their own foreign
            // key. Move them before deleting the hidden draft project or the
            // project's ON DELETE CASCADE would erase the imported source
            // immediately after a successful wizard create.
            transaction.execute(
                "UPDATE source_revisions SET project_id = ?1 WHERE source_id = ?2",
                params![project_id.to_string(), request.source_id.to_string()],
            )?;
            transaction.execute("DELETE FROM wizard_sources WHERE draft_id = ?1", [draft_id])?;
            transaction.execute("DELETE FROM projects WHERE id = ?1", [staging_project_id])?;
        }
        transaction.execute(
            "INSERT INTO template_snapshots(id, project_id, template_id, template_revision, blob_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![template_snapshot_id.to_string(), project_id.to_string(), rewrite_template_id.to_string(), rewrite_template_revision, rewrite_template_blob_hash, timestamp],
        )?;
        if summary_template_snapshot_id != template_snapshot_id {
            transaction.execute(
                "INSERT INTO template_snapshots(id, project_id, template_id, template_revision, blob_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![summary_template_snapshot_id.to_string(), project_id.to_string(), summary_template_id.to_string(), summary_template_revision, summary_template_blob_hash, timestamp],
            )?;
        }
        transaction.execute(
            "INSERT INTO project_snapshots(id, project_id, source_id, source_revision, split_revision, model_id, model_revision, model_config_json, template_id, template_revision, template_snapshot_id, mode, concurrency, target_characters, config_json, idempotency_key, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            params![snapshot_id.to_string(), project_id.to_string(), request.source_id.to_string(), request.source_revision, request.split_revision, request.model_id.to_string(), model_revision, model_config_json, request.template_id.to_string(), request.template_revision, template_snapshot_id.to_string(), mode, request.concurrency, request.target_characters, snapshot_config_json, request.idempotency_key, timestamp],
        )?;
        if let Some(draft_id) = promoted_draft_id {
            transaction.execute("DELETE FROM wizard_drafts WHERE id = ?1", [draft_id])?;
        }
        transaction.commit()?;
        Ok(ProjectSnapshot {
            id: snapshot_id,
            project_id,
            source_id: request.source_id,
            source_revision: request.source_revision,
            split_revision: request.split_revision,
            model_id: request.model_id,
            model_revision,
            model_config_json,
            template_id: rewrite_template_id,
            template_revision: rewrite_template_revision,
            template_snapshot_id,
            mode: mode.to_owned(),
            concurrency: request.concurrency,
            target_characters: request.target_characters,
            config_json: snapshot_config_json,
            idempotency_key: request.idempotency_key.clone(),
            created_at: timestamp,
        })
    }

    pub fn find_project_snapshot_by_creation_key(
        &self,
        key: &str,
    ) -> Result<Option<ProjectSnapshot>, StorageError> {
        let connection = self.read_lock()?;
        Ok(connection.query_row(
            "SELECT id, project_id, source_id, source_revision, split_revision, model_id, model_revision, model_config_json, template_id, template_revision, template_snapshot_id, mode, concurrency, target_characters, config_json, idempotency_key, created_at FROM project_snapshots WHERE idempotency_key = ?1",
            [key],
            project_snapshot_from_row,
        ).optional()?)
    }

    pub fn get_project_snapshot(
        &self,
        project_id: EntityId,
    ) -> Result<ProjectSnapshot, StorageError> {
        let connection = self.read_lock()?;
        connection.query_row(
            "SELECT id, project_id, source_id, source_revision, split_revision, model_id, model_revision, model_config_json, template_id, template_revision, template_snapshot_id, mode, concurrency, target_characters, config_json, idempotency_key, created_at FROM project_snapshots WHERE project_id = ?1",
            [project_id.to_string()],
            project_snapshot_from_row,
        ).optional()?.ok_or_else(|| StorageError::NotFound {
            entity: "project snapshot",
            id: project_id.to_string(),
        })
    }

    pub fn create_model(
        &self,
        provider: &str,
        model_id: &str,
        display_name: &str,
        config_json: &str,
    ) -> Result<Model, StorageError> {
        Ok(self
            .create_model_with_connection(provider, model_id, display_name, config_json, None)?
            .model)
    }

    /// Check name availability before a host writes a replacement credential.
    /// The unique database constraint remains authoritative for concurrent writes.
    pub fn check_model_name_available(
        &self,
        display_name: &str,
        model_id: Option<EntityId>,
    ) -> Result<(), StorageError> {
        let connection = self.lock()?;
        ensure_model_name_available(&connection, display_name, model_id)
    }

    /// Create a model while keeping its credential reference outside the
    /// model configuration JSON.  `config_json` must be a JSON object without
    /// secret-looking fields; callers store the actual credential in their
    /// platform secret store before invoking the provider.
    pub fn create_model_with_connection(
        &self,
        provider: &str,
        model_id: &str,
        display_name: &str,
        config_json: &str,
        credential_ref: Option<&str>,
    ) -> Result<ModelRecord, StorageError> {
        validate_model_fields(provider, model_id, display_name)?;
        validate_model_config(config_json)?;
        let normalized = model_config_with_image_capability(provider, model_id, config_json)?;
        let config_json = normalized.as_ref();
        let id = Uuid::new_v4();
        let config_hash = digest(config_json.as_bytes());
        let credential_ref = credential_ref.unwrap_or_default();
        let connection = self.lock()?;
        ensure_model_name_available(&connection, display_name, None)?;
        connection.execute(
            "INSERT INTO models(id, provider, model_id, display_name, config_json, revision, credential_ref, is_default, config_hash) VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, 0, ?7)",
            params![id.to_string(), provider.trim(), model_id.trim(), display_name.trim(), config_json, credential_ref, config_hash],
        ).map_err(|error| model_write_error(error, display_name))?;
        Ok(ModelRecord {
            model: Model {
                id,
                provider: provider.trim().to_owned(),
                model_id: model_id.trim().to_owned(),
                display_name: display_name.trim().to_owned(),
                config_json: config_json.to_owned(),
                revision: 1,
            },
            credential_ref: (!credential_ref.is_empty()).then(|| credential_ref.to_owned()),
            is_default: false,
            config_hash,
        })
    }

    /// Update a model with compare-and-swap semantics.  The credential
    /// reference may be retained by passing `None`.
    #[allow(clippy::too_many_arguments)]
    pub fn update_model_with_connection(
        &self,
        model_id: EntityId,
        expected_revision: i64,
        provider: &str,
        model_name: &str,
        display_name: &str,
        config_json: &str,
        credential_ref: Option<&str>,
    ) -> Result<ModelRecord, StorageError> {
        validate_model_fields(provider, model_name, display_name)?;
        validate_model_config(config_json)?;
        let normalized = model_config_with_image_capability(provider, model_name, config_json)?;
        let config_json = normalized.as_ref();
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        let current = transaction
            .query_row(
                "SELECT revision, credential_ref, is_default FROM models WHERE id = ?1 AND deleted_at IS NULL",
                [model_id.to_string()],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "model",
                id: model_id.to_string(),
            })?;
        if current.0 != expected_revision {
            return Err(StorageError::CasConflict {
                entity: "model",
                expected: expected_revision,
                current: current.0,
            });
        }
        ensure_model_name_available(&*transaction, display_name, Some(model_id))?;
        let next_revision = expected_revision + 1;
        let credential_ref = credential_ref.unwrap_or(current.1.as_str());
        let config_hash = digest(config_json.as_bytes());
        transaction.execute(
            "UPDATE models SET provider = ?1, model_id = ?2, display_name = ?3, config_json = ?4, revision = ?5, credential_ref = ?6, config_hash = ?7 WHERE id = ?8 AND revision = ?9",
            params![provider.trim(), model_name.trim(), display_name.trim(), config_json, next_revision, credential_ref, config_hash, model_id.to_string(), expected_revision],
        ).map_err(|error| model_write_error(error, display_name))?;
        transaction.commit()?;
        Ok(ModelRecord {
            model: Model {
                id: model_id,
                provider: provider.trim().to_owned(),
                model_id: model_name.trim().to_owned(),
                display_name: display_name.trim().to_owned(),
                config_json: config_json.to_owned(),
                revision: next_revision,
            },
            credential_ref: (!credential_ref.is_empty()).then(|| credential_ref.to_owned()),
            is_default: current.2 != 0,
            config_hash,
        })
    }

    /// Soft delete a model after checking the caller's revision.  SQLite's
    /// foreign key keeps snapshots from losing their model provenance.
    pub fn delete_model(
        &self,
        model_id: EntityId,
        expected_revision: i64,
    ) -> Result<(), StorageError> {
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        let current: (i64, String) = transaction
            .query_row(
                "SELECT revision, display_name FROM models WHERE id = ?1",
                [model_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "model",
                id: model_id.to_string(),
            })?;
        if current.0 != expected_revision {
            return Err(StorageError::CasConflict {
                entity: "model",
                expected: expected_revision,
                current: current.0,
            });
        }
        let changed = transaction.execute(
            "UPDATE models SET deleted_at = ?1, is_default = 0, display_name = display_name || ' (已删除 ' || substr(id, 1, 8) || ')' WHERE id = ?2 AND revision = ?3 AND deleted_at IS NULL",
            params![now(), model_id.to_string(), expected_revision],
        )?;
        if changed != 1 {
            return Err(StorageError::CasConflict {
                entity: "model",
                expected: expected_revision,
                current: current.0,
            });
        }
        transaction.execute(
            "UPDATE global_config SET provider_json=json_remove(provider_json,
                CASE WHEN json_extract(provider_json,'$.defaults.videoModelId')=?1
                    THEN '$.defaults.videoModelId' ELSE '$.defaults.visionModelId' END),
             revision=revision+1,updated_at=?2 WHERE id=1 AND json_valid(provider_json)
             AND (json_extract(provider_json,'$.defaults.videoModelId')=?1
                OR json_extract(provider_json,'$.defaults.visionModelId')=?1)",
            params![model_id.to_string(), now()],
        )?;
        transaction.commit()?;
        drop(connection);
        self.mark_sync_deleted(
            SyncScope::Models,
            "model",
            &model_id.to_string(),
            &current.1,
        )?;
        Ok(())
    }

    /// Make one model the default.  The default marker is metadata and does
    /// not mutate the model's configuration revision, so snapshots retain the
    /// exact config revision they were created with.
    pub fn set_default_model(&self, model_id: EntityId) -> Result<ModelRecord, StorageError> {
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        let exists = transaction
            .query_row(
                "SELECT 1 FROM models WHERE id = ?1 AND deleted_at IS NULL",
                [model_id.to_string()],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(StorageError::NotFound {
                entity: "model",
                id: model_id.to_string(),
            });
        }
        transaction.execute("UPDATE models SET is_default = 0", [])?;
        transaction.execute(
            "UPDATE models SET is_default = 1 WHERE id = ?1",
            [model_id.to_string()],
        )?;
        transaction.commit()?;
        drop(connection);
        self.get_model_record(model_id)
    }

    pub fn get_model_record(&self, model_id: EntityId) -> Result<ModelRecord, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, provider, model_id, display_name, config_json, revision, credential_ref, is_default, config_hash FROM models WHERE id = ?1",
                [model_id.to_string()],
                model_record_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "model",
                id: model_id.to_string(),
            })
    }

    pub fn list_model_records(&self) -> Result<Vec<ModelRecord>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, provider, model_id, display_name, config_json, revision, credential_ref, is_default, config_hash FROM models WHERE deleted_at IS NULL ORDER BY is_default DESC, display_name, id",
        )?;
        let rows = statement.query_map([], model_record_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(|mut record| {
                if record.config_hash.is_empty() {
                    record.config_hash = digest(record.model.config_json.as_bytes());
                }
                Ok(record)
            })
            .collect()
    }

    pub fn get_model(&self, model_id: EntityId) -> Result<Model, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, provider, model_id, display_name, config_json, revision FROM models WHERE id = ?1",
                [model_id.to_string()],
                model_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "model",
                id: model_id.to_string(),
            })
    }

    pub fn list_models(&self) -> Result<Vec<Model>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, provider, model_id, display_name, config_json, revision FROM models WHERE deleted_at IS NULL ORDER BY display_name, id",
        )?;
        let rows = statement.query_map([], model_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn create_run(
        &self,
        project_id: EntityId,
        status: &str,
        config_json: &str,
    ) -> Result<Run, StorageError> {
        let id = Uuid::new_v4();
        let connection = self.lock()?;
        ensure_exists(&connection, "projects", project_id)?;
        connection.execute(
            "INSERT INTO runs(id, project_id, status, config_json, revision) VALUES (?1, ?2, ?3, ?4, 1)",
            params![id.to_string(), project_id.to_string(), status, config_json],
        )?;
        Ok(Run {
            id,
            project_id,
            status: status.to_owned(),
            config_json: config_json.to_owned(),
            revision: 1,
        })
    }

    pub fn create_job(
        &self,
        run_id: EntityId,
        stage: &str,
        status: &str,
        idempotency_key: &str,
    ) -> Result<Job, StorageError> {
        let id = Uuid::new_v4();
        let connection = self.lock()?;
        ensure_exists(&connection, "runs", run_id)?;
        connection.execute(
            "INSERT INTO jobs(id, run_id, stage, status, attempt, idempotency_key, revision) VALUES (?1, ?2, ?3, ?4, 0, ?5, 1)",
            params![id.to_string(), run_id.to_string(), stage, status, idempotency_key],
        )?;
        Ok(Job {
            id,
            run_id,
            stage: stage.to_owned(),
            status: status.to_owned(),
            attempt: 0,
            idempotency_key: idempotency_key.to_owned(),
            revision: 1,
        })
    }

    pub fn create_result(
        &self,
        job_id: EntityId,
        input_hash: &str,
        status: &str,
        content: &[u8],
    ) -> Result<ResultRecord, StorageError> {
        let staged = self.blobs.prepare(content)?;
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure_exists(&transaction, "jobs", job_id)?;
        let blob = self.publish_and_register_blob(&transaction, staged)?;
        let id = Uuid::new_v4();
        transaction.execute(
            "INSERT INTO results(id, job_id, blob_hash, input_hash, status, revision) VALUES (?1, ?2, ?3, ?4, ?5, 1)",
            params![id.to_string(), job_id.to_string(), blob.hash, input_hash, status],
        )?;
        transaction.commit()?;
        Ok(ResultRecord {
            id,
            job_id,
            blob_hash: blob.hash,
            input_hash: input_hash.to_owned(),
            status: status.to_owned(),
            revision: 1,
        })
    }

    /// Start one durable write run and acquire the project's database lock in
    /// the same transaction. Repeating the idempotency key returns the first
    /// run, while a different key is rejected until the active run reaches a
    /// terminal or paused state.
    pub fn start_pipeline_run(
        &self,
        project_id: EntityId,
        snapshot_json: &str,
        idempotency_key: &str,
        jobs: &[PipelineJobSpec],
    ) -> Result<PipelineRun, StorageError> {
        self.start_pipeline_run_internal(project_id, None, snapshot_json, idempotency_key, jobs)
    }

    /// Start a run bound to an immutable project snapshot. The snapshot row
    /// is checked before the run is inserted and is protected by a foreign
    /// key, so a run cannot silently execute against a later configuration.
    pub fn start_pipeline_run_for_snapshot(
        &self,
        snapshot: &ProjectSnapshot,
        idempotency_key: &str,
        jobs: &[PipelineJobSpec],
    ) -> Result<PipelineRun, StorageError> {
        let stored = self.get_project_snapshot(snapshot.project_id)?;
        if stored.id != snapshot.id || stored.config_json != snapshot.config_json {
            return Err(StorageError::InvalidPipelineConfig(
                "project snapshot does not match the persisted immutable snapshot".to_owned(),
            ));
        }
        self.start_pipeline_run_internal(
            snapshot.project_id,
            Some(snapshot.id),
            &snapshot.config_json,
            idempotency_key,
            jobs,
        )
    }

    fn start_pipeline_run_internal(
        &self,
        project_id: EntityId,
        snapshot_id: Option<EntityId>,
        snapshot_json: &str,
        idempotency_key: &str,
        jobs: &[PipelineJobSpec],
    ) -> Result<PipelineRun, StorageError> {
        if idempotency_key.trim().is_empty() {
            return Err(StorageError::InvalidPipelineConfig(
                "idempotency key is required".to_owned(),
            ));
        }
        if jobs.is_empty() {
            return Err(StorageError::InvalidPipelineConfig(
                "at least one pipeline job is required".to_owned(),
            ));
        }
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        ensure_exists(&transaction, "projects", project_id)?;
        if let Some(existing) = transaction
            .query_row(
                "SELECT id, project_id, generation, status, snapshot_id, snapshot_hash, snapshot_json, idempotency_key, stop_requested, created_at, updated_at, revision FROM pipeline_runs WHERE idempotency_key = ?1",
                [idempotency_key],
                pipeline_run_from_row,
            )
            .optional()?
        {
            transaction.commit()?;
            return Ok(existing);
        }
        ensure_project_unlocked_tx(&transaction, project_id)?;
        let generation: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(generation), 0) + 1 FROM pipeline_runs WHERE project_id = ?1",
            [project_id.to_string()],
            |row| row.get(0),
        )?;
        let run_id = Uuid::new_v4();
        let timestamp = now();
        let snapshot_hash = digest(snapshot_json.as_bytes());
        if let Err(error) = transaction.execute(
            "INSERT INTO pipeline_runs(id, project_id, generation, status, snapshot_id, snapshot_hash, snapshot_json, idempotency_key, stop_requested, created_at, updated_at, revision) VALUES (?1, ?2, ?3, 'running', ?4, ?5, ?6, ?7, 0, ?8, ?8, 1)",
            params![run_id.to_string(), project_id.to_string(), generation, snapshot_id.map(|value| value.to_string()), snapshot_hash, snapshot_json, idempotency_key, timestamp],
        ) {
            transaction.rollback()?;
            drop(connection);
            if let Some(existing) = self
                .lock()?
                .query_row(
                    "SELECT id, project_id, generation, status, snapshot_id, snapshot_hash, snapshot_json, idempotency_key, stop_requested, created_at, updated_at, revision FROM pipeline_runs WHERE idempotency_key = ?1",
                    [idempotency_key],
                    pipeline_run_from_row,
                )
                .optional()?
            {
                return Ok(existing);
            }
            return Err(error.into());
        }
        if let Err(error) = transaction.execute(
            "INSERT INTO pipeline_project_locks(project_id, run_id, generation, acquired_at) VALUES (?1, ?2, ?3, ?4)",
            params![project_id.to_string(), run_id.to_string(), generation, timestamp],
        ) {
            transaction.rollback()?;
            drop(connection);
            if let Some(existing) = self
                .lock()?
                .query_row(
                    "SELECT id, project_id, generation, status, snapshot_id, snapshot_hash, snapshot_json, idempotency_key, stop_requested, created_at, updated_at, revision FROM pipeline_runs WHERE idempotency_key = ?1",
                    [idempotency_key],
                    pipeline_run_from_row,
                )
                .optional()?
            {
                return Ok(existing);
            }
            if let Some(run_id) = self
                .lock()?
                .query_row(
                    "SELECT run_id FROM pipeline_project_locks WHERE project_id = ?1",
                    [project_id.to_string()],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
            {
                return Err(StorageError::ProjectRunLocked {
                    project_id,
                    run_id: parse_id(&run_id)?,
                });
            }
            return Err(error.into());
        }
        transaction.execute(
            "INSERT INTO project_operation_locks(project_id, lock_id, kind, reason, affected_chapters, acquired_at) VALUES (?1, ?2, 'pipeline', 'pipeline run is active', ?3, ?4)",
            params![project_id.to_string(), run_id.to_string(), jobs.len() as i64, timestamp],
        )?;
        for (index, job) in jobs.iter().enumerate() {
            if job.stage.trim().is_empty()
                || job.idempotency_key.trim().is_empty()
                || job.input_hash.trim().is_empty()
            {
                return Err(StorageError::InvalidPipelineConfig(
                    "job stage, input hash, and idempotency key are required".to_owned(),
                ));
            }
            let position = if job.position == 0 && index > 0 {
                index as i64
            } else {
                job.position
            };
            transaction.execute(
                "INSERT INTO pipeline_jobs(id, run_id, stage, status, input_hash, idempotency_key, provider_scope, position, attempt, next_run_at, payload_json, revision) VALUES (?1, ?2, ?3, 'queued', ?4, ?5, ?6, ?7, 0, ?8, ?9, 1)",
                params![Uuid::new_v4().to_string(), run_id.to_string(), job.stage, job.input_hash, job.idempotency_key, job.provider_scope, position, timestamp, job.payload_json],
            )?;
        }
        append_pipeline_event_tx(
            &transaction,
            run_id,
            "run_started",
            &serde_json::json!({ "generation": generation, "jobCount": jobs.len() }).to_string(),
            timestamp,
        )?;
        transaction.commit()?;
        drop(connection);
        self.get_pipeline_run(run_id)
    }

    /// Alias used by host adapters that deal in runs rather than pipeline
    /// terminology.
    pub fn start_run_with_jobs(
        &self,
        project_id: EntityId,
        snapshot_json: &str,
        idempotency_key: &str,
        jobs: &[PipelineJobSpec],
    ) -> Result<PipelineRun, StorageError> {
        self.start_pipeline_run(project_id, snapshot_json, idempotency_key, jobs)
    }

    pub fn get_pipeline_run(&self, run_id: EntityId) -> Result<PipelineRun, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, project_id, generation, status, snapshot_id, snapshot_hash, snapshot_json, idempotency_key, stop_requested, created_at, updated_at, revision FROM pipeline_runs WHERE id = ?1",
                [run_id.to_string()],
                pipeline_run_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "pipeline run",
                id: run_id.to_string(),
        })
    }

    pub fn list_pipeline_runs(&self) -> Result<Vec<PipelineRun>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, project_id, generation, status, snapshot_id, snapshot_hash, snapshot_json, idempotency_key, stop_requested, created_at, updated_at, revision FROM pipeline_runs ORDER BY created_at, id",
        )?;
        let rows = statement.query_map([], pipeline_run_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn active_pipeline_run(
        &self,
        project_id: EntityId,
    ) -> Result<Option<PipelineRun>, StorageError> {
        let connection = self.lock()?;
        let run_id = connection
            .query_row(
                "SELECT run_id FROM pipeline_project_locks WHERE project_id = ?1",
                [project_id.to_string()],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        drop(connection);
        run_id
            .map(|value| self.get_pipeline_run(parse_id(&value)?))
            .transpose()
    }

    /// Return whether a project currently owns a live pipeline lock.  Sync
    /// uses this guard so a project cannot be exported while workers may still
    /// publish results into the same logical package.
    pub fn project_has_active_work(&self, project_id: EntityId) -> Result<bool, StorageError> {
        Ok(self.active_pipeline_run(project_id)?.is_some())
    }

    pub fn list_pipeline_jobs(&self, run_id: EntityId) -> Result<Vec<PipelineJob>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, run_id, stage, status, input_hash, idempotency_key, provider_scope, position, attempt, next_run_at, payload_json, revision FROM pipeline_jobs WHERE run_id = ?1 ORDER BY position, id",
        )?;
        let rows = statement.query_map([run_id.to_string()], pipeline_job_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn get_pipeline_job(&self, job_id: EntityId) -> Result<PipelineJob, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, run_id, stage, status, input_hash, idempotency_key, provider_scope, position, attempt, next_run_at, payload_json, revision FROM pipeline_jobs WHERE id = ?1",
                [job_id.to_string()],
                pipeline_job_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "pipeline job",
                id: job_id.to_string(),
            })
    }

    /// Ask a run to stop. Workers observe this flag before every lease and
    /// commit, so a late provider response cannot publish after cancellation.
    pub fn request_pipeline_stop(&self, run_id: EntityId) -> Result<PipelineRun, StorageError> {
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let status: Option<String> = transaction
            .query_row(
                "SELECT status FROM pipeline_runs WHERE id = ?1",
                [run_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        let Some(status) = status else {
            return Err(StorageError::NotFound {
                entity: "pipeline run",
                id: run_id.to_string(),
            });
        };
        if matches!(
            status.as_str(),
            "completed" | "completed_with_issues" | "cancelled"
        ) {
            transaction.commit()?;
            drop(connection);
            return self.get_pipeline_run(run_id);
        }
        let timestamp = now();
        transaction.execute(
            "UPDATE pipeline_runs SET status = 'stopping', stop_requested = 1, updated_at = ?1, revision = revision + 1 WHERE id = ?2",
            params![timestamp, run_id.to_string()],
        )?;
        append_pipeline_event_tx(&transaction, run_id, "run_stopping", "{}", timestamp)?;
        transaction.commit()?;
        drop(connection);
        self.reconcile_pipeline_run(run_id)
    }

    /// Cancel a run and fence every in-flight attempt immediately. Existing
    /// published results remain immutable and queryable; no late provider
    /// response can create another result after this transaction commits.
    pub fn cancel_pipeline_run(&self, run_id: EntityId) -> Result<PipelineRun, StorageError> {
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let status: Option<String> = transaction
            .query_row(
                "SELECT status FROM pipeline_runs WHERE id = ?1",
                [run_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        let Some(status) = status else {
            return Err(StorageError::NotFound {
                entity: "pipeline run",
                id: run_id.to_string(),
            });
        };
        if !matches!(
            status.as_str(),
            "completed" | "completed_with_issues" | "cancelled"
        ) {
            let timestamp = now();
            transaction.execute(
                "UPDATE pipeline_attempts SET status = 'cancelled', finished_at = ?1, error_code = 'run_cancelled', revision = revision + 1 WHERE job_id IN (SELECT id FROM pipeline_jobs WHERE run_id = ?2) AND status IN ('leased', 'running')",
                params![timestamp, run_id.to_string()],
            )?;
            transaction.execute(
                "UPDATE pipeline_jobs SET status = 'cancelled', revision = revision + 1 WHERE run_id = ?1 AND status IN ('queued', 'leased', 'running', 'retry_wait')",
                [run_id.to_string()],
            )?;
            transaction.execute(
                "UPDATE pipeline_runs SET status = 'cancelled', stop_requested = 1, updated_at = ?1, revision = revision + 1 WHERE id = ?2",
                params![timestamp, run_id.to_string()],
            )?;
            transaction.execute(
                "DELETE FROM pipeline_project_locks WHERE run_id = ?1",
                [run_id.to_string()],
            )?;
            transaction.execute(
                "DELETE FROM project_operation_locks WHERE project_id = (SELECT project_id FROM pipeline_runs WHERE id = ?1) AND lock_id = ?1",
                [run_id.to_string()],
            )?;
            append_pipeline_event_tx(&transaction, run_id, "run_cancelled", "{}", timestamp)?;
        }
        transaction.commit()?;
        drop(connection);
        self.get_pipeline_run(run_id)
    }

    /// Release the lock after stop/cancel once all in-flight attempts have
    /// either committed or been fenced. Queued work remains durable for resume.
    pub fn reconcile_pipeline_run(&self, run_id: EntityId) -> Result<PipelineRun, StorageError> {
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let run = transaction
            .query_row(
                "SELECT id, project_id, generation, status, snapshot_id, snapshot_hash, snapshot_json, idempotency_key, stop_requested, created_at, updated_at, revision FROM pipeline_runs WHERE id = ?1",
                [run_id.to_string()],
                pipeline_run_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "pipeline run",
                id: run_id.to_string(),
            })?;
        let active_attempts: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM pipeline_attempts a JOIN pipeline_jobs j ON j.id = a.job_id WHERE j.run_id = ?1 AND a.status IN ('leased', 'running')",
            [run_id.to_string()],
            |row| row.get(0),
        )?;
        let pending_jobs: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM pipeline_jobs WHERE run_id = ?1 AND status IN ('queued', 'leased', 'running', 'retry_wait')",
            [run_id.to_string()],
            |row| row.get(0),
        )?;
        let failed_jobs: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM pipeline_jobs WHERE run_id = ?1 AND status = 'failed'",
            [run_id.to_string()],
            |row| row.get(0),
        )?;
        let timestamp = now();
        let mut next_status = run.status.clone();
        if run.status == "stopping" && active_attempts == 0 {
            next_status = "paused".to_owned();
            transaction.execute(
                "DELETE FROM pipeline_project_locks WHERE run_id = ?1",
                [run_id.to_string()],
            )?;
            transaction.execute(
                "DELETE FROM project_operation_locks WHERE project_id = (SELECT project_id FROM pipeline_runs WHERE id = ?1) AND lock_id = ?1",
                [run_id.to_string()],
            )?;
        } else if matches!(run.status.as_str(), "running" | "queued")
            && pending_jobs == 0
            && active_attempts == 0
        {
            next_status = if failed_jobs == 0 {
                "completed"
            } else {
                "completed_with_issues"
            }
            .to_owned();
            transaction.execute(
                "DELETE FROM pipeline_project_locks WHERE run_id = ?1",
                [run_id.to_string()],
            )?;
            transaction.execute(
                "DELETE FROM project_operation_locks WHERE project_id = (SELECT project_id FROM pipeline_runs WHERE id = ?1) AND lock_id = ?1",
                [run_id.to_string()],
            )?;
        }
        if next_status != run.status {
            transaction.execute(
                "UPDATE pipeline_runs SET status = ?1, updated_at = ?2, revision = revision + 1 WHERE id = ?3",
                params![next_status, timestamp, run_id.to_string()],
            )?;
            append_pipeline_event_tx(
                &transaction,
                run_id,
                "run_state_changed",
                &serde_json::json!({ "status": next_status }).to_string(),
                timestamp,
            )?;
        }
        transaction.commit()?;
        drop(connection);
        self.get_pipeline_run(run_id)
    }

    pub fn continue_pipeline_run(&self, run_id: EntityId) -> Result<PipelineRun, StorageError> {
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let run = transaction
            .query_row(
                "SELECT id, project_id, generation, status, snapshot_id, snapshot_hash, snapshot_json, idempotency_key, stop_requested, created_at, updated_at, revision FROM pipeline_runs WHERE id = ?1",
                [run_id.to_string()],
                pipeline_run_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "pipeline run",
                id: run_id.to_string(),
            })?;
        if !matches!(run.status.as_str(), "paused" | "interrupted") {
            return Err(StorageError::InvalidRunState {
                run_id,
                status: run.status,
            });
        }
        if let Some(existing) = transaction
            .query_row(
                "SELECT run_id FROM pipeline_project_locks WHERE project_id = ?1",
                [run.project_id.to_string()],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        {
            return Err(StorageError::ProjectRunLocked {
                project_id: run.project_id,
                run_id: parse_id(&existing)?,
            });
        }
        let timestamp = now();
        transaction.execute(
            "UPDATE pipeline_runs SET status = 'running', stop_requested = 0, updated_at = ?1, revision = revision + 1 WHERE id = ?2",
            params![timestamp, run_id.to_string()],
        )?;
        transaction.execute(
            "INSERT INTO pipeline_project_locks(project_id, run_id, generation, acquired_at) VALUES (?1, ?2, ?3, ?4)",
            params![run.project_id.to_string(), run_id.to_string(), run.generation, timestamp],
        )?;
        transaction.execute(
            "INSERT INTO project_operation_locks(project_id, lock_id, kind, reason, affected_chapters, acquired_at) VALUES (?1, ?2, 'pipeline', 'pipeline run is active', (SELECT COUNT(*) FROM pipeline_jobs WHERE run_id = ?2), ?3)",
            params![run.project_id.to_string(), run_id.to_string(), timestamp],
        )?;
        append_pipeline_event_tx(&transaction, run_id, "run_continued", "{}", timestamp)?;
        transaction.commit()?;
        drop(connection);
        self.get_pipeline_run(run_id)
    }

    /// Mark all in-flight work interrupted after a process restart. This is a
    /// database operation, so a killed worker cannot leave a permanent lock.
    pub fn recover_interrupted_runs(&self) -> Result<usize, StorageError> {
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let mut statement = transaction
            .prepare("SELECT id FROM pipeline_runs WHERE status IN ('running', 'stopping')")?;
        let run_ids = statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(statement);
        let timestamp = now();
        for run_id in &run_ids {
            transaction.execute(
                "UPDATE pipeline_attempts SET status = 'fenced', finished_at = ?1, revision = revision + 1 WHERE job_id IN (SELECT id FROM pipeline_jobs WHERE run_id = ?2) AND status IN ('leased', 'running')",
                params![timestamp, run_id],
            )?;
            transaction.execute(
                "UPDATE pipeline_jobs SET status = CASE WHEN status IN ('leased', 'running') THEN 'retry_wait' ELSE status END, next_run_at = ?1, revision = revision + 1 WHERE run_id = ?2",
                params![timestamp, run_id],
            )?;
            transaction.execute(
                "UPDATE pipeline_runs SET status = 'interrupted', stop_requested = 0, updated_at = ?1, revision = revision + 1 WHERE id = ?2",
                params![timestamp, run_id],
            )?;
            transaction.execute(
                "DELETE FROM pipeline_project_locks WHERE run_id = ?1",
                [run_id],
            )?;
            transaction.execute(
                "DELETE FROM project_operation_locks WHERE project_id = (SELECT project_id FROM pipeline_runs WHERE id = ?1) AND lock_id = ?1",
                [run_id],
            )?;
            append_pipeline_event_tx(
                &transaction,
                parse_id(run_id)?,
                "run_interrupted",
                "{\"reason\":\"process_restart\"}",
                timestamp,
            )?;
        }
        transaction.commit()?;
        Ok(run_ids.len())
    }

    /// Recover summary work left behind by a crashed desktop process. Summary
    /// requests do not use the pipeline job lease table, so their operation
    /// lock and in-flight chapter statuses must be fenced explicitly before a
    /// later UI session can resume the run.
    pub fn recover_interrupted_summary_runs(&self) -> Result<usize, StorageError> {
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let mut statement = transaction.prepare(
            "SELECT id, project_id FROM summary_runs
             WHERE status IN ('running', 'stopping')
                OR (status = 'paused' AND (
                    stop_requested = 1
                    OR EXISTS (
                        SELECT 1 FROM summary_chapters c
                        WHERE c.run_id = summary_runs.id
                          AND (c.status IN ('processing', 'running')
                               OR c.summary_status IN ('processing', 'running')
                               OR c.identification_status IN ('processing', 'running'))
                )))",
        )?;
        let run_ids = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(statement);
        let timestamp = now();
        for (run_id, project_id) in &run_ids {
            transaction.execute(
                "UPDATE summary_chapters SET
                    summary_status = CASE WHEN summary_status IN ('processing', 'running') THEN 'queued' ELSE summary_status END,
                    identification_status = CASE WHEN identification_status IN ('processing', 'running') THEN 'queued' ELSE identification_status END,
                    status = CASE WHEN status IN ('processing', 'running', 'queued') THEN 'queued' ELSE status END,
                    error_kind = NULL,
                    error_message = NULL,
                    updated_at = ?1
                 WHERE run_id = ?2",
                params![timestamp, run_id],
            )?;
            // `paused` is part of the summary-run contract on existing
            // databases as well as fresh installs.  Treat a process restart
            // like a resumable pause so older databases do not fail their
            // CHECK constraint while still releasing the stale operation
            // lock and putting in-flight chapters back in the queue.
            transaction.execute(
                "UPDATE summary_runs SET status = 'paused', stop_requested = 0, updated_at = ?1, revision = revision + 1 WHERE id = ?2",
                params![timestamp, run_id],
            )?;
            transaction.execute(
                "DELETE FROM project_operation_locks WHERE project_id = ?1 AND kind = 'summary'",
                [project_id],
            )?;
        }
        transaction.commit()?;
        Ok(run_ids.len())
    }

    /// Clear durable execution markers that can outlive the native process.
    ///
    /// Summary workers, rewrite publication guards, and pipeline workers are
    /// all owned by the process that created them. If that process is killed
    /// before its Drop handlers run, the database must not keep treating those
    /// rows as an active worker. The stage payloads remain durable; only the
    /// in-flight markers are fenced so the next start can resume them.
    pub fn recover_interrupted_operations(&self) -> Result<usize, StorageError> {
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let pipeline_locks = transaction.execute(
            "DELETE FROM pipeline_project_locks
             WHERE NOT EXISTS (
                 SELECT 1 FROM pipeline_runs
                 WHERE pipeline_runs.id = pipeline_project_locks.run_id
                   AND pipeline_runs.status IN ('running', 'stopping')
             )",
            [],
        )?;
        let operation_locks = transaction.execute(
            "DELETE FROM project_operation_locks
             WHERE NOT EXISTS (
                 SELECT 1 FROM pipeline_project_locks
                 WHERE pipeline_project_locks.project_id = project_operation_locks.project_id
             )
               AND NOT EXISTS (
                 SELECT 1 FROM summary_runs
                 WHERE summary_runs.project_id = project_operation_locks.project_id
                   AND summary_runs.status IN ('running', 'stopping')
             )",
            [],
        )?;
        transaction.commit()?;
        Ok(pipeline_locks + operation_locks)
    }

    /// Reset the durable execution markers for one project before a new
    /// workbench start.
    ///
    /// A process restart normally reaches the global recovery methods above,
    /// but a force-closed legacy workbench can leave a summary regeneration
    /// lock behind while the current native process is still alive.  The
    /// explicit start path calls this method with `force = false` first so a
    /// stale marker is removed without touching an active worker.  After the
    /// UI has requested and waited for a stop it calls the method with
    /// `force = true`; this fences any durable run that has no worker left to
    /// settle and makes the next start resumable.
    pub fn recover_project_execution_state(
        &self,
        project_id: EntityId,
        force: bool,
    ) -> Result<usize, StorageError> {
        self.recover_project_execution_state_with_options(project_id, force, false)
    }

    /// Prepare a project for a fresh Start command. Successful revisions are
    /// retained as checkpoints; unfinished stages and their retry budgets are
    /// queued from a clean execution epoch.
    pub fn restart_project_execution_state(
        &self,
        project_id: EntityId,
    ) -> Result<usize, StorageError> {
        self.recover_project_execution_state_with_options(project_id, true, true)
    }

    fn recover_project_execution_state_with_options(
        &self,
        project_id: EntityId,
        force: bool,
        reset_retries: bool,
    ) -> Result<usize, StorageError> {
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        ensure_exists(&transaction, "projects", project_id)?;

        let active_summary_runs = transaction
            .prepare(
                "SELECT id FROM summary_runs
                 WHERE project_id = ?1 AND status IN ('queued', 'running', 'stopping')
                 ORDER BY updated_at, id",
            )?
            .query_map([project_id.to_string()], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let active_pipeline_runs = transaction
            .prepare(
                "SELECT r.id FROM pipeline_runs r
                 WHERE r.project_id = ?1 AND r.status IN ('queued', 'running', 'stopping')
                 ORDER BY r.updated_at, r.id",
            )?
            .query_map([project_id.to_string()], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        if !force && (!active_summary_runs.is_empty() || !active_pipeline_runs.is_empty()) {
            transaction.commit()?;
            return Ok(0);
        }

        let timestamp = now();
        let mut recovered = 0usize;

        // Put any provider call that was in flight back in the resumable
        // queue.  Published revisions remain untouched and are still used as
        // checkpoints by the next run.
        let summary_run_ids = transaction
            .prepare("SELECT id FROM summary_runs WHERE project_id = ?1")?
            .query_map([project_id.to_string()], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        for run_id in &summary_run_ids {
            recovered += transaction.execute(
                "UPDATE summary_chapters SET
                    summary_status = CASE
                        WHEN summary_status IN ('processing', 'running')
                          OR (?3 = 1 AND summary_status NOT IN ('succeeded', 'succeeded_with_review'))
                        THEN 'queued' ELSE summary_status END,
                    identification_status = CASE
                        WHEN summary_status IN ('processing', 'running')
                          OR identification_status IN ('processing', 'running')
                          OR (?3 = 1 AND identification_status NOT IN ('succeeded', 'succeeded_with_review'))
                        THEN 'queued' ELSE identification_status END,
                    status = CASE
                        WHEN status IN ('processing', 'running')
                          OR summary_status IN ('processing', 'running')
                          OR identification_status IN ('processing', 'running')
                          OR (?3 = 1 AND (summary_status NOT IN ('succeeded', 'succeeded_with_review')
                                          OR identification_status NOT IN ('succeeded', 'succeeded_with_review')))
                        THEN 'queued' ELSE status END,
                    error_kind = CASE WHEN status IN ('processing', 'running')
                                       OR summary_status IN ('processing', 'running')
                                       OR identification_status IN ('processing', 'running')
                                       OR (?3 = 1 AND (summary_status NOT IN ('succeeded', 'succeeded_with_review')
                                                       OR identification_status NOT IN ('succeeded', 'succeeded_with_review')))
                                   THEN NULL ELSE error_kind END,
                    error_message = CASE WHEN status IN ('processing', 'running')
                                       OR summary_status IN ('processing', 'running')
                                       OR identification_status IN ('processing', 'running')
                                       OR (?3 = 1 AND (summary_status NOT IN ('succeeded', 'succeeded_with_review')
                                                       OR identification_status NOT IN ('succeeded', 'succeeded_with_review')))
                                   THEN NULL ELSE error_message END,
                    revision = revision + 1,
                    updated_at = ?1
                 WHERE run_id = ?2
                   AND (status IN ('processing', 'running')
                        OR summary_status IN ('processing', 'running')
                        OR identification_status IN ('processing', 'running')
                        OR (?3 = 1 AND (summary_status NOT IN ('succeeded', 'succeeded_with_review')
                                        OR identification_status NOT IN ('succeeded', 'succeeded_with_review'))))",
                params![timestamp, run_id, i64::from(reset_retries)],
            )?;
            if force {
                recovered += transaction.execute(
                    "UPDATE summary_runs
                     SET status = 'paused', stop_requested = 0,
                         updated_at = ?1, revision = revision + 1
                     WHERE id = ?2 AND status IN ('queued', 'running', 'stopping')",
                    params![timestamp, run_id],
                )?;
            }
        }

        if reset_retries {
            // Retry counters are execution state, not source-bound history.
            // A fresh Start must give every chapter and every summary stage a
            // new budget; immutable summary revisions remain available through
            // the history endpoint.
            recovered += transaction.execute(
                "DELETE FROM summary_attempts
                 WHERE task_id IN (
                     SELECT c.id FROM summary_chapters c
                     JOIN summary_runs r ON r.id = c.run_id
                     WHERE r.project_id = ?1
                 )",
                [project_id.to_string()],
            )?;
        }

        // Legacy pipeline runs use a separate lease table.  Fence attempts
        // before releasing their project lock so a late worker cannot publish
        // into a newly started run.
        for run_id in &active_pipeline_runs {
            if force {
                recovered += transaction.execute(
                    "UPDATE pipeline_attempts
                     SET status = 'fenced', finished_at = ?1, revision = revision + 1
                     WHERE job_id IN (SELECT id FROM pipeline_jobs WHERE run_id = ?2)
                       AND status IN ('leased', 'running')",
                    params![timestamp, run_id],
                )?;
                recovered += transaction.execute(
                    "UPDATE pipeline_jobs
                     SET status = CASE WHEN status IN ('leased', 'running') THEN 'retry_wait' ELSE status END,
                         next_run_at = ?1, revision = revision + 1
                     WHERE run_id = ?2",
                    params![timestamp, run_id],
                )?;
                recovered += transaction.execute(
                    "UPDATE pipeline_runs SET status = 'interrupted', stop_requested = 0,
                         updated_at = ?1, revision = revision + 1
                     WHERE id = ?2 AND status IN ('queued', 'running', 'stopping')",
                    params![timestamp, run_id],
                )?;
                append_pipeline_event_tx(
                    &transaction,
                    parse_id(run_id)?,
                    "run_interrupted",
                    "{\"reason\":\"project_start_recovery\"}",
                    timestamp,
                )?;
            }
        }

        if reset_retries {
            // Reset retryable legacy pipeline jobs after fencing their old
            // leases. Keep jobs with a published result immutable, but let
            // failed/interrupted jobs start again at attempt 1 on Continue.
            recovered += transaction.execute(
                "DELETE FROM pipeline_attempts
                 WHERE job_id IN (
                     SELECT j.id FROM pipeline_jobs j
                     JOIN pipeline_runs r ON r.id = j.run_id
                     WHERE r.project_id = ?1
                       AND j.status IN ('failed', 'retry_wait', 'cancelled', 'leased', 'running')
                       AND NOT EXISTS (
                           SELECT 1 FROM pipeline_results p WHERE p.job_id = j.id
                       )
                 )",
                [project_id.to_string()],
            )?;
            recovered += transaction.execute(
                "UPDATE pipeline_jobs
                 SET status = 'queued', attempt = 0, next_run_at = ?2, revision = revision + 1
                 WHERE run_id IN (SELECT id FROM pipeline_runs WHERE project_id = ?1)
                   AND status IN ('failed', 'retry_wait', 'cancelled', 'leased', 'running')
                   AND NOT EXISTS (
                       SELECT 1 FROM pipeline_results p WHERE p.job_id = pipeline_jobs.id
                   )",
                params![project_id.to_string(), timestamp],
            )?;
            recovered += transaction.execute(
                "UPDATE pipeline_runs
                 SET status = 'interrupted', stop_requested = 0,
                     updated_at = ?2, revision = revision + 1
                 WHERE project_id = ?1
                   AND status IN ('paused', 'completed_with_issues', 'cancelled')
                   AND EXISTS (
                       SELECT 1 FROM pipeline_jobs j
                       WHERE j.run_id = pipeline_runs.id
                         AND j.status = 'queued'
                         AND NOT EXISTS (
                             SELECT 1 FROM pipeline_results p WHERE p.job_id = j.id
                         )
                   )",
                params![project_id.to_string(), timestamp],
            )?;
        }

        // Pipeline locks whose run is already terminal are stale even when
        // this method is called in safe mode.  A force recovery also removes
        // locks belonging to runs fenced above.
        recovered += transaction.execute(
            "DELETE FROM pipeline_project_locks
             WHERE project_id = ?1
               AND ( ?2 = 1 OR NOT EXISTS (
                    SELECT 1 FROM pipeline_runs
                    WHERE pipeline_runs.id = pipeline_project_locks.run_id
                      AND pipeline_runs.status IN ('queued', 'running', 'stopping')
               ))",
            params![project_id.to_string(), i64::from(force)],
        )?;
        recovered += transaction.execute(
            "DELETE FROM project_operation_locks WHERE project_id = ?1",
            [project_id.to_string()],
        )?;
        transaction.commit()?;
        Ok(recovered)
    }

    /// Fence attempts whose lease deadline passed. A future worker may claim
    /// the job again, but the old token can no longer publish a result.
    pub fn fence_expired_pipeline_leases(&self, at: i64) -> Result<usize, StorageError> {
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let mut statement = transaction.prepare(
            "SELECT a.id, a.job_id, j.run_id FROM pipeline_attempts a JOIN pipeline_jobs j ON j.id = a.job_id WHERE a.status IN ('leased', 'running') AND a.lease_expires_at <= ?1",
        )?;
        let expired = statement
            .query_map([at], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(statement);
        for (attempt_id, job_id, run_id) in &expired {
            transaction.execute(
                "UPDATE pipeline_attempts SET status = 'fenced', finished_at = ?1, error_code = 'lease_expired', revision = revision + 1 WHERE id = ?2 AND status IN ('leased', 'running')",
                params![at, attempt_id],
            )?;
            transaction.execute(
                "UPDATE pipeline_jobs SET status = 'retry_wait', next_run_at = ?1, revision = revision + 1 WHERE id = ?2 AND status IN ('leased', 'running')",
                params![at, job_id],
            )?;
            append_pipeline_event_tx(
                &transaction,
                parse_id(run_id)?,
                "lease_expired",
                &serde_json::json!({ "attemptId": attempt_id, "jobId": job_id }).to_string(),
                at,
            )?;
        }
        transaction.commit()?;
        Ok(expired.len())
    }

    pub fn set_pipeline_global_limit(&self, max_concurrency: i64) -> Result<(), StorageError> {
        if max_concurrency < 1 {
            return Err(StorageError::InvalidPipelineConfig(
                "global concurrency must be at least one".to_owned(),
            ));
        }
        let connection = self.lock()?;
        connection.execute(
            "INSERT INTO pipeline_global_limits(id, max_concurrency, updated_at) VALUES (1, ?1, ?2) ON CONFLICT(id) DO UPDATE SET max_concurrency = excluded.max_concurrency, updated_at = excluded.updated_at",
            params![max_concurrency, now()],
        )?;
        Ok(())
    }

    pub fn set_pipeline_provider_limit(
        &self,
        provider_scope: &str,
        max_concurrency: i64,
        requests_per_minute: Option<i64>,
    ) -> Result<(), StorageError> {
        if provider_scope.trim().is_empty()
            || max_concurrency < 1
            || requests_per_minute.is_some_and(|value| value < 1)
        {
            return Err(StorageError::InvalidPipelineConfig(
                "provider scope and concurrency are required".to_owned(),
            ));
        }
        let connection = self.lock()?;
        connection.execute(
            "INSERT INTO pipeline_provider_limits(provider_scope, max_concurrency, requests_per_minute, updated_at) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(provider_scope) DO UPDATE SET max_concurrency = excluded.max_concurrency, requests_per_minute = excluded.requests_per_minute, updated_at = excluded.updated_at",
            params![provider_scope, max_concurrency, requests_per_minute, now()],
        )?;
        Ok(())
    }

    /// Claim one ready job while enforcing both global and provider limits.
    /// The returned lease token is the fencing authority for every later
    /// heartbeat, failure, and publication call.
    pub fn claim_pipeline_job(
        &self,
        run_id: EntityId,
        lease_owner: &str,
        lease_seconds: i64,
    ) -> Result<Option<PipelineLease>, StorageError> {
        if lease_owner.trim().is_empty() || lease_seconds < 1 {
            return Err(StorageError::InvalidPipelineConfig(
                "lease owner and positive lease duration are required".to_owned(),
            ));
        }
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let run = transaction
            .query_row(
                "SELECT id, project_id, generation, status, snapshot_id, snapshot_hash, snapshot_json, idempotency_key, stop_requested, created_at, updated_at, revision FROM pipeline_runs WHERE id = ?1",
                [run_id.to_string()],
                pipeline_run_from_row,
            )
            .optional()?;
        let Some(run) = run else {
            return Err(StorageError::NotFound {
                entity: "pipeline run",
                id: run_id.to_string(),
            });
        };
        if run.status != "running" || run.stop_requested {
            transaction.commit()?;
            return Ok(None);
        }
        let now_value = now();
        let global_limit: i64 = transaction.query_row(
            "SELECT max_concurrency FROM pipeline_global_limits WHERE id = 1",
            [],
            |row| row.get(0),
        )?;
        let active_global: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM pipeline_attempts a JOIN pipeline_jobs j ON j.id = a.job_id JOIN pipeline_runs r ON r.id = j.run_id WHERE r.status = 'running' AND a.status IN ('leased', 'running')",
            [],
            |row| row.get(0),
        )?;
        if active_global >= global_limit {
            transaction.commit()?;
            return Ok(None);
        }
        let job_row = transaction
            .query_row(
                "SELECT id, run_id, stage, status, input_hash, idempotency_key, provider_scope, position, attempt, next_run_at, payload_json, revision FROM pipeline_jobs WHERE run_id = ?1 AND status IN ('queued', 'retry_wait') AND next_run_at <= ?2 ORDER BY position, id LIMIT 1",
                params![run_id.to_string(), now_value],
                pipeline_job_from_row,
            )
            .optional()?;
        let Some(job) = job_row else {
            transaction.commit()?;
            return Ok(None);
        };
        if let Some(provider) = job.provider_scope.as_deref()
            && let Some((provider_limit, rpm_limit)) = transaction
                .query_row(
                    "SELECT max_concurrency, requests_per_minute FROM pipeline_provider_limits WHERE provider_scope = ?1",
                    [provider],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?)),
                )
                .optional()?
        {
                let active_provider: i64 = transaction.query_row(
                    "SELECT COUNT(*) FROM pipeline_attempts a JOIN pipeline_jobs j ON j.id = a.job_id JOIN pipeline_runs r ON r.id = j.run_id WHERE r.status = 'running' AND j.provider_scope = ?1 AND a.status IN ('leased', 'running')",
                    [provider],
                    |row| row.get(0),
                )?;
                if active_provider >= provider_limit {
                    transaction.commit()?;
                    return Ok(None);
                }
                if let Some(rpm_limit) = rpm_limit {
                    let recent_requests: i64 = transaction.query_row(
                        "SELECT COUNT(*) FROM pipeline_attempts a JOIN pipeline_jobs j ON j.id = a.job_id WHERE j.provider_scope = ?1 AND a.started_at >= ?2",
                        params![provider, now_value - 60],
                        |row| row.get(0),
                    )?;
                    if recent_requests >= rpm_limit {
                        transaction.commit()?;
                        return Ok(None);
                    }
                }
            }
        let attempt_no = job.attempt + 1;
        let attempt_id = Uuid::new_v4();
        let lease_token = Uuid::new_v4().to_string();
        let expires = now_value + lease_seconds;
        transaction.execute(
            "INSERT INTO pipeline_attempts(id, job_id, attempt_no, status, lease_owner, lease_token, lease_expires_at, started_at, finished_at, error_code, retry_after, revision) VALUES (?1, ?2, ?3, 'running', ?4, ?5, ?6, ?7, NULL, NULL, NULL, 1)",
            params![attempt_id.to_string(), job.id.to_string(), attempt_no, lease_owner, lease_token, expires, now_value],
        )?;
        transaction.execute(
            "UPDATE pipeline_jobs SET status = 'running', attempt = ?1, revision = revision + 1 WHERE id = ?2 AND status IN ('queued', 'retry_wait')",
            params![attempt_no, job.id.to_string()],
        )?;
        append_pipeline_event_tx(
            &transaction,
            run_id,
            "job_leased",
            &serde_json::json!({ "jobId": job.id, "attempt": attempt_no }).to_string(),
            now_value,
        )?;
        transaction.commit()?;
        Ok(Some(PipelineLease {
            attempt_id,
            job_id: job.id,
            run_id,
            attempt_no,
            lease_owner: lease_owner.to_owned(),
            lease_token,
            lease_expires_at: expires,
            generation: run.generation,
            stage: job.stage,
            provider_scope: job.provider_scope,
            payload_json: job.payload_json,
        }))
    }

    pub fn heartbeat_pipeline_lease(
        &self,
        attempt_id: EntityId,
        lease_token: &str,
        lease_seconds: i64,
    ) -> Result<i64, StorageError> {
        let connection = self.lock()?;
        let now_value = now();
        let current: Option<(i64, String)> = connection
            .query_row(
                "SELECT lease_expires_at, status FROM pipeline_attempts WHERE id = ?1 AND lease_token = ?2",
                params![attempt_id.to_string(), lease_token],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((expires, status)) = current else {
            return Err(StorageError::LeaseFenced);
        };
        if !matches!(status.as_str(), "leased" | "running") {
            return Err(StorageError::LeaseFenced);
        }
        if expires <= now_value {
            return Err(StorageError::LeaseExpired);
        }
        let next = now_value + lease_seconds.max(1);
        connection.execute(
            "UPDATE pipeline_attempts SET lease_expires_at = ?1, revision = revision + 1 WHERE id = ?2 AND lease_token = ?3 AND status IN ('leased', 'running')",
            params![next, attempt_id.to_string(), lease_token],
        )?;
        Ok(next)
    }

    /// Publish exactly one result for a job/attempt. Blob publication happens
    /// before the short transaction; a stale lease is cleaned up and can never
    /// update the job or create a second result row.
    pub fn publish_pipeline_result(
        &self,
        lease: &PipelineLease,
        publication_key: &str,
        status: &str,
        content: &[u8],
    ) -> Result<PipelineResult, StorageError> {
        if publication_key.trim().is_empty() {
            return Err(StorageError::InvalidPipelineConfig(
                "publication key is required".to_owned(),
            ));
        }
        let staged = self.blobs.prepare(content)?;
        let published_hash = staged.hash.clone();
        let result = (|| -> Result<PipelineResult, StorageError> {
            let connection = self.lock()?;
            let transaction =
                rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
            if let Some(existing) = transaction
                .query_row(
                    "SELECT id, run_id, job_id, attempt_id, publication_key, input_hash, blob_hash, status, created_at FROM pipeline_results WHERE publication_key = ?1",
                    [publication_key],
                    pipeline_result_from_row,
                )
                .optional()?
            {
                transaction.commit()?;
                return Ok(existing);
            }
            let state: Option<(String, String, String, String, i64, String, i64)> = transaction
                .query_row(
                    "SELECT a.status, a.lease_token, j.status, r.status, a.lease_expires_at, j.input_hash, r.stop_requested FROM pipeline_attempts a JOIN pipeline_jobs j ON j.id = a.job_id JOIN pipeline_runs r ON r.id = j.run_id WHERE a.id = ?1 AND j.id = ?2 AND r.id = ?3",
                    params![lease.attempt_id.to_string(), lease.job_id.to_string(), lease.run_id.to_string()],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?)),
                )
                .optional()?;
            let Some((attempt_status, token, job_status, run_status, expires, input_hash, stop)) =
                state
            else {
                return Err(StorageError::LeaseFenced);
            };
            if token != lease.lease_token {
                return Err(StorageError::LeaseFenced);
            }
            if expires <= now() {
                return Err(StorageError::LeaseExpired);
            }
            if stop != 0
                || run_status != "running"
                || !matches!(attempt_status.as_str(), "leased" | "running")
            {
                if stop != 0 && matches!(attempt_status.as_str(), "leased" | "running") {
                    let timestamp = now();
                    transaction.execute(
                        "UPDATE pipeline_attempts SET status = 'cancelled', finished_at = ?1, error_code = 'run_stopping', revision = revision + 1 WHERE id = ?2 AND lease_token = ?3",
                        params![timestamp, lease.attempt_id.to_string(), lease.lease_token],
                    )?;
                    transaction.execute(
                        "UPDATE pipeline_jobs SET status = 'cancelled', revision = revision + 1 WHERE id = ?1 AND status IN ('leased', 'running')",
                        [lease.job_id.to_string()],
                    )?;
                    transaction.commit()?;
                }
                return Err(StorageError::LeaseFenced);
            }
            if job_status == "succeeded" {
                return Err(StorageError::LeaseFenced);
            }
            let id = Uuid::new_v4();
            let timestamp = now();
            let blob = self.publish_and_register_blob(&transaction, staged)?;
            transaction.execute(
                "INSERT INTO pipeline_results(id, run_id, job_id, attempt_id, publication_key, input_hash, blob_hash, status, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![id.to_string(), lease.run_id.to_string(), lease.job_id.to_string(), lease.attempt_id.to_string(), publication_key, input_hash, blob.hash, status, timestamp],
            )?;
            transaction.execute(
                "UPDATE pipeline_attempts SET status = 'succeeded', finished_at = ?1, revision = revision + 1 WHERE id = ?2 AND lease_token = ?3",
                params![timestamp, lease.attempt_id.to_string(), lease.lease_token],
            )?;
            transaction.execute(
                "UPDATE pipeline_jobs SET status = 'succeeded', revision = revision + 1 WHERE id = ?1 AND status IN ('leased', 'running')",
                [lease.job_id.to_string()],
            )?;
            transaction.execute(
                "UPDATE pipeline_runs SET updated_at = ?1, revision = revision + 1 WHERE id = ?2",
                params![timestamp, lease.run_id.to_string()],
            )?;
            append_pipeline_event_tx(
                &transaction,
                lease.run_id,
                "job_succeeded",
                &serde_json::json!({ "jobId": lease.job_id, "attempt": lease.attempt_no })
                    .to_string(),
                timestamp,
            )?;
            transaction.commit()?;
            Ok(PipelineResult {
                id,
                run_id: lease.run_id,
                job_id: lease.job_id,
                attempt_id: lease.attempt_id,
                publication_key: publication_key.to_owned(),
                input_hash,
                blob_hash: blob.hash.clone(),
                status: status.to_owned(),
                created_at: timestamp,
            })
        })();
        if result
            .as_ref()
            .map(|published| published.blob_hash != published_hash)
            .unwrap_or(true)
        {
            self.cleanup_unreferenced_blob(&published_hash);
        }
        let _ = self.reconcile_pipeline_run(lease.run_id);
        result
    }

    pub fn list_pipeline_results(
        &self,
        run_id: EntityId,
    ) -> Result<Vec<PipelineResult>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, run_id, job_id, attempt_id, publication_key, input_hash, blob_hash, status, created_at FROM pipeline_results WHERE run_id = ?1 ORDER BY created_at, id",
        )?;
        let rows = statement.query_map([run_id.to_string()], pipeline_result_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn fail_pipeline_attempt(
        &self,
        lease: &PipelineLease,
        error_code: &str,
        retryable: bool,
        retry_after_seconds: i64,
    ) -> Result<PipelineAttempt, StorageError> {
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        let state: Option<(String, String, String, i64)> = transaction
            .query_row(
                "SELECT a.status, a.lease_token, r.status, a.lease_expires_at FROM pipeline_attempts a JOIN pipeline_jobs j ON j.id = a.job_id JOIN pipeline_runs r ON r.id = j.run_id WHERE a.id = ?1 AND j.id = ?2",
                params![lease.attempt_id.to_string(), lease.job_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let Some((status, token, run_status, expires)) = state else {
            return Err(StorageError::LeaseFenced);
        };
        if token != lease.lease_token || !matches!(status.as_str(), "leased" | "running") {
            return Err(StorageError::LeaseFenced);
        }
        if expires <= now() {
            return Err(StorageError::LeaseExpired);
        }
        let timestamp = now();
        let will_retry = retryable && run_status == "running" && lease.attempt_no < 3;
        let exponential_delay = 2_i64.saturating_pow((lease.attempt_no - 1).clamp(0, 8) as u32);
        let next_run_at = timestamp + retry_after_seconds.max(exponential_delay);
        let attempt_status = if will_retry {
            "retry_wait"
        } else if run_status == "stopping" {
            "cancelled"
        } else {
            "failed"
        };
        let job_status = if will_retry {
            "retry_wait"
        } else if run_status == "stopping" {
            "cancelled"
        } else {
            "failed"
        };
        transaction.execute(
            "UPDATE pipeline_attempts SET status = ?1, finished_at = ?2, error_code = ?3, retry_after = ?4, revision = revision + 1 WHERE id = ?5 AND lease_token = ?6",
            params![attempt_status, timestamp, error_code, if will_retry { Some(next_run_at) } else { None }, lease.attempt_id.to_string(), lease.lease_token],
        )?;
        transaction.execute(
            "UPDATE pipeline_jobs SET status = ?1, next_run_at = ?2, revision = revision + 1 WHERE id = ?3",
            params![job_status, next_run_at, lease.job_id.to_string()],
        )?;
        append_pipeline_event_tx(
            &transaction,
            lease.run_id,
            "job_failed",
            &serde_json::json!({ "jobId": lease.job_id, "errorCode": error_code, "retryable": will_retry }).to_string(),
            timestamp,
        )?;
        transaction.commit()?;
        drop(connection);
        let _ = self.reconcile_pipeline_run(lease.run_id);
        self.get_pipeline_attempt(lease.attempt_id)
    }

    pub fn get_pipeline_attempt(
        &self,
        attempt_id: EntityId,
    ) -> Result<PipelineAttempt, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, job_id, attempt_no, status, lease_owner, lease_token, lease_expires_at, started_at, finished_at, error_code, retry_after, revision FROM pipeline_attempts WHERE id = ?1",
                [attempt_id.to_string()],
                pipeline_attempt_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "pipeline attempt",
                id: attempt_id.to_string(),
            })
    }

    pub fn list_pipeline_attempts(
        &self,
        job_id: EntityId,
    ) -> Result<Vec<PipelineAttempt>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, job_id, attempt_no, status, lease_owner, lease_token, lease_expires_at, started_at, finished_at, error_code, retry_after, revision FROM pipeline_attempts WHERE job_id = ?1 ORDER BY attempt_no",
        )?;
        let rows = statement.query_map([job_id.to_string()], pipeline_attempt_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn list_pipeline_events(
        &self,
        run_id: EntityId,
        after_sequence: i64,
        limit: i64,
    ) -> Result<Vec<PipelineEvent>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT run_id, sequence, event_type, payload_json, created_at FROM pipeline_events WHERE run_id = ?1 AND sequence > ?2 ORDER BY sequence LIMIT ?3",
        )?;
        let rows = statement.query_map(
            params![
                run_id.to_string(),
                after_sequence.max(0),
                limit.clamp(1, 1000)
            ],
            pipeline_event_from_row,
        )?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn update_project_name(
        &self,
        project_id: EntityId,
        expected_revision: i64,
        name: &str,
    ) -> Result<Project, StorageError> {
        let connection = self.lock()?;
        let transaction =
            rusqlite::Transaction::new_unchecked(&connection, TransactionBehavior::Immediate)?;
        ensure_project_settings_unlocked_tx(&transaction, project_id)?;
        let timestamp = now();
        let changed = transaction.execute(
            "UPDATE projects SET name = ?1, updated_at = ?2, revision = revision + 1 WHERE id = ?3 AND revision = ?4",
            params![name.trim(), timestamp, project_id.to_string(), expected_revision],
        )?;
        if changed != 1 {
            let current: i64 = transaction
                .query_row(
                    "SELECT revision FROM projects WHERE id = ?1",
                    [project_id.to_string()],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or_else(|| StorageError::NotFound {
                    entity: "project",
                    id: project_id.to_string(),
                })?;
            return Err(StorageError::CasConflict {
                entity: "project",
                expected: expected_revision,
                current,
            });
        }
        transaction.commit()?;
        drop(connection);
        self.get_project(project_id)
    }

    pub fn backup_to(&self, destination: impl AsRef<Path>) -> Result<(), StorageError> {
        let destination = destination.as_ref();
        let (database_destination, blob_destination) = backup_paths(destination)?;
        if let Some(parent) = database_destination.parent() {
            fs::create_dir_all(parent)?;
        }
        let connection = self.lock()?;
        // SQLite backup cannot progress if its source connection itself owns a
        // write transaction. A separate guard serializes other Storage writers
        // and GC until both the committed database and its files are captured.
        // An unnamed in-memory database has no independent writers to guard.
        let mut guard = connection
            .path()
            .filter(|path| !path.is_empty())
            .map(|path| {
                Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
            })
            .transpose()?;
        if let Some(guard) = guard.as_ref() {
            guard.busy_timeout(Duration::from_secs(5))?;
        }
        let guard_transaction = guard
            .as_mut()
            .map(|guard| guard.transaction_with_behavior(TransactionBehavior::Immediate))
            .transpose()?;
        let mut target = Connection::open(&database_destination)?;
        rusqlite::backup::Backup::new(&connection, &mut target)?.run_to_completion(
            5,
            Duration::from_millis(10),
            None,
        )?;
        drop(target);
        #[cfg(test)]
        illustrations::concurrency_tests::notify(
            connection.path().unwrap_or(":memory:"),
            illustrations::concurrency_tests::HookPoint::AfterBackupSnapshot,
        );
        self.blobs.copy_to(&blob_destination)?;
        // The guard intentionally makes no changes. Dropping it releases the
        // writer reservation only after every captured blob has been copied.
        drop(guard_transaction);
        Ok(())
    }

    pub fn restore_from(
        backup: impl AsRef<Path>,
        db_path: impl AsRef<Path>,
        blob_root: impl AsRef<Path>,
    ) -> Result<Self, StorageError> {
        let backup = backup.as_ref();
        let (backup_db, backup_blobs) = backup_paths(backup)?;
        let db_path = db_path.as_ref();
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(backup_db, db_path)?;
        if blob_root.as_ref().exists() {
            fs::remove_dir_all(blob_root.as_ref())?;
        }
        copy_directory(&backup_blobs, blob_root.as_ref())?;
        Self::open(db_path, blob_root)
    }

    fn publish_and_register_blob(
        &self,
        transaction: &rusqlite::Transaction<'_>,
        staged: StagedBlob<'_>,
    ) -> Result<BlobRef, StorageError> {
        let blob = self.blobs.publish_prepared(staged)?;
        transaction.execute(
            "INSERT OR IGNORE INTO blobs(hash, byte_len, created_at) VALUES (?1, ?2, ?3)",
            params![blob.hash, blob.byte_len, now()],
        )?;
        Ok(blob)
    }

    fn refresh_sync_catalog(
        &self,
        scopes: &[SyncScope],
    ) -> Result<Vec<SyncManifestIssue>, StorageError> {
        let mut issues = Vec::new();
        let requested = scopes
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        if requested.contains(&SyncScope::ProjectTemplates) {
            for value in self.list_project_templates(true)? {
                let id = value
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                let name = value
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("未命名工程模板");
                let deleted = value.get("deletedAt").is_some_and(|value| !value.is_null());
                let payload =
                    if deleted {
                        None
                    } else {
                        Some(serde_json::to_string(&value).map_err(|error| {
                            StorageError::Io(io::Error::other(error.to_string()))
                        })?)
                    };
                self.upsert_sync_entity(
                    SyncScope::ProjectTemplates,
                    "project_template",
                    id,
                    name,
                    payload.as_deref(),
                    deleted,
                )?;
            }
            for template in self.list_templates(true)? {
                let deleted = self.template_is_deleted(template.id)?;
                let content = if !deleted && template.current_revision > 0 {
                    match self.read_template_revision(template.id, template.current_revision) {
                        Ok(bytes) => Some(bytes),
                        Err(error) => {
                            if let Some(issue) = sync_catalog_issue(
                                SyncScope::ProjectTemplates,
                                "prompt_template",
                                &template.id.to_string(),
                                &template.name,
                                &error,
                            ) {
                                self.remove_sync_entity(
                                    SyncScope::ProjectTemplates,
                                    "prompt_template",
                                    &template.id.to_string(),
                                )?;
                                issues.push(issue);
                                continue;
                            }
                            return Err(error);
                        }
                    }
                } else {
                    None
                };
                let payload = if deleted {
                    None
                } else {
                    Some(serde_json::json!({
                        "template": template,
                        "contentBase64": content.map(|bytes| BASE64.encode(bytes)),
                    }))
                };
                let payload = payload
                    .map(|value| {
                        serde_json::to_string(&value)
                            .map_err(|error| StorageError::Io(io::Error::other(error.to_string())))
                    })
                    .transpose()?;
                self.upsert_sync_entity(
                    SyncScope::ProjectTemplates,
                    "prompt_template",
                    &template.id.to_string(),
                    &template.name,
                    payload.as_deref(),
                    deleted,
                )?;
            }
        }
        if requested.contains(&SyncScope::Models) {
            for record in self.list_model_records()? {
                let payload = serde_json::json!({
                    "id": record.model.id,
                    "provider": record.model.provider,
                    "modelId": record.model.model_id,
                    "displayName": record.model.display_name,
                    "configJson": record.model.config_json,
                    "credentialRef": record.credential_ref,
                    "isDefault": record.is_default,
                    "revision": record.model.revision,
                });
                let payload = serde_json::to_string(&payload)
                    .map_err(|error| StorageError::Io(io::Error::other(error.to_string())))?;
                self.upsert_sync_entity(
                    SyncScope::Models,
                    "model",
                    &record.model.id.to_string(),
                    &record.model.display_name,
                    Some(&payload),
                    false,
                )?;
            }
        }
        if requested.contains(&SyncScope::Projects) {
            // Older builds persisted project tombstones. Project deletion is
            // final, so clean those historical rows while refreshing the
            // catalog before exposing a manifest to a peer.
            {
                let connection = self.lock()?;
                connection.execute(
                    "DELETE FROM sync_entities WHERE scope = ?1 AND entity_kind = 'project' AND deleted_at_ms IS NOT NULL",
                    [SyncScope::Projects.as_str()],
                )?;
            }
            for project in self.list_projects()? {
                let payload = match self.project_sync_payload(
                    project.id,
                    requested.contains(&SyncScope::Models),
                    requested.contains(&SyncScope::ProjectTemplates),
                ) {
                    Ok(payload) => payload,
                    Err(error) => {
                        if let Some(issue) = sync_catalog_issue(
                            SyncScope::Projects,
                            "project",
                            &project.id.to_string(),
                            &project.name,
                            &error,
                        ) {
                            self.remove_sync_entity(
                                SyncScope::Projects,
                                "project",
                                &project.id.to_string(),
                            )?;
                            issues.push(issue);
                            continue;
                        }
                        return Err(error);
                    }
                };
                let payload = serde_json::to_string(&payload)
                    .map_err(|error| StorageError::Io(io::Error::other(error.to_string())))?;
                self.upsert_sync_entity(
                    SyncScope::Projects,
                    "project",
                    &project.id.to_string(),
                    &project.name,
                    Some(&payload),
                    false,
                )?;
            }
        }
        Ok(issues)
    }

    fn remove_sync_entity(
        &self,
        scope: SyncScope,
        entity_kind: &str,
        entity_id: &str,
    ) -> Result<(), StorageError> {
        let connection = self.lock()?;
        connection.execute(
            "DELETE FROM sync_entities WHERE scope = ?1 AND entity_kind = ?2 AND entity_id = ?3",
            params![scope.as_str(), entity_kind, entity_id],
        )?;
        Ok(())
    }

    fn upsert_sync_entity(
        &self,
        scope: SyncScope,
        entity_kind: &str,
        entity_id: &str,
        name: &str,
        payload_json: Option<&str>,
        deleted: bool,
    ) -> Result<(), StorageError> {
        if let Some(payload) = payload_json {
            validate_sync_json(payload)?;
        }
        let content_hash = payload_json
            .map(|payload| sync_sha256_hex(payload.as_bytes()))
            .unwrap_or_else(|| {
                sync_sha256_hex(format!("{}/{}/{}", scope, entity_kind, entity_id).as_bytes())
            });
        let byte_len = payload_json.map_or(0, |payload| payload.len()) as i64;
        let scope_name = scope.as_str();
        let unchanged = {
            let connection = self.lock()?;
            connection
                .query_row(
                    "SELECT content_hash, deleted_at_ms, name FROM sync_entities WHERE scope = ?1 AND entity_kind = ?2 AND entity_id = ?3",
                    params![scope_name, entity_kind, entity_id],
                    |row| {
                        let old_hash: String = row.get(0)?;
                        let old_deleted = row.get::<_, Option<i64>>(1)?.is_some();
                        let old_name: String = row.get(2)?;
                        Ok(old_hash == content_hash && old_deleted == deleted && old_name == name)
                    },
                )
                .optional()?
                .unwrap_or(false)
        };
        if unchanged {
            return Ok(());
        }
        let version = self.next_sync_version()?;
        let connection = self.lock()?;
        connection.execute(
            "INSERT INTO sync_entities(scope, entity_kind, entity_id, name, updated_at_ms, logical_counter, device_id, content_hash, byte_len, deleted_at_ms, payload_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11) ON CONFLICT(scope, entity_kind, entity_id) DO UPDATE SET name = excluded.name, updated_at_ms = excluded.updated_at_ms, logical_counter = excluded.logical_counter, device_id = excluded.device_id, content_hash = excluded.content_hash, byte_len = excluded.byte_len, deleted_at_ms = excluded.deleted_at_ms, payload_json = excluded.payload_json",
            params![
                scope_name,
                entity_kind,
                entity_id,
                name,
                version.updated_at_ms,
                version.logical_counter as i64,
                version.device_id,
                content_hash,
                byte_len,
                deleted.then_some(version.updated_at_ms),
                payload_json,
            ],
        )?;
        Ok(())
    }

    fn mark_sync_deleted(
        &self,
        scope: SyncScope,
        entity_kind: &str,
        entity_id: &str,
        name: &str,
    ) -> Result<(), StorageError> {
        self.upsert_sync_entity(scope, entity_kind, entity_id, name, None, true)
    }

    fn project_sync_payload(
        &self,
        project_id: EntityId,
        include_models: bool,
        include_templates: bool,
    ) -> Result<serde_json::Value, StorageError> {
        self.export_sync_project_package(project_id, include_models, include_templates)
    }

    /// WAL readers do not queue behind the application's write mutex.
    fn read_lock(&self) -> Result<MutexGuard<'_, Connection>, StorageError> {
        if self.readers.is_empty() {
            return self.lock();
        }
        for reader in &self.readers {
            if let Ok(connection) = reader.try_lock() {
                return Ok(connection);
            }
        }
        self.readers[0]
            .lock()
            .map_err(|_| StorageError::Io(io::Error::other("reader mutex poisoned")))
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>, StorageError> {
        self.connection
            .lock()
            .map_err(|_| StorageError::Io(io::Error::other("storage mutex poisoned")))
    }
}

fn sync_catalog_issue(
    scope: SyncScope,
    entity_kind: &str,
    entity_id: &str,
    name: &str,
    error: &StorageError,
) -> Option<SyncManifestIssue> {
    let (code, message): (String, String) = match error {
        StorageError::BlobMissing(hash) => (
            "SYNC_BLOB_MISSING".to_owned(),
            format!("blob {hash} is missing from the blob store"),
        ),
        StorageError::BlobHashMismatch { expected, actual } => (
            "SYNC_BLOB_HASH_MISMATCH".to_owned(),
            format!("blob {expected} failed integrity check (got {actual})"),
        ),
        StorageError::NotFound { entity, id } if *entity == "template revision" => (
            "SYNC_TEMPLATE_DOCUMENT_MISSING".to_owned(),
            format!("template revision {id} is missing from the template catalog"),
        ),
        StorageError::Io(error) if error.kind() == io::ErrorKind::InvalidData => {
            let message = error.to_string();
            let Some((code, detail)) = message.split_once(':') else {
                return None;
            };
            if !code.starts_with("SYNC_") {
                return None;
            }
            (code.to_owned(), detail.trim().to_owned())
        }
        _ => return None,
    };
    Some(SyncManifestIssue {
        scope,
        entity_kind: entity_kind.to_owned(),
        entity_id: entity_id.to_owned(),
        name: name.to_owned(),
        code,
        message,
    })
}

/// Repair the proven legacy settings-invalidation shape once at startup.
/// Ordinary reads must never open a write transaction to repair history.
fn recover_legacy_rewrite_pointers(connection: &Connection) -> Result<(), StorageError> {
    let has_rewrite_table: Option<i64> = connection
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='rewrite_revisions'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if has_rewrite_table.is_none() {
        return Ok(());
    }
    let transaction =
        rusqlite::Transaction::new_unchecked(connection, TransactionBehavior::Immediate)?;
    transaction.execute_batch(
        "CREATE TEMP TABLE legacy_rewrite_recovery AS
         SELECT source_id, source_revision, chapter_id, id FROM (
           SELECT r.id, r.source_id, r.source_revision, r.chapter_id,
             ROW_NUMBER() OVER (PARTITION BY r.source_id, r.source_revision, r.chapter_id ORDER BY r.created_at DESC, r.rowid DESC) AS rank
           FROM rewrite_revisions r JOIN sources s ON s.id=r.source_id AND s.project_id=r.project_id
           WHERE r.status='historical' AND s.current_revision=r.source_revision AND s.current_split_revision=r.split_revision
             AND NOT EXISTS (SELECT 1 FROM rewrite_current c JOIN rewrite_revisions existing ON existing.id=c.revision_id WHERE c.source_id=r.source_id AND c.source_revision=r.source_revision AND c.chapter_id=r.chapter_id AND existing.status='current')
             AND EXISTS (SELECT 1 FROM derived_invalidations i WHERE i.project_id=r.project_id AND i.kind='rewrite_output' AND (i.chapter_id IS NULL OR i.chapter_id=r.chapter_id) AND i.created_at>=r.created_at)
         ) WHERE rank=1;
         INSERT OR REPLACE INTO rewrite_current(source_id, source_revision, chapter_id, revision_id) SELECT source_id, source_revision, chapter_id, id FROM legacy_rewrite_recovery;
         UPDATE rewrite_revisions SET status='current' WHERE id IN (SELECT id FROM legacy_rewrite_recovery);
         DROP TABLE legacy_rewrite_recovery;"
    )?;
    transaction.commit()?;
    Ok(())
}

fn configure_connection(connection: &Connection) -> Result<(), StorageError> {
    // Keep every committed mutation durable across a process restart or an
    // abrupt mobile/desktop shutdown.  SQLite's default is FULL today, but
    // setting it explicitly prevents a build/runtime default from silently
    // weakening the guarantee for the shared app database.
    connection.execute_batch(
        "PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000; PRAGMA synchronous = FULL;",
    )?;
    let mut last_error = None;
    for _ in 0..50 {
        match connection.execute_batch("PRAGMA journal_mode = WAL;") {
            Ok(()) => return Ok(()),
            Err(error) if is_busy(&error) => {
                last_error = Some(error);
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => return Err(error.into()),
        }
    }
    Err(last_error
        .expect("journal mode retry records an error")
        .into())
}

fn migrate(connection: &Connection) -> Result<(), StorageError> {
    // Model-table replacement must happen with foreign-key checks paused,
    // outside the transaction. The migration verifies every reference before
    // committing and restores enforcement even after a failed upgrade.
    connection.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let result = migrate_schema(connection);
    let restore = connection.execute_batch("PRAGMA foreign_keys = ON;");
    result?;
    restore?;
    Ok(())
}

fn migrate_schema(connection: &Connection) -> Result<(), StorageError> {
    let mut last_error = None;
    for _ in 0..50 {
        let result = (|| -> Result<(), StorageError> {
            let transaction = connection.unchecked_transaction()?;
            transaction.execute_batch(MIGRATION_1)?;
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest > MAX_SUPPORTED_SCHEMA_VERSION {
                return Err(StorageError::UnsupportedSchemaVersion {
                    found: latest,
                    supported: MAX_SUPPORTED_SCHEMA_VERSION,
                });
            }
            if latest < 1 {
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![1_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 2 {
                transaction.execute_batch(MIGRATION_2)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![2_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 3 {
                transaction.execute_batch(MIGRATION_3)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![3_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 4 {
                transaction.execute_batch(MIGRATION_4)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![4_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 5 {
                transaction.execute_batch(MIGRATION_5)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![5_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 6 {
                transaction.execute_batch(MIGRATION_6)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![6_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 7 {
                transaction.execute_batch(MIGRATION_7)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![7_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 8 {
                transaction.execute_batch(MIGRATION_8)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![8_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 9 {
                transaction.execute_batch(MIGRATION_9)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![9_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 10 {
                transaction.execute_batch(MIGRATION_10)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![10_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 11 {
                transaction.execute_batch(MIGRATION_11)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![11_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 12 {
                transaction.execute_batch(MIGRATION_12)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![12_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 13 {
                transaction.execute_batch(MIGRATION_13)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![13_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 14 {
                transaction.execute_batch(MIGRATION_14)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![14_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 15 {
                migrate_model_identity(&transaction)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![15_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 16 {
                migrate_processing_modes(&transaction)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![16_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 17 {
                // Some minimal legacy fixtures (and a few early desktop
                // snapshots) contain only the catalog tables. They still
                // carry a schema marker, but have never created rewrite
                // revisions; the additive migration is a no-op for those
                // databases and must not make them unopenable.
                let has_rewrite_revisions: bool = transaction.query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'rewrite_revisions')",
                    [],
                    |row| row.get(0),
                )?;
                if has_rewrite_revisions {
                    transaction.execute_batch(MIGRATION_17)?;
                    migrate_quality_state(&transaction)?;
                }
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![17_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 18 {
                let has_summary_runs: bool = transaction.query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'summary_runs')",
                    [],
                    |row| row.get(0),
                )?;
                if has_summary_runs {
                    transaction.execute_batch(MIGRATION_18)?;
                }
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![18_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 19 {
                transaction.execute_batch(MIGRATION_19)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![19_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 20 {
                // Legacy fixtures may not contain the synchronization tables.
                // Additive ALTER statements are safe for released databases;
                // create the project identity table only when projects exist.
                let has_devices: bool = transaction.query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='sync_devices')",
                    [], |row| row.get(0)
                )?;
                if has_devices {
                    transaction.execute_batch(MIGRATION_20)?;
                } else {
                    transaction.execute_batch("CREATE TABLE IF NOT EXISTS sync_project_keys (project_id TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE, sync_key TEXT NOT NULL UNIQUE, created_at INTEGER NOT NULL);")?;
                }
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![20_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 21 {
                transaction.execute_batch(MIGRATION_21)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![21_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 22 {
                let has_project_snapshots: bool = transaction.query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='project_snapshots')",
                    [],
                    |row| row.get(0),
                )?;
                if has_project_snapshots {
                    transaction.execute_batch(MIGRATION_22)?;
                }
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![22_i64, now()],
                )?;
            }
            // Transfer events are additive runtime state rather than part of
            // the logical project package schema.  Create the table on every
            // open so databases already at schema 22 gain the event log
            // without forcing a package-version bump on older peers.
            cleanup_project_sync_placeholders(&transaction)?;
            transaction.execute_batch(MIGRATION_23)?;
            transaction.execute_batch(MIGRATION_REWRITE_CHECKPOINTS)?;
            transaction.execute_batch(illustrations::MIGRATION_24)?;
            illustrations::character_batches::ensure_schema(&transaction)?;
            illustration_prompt_tasks::ensure_schema(&transaction)?;
            illustrations::character_merges::ensure_schema(&transaction)?;
            transaction.execute(
                "INSERT OR IGNORE INTO schema_migrations(version, applied_at) VALUES (24, ?1)",
                [now()],
            )?;
            transaction.execute_batch(illustrations::MIGRATION_25)?;
            let has_primary_migration: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=25)",
                [],
                |row| row.get(0),
            )?;
            if !has_primary_migration {
                illustrations::backfill_primary_portraits(&transaction, None)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (25, ?1)",
                    [now()],
                )?;
            }
            transaction.execute_batch(illustrations::MIGRATION_26)?;
            let has_identity_migration: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=26)",
                [],
                |row| row.get(0),
            )?;
            if !has_identity_migration {
                illustrations::reconcile_all_character_identities(&transaction)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (26, ?1)",
                    [now()],
                )?;
            }
            // Also compensate already-upgraded schema26 databases before they
            // can export a package containing an obsolete character FK.
            illustrations::repair_redirected_character_occurrences(&transaction)?;
            transaction.execute_batch(illustrations::MIGRATION_27)?;
            let has_conservative_identity_migration: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=27)",
                [],
                |row| row.get(0),
            )?;
            if !has_conservative_identity_migration {
                illustrations::repair_legacy_character_identities(&transaction, None)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES(27, ?1)",
                    [now()],
                )?;
            }
            transaction.execute_batch(illustrations::MIGRATION_28)?;
            let has_history_migration: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=28)",
                [],
                |row| row.get(0),
            )?;
            if !has_history_migration {
                illustrations::backfill_abandoned_history(&transaction, None)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES(28, ?1)",
                    [now()],
                )?;
            }
            let has_rewrite_table: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='rewrite_revisions')", [], |row| row.get(0),
            )?;
            if has_rewrite_table {
                let has_budget_column: bool = transaction.query_row(
                    "SELECT EXISTS(SELECT 1 FROM pragma_table_info('rewrite_revisions') WHERE name='budget_snapshot_json')", [], |row| row.get(0),
                )?;
                if !has_budget_column {
                    transaction.execute_batch(
                        "ALTER TABLE rewrite_revisions ADD COLUMN budget_snapshot_json TEXT;",
                    )?;
                }
            }
            transaction.execute(
                "INSERT OR IGNORE INTO schema_migrations(version, applied_at) VALUES(29, ?1)",
                [now()],
            )?;
            transaction.execute_batch(videos::MIGRATION_30)?;
            videos::migrate_composer(&transaction)?;
            blob_cleanup::initialize(&transaction)?;
            transaction.execute(
                "INSERT OR IGNORE INTO schema_migrations(version, applied_at) VALUES(30, ?1)",
                [now()],
            )?;
            transaction.execute(
                "INSERT OR IGNORE INTO schema_migrations(version, applied_at) VALUES(31, ?1)",
                [now()],
            )?;
            transaction.execute_batch(videos::MIGRATION_32)?;
            transaction.execute(
                "INSERT OR IGNORE INTO schema_migrations(version, applied_at) VALUES(32, ?1)",
                [now()],
            )?;
            // Repair reservations left by earlier versions after history cleanup
            // or explicit abandonment, including already-migrated databases.
            illustrations::reconcile_reviewed_batch_scenes(&transaction, None)?;
            transaction.commit()?;
            Ok(())
        })();
        match result {
            Ok(()) => return Ok(()),
            Err(error) if is_storage_busy(&error) => {
                last_error = Some(error);
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => return Err(error),
        }
    }
    Err(last_error.expect("migration retry records an error"))
}

fn migrate_model_identity(transaction: &rusqlite::Transaction<'_>) -> Result<(), StorageError> {
    use std::collections::BTreeSet;

    transaction.execute_batch(MIGRATION_15)?;
    let models = transaction
        .prepare("SELECT id, display_name FROM models ORDER BY is_default DESC, id")?
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let reserved_names = models
        .iter()
        .map(|(_, name)| name.trim().to_owned())
        .collect::<BTreeSet<_>>();
    let mut used_names = BTreeSet::new();
    for (id, original_name) in models {
        let name = original_name.trim();
        let unique_name = if used_names.contains(name) {
            let mut suffix = 2;
            loop {
                let candidate = format!("{name} ({suffix})");
                if !used_names.contains(&candidate) && !reserved_names.contains(&candidate) {
                    break candidate;
                }
                suffix += 1;
            }
        } else {
            name.to_owned()
        };
        used_names.insert(unique_name.clone());
        transaction.execute(
            "INSERT INTO models_v15(id, provider, model_id, display_name, config_json, revision, credential_ref, is_default, config_hash) SELECT id, provider, model_id, ?1, config_json, revision, credential_ref, is_default, config_hash FROM models WHERE id = ?2",
            params![unique_name, id],
        )?;
    }
    transaction.execute_batch(
        "DROP TABLE models; ALTER TABLE models_v15 RENAME TO models;
         CREATE UNIQUE INDEX idx_models_single_default ON models(is_default) WHERE is_default = 1;",
    )?;
    if transaction
        .prepare("PRAGMA foreign_key_check")?
        .exists([])?
    {
        return Err(StorageError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            "model migration would invalidate a database reference",
        )));
    }
    Ok(())
}

/// Hide placeholder rows left by older project-only imports. A few very old
/// catalog-only fixtures do not contain the global template table, so this is
/// deliberately table-aware rather than part of the unconditional SQL batch.
fn cleanup_project_sync_placeholders(
    transaction: &rusqlite::Transaction<'_>,
) -> Result<(), StorageError> {
    let has_models: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'models')",
        [],
        |row| row.get(0),
    )?;
    if has_models {
        // The legacy table has a catalog-wide UNIQUE(display_name). Rename
        // archived rows once so a newly configured model can reuse the user
        // visible name without touching snapshot foreign keys.
        transaction.execute(
            "UPDATE models
             SET display_name = display_name || ' (已删除 ' || substr(id, 1, 8) || ')'
             WHERE deleted_at IS NOT NULL
               AND display_name NOT LIKE '% (已删除 %'",
            [],
        )?;
        transaction.execute(
            "UPDATE models
             SET deleted_at = COALESCE(deleted_at, strftime('%s','now')), is_default = 0
             WHERE deleted_at IS NULL
               AND provider = 'custom'
               AND model_id LIKE 'imported-%'
               AND display_name LIKE '待配置模型 %'
               AND config_json = '{}'
               AND credential_ref = ''",
            [],
        )?;
    }
    let has_templates: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'templates')",
        [],
        |row| row.get(0),
    )?;
    if has_templates {
        let has_deleted_at: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('templates') WHERE name = 'deleted_at')",
            [],
            |row| row.get(0),
        )?;
        if has_deleted_at {
            transaction.execute(
                "UPDATE templates
                 SET deleted_at = COALESCE(deleted_at, strftime('%s','now'))
                 WHERE deleted_at IS NULL
                   AND current_revision = 0
                   AND external_id IS NULL
                   AND name LIKE '待配置模板 %'",
                [],
            )?;
        }
    }
    Ok(())
}

fn migrate_processing_modes(transaction: &rusqlite::Transaction<'_>) -> Result<(), StorageError> {
    let default_retry_count = renovel_domain::DEFAULT_AUTO_RETRY_COUNT;
    let table_exists = |table: &str| -> Result<bool, StorageError> {
        Ok(transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
            [table],
            |row| row.get::<_, i64>(0),
        )? != 0)
    };

    if table_exists("project_snapshots")? {
        transaction.execute_batch(MIGRATION_16)?;
        let snapshots = transaction
            .prepare("SELECT id, config_json FROM project_snapshots")?
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (id, config_json) in snapshots {
            let mut config = serde_json::from_str::<serde_json::Value>(&config_json)
                .unwrap_or_else(|_| serde_json::json!({}));
            if let Some(object) = config.as_object_mut() {
                object.insert(
                    "mode".to_owned(),
                    serde_json::Value::String("semi_automatic".to_owned()),
                );
                object.insert(
                    "processingMode".to_owned(),
                    serde_json::Value::String("semi_automatic".to_owned()),
                );
                let retry_count = object
                    .get("autoRetryCount")
                    .and_then(serde_json::Value::as_i64)
                    .filter(|value| (0..=10).contains(value))
                    .unwrap_or(default_retry_count);
                object.insert(
                    "autoRetryCount".to_owned(),
                    serde_json::Value::from(retry_count),
                );
            }
            transaction.execute(
                "UPDATE project_snapshots SET config_json = ?1 WHERE id = ?2",
                rusqlite::params![config.to_string(), id],
            )?;
        }
    }

    if table_exists("wizard_drafts")? {
        let draft_rows = transaction
            .prepare("SELECT id, payload_json FROM wizard_drafts")?
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (id, payload_json) in draft_rows {
            let mut payload = serde_json::from_str::<serde_json::Value>(&payload_json)
                .unwrap_or_else(|_| serde_json::json!({}));
            if let Some(object) = payload.as_object_mut() {
                object.insert(
                    "mode".to_owned(),
                    serde_json::Value::String("semi_automatic".to_owned()),
                );
                let retry_count = object
                    .get("autoRetryCount")
                    .and_then(serde_json::Value::as_i64)
                    .filter(|value| (0..=10).contains(value))
                    .unwrap_or(default_retry_count);
                object.insert(
                    "autoRetryCount".to_owned(),
                    serde_json::Value::from(retry_count),
                );
            }
            transaction.execute(
                "UPDATE wizard_drafts SET payload_json = ?1 WHERE id = ?2",
                rusqlite::params![payload.to_string(), id],
            )?;
        }
    }

    if table_exists("project_settings")? {
        let settings_rows = transaction
            .prepare("SELECT id, strategy_json, config_json FROM project_settings")?
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (id, strategy_json, config_json) in settings_rows {
            let mut strategy = serde_json::from_str::<serde_json::Value>(&strategy_json)
                .unwrap_or_else(|_| serde_json::json!({}));
            if let Some(object) = strategy.as_object_mut() {
                object.insert(
                    "mode".to_owned(),
                    serde_json::Value::String("semi_automatic".to_owned()),
                );
                let retry_count = object
                    .get("autoRetryCount")
                    .and_then(serde_json::Value::as_i64)
                    .filter(|value| (0..=10).contains(value))
                    .unwrap_or(default_retry_count);
                object.insert(
                    "autoRetryCount".to_owned(),
                    serde_json::Value::from(retry_count),
                );
            }
            let mut config = serde_json::from_str::<serde_json::Value>(&config_json)
                .unwrap_or_else(|_| serde_json::json!({}));
            if let Some(object) = config.as_object_mut() {
                object.insert(
                    "mode".to_owned(),
                    serde_json::Value::String("semi_automatic".to_owned()),
                );
                object.insert(
                    "processingMode".to_owned(),
                    serde_json::Value::String("semi_automatic".to_owned()),
                );
                object.insert(
                    "autoRetryCount".to_owned(),
                    serde_json::Value::from(default_retry_count),
                );
            }
            transaction.execute(
                "UPDATE project_settings SET strategy_json = ?1, config_json = ?2 WHERE id = ?3",
                rusqlite::params![strategy.to_string(), config.to_string(), id],
            )?;
        }
    }
    Ok(())
}

fn is_busy(error: &rusqlite::Error) -> bool {
    matches!(
        error,
        rusqlite::Error::SqliteFailure(failure, _)
            if failure.code == rusqlite::ErrorCode::DatabaseBusy
                || failure.code == rusqlite::ErrorCode::DatabaseLocked
    )
}

fn is_storage_busy(error: &StorageError) -> bool {
    matches!(error, StorageError::Sqlite(error) if is_busy(error))
}

fn ensure_exists(connection: &Connection, table: &str, id: EntityId) -> Result<(), StorageError> {
    let query = format!("SELECT 1 FROM {table} WHERE id = ?1");
    let exists = connection
        .query_row(&query, [id.to_string()], |row| row.get::<_, i64>(0))
        .optional()?;
    if exists.is_none() {
        return Err(StorageError::NotFound {
            entity: table_name(table),
            id: id.to_string(),
        });
    }
    Ok(())
}

fn ensure_project_unlocked_tx(
    transaction: &rusqlite::Transaction<'_>,
    project_id: EntityId,
) -> Result<(), StorageError> {
    let run_id = transaction
        .query_row(
            "SELECT run_id FROM pipeline_project_locks WHERE project_id = ?1",
            [project_id.to_string()],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    if let Some(run_id) = run_id {
        return Err(StorageError::ProjectRunLocked {
            project_id,
            run_id: parse_id(&run_id)?,
        });
    }
    if let Some((lock_id, kind, reason, affected_chapters)) = transaction
        .query_row(
            "SELECT lock_id, kind, reason, affected_chapters FROM project_operation_locks WHERE project_id = ?1",
            [project_id.to_string()],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            },
        )
        .optional()?
    {
        return Err(StorageError::ProjectOperationLocked {
            project_id,
            lock_id: parse_id(&lock_id)?,
            kind,
            reason,
            affected_chapters,
        });
    }
    Ok(())
}

/// Settings and global configuration writes also wait for an active summary
/// run.  Summary runs are intentionally created before processing starts so
/// the run id can be resumed, therefore their durable run status is the
/// authoritative lock until the processing guard is acquired.
fn ensure_project_settings_unlocked_tx(
    transaction: &rusqlite::Transaction<'_>,
    project_id: EntityId,
) -> Result<(), StorageError> {
    ensure_project_unlocked_tx(transaction, project_id)?;
    if let Some((run_id, affected_chapters)) = transaction
        .query_row(
            "SELECT r.id, COUNT(c.id) FROM summary_runs r LEFT JOIN summary_chapters c ON c.run_id = r.id WHERE r.project_id = ?1 AND r.status IN ('running', 'stopping') GROUP BY r.id ORDER BY r.updated_at DESC, r.id DESC LIMIT 1",
            [project_id.to_string()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
        )
        .optional()?
    {
        return Err(StorageError::ProjectOperationLocked {
            project_id,
            lock_id: parse_id(&run_id)?,
            kind: "summary".to_owned(),
            reason: "summary and scene identification are running".to_owned(),
            affected_chapters,
        });
    }
    Ok(())
}

fn table_name(table: &str) -> &'static str {
    match table {
        "projects" => "projects",
        "runs" => "runs",
        "jobs" => "jobs",
        "sources" => "sources",
        "templates" => "templates",
        "models" => "models",
        "results" => "results",
        "blobs" => "blobs",
        _ => "entity",
    }
}

fn parse_sync_scope(value: &str) -> rusqlite::Result<SyncScope> {
    match value {
        "project_templates" => Ok(SyncScope::ProjectTemplates),
        "models" => Ok(SyncScope::Models),
        "projects" => Ok(SyncScope::Projects),
        _ => Err(rusqlite::Error::InvalidColumnType(
            0,
            "scope".to_owned(),
            rusqlite::types::Type::Text,
        )),
    }
}

fn validate_sync_json(payload_json: &str) -> Result<(), StorageError> {
    let value = serde_json::from_str::<serde_json::Value>(payload_json).map_err(|error| {
        StorageError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            error.to_string(),
        ))
    })?;
    if !value.is_object() {
        return Err(StorageError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            "sync payload must be a JSON object",
        )));
    }
    if contains_secret_key_value(&value) {
        return Err(StorageError::Io(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "sync payload contains a secret value",
        )));
    }
    Ok(())
}

fn pipeline_run_from_row(row: &Row<'_>) -> rusqlite::Result<PipelineRun> {
    Ok(PipelineRun {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        project_id: parse_id_value(row.get::<_, String>(1)?)?,
        generation: row.get(2)?,
        status: row.get(3)?,
        snapshot_id: row
            .get::<_, Option<String>>(4)?
            .map(parse_id_value)
            .transpose()?,
        snapshot_hash: row.get(5)?,
        snapshot_json: row.get(6)?,
        idempotency_key: row.get(7)?,
        stop_requested: row.get::<_, i64>(8)? != 0,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
        revision: row.get(11)?,
    })
}

fn pipeline_job_from_row(row: &Row<'_>) -> rusqlite::Result<PipelineJob> {
    Ok(PipelineJob {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        run_id: parse_id_value(row.get::<_, String>(1)?)?,
        stage: row.get(2)?,
        status: row.get(3)?,
        input_hash: row.get(4)?,
        idempotency_key: row.get(5)?,
        provider_scope: row.get(6)?,
        position: row.get(7)?,
        attempt: row.get(8)?,
        next_run_at: row.get(9)?,
        payload_json: row.get(10)?,
        revision: row.get(11)?,
    })
}

fn pipeline_attempt_from_row(row: &Row<'_>) -> rusqlite::Result<PipelineAttempt> {
    Ok(PipelineAttempt {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        job_id: parse_id_value(row.get::<_, String>(1)?)?,
        attempt_no: row.get(2)?,
        status: row.get(3)?,
        lease_owner: row.get(4)?,
        lease_token: row.get(5)?,
        lease_expires_at: row.get(6)?,
        started_at: row.get(7)?,
        finished_at: row.get(8)?,
        error_code: row.get(9)?,
        retry_after: row.get(10)?,
        revision: row.get(11)?,
    })
}

fn pipeline_event_from_row(row: &Row<'_>) -> rusqlite::Result<PipelineEvent> {
    Ok(PipelineEvent {
        run_id: parse_id_value(row.get::<_, String>(0)?)?,
        sequence: row.get(1)?,
        event_type: row.get(2)?,
        payload_json: row.get(3)?,
        created_at: row.get(4)?,
    })
}

fn pipeline_result_from_row(row: &Row<'_>) -> rusqlite::Result<PipelineResult> {
    Ok(PipelineResult {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        run_id: parse_id_value(row.get::<_, String>(1)?)?,
        job_id: parse_id_value(row.get::<_, String>(2)?)?,
        attempt_id: parse_id_value(row.get::<_, String>(3)?)?,
        publication_key: row.get(4)?,
        input_hash: row.get(5)?,
        blob_hash: row.get(6)?,
        status: row.get(7)?,
        created_at: row.get(8)?,
    })
}

fn summary_run_from_row(row: &Row<'_>) -> rusqlite::Result<SummaryRun> {
    Ok(SummaryRun {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        project_id: parse_id_value(row.get::<_, String>(1)?)?,
        source_id: parse_id_value(row.get::<_, String>(2)?)?,
        source_revision: row.get(3)?,
        split_revision: row.get(4)?,
        source_hash: row.get(5)?,
        snapshot_hash: row.get(6)?,
        snapshot_json: row.get(7)?,
        process_stage: row.get(8)?,
        status: row.get(9)?,
        idempotency_key: row.get(10)?,
        stop_requested: row.get::<_, i64>(11)? != 0,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
        revision: row.get(14)?,
    })
}

fn summary_chapter_from_row(row: &Row<'_>) -> rusqlite::Result<SummaryChapterTask> {
    Ok(SummaryChapterTask {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        run_id: parse_id_value(row.get::<_, String>(1)?)?,
        chapter_id: row.get(2)?,
        chapter_order: row.get(3)?,
        source_hash: row.get(4)?,
        snapshot_hash: row.get(5)?,
        summary_status: row.get(6)?,
        identification_status: row.get(7)?,
        status: row.get(8)?,
        current_revision_id: row
            .get::<_, Option<String>>(9)?
            .map(parse_id_value)
            .transpose()?,
        error_kind: row.get(10)?,
        error_message: row.get(11)?,
        revision: row.get(12)?,
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

fn summary_revision_from_row(row: &Row<'_>) -> rusqlite::Result<SummaryRevision> {
    Ok(SummaryRevision {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        task_id: parse_id_value(row.get::<_, String>(1)?)?,
        run_id: parse_id_value(row.get::<_, String>(2)?)?,
        chapter_id: row.get(3)?,
        source_hash: row.get(4)?,
        snapshot_hash: row.get(5)?,
        summary_status: row.get(6)?,
        identification_status: row.get(7)?,
        status: row.get(8)?,
        summary_json: row.get(9)?,
        identification_json: row.get(10)?,
        error_kind: row.get(11)?,
        error_message: row.get(12)?,
        created_at: row.get(13)?,
    })
}

fn summary_attempt_from_row(row: &Row<'_>) -> rusqlite::Result<SummaryAttempt> {
    Ok(SummaryAttempt {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        task_id: parse_id_value(row.get::<_, String>(1)?)?,
        stage: row.get(2)?,
        attempt_no: row.get(3)?,
        status: row.get(4)?,
        error_kind: row.get(5)?,
        created_at: row.get(6)?,
    })
}

fn approved_scene_set_from_row(row: &Row<'_>) -> rusqlite::Result<ApprovedSceneSet> {
    let scenes_json: String = row.get(9)?;
    let summary_revision_ids_json: String = row.get(10)?;
    let stored: StoredSceneSet = serde_json::from_str(&scenes_json).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(9, rusqlite::types::Type::Text, Box::new(error))
    })?;
    let summary_revision_ids: Vec<EntityId> = serde_json::from_str(&summary_revision_ids_json)
        .map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                10,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?;
    Ok(ApprovedSceneSet {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        project_id: parse_id_value(row.get::<_, String>(1)?)?,
        source_id: parse_id_value(row.get::<_, String>(2)?)?,
        source_revision: row.get(3)?,
        split_revision: row.get(4)?,
        summary_run_id: parse_id_value(row.get::<_, String>(5)?)?,
        source_hash: row.get(6)?,
        revision: row.get(7)?,
        status: row.get(8)?,
        scenes: stored.scenes,
        reviewed: stored.reviewed,
        category_rules: stored.category_rules,
        summary_revision_ids,
        created_at: row.get(11)?,
    })
}

fn migrate_quality_state(transaction: &rusqlite::Transaction<'_>) -> Result<(), StorageError> {
    // Releases before schema 17 overloaded quality_status="stale" when a
    // configuration invalidation happened. The immutable patch set still
    // contains the status measured at publication, so recover it when
    // possible and keep the configuration change in its own field.
    let rows = transaction
        .prepare(
            "SELECT id, quality_status, patch_set_json FROM rewrite_revisions WHERE quality_status = 'stale'",
        )?
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (id, quality_status, patch_set_json) in rows {
        let recovered = serde_json::from_str::<PatchSet>(&patch_set_json)
            .ok()
            .map(|patch_set| patch_set.quality_status)
            .filter(|status| !status.trim().is_empty() && status != "stale");
        let status = recovered.as_deref().unwrap_or(&quality_status);
        let reason = if recovered.is_some() {
            "legacy_quality_status_recovered"
        } else {
            "legacy_quality_status_unrecoverable"
        };
        transaction.execute(
            "UPDATE rewrite_revisions SET quality_status = ?1, quality_config_changed = 1, quality_config_change_reason = ?2 WHERE id = ?3",
            params![status, reason, id],
        )?;
    }
    Ok(())
}

fn rewrite_revision_from_row(row: &Row<'_>) -> rusqlite::Result<RewriteRevision> {
    Ok(RewriteRevision {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        project_id: parse_id_value(row.get::<_, String>(1)?)?,
        source_id: parse_id_value(row.get::<_, String>(2)?)?,
        source_revision: row.get(3)?,
        split_revision: row.get(4)?,
        chapter_id: row.get(5)?,
        source_hash: row.get(6)?,
        plan_id: row.get(7)?,
        input_hash: row.get(8)?,
        publication_key: row.get(9)?,
        patch_set_json: row.get(10)?,
        result_blob_hash: row.get(11)?,
        result_hash: row.get(12)?,
        status: row.get(13)?,
        quality_status: row.get(14)?,
        quality_config_changed: row.get::<_, i64>(15)? != 0,
        quality_config_change_reason: row.get(16)?,
        budget_snapshot_json: row.get(18)?,
        created_at: row.get(17)?,
    })
}

fn rewrite_checkpoint_status_is_success(status: &str) -> bool {
    matches!(
        status.trim().to_ascii_lowercase().as_str(),
        "succeeded" | "completed" | "published" | "valid" | "reused"
    )
}

fn validate_checkpoint_json_value(
    value: &serde_json::Value,
    field: &str,
) -> Result<(), StorageError> {
    if contains_secret_key_value(value) {
        return Err(StorageError::InvalidPipelineConfig(format!(
            "rewrite checkpoint {field} contains a secret value"
        )));
    }
    Ok(())
}

fn validate_rewrite_checkpoint_input(input: &RewriteCheckpointUpsert) -> Result<(), StorageError> {
    if input.source_revision < 1
        || input.split_revision < 1
        || input.retry_count < 0
        || input.chapter_id.trim().is_empty()
        || input.window_id.trim().is_empty()
        || input.structural_fingerprint.trim().is_empty()
        || input.status.trim().is_empty()
        || !matches!(input.kind.as_str(), "allocation" | "scene")
    {
        return Err(StorageError::InvalidPipelineConfig(
            "rewrite checkpoint requires source, chapter, window, kind, status and structural fingerprint"
                .to_owned(),
        ));
    }
    if input.kind == "scene"
        && rewrite_checkpoint_status_is_success(&input.status)
        && input
            .replacement
            .as_deref()
            .is_none_or(|replacement| replacement.is_empty())
    {
        return Err(StorageError::InvalidPipelineConfig(
            "successful scene checkpoint requires a replacement".to_owned(),
        ));
    }
    if let Some(allocation) = input.allocation.as_ref() {
        validate_checkpoint_json_value(allocation, "allocation")?;
    }
    validate_checkpoint_json_value(&input.generation_context, "generationContext")?;
    if let Some(error) = input.error.as_ref() {
        validate_checkpoint_json_value(error, "error")?;
    }
    Ok(())
}

fn validate_rewrite_checkpoint_scope(
    _project_id: EntityId,
    _source_id: EntityId,
    source_revision: i64,
    split_revision: i64,
    chapter_id: Option<&str>,
    window_id: Option<&str>,
    kind: Option<&str>,
) -> Result<(), StorageError> {
    if source_revision < 1 || split_revision < 1 {
        return Err(StorageError::InvalidPipelineConfig(
            "rewrite checkpoint scope requires positive source and split revisions".to_owned(),
        ));
    }
    if chapter_id.is_some_and(|value| value.trim().is_empty())
        || window_id.is_some_and(|value| value.trim().is_empty())
        || kind.is_some_and(|value| !matches!(value, "allocation" | "scene"))
    {
        return Err(StorageError::InvalidPipelineConfig(
            "rewrite checkpoint filters are invalid".to_owned(),
        ));
    }
    Ok(())
}

fn rewrite_checkpoint_row_from_row(row: &Row<'_>) -> rusqlite::Result<RewriteCheckpointRow> {
    Ok(RewriteCheckpointRow {
        checkpoint: RewriteCheckpoint {
            id: parse_id_value(row.get::<_, String>(0)?)?,
            project_id: parse_id_value(row.get::<_, String>(1)?)?,
            source_id: parse_id_value(row.get::<_, String>(2)?)?,
            source_revision: row.get(3)?,
            split_revision: row.get(4)?,
            chapter_id: row.get(5)?,
            window_id: row.get(6)?,
            kind: row.get(7)?,
            status: row.get(8)?,
            retry_count: row.get(9)?,
            structural_fingerprint: row.get(10)?,
            allocation: None,
            replacement: None,
            expected_original_hash: row.get(13)?,
            input_hash: row.get(14)?,
            response_hash: row.get(15)?,
            model_id: row.get(16)?,
            model_revision: row.get(17)?,
            template_id: row.get(18)?,
            template_revision: row.get(19)?,
            generation_context: serde_json::Value::Null,
            error: None,
            created_at: row.get(22)?,
            updated_at: row.get(23)?,
        },
        allocation_json: row.get(11)?,
        replacement_blob_hash: row.get(12)?,
        generation_context_json: row.get(20)?,
        error_json: row.get(21)?,
    })
}

fn hydrate_rewrite_checkpoint(
    storage: &Storage,
    mut row: RewriteCheckpointRow,
) -> Result<RewriteCheckpoint, StorageError> {
    row.checkpoint.allocation = row
        .allocation_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|error| StorageError::Io(io::Error::new(io::ErrorKind::InvalidData, error)))?;
    row.checkpoint.generation_context = serde_json::from_str(&row.generation_context_json)
        .map_err(|error| StorageError::Io(io::Error::new(io::ErrorKind::InvalidData, error)))?;
    row.checkpoint.error = row
        .error_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|error| StorageError::Io(io::Error::new(io::ErrorKind::InvalidData, error)))?;
    row.checkpoint.replacement = row
        .replacement_blob_hash
        .as_deref()
        .map(|hash| storage.read_blob(hash))
        .transpose()?
        .map(|bytes| {
            String::from_utf8(bytes).map_err(|error| {
                StorageError::Io(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("rewrite checkpoint replacement is not UTF-8: {error}"),
                ))
            })
        })
        .transpose()?;
    Ok(row.checkpoint)
}

fn rewrite_window_cache_from_row(row: &Row<'_>) -> rusqlite::Result<RewriteWindowCacheEntry> {
    Ok(RewriteWindowCacheEntry {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        project_id: parse_id_value(row.get::<_, String>(1)?)?,
        source_id: parse_id_value(row.get::<_, String>(2)?)?,
        source_revision: row.get(3)?,
        split_revision: row.get(4)?,
        chapter_id: row.get(5)?,
        plan_id: row.get(6)?,
        window_id: row.get(7)?,
        expected_original_hash: row.get(8)?,
        input_hash: row.get(9)?,
        replacement_blob_hash: row.get(10)?,
        response_hash: row.get(11)?,
        status: row.get(12)?,
        created_at: row.get(13)?,
    })
}

fn append_pipeline_event_tx(
    transaction: &rusqlite::Transaction<'_>,
    run_id: EntityId,
    event_type: &str,
    payload_json: &str,
    created_at: i64,
) -> Result<PipelineEvent, StorageError> {
    let sequence: i64 = transaction.query_row(
        "SELECT COALESCE(MAX(sequence), 0) + 1 FROM pipeline_events WHERE run_id = ?1",
        [run_id.to_string()],
        |row| row.get(0),
    )?;
    transaction.execute(
        "INSERT INTO pipeline_events(run_id, sequence, event_type, payload_json, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![run_id.to_string(), sequence, event_type, payload_json, created_at],
    )?;
    Ok(PipelineEvent {
        run_id,
        sequence,
        event_type: event_type.to_owned(),
        payload_json: payload_json.to_owned(),
        created_at,
    })
}

fn source_from_row(row: &Row<'_>) -> rusqlite::Result<Source> {
    Ok(Source {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        project_id: parse_id_value(row.get::<_, String>(1)?)?,
        current_revision: row.get(2)?,
        current_split_revision: row.get(3)?,
    })
}

fn project_from_row(row: &Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        name: row.get(1)?,
        created_at: row.get(2)?,
        updated_at: row.get(3)?,
        revision: row.get(4)?,
    })
}

fn project_settings_from_row(row: &Row<'_>) -> rusqlite::Result<ProjectSettings> {
    Ok(ProjectSettings {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        project_id: parse_id_value(row.get::<_, String>(1)?)?,
        revision: row.get(2)?,
        base_json: row.get(3)?,
        ai_json: row.get(4)?,
        strategy_json: row.get(5)?,
        config_json: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

fn project_settings_revision_from_row(row: &Row<'_>) -> rusqlite::Result<ProjectSettingsRevision> {
    Ok(ProjectSettingsRevision {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        project_id: parse_id_value(row.get::<_, String>(1)?)?,
        revision: row.get(2)?,
        base_json: row.get(3)?,
        ai_json: row.get(4)?,
        strategy_json: row.get(5)?,
        config_json: row.get(6)?,
        created_at: row.get(7)?,
    })
}

fn project_operation_lock_from_row(row: &Row<'_>) -> rusqlite::Result<ProjectOperationLock> {
    Ok(ProjectOperationLock {
        project_id: parse_id_value(row.get::<_, String>(0)?)?,
        lock_id: parse_id_value(row.get::<_, String>(1)?)?,
        kind: row.get(2)?,
        reason: row.get(3)?,
        affected_chapters: row.get(4)?,
        acquired_at: row.get(5)?,
    })
}

fn derived_invalidation_from_row(row: &Row<'_>) -> rusqlite::Result<DerivedInvalidation> {
    Ok(DerivedInvalidation {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        project_id: parse_id_value(row.get::<_, String>(1)?)?,
        kind: row.get(2)?,
        chapter_id: row.get(3)?,
        reason: row.get(4)?,
        settings_revision: row.get(5)?,
        created_at: row.get(6)?,
    })
}

fn model_from_row(row: &Row<'_>) -> rusqlite::Result<Model> {
    Ok(Model {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        provider: row.get(1)?,
        model_id: row.get(2)?,
        display_name: row.get(3)?,
        config_json: row.get(4)?,
        revision: row.get(5)?,
    })
}

fn model_record_from_row(row: &Row<'_>) -> rusqlite::Result<ModelRecord> {
    let credential_ref: String = row.get(6)?;
    Ok(ModelRecord {
        model: Model {
            id: parse_id_value(row.get::<_, String>(0)?)?,
            provider: row.get(1)?,
            model_id: row.get(2)?,
            display_name: row.get(3)?,
            config_json: row.get(4)?,
            revision: row.get(5)?,
        },
        credential_ref: (!credential_ref.trim().is_empty()).then_some(credential_ref),
        is_default: row.get::<_, i64>(7)? != 0,
        config_hash: row.get(8)?,
    })
}

fn ensure_model_name_available(
    connection: &Connection,
    display_name: &str,
    model_id: Option<EntityId>,
) -> Result<(), StorageError> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM models WHERE deleted_at IS NULL AND display_name = ?1 AND id <> ?2)",
        params![
            display_name.trim(),
            model_id.map(|id| id.to_string()).unwrap_or_default()
        ],
        |row| row.get(0),
    )?;
    if exists {
        return Err(StorageError::ModelNameConflict(
            display_name.trim().to_owned(),
        ));
    }
    Ok(())
}

fn model_write_error(error: rusqlite::Error, display_name: &str) -> StorageError {
    if matches!(&error, rusqlite::Error::SqliteFailure(failure, Some(message))
        if failure.code == rusqlite::ErrorCode::ConstraintViolation
            && message == "UNIQUE constraint failed: models.display_name")
    {
        StorageError::ModelNameConflict(display_name.trim().to_owned())
    } else {
        StorageError::Sqlite(error)
    }
}

fn validate_model_fields(
    provider: &str,
    model_id: &str,
    display_name: &str,
) -> Result<(), StorageError> {
    if provider.trim().is_empty() || model_id.trim().is_empty() || display_name.trim().is_empty() {
        return Err(StorageError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "provider, model id, and display name are required",
        )));
    }
    Ok(())
}

fn validate_model_config(config_json: &str) -> Result<(), StorageError> {
    let value = serde_json::from_str::<serde_json::Value>(config_json).map_err(|error| {
        StorageError::InvalidPipelineConfig(format!("model config JSON is invalid: {error}"))
    })?;
    if !value.is_object() {
        return Err(StorageError::InvalidPipelineConfig(
            "model config must be a JSON object".to_owned(),
        ));
    }
    if contains_secret_key_value(&value) {
        return Err(StorageError::InvalidPipelineConfig(
            "model config accepts credential references, never raw credentials".to_owned(),
        ));
    }
    Ok(())
}

fn project_snapshot_from_row(row: &Row<'_>) -> rusqlite::Result<ProjectSnapshot> {
    Ok(ProjectSnapshot {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        project_id: parse_id_value(row.get::<_, String>(1)?)?,
        source_id: parse_id_value(row.get::<_, String>(2)?)?,
        source_revision: row.get(3)?,
        split_revision: row.get(4)?,
        model_id: parse_id_value(row.get::<_, String>(5)?)?,
        model_revision: row.get(6)?,
        model_config_json: row.get(7)?,
        template_id: parse_id_value(row.get::<_, String>(8)?)?,
        template_revision: row.get(9)?,
        template_snapshot_id: parse_id_value(row.get::<_, String>(10)?)?,
        mode: row.get(11)?,
        concurrency: row.get(12)?,
        target_characters: row.get(13)?,
        config_json: row.get(14)?,
        idempotency_key: row.get(15)?,
        created_at: row.get(16)?,
    })
}

fn export_snapshot_record_from_row(row: &Row<'_>) -> rusqlite::Result<ExportSnapshotRecord> {
    Ok(ExportSnapshotRecord {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        project_id: parse_id_value(row.get::<_, String>(1)?)?,
        source_id: parse_id_value(row.get::<_, String>(2)?)?,
        source_revision: row.get(3)?,
        split_revision: row.get(4)?,
        source_hash: row.get(5)?,
        mode: row.get(6)?,
        snapshot_hash: row.get(7)?,
        snapshot_json: row.get(8)?,
        created_at: row.get(9)?,
    })
}

fn source_revision_from_row(row: &Row<'_>) -> rusqlite::Result<SourceRevision> {
    Ok(SourceRevision {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        source_id: parse_id_value(row.get::<_, String>(1)?)?,
        project_id: parse_id_value(row.get::<_, String>(2)?)?,
        revision: row.get(3)?,
        blob_hash: row.get(4)?,
        byte_len: row.get(5)?,
        working_blob_hash: row.get(6)?,
        working_byte_len: row.get(7)?,
        encoding: row.get(8)?,
        created_at: row.get(9)?,
    })
}

fn split_revision_from_row(row: &Row<'_>) -> rusqlite::Result<SplitRevision> {
    Ok(SplitRevision {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        source_id: parse_id_value(row.get::<_, String>(1)?)?,
        source_revision: row.get(2)?,
        revision: row.get(3)?,
        input_hash: row.get(4)?,
        node_blob_hash: row.get(5)?,
        node_count: row.get(6)?,
        chapter_count: row.get(7)?,
        config_json: row.get(8)?,
        created_at: row.get(9)?,
    })
}

fn source_dependent_from_row(row: &Row<'_>) -> rusqlite::Result<SourceDependent> {
    Ok(SourceDependent {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        source_id: parse_id_value(row.get::<_, String>(1)?)?,
        source_revision: row.get(2)?,
        kind: row.get(3)?,
        input_hash: row.get(4)?,
        status: row.get(5)?,
        created_at: row.get(6)?,
    })
}

fn template_from_row(row: &Row<'_>) -> rusqlite::Result<Template> {
    Ok(Template {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        name: row.get(1)?,
        current_revision: row.get(2)?,
    })
}

fn template_snapshot_from_row(row: &Row<'_>) -> rusqlite::Result<TemplateSnapshot> {
    Ok(TemplateSnapshot {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        project_id: parse_id_value(row.get::<_, String>(1)?)?,
        template_id: parse_id_value(row.get::<_, String>(2)?)?,
        template_revision: row.get(3)?,
        blob_hash: row.get(4)?,
        created_at: row.get(5)?,
    })
}

fn parse_id(value: &str) -> Result<EntityId, StorageError> {
    Uuid::parse_str(value).map_err(|_| StorageError::InvalidId(value.to_owned()))
}

fn parse_id_value(value: String) -> rusqlite::Result<EntityId> {
    Uuid::parse_str(&value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            value.len(),
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })
}

fn digest(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex_encode(&hasher.finalize())
}

fn digest_file(path: &Path) -> Result<String, StorageError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 8192];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(hex_encode(&hasher.finalize()))
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

fn contains_secret_key_value(value: &serde_json::Value) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(map) => map.iter().any(|(key, value)| {
                let key = key.to_ascii_lowercase();
                key.contains("apikey")
                    || key.contains("api_key")
                    || key == "key"
                    || key == "token"
                    || key.contains("access_token")
                    || key.contains("authorization")
                    || key.contains("secret")
                    || key.contains("password")
                    || visit(value)
            }),
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(value)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn backup_paths(path: &Path) -> Result<(PathBuf, PathBuf), StorageError> {
    if path.extension().and_then(|extension| extension.to_str()) == Some("db") {
        let blobs = path.with_file_name(format!(
            "{}.blobs",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        return Ok((path.to_path_buf(), blobs));
    }
    if path.exists() && !path.is_dir() {
        return Err(StorageError::InvalidBackupPath(path.display().to_string()));
    }
    Ok((path.join("renovel.db"), path.join("blobs")))
}

fn copy_directory(source: &Path, destination: &Path) -> Result<(), StorageError> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            fs::copy(entry.path(), destination.join(entry.file_name()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::Arc, thread};

    use tempfile::TempDir;

    use super::*;

    fn storage() -> (TempDir, Storage) {
        let directory = TempDir::new().expect("temporary storage directory");
        let storage = Storage::open(
            directory.path().join("renovel.db"),
            directory.path().join("blobs"),
        )
        .expect("storage opens");
        (directory, storage)
    }

    #[test]
    fn empty_database_migrates_and_reopens() {
        let directory = TempDir::new().expect("temporary directory");
        let db = directory.path().join("renovel.db");
        let blobs = directory.path().join("blobs");
        {
            let storage = Storage::open(&db, &blobs).expect("first open");
            assert_eq!(
                storage.schema_version().expect("schema version"),
                SCHEMA_VERSION
            );
        }
        let storage = Storage::open(&db, &blobs).expect("reopen");
        assert_eq!(
            storage.schema_version().expect("schema version"),
            SCHEMA_VERSION
        );
    }

    #[test]
    fn sync_endpoint_and_project_identity_survive_reopen() {
        let directory = TempDir::new().expect("temporary directory");
        let db = directory.path().join("renovel.db");
        let blobs = directory.path().join("blobs");
        let project_id;
        let sync_key;
        {
            let storage = Storage::open(&db, &blobs).expect("open");
            storage.set_sync_listen_port(43123).expect("port");
            assert_eq!(storage.sync_listen_port().expect("port"), Some(43123));
            let project = storage.create_project("identity").expect("project");
            project_id = project.id;
            sync_key = storage
                .get_or_create_sync_project_key(project.id)
                .expect("key");
            storage
                .upsert_sync_device("peer", "Phone", "public", "fingerprint", true)
                .expect("device");
            storage
                .update_sync_endpoint("peer", "192.168.1.7", 43124)
                .expect("endpoint");
        }
        let storage = Storage::open(&db, &blobs).expect("reopen");
        assert_eq!(storage.sync_listen_port().expect("port"), Some(43123));
        assert_eq!(
            storage.find_project_by_sync_key(&sync_key).expect("key"),
            Some(project_id)
        );
        let peer = storage
            .list_sync_devices()
            .expect("devices")
            .into_iter()
            .find(|item| item.device_id == "peer")
            .expect("peer");
        assert_eq!(peer.last_host.as_deref(), Some("192.168.1.7"));
        assert_eq!(peer.last_port, Some(43124));
    }

    #[test]
    fn models_allow_repeated_provider_model_pairs_when_custom_names_differ() {
        let (_directory, storage) = storage();
        let first = storage
            .create_model("provider-a", "shared-model", "供应商 A", "{}")
            .expect("first model");
        let second = storage
            .create_model("provider-b", "shared-model", "供应商 B", "{}")
            .expect("same model ID from another provider");
        let third = storage
            .create_model("provider-a", "shared-model", "供应商 A 第二配置", "{}")
            .expect("same provider and model ID with another custom name");
        assert!(matches!(
            storage.create_model("provider-c", "another-model", "供应商 A", "{}"),
            Err(StorageError::ModelNameConflict(name)) if name == "供应商 A"
        ));

        assert_ne!(first.id, second.id);
        assert_ne!(second.id, third.id);
        assert_eq!(storage.list_models().expect("models").len(), 3);
    }

    #[test]
    fn deleting_model_keeps_project_snapshot_provenance() {
        let (_directory, storage) = storage();
        let source = storage
            .ensure_wizard_source(Uuid::new_v4())
            .expect("staging source");
        let source_revision = storage
            .append_source_revision(source.id, 0, b"Chapter 1\nbody", "UTF-8")
            .expect("source revision");
        let split = storage
            .append_split_revision(
                source.id,
                source_revision.revision,
                "split-hash",
                "{}",
                br#"{"chapter_count":1}"#,
                1,
                1,
            )
            .expect("split revision");
        let model = storage
            .create_model("mock", "referenced-model", "Referenced model", "{}")
            .expect("model");
        let (template, template_revision) = storage
            .create_template_with_revision("Referenced template", None, br#"{"schemaVersion":2}"#)
            .expect("template");
        let snapshot = storage
            .create_project_snapshot(&ProjectCreationRequest {
                project_name: "保留模型来源".to_owned(),
                source_id: source.id,
                source_revision: source_revision.revision,
                split_revision: split.revision,
                model_id: model.id,
                template_id: template.id,
                template_revision: template_revision.revision,
                mode: "automatic".to_owned(),
                concurrency: 1,
                target_characters: 300,
                config_json: "{}".to_owned(),
                idempotency_key: "delete-referenced-model".to_owned(),
            })
            .expect("snapshot");

        assert_eq!(snapshot.target_characters, 300);

        storage
            .delete_model(model.id, model.revision)
            .expect("delete referenced model");

        assert!(storage.list_models().expect("active models").is_empty());
        assert_eq!(
            storage
                .get_project_snapshot(snapshot.project_id)
                .expect("snapshot after delete")
                .model_id,
            model.id
        );
        assert!(
            storage
                .get_model_record(model.id)
                .expect("archived model")
                .model
                .display_name
                .starts_with("Referenced model (已删除 ")
        );
        let replacement = storage
            .create_model("mock", "replacement-model", "Referenced model", "{}")
            .expect("reuse a deleted model name");
        assert_eq!(replacement.display_name, "Referenced model");
        assert_eq!(storage.list_models().expect("active models").len(), 1);
    }

    #[test]
    fn model_identity_migration_removes_provider_model_unique_constraint() {
        let directory = TempDir::new().expect("temporary directory");
        let db = directory.path().join("renovel.db");
        let blobs = directory.path().join("blobs");
        {
            let connection = Connection::open(&db).expect("legacy database");
            connection
                .execute_batch(
                    r#"
                    CREATE TABLE schema_migrations(version INTEGER PRIMARY KEY, applied_at INTEGER NOT NULL);
                    INSERT INTO schema_migrations(version, applied_at) VALUES (14, 0);
                    CREATE TABLE models(
                        id TEXT PRIMARY KEY,
                        provider TEXT NOT NULL,
                        model_id TEXT NOT NULL,
                        display_name TEXT NOT NULL,
                        config_json TEXT NOT NULL,
                        revision INTEGER NOT NULL,
                        credential_ref TEXT NOT NULL DEFAULT '',
                        is_default INTEGER NOT NULL DEFAULT 0,
                        config_hash TEXT NOT NULL DEFAULT '',
                        UNIQUE(provider, model_id)
                    );
                    CREATE TABLE model_refs(model_id TEXT REFERENCES models(id));
                    INSERT INTO models(id, provider, model_id, display_name, config_json, revision)
                    VALUES ('00000000-0000-0000-0000-000000000001', 'legacy-provider', 'shared-model', 'Legacy model', '{}', 1);
                    INSERT INTO models(id, provider, model_id, display_name, config_json, revision)
                    VALUES ('00000000-0000-0000-0000-000000000002', 'legacy-provider-2', 'other-model', 'Legacy model', '{}', 1);
                    INSERT INTO model_refs(model_id) VALUES ('00000000-0000-0000-0000-000000000001');
                    "#,
                )
                .expect("legacy schema");
        }

        let storage = Storage::open(&db, &blobs).expect("migrated storage");
        assert_eq!(
            storage.schema_version().expect("schema version"),
            SCHEMA_VERSION
        );
        storage
            .create_model("new-provider", "shared-model", "New provider", "{}")
            .expect("same model ID after migration");
        let models = storage.list_models().expect("models");
        assert_eq!(models.len(), 3);
        assert!(
            models
                .iter()
                .any(|model| model.display_name == "Legacy model (2)")
        );

        let connection = Connection::open(&db).expect("inspect migrated database");
        connection
            .execute_batch("PRAGMA foreign_keys = ON;")
            .expect("foreign keys");
        let foreign_key_errors: Vec<String> = connection
            .prepare("PRAGMA foreign_key_check")
            .expect("foreign key check")
            .query_map([], |row| row.get(0))
            .expect("foreign key rows")
            .collect::<Result<_, _>>()
            .expect("foreign key check rows");
        assert!(foreign_key_errors.is_empty());
    }

    #[test]
    fn sync_catalog_keeps_tombstones_and_excludes_api_keys() {
        let (_directory, storage) = storage();
        let record = storage
            .create_model_with_connection(
                "mock",
                "model",
                "模型",
                r#"{"temperature":0.2}"#,
                Some("model-key"),
            )
            .expect("model");
        let entities = storage
            .list_sync_entities(&[SyncScope::Models])
            .expect("catalog");
        let entity = entities
            .iter()
            .find(|entity| entity.entity_id == record.model.id.to_string())
            .expect("model entity");
        let payload = entity.payload_json.as_deref().expect("payload");
        assert!(payload.contains("credentialRef"));
        assert!(!payload.contains("secret"));
        storage
            .delete_model(record.model.id, record.model.revision)
            .expect("delete model");
        let tombstone = storage
            .list_sync_entities(&[SyncScope::Models])
            .expect("tombstone catalog")
            .into_iter()
            .find(|entity| entity.entity_id == record.model.id.to_string())
            .expect("tombstone");
        assert!(tombstone.deleted);
    }

    #[test]
    fn project_template_sync_payload_is_validated_and_importable() {
        let (_directory, storage) = storage();
        let (id, revision, _) = storage
            .save_project_template(None, None, "工程模板", r#"{"schemaVersion":1,"rules":[]}"#)
            .expect("template");
        let entity = storage
            .list_sync_entities(&[SyncScope::ProjectTemplates])
            .expect("catalog")
            .into_iter()
            .find(|entity| {
                entity.entity_id == id.to_string() && entity.entity_kind == "project_template"
            })
            .expect("project template entity");
        assert_eq!(entity.version.logical_counter, revision as u64);
        assert!(entity.content_hash.len() == 64);
    }

    #[test]
    fn complete_project_package_commits_atomically() {
        let (_source_dir, source) = storage();
        let (_target_dir, target) = storage();
        let project = source.create_project("完整项目包").expect("project");
        let source_record = source.create_source(project.id).expect("source");
        source
            .append_source_revision(source_record.id, 0, "原文内容".as_bytes(), "UTF-8")
            .expect("source revision");
        let entity = source
            .list_sync_entities(&[SyncScope::Projects])
            .expect("catalog")
            .into_iter()
            .find(|entity| entity.entity_id == project.id.to_string())
            .expect("package");
        assert!(
            entity
                .payload_json
                .as_deref()
                .is_some_and(|payload| payload.contains("packageVersion"))
        );
        target.apply_sync_entity(&entity).expect("import package");
        assert_eq!(
            target
                .get_project(project.id)
                .expect("imported project")
                .name,
            "完整项目包"
        );
        let imported_source = target
            .get_source_for_project(project.id)
            .expect("imported source");
        assert_eq!(
            target
                .read_source_revision_text(imported_source.id, 1)
                .expect("imported source text"),
            "原文内容"
        );
        target.verify_blob_integrity().expect("blob integrity");
    }

    #[test]
    fn project_package_preserves_large_chapter_counts_and_content() {
        for chapter_count in [172_i64, 176_i64] {
            let (_source_dir, source) = storage();
            let (_target_dir, target) = storage();
            let project = source
                .create_project(&format!("large sync fixture {chapter_count}"))
                .expect("project");
            let source_record = source.create_source(project.id).expect("source");
            source
                .append_source_revision(
                    source_record.id,
                    0,
                    format!("raw source {chapter_count}").as_bytes(),
                    "UTF-8",
                )
                .expect("source revision");
            let nodes = (0..chapter_count)
                .map(|order| {
                    serde_json::json!({
                        "kind": "chapter",
                        "title": format!("第{}章", order + 1),
                        "text": format!("chapter-{chapter_count}-{order}"),
                        "chapter_index": order,
                        "byte_start": order,
                        "byte_end": order + 1,
                    })
                })
                .collect::<Vec<_>>();
            let nodes_json =
                serde_json::to_vec(&serde_json::json!({ "nodes": nodes })).expect("nodes json");
            source
                .append_split_revision(
                    source_record.id,
                    1,
                    "large-fixture-input",
                    "{}",
                    &nodes_json,
                    chapter_count,
                    chapter_count,
                )
                .expect("split revision");
            let entity = source
                .list_sync_entities(&[SyncScope::Projects])
                .expect("catalog")
                .into_iter()
                .find(|entity| entity.entity_id == project.id.to_string())
                .expect("package");

            target.apply_sync_entity(&entity).expect("import package");
            assert_eq!(
                target.count_project_chapters(project.id).expect("count"),
                chapter_count
            );
            let imported_source = target
                .get_source_for_project(project.id)
                .expect("imported source");
            let split = target
                .current_split_revision(imported_source.id)
                .expect("current split")
                .expect("split");
            assert_eq!(split.chapter_count, chapter_count);
            let index = target
                .split_chapter_index(&split.node_blob_hash)
                .expect("chapter index");
            assert_eq!(index.len(), chapter_count as usize);
            assert_eq!(
                target
                    .read_split_chapter_text(&index[chapter_count as usize - 1])
                    .expect("chapter text"),
                format!("chapter-{chapter_count}-{}", chapter_count - 1)
            );
        }
    }

    #[test]
    fn project_package_rejects_corrupt_split_blob_before_mutating_target() {
        let (_source_dir, source) = storage();
        let (_target_dir, target) = storage();
        let project = source.create_project("损坏 split 包").expect("project");
        let source_record = source.create_source(project.id).expect("source");
        source
            .append_source_revision(source_record.id, 0, b"source", "UTF-8")
            .expect("source revision");
        source
            .append_split_revision(
                source_record.id,
                1,
                "corrupt-fixture-input",
                "{}",
                br#"{"nodes":[{"kind":"chapter","text":"chapter","chapter_index":0,"byte_start":0,"byte_end":7}]}"#,
                1,
                1,
            )
            .expect("split revision");
        let entity = source
            .list_sync_entities(&[SyncScope::Projects])
            .expect("catalog")
            .into_iter()
            .find(|entity| entity.entity_id == project.id.to_string())
            .expect("package");
        let mut payload: serde_json::Value =
            serde_json::from_str(entity.payload_json.as_deref().expect("payload")).expect("json");
        let node_hash = payload["tables"]["split_revisions"][0]["node_blob_hash"]
            .as_str()
            .expect("node hash")
            .to_owned();
        payload["blobs"][&node_hash] = serde_json::Value::String(BASE64.encode(b"broken"));
        let mut corrupted = entity.clone();
        corrupted.payload_json = Some(serde_json::to_string(&payload).expect("payload json"));

        let error = target
            .apply_sync_entity(&corrupted)
            .expect_err("corrupt package rejected");
        assert!(error.to_string().contains("SYNC_PACKAGE_BLOB_CHECKSUM"));
        assert!(matches!(
            target.get_project(project.id),
            Err(StorageError::NotFound { .. })
        ));
    }

    #[test]
    fn project_package_rejects_snapshot_mismatch_and_rolls_back_existing_project() {
        let (_source_dir, source) = storage();
        let (_target_dir, target) = storage();
        let staged_source = source
            .ensure_wizard_source(Uuid::new_v4())
            .expect("wizard source");
        source
            .append_source_revision(staged_source.id, 0, b"snapshot source", "UTF-8")
            .expect("source revision");
        source
            .append_split_revision(
                staged_source.id,
                1,
                "snapshot-fixture-input",
                "{}",
                br#"{"nodes":[{"kind":"chapter","text":"snapshot chapter","chapter_index":0,"byte_start":0,"byte_end":17}]}"#,
                1,
                1,
            )
            .expect("split revision");
        let model = source
            .create_model(
                "mock",
                "snapshot-fixture-model",
                "snapshot fixture model",
                "{}",
            )
            .expect("model");
        let (template, template_revision) = source
            .create_template_with_revision("snapshot fixture template", None, br#"{}"#)
            .expect("template");
        let snapshot = source
            .create_project_snapshot(&ProjectCreationRequest {
                project_name: "snapshot fixture".to_owned(),
                source_id: staged_source.id,
                source_revision: 1,
                split_revision: 1,
                model_id: model.id,
                template_id: template.id,
                template_revision: template_revision.revision,
                mode: "automatic".to_owned(),
                concurrency: 1,
                target_characters: 500,
                config_json: "{}".to_owned(),
                idempotency_key: "snapshot-fixture-idempotency".to_owned(),
            })
            .expect("snapshot");
        let entity = source
            .list_sync_entities(&[SyncScope::Projects])
            .expect("catalog")
            .into_iter()
            .find(|entity| entity.entity_id == snapshot.project_id.to_string())
            .expect("package");

        let mut payload: serde_json::Value =
            serde_json::from_str(entity.payload_json.as_deref().expect("payload")).expect("json");
        payload["tables"]["project_snapshots"][0]["split_revision"] = serde_json::json!(2);
        let mut mismatched = entity.clone();
        mismatched.payload_json = Some(serde_json::to_string(&payload).expect("payload json"));
        let error = target
            .apply_sync_entity(&mismatched)
            .expect_err("snapshot mismatch rejected");
        assert!(error.to_string().contains("SYNC_PACKAGE_SNAPSHOT_MISMATCH"));
        assert!(matches!(
            target.get_project(snapshot.project_id),
            Err(StorageError::NotFound { .. })
        ));

        // A failure discovered after row insertion must still roll back an
        // existing sync-linked shell rather than leaving it empty.
        let shell = target.create_project("snapshot fixture").expect("shell");
        let shell_source = target.create_source(shell.id).expect("shell source");
        target
            .append_source_revision(shell_source.id, 0, b"old shell content", "UTF-8")
            .expect("shell revision");
        let mut bad_report: serde_json::Value =
            serde_json::from_str(entity.payload_json.as_deref().expect("payload")).expect("json");
        bad_report["rewrittenChapterCount"] = serde_json::json!(1);
        let mut bad_entity = entity.clone();
        bad_entity.entity_id = shell.id.to_string();
        bad_entity.payload_json = Some(serde_json::to_string(&bad_report).expect("payload json"));
        let error = target
            .apply_sync_entity(&bad_entity)
            .expect_err("post-import count mismatch");
        assert!(
            error
                .to_string()
                .contains("SYNC_PACKAGE_REWRITTEN_COUNT_MISMATCH")
        );
        assert_eq!(
            target
                .read_source_revision_text(shell_source.id, 1)
                .expect("shell remains readable"),
            "old shell content"
        );
    }

    #[test]
    fn sync_transfer_events_are_durable_and_cursored() {
        let (directory, storage) = storage();
        let transfer = storage
            .begin_sync_transfer("peer-events", "send", r#"{"projects":2}"#)
            .expect("transfer");
        assert_eq!(
            storage.get_sync_transfer(&transfer).expect("record").state,
            "running"
        );
        assert_eq!(
            storage
                .append_sync_transfer_event(
                    &transfer,
                    r#"{"stage":"project","projectId":"p1","status":"running","completed":1,"total":2}"#,
                )
                .expect("event 1"),
            1
        );
        assert_eq!(
            storage
                .append_sync_transfer_event(
                    &transfer,
                    r#"{"stage":"chapter","projectId":"p1","chapterId":"c1","kind":"original","status":"completed"}"#,
                )
                .expect("event 2"),
            2
        );
        let events = storage
            .list_sync_transfer_events(&transfer, 1, 100)
            .expect("events after cursor");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].seq, 2);
        assert_eq!(events[0].payload["kind"], "original");
        storage
            .update_sync_transfer_json(&transfer, "completed", r#"{"completed":2,"total":2}"#)
            .expect("complete");
        assert_eq!(
            storage.get_sync_transfer(&transfer).expect("record").state,
            "completed"
        );
        drop(storage);
        let reopened = Storage::open(
            directory.path().join("renovel.db"),
            directory.path().join("blobs"),
        )
        .expect("reopen");
        assert_eq!(
            reopened
                .list_sync_transfer_events(&transfer, 0, 100)
                .expect("durable events")
                .len(),
            2
        );
    }

    #[test]
    fn missing_project_tombstone_is_idempotent() {
        let (_directory, storage) = storage();
        let entity = SyncEntityRecord {
            scope: SyncScope::Projects,
            entity_kind: "project".to_owned(),
            entity_id: Uuid::new_v4().to_string(),
            name: "已删除项目".to_owned(),
            version: renovel_sync::SyncVersion {
                updated_at_ms: 1,
                logical_counter: 1,
                device_id: "peer".to_owned(),
            },
            content_hash: sync_sha256_hex(b""),
            byte_len: 0,
            deleted: true,
            payload_json: None,
        };
        storage
            .apply_sync_entity(&entity)
            .expect("missing tombstone is a no-op");
        assert!(
            storage
                .list_sync_entities(&[SyncScope::Projects])
                .expect("project catalog")
                .into_iter()
                .all(|item| item.entity_id != entity.entity_id)
        );
    }

    #[test]
    fn deleting_project_removes_sync_catalog_entry() {
        let (_directory, storage) = storage();
        let project = storage.create_project("不可恢复项目").expect("project");
        assert!(
            storage
                .list_sync_entities(&[SyncScope::Projects])
                .expect("project catalog")
                .iter()
                .any(|item| item.entity_id == project.id.to_string() && !item.deleted)
        );

        storage.delete_project(project.id).expect("delete project");

        assert!(
            storage
                .list_sync_entities(&[SyncScope::Projects])
                .expect("project catalog after delete")
                .into_iter()
                .all(|item| item.entity_id != project.id.to_string())
        );
    }

    #[test]
    fn project_scope_keeps_global_models_and_templates_out_of_the_package() {
        let (_source_dir, source) = storage();
        let (_target_dir, target) = storage();
        let source_record = source
            .ensure_wizard_source(Uuid::new_v4())
            .expect("wizard source");
        source
            .append_source_revision(source_record.id, 0, "项目原文".as_bytes(), "UTF-8")
            .expect("source revision");
        source
            .append_split_revision(
                source_record.id,
                1,
                "project-scope-split",
                "{}",
                br#"{"nodes":[1]}"#,
                1,
                1,
            )
            .expect("split revision");
        let model = source
            .create_model("mock", "project-scope-model", "项目范围模型", "{}")
            .expect("model");
        let (template, revision) = source
            .create_template_with_revision(
                "项目范围模板",
                None,
                br#"{"schemaVersion":2,"systemPrompt":"project"}"#,
            )
            .expect("template");
        let snapshot = source
            .create_project_snapshot(&ProjectCreationRequest {
                project_name: "项目范围不携带全局配置".to_owned(),
                source_id: source_record.id,
                source_revision: 1,
                split_revision: 1,
                model_id: model.id,
                template_id: template.id,
                template_revision: revision.revision,
                mode: "automatic".to_owned(),
                concurrency: 1,
                target_characters: 500,
                config_json: "{}".to_owned(),
                idempotency_key: "project-scope-package".to_owned(),
            })
            .expect("snapshot");
        let project_id = snapshot.project_id;

        let entity = source
            .list_sync_entities(&[SyncScope::Projects])
            .expect("project catalog")
            .into_iter()
            .find(|entity| entity.entity_id == project_id.to_string())
            .expect("project entity");
        let payload: serde_json::Value =
            serde_json::from_str(entity.payload_json.as_deref().expect("payload"))
                .expect("package JSON");
        let tables = payload
            .get("tables")
            .and_then(serde_json::Value::as_object)
            .expect("package tables");
        assert!(!tables.contains_key("models"));
        assert!(!tables.contains_key("templates"));
        assert!(!tables.contains_key("template_revisions"));

        // Exercise the same-name association path used by LAN send: the
        // package's original project ID must be remapped to an already
        // existing peer project ID while all source-bound rows remain intact.
        let existing_peer_project = target
            .create_project("项目范围不携带全局配置")
            .expect("existing peer project");
        let mut linked_entity = entity.clone();
        linked_entity.entity_id = existing_peer_project.id.to_string();
        target
            .apply_sync_entity(&linked_entity)
            .expect("import project");
        assert_eq!(
            target
                .get_project_snapshot(existing_peer_project.id)
                .expect("snapshot")
                .model_id,
            model.id
        );
        let imported_source = target
            .get_source_for_project(existing_peer_project.id)
            .expect("imported source");
        assert_eq!(
            target
                .read_source_revision_text(imported_source.id, 1)
                .expect("imported source text"),
            "项目原文"
        );
        assert_eq!(
            target
                .get_split_revision(imported_source.id, 1)
                .expect("imported split")
                .chapter_count,
            1
        );
        assert_eq!(
            target
                .get_model(model.id)
                .expect("placeholder model")
                .config_json,
            "{}"
        );
        assert!(
            target
                .list_model_records()
                .expect("active models")
                .iter()
                .all(|record| record.model.id != model.id)
        );
        assert_eq!(
            target
                .get_template(template.id)
                .expect("placeholder template")
                .current_revision,
            revision.revision
        );
        assert_eq!(
            target
                .read_template_revision(template.id, revision.revision)
                .expect("imported project template content"),
            br#"{"schemaVersion":2,"systemPrompt":"project"}"#
        );
        assert!(
            target
                .list_templates(false)
                .expect("active templates")
                .iter()
                .all(|item| item.id != template.id)
        );
    }

    #[test]
    fn project_export_recovers_missing_blob_from_persisted_sync_package() {
        let (directory, source) = storage();
        let source_record = source
            .ensure_wizard_source(Uuid::new_v4())
            .expect("wizard source");
        source
            .append_source_revision(source_record.id, 0, "项目原文".as_bytes(), "UTF-8")
            .expect("source revision");
        source
            .append_split_revision(
                source_record.id,
                1,
                "project-export-recovery-split",
                "{}",
                br#"{"nodes":[1]}"#,
                1,
                1,
            )
            .expect("split revision");
        let model = source
            .create_model("mock", "project-export-recovery-model", "恢复模型", "{}")
            .expect("model");
        let (template, revision) = source
            .create_template_with_revision(
                "恢复模板",
                None,
                br#"{"schemaVersion":2,"systemPrompt":"recover me"}"#,
            )
            .expect("template");
        let snapshot = source
            .create_project_snapshot(&ProjectCreationRequest {
                project_name: "缺失 Blob 恢复".to_owned(),
                source_id: source_record.id,
                source_revision: 1,
                split_revision: 1,
                model_id: model.id,
                template_id: template.id,
                template_revision: revision.revision,
                mode: "automatic".to_owned(),
                concurrency: 1,
                target_characters: 500,
                config_json: "{}".to_owned(),
                idempotency_key: "project-export-recovery".to_owned(),
            })
            .expect("snapshot");

        let first = source
            .list_sync_entities(&[SyncScope::Projects])
            .expect("initial catalog")
            .into_iter()
            .find(|entity| entity.entity_id == snapshot.project_id.to_string())
            .expect("project package");
        let package: serde_json::Value =
            serde_json::from_str(first.payload_json.as_deref().expect("package payload"))
                .expect("package JSON");
        let template_hash = package["tables"]["template_snapshots"][0]["blob_hash"]
            .as_str()
            .expect("template snapshot hash")
            .to_owned();
        let template_path = directory.path().join("blobs").join(&template_hash);
        assert!(template_path.is_file(), "template blob exists before fault");
        fs::remove_file(&template_path).expect("remove template blob");

        let recovered = source
            .list_sync_entities(&[SyncScope::Projects])
            .expect("catalog recovers missing template blob")
            .into_iter()
            .find(|entity| entity.entity_id == snapshot.project_id.to_string())
            .expect("recovered project package");
        assert!(
            template_path.is_file(),
            "template blob restored from package"
        );
        let recovered_package: serde_json::Value = serde_json::from_str(
            recovered
                .payload_json
                .as_deref()
                .expect("recovered payload"),
        )
        .expect("recovered package JSON");
        assert_eq!(
            recovered_package["blobs"][&template_hash]
                .as_str()
                .map(|value| value.len()),
            package["blobs"][&template_hash]
                .as_str()
                .map(|value| value.len())
        );
        source.verify_blob_integrity().expect("repaired blob store");
    }

    #[test]
    fn project_export_reports_missing_blob_with_project_context() {
        let (directory, source) = storage();
        let project = source.create_project("无同步备份的项目").expect("project");
        let source_record = source.create_source(project.id).expect("source");
        source
            .append_source_revision(source_record.id, 0, b"source", "UTF-8")
            .expect("source revision");
        let entity = source
            .list_sync_entities(&[SyncScope::Projects])
            .expect("initial catalog")
            .into_iter()
            .find(|entity| entity.entity_id == project.id.to_string())
            .expect("project package");
        let package: serde_json::Value =
            serde_json::from_str(entity.payload_json.as_deref().expect("package payload"))
                .expect("package JSON");
        let source_hash = package["tables"]["source_revisions"][0]["blob_hash"]
            .as_str()
            .expect("source hash")
            .to_owned();
        fs::remove_file(directory.path().join("blobs").join(&source_hash))
            .expect("remove source blob");
        source
            .lock()
            .expect("storage lock")
            .execute(
                "DELETE FROM sync_entities WHERE scope = 'projects' AND entity_kind = 'project' AND entity_id = ?1",
                [project.id.to_string()],
            )
            .expect("remove stale sync backup");

        let healthy = source
            .create_project("健康同步项目")
            .expect("healthy project");
        let healthy_source = source.create_source(healthy.id).expect("healthy source");
        source
            .append_source_revision(healthy_source.id, 0, b"healthy source", "UTF-8")
            .expect("healthy source revision");

        let (entities, issues) = source
            .list_sync_entities_with_issues(&[SyncScope::Projects])
            .expect("catalog should isolate the damaged project");
        assert!(
            entities
                .iter()
                .any(|entity| entity.entity_id == healthy.id.to_string())
        );
        let issue = issues
            .iter()
            .find(|issue| issue.entity_id == project.id.to_string())
            .expect("missing blob issue");
        assert_eq!(issue.code, "SYNC_PROJECT_BLOB_MISSING");
        assert!(issue.message.contains(&source_hash));
    }

    #[test]
    fn soft_deleted_template_stays_hidden_after_database_reopen() {
        let directory = TempDir::new().expect("temporary directory");
        let db = directory.path().join("renovel.db");
        let blobs = directory.path().join("blobs");
        let template_id = {
            let storage = Storage::open(&db, &blobs).expect("first open");
            let (template, revision) = storage
                .create_template_with_revision(
                    "deleted after restart",
                    Some("deleted-after-restart"),
                    br#"{}"#,
                )
                .expect("template");
            storage
                .soft_delete_template(template.id, revision.revision)
                .expect("soft delete");
            assert!(
                storage
                    .list_templates(false)
                    .expect("active templates")
                    .is_empty()
            );
            assert!(storage.template_is_deleted(template.id).expect("deleted"));
            template.id
        };

        let reopened = Storage::open(&db, &blobs).expect("reopen");
        assert!(
            reopened
                .list_templates(false)
                .expect("active templates after reopen")
                .is_empty()
        );
        let history = reopened
            .list_templates(true)
            .expect("template history after reopen");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].id, template_id);
        assert!(reopened.template_is_deleted(template_id).expect("deleted"));
    }

    #[test]
    fn template_import_and_edit_survive_database_reopen() {
        let directory = TempDir::new().expect("temporary directory");
        let db = directory.path().join("renovel.db");
        let blobs = directory.path().join("blobs");
        let template_id = {
            let storage = Storage::open(&db, &blobs).expect("first open");
            let (template, initial_revision) = storage
                .create_template_with_revision(
                    "neutral persistence fixture",
                    Some("codex-persistence-fixture"),
                    br#"{"version":1,"prompt":"initial"}"#,
                )
                .expect("imported template");
            let edited_revision = storage
                .append_template_revision_with_name(
                    template.id,
                    initial_revision.revision,
                    "neutral persistence fixture edited",
                    br#"{"version":2,"prompt":"edited"}"#,
                )
                .expect("edited template");
            assert_eq!(edited_revision.revision, 2);
            template.id
        };

        let reopened = Storage::open(&db, &blobs).expect("reopen");
        let template = reopened
            .get_template(template_id)
            .expect("template after reopen");
        assert_eq!(template.name, "neutral persistence fixture edited");
        assert_eq!(template.current_revision, 2);
        assert_eq!(
            reopened
                .read_template_revision(template_id, 1)
                .expect("initial revision after reopen"),
            br#"{"version":1,"prompt":"initial"}"#
        );
        assert_eq!(
            reopened
                .read_template_revision(template_id, 2)
                .expect("edited revision after reopen"),
            br#"{"version":2,"prompt":"edited"}"#
        );
    }

    #[test]
    fn project_catalog_survives_database_reopen() {
        let directory = TempDir::new().expect("temporary directory");
        let db = directory.path().join("renovel.db");
        let blobs = directory.path().join("blobs");
        let project = {
            let storage = Storage::open(&db, &blobs).expect("first open");
            storage
                .create_project("persisted project")
                .expect("project")
        };

        let reopened = Storage::open(&db, &blobs).expect("reopen");
        let projects = reopened.list_projects().expect("projects after reopen");
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].id, project.id);
        assert_eq!(projects[0].name, "persisted project");
    }

    #[test]
    fn project_catalog_uses_saved_processing_mode_before_creation_snapshot() {
        let (_directory, storage) = storage();
        let source = storage
            .ensure_wizard_source(Uuid::new_v4())
            .expect("staging source");
        let source_revision = storage
            .append_source_revision(source.id, 0, b"fixture", "UTF-8")
            .expect("source revision");
        let split_revision = storage
            .append_split_revision(
                source.id,
                source_revision.revision,
                "processing-mode-split",
                "{}",
                br#"{"nodes":[{"kind":"chapter","title":"fixture","text":"fixture","byte_start":0,"byte_end":7,"chapter_index":0}]}"#,
                1,
                1,
            )
            .expect("split revision");
        let model = storage
            .create_model("mock", "processing-mode-model", "Processing mode", "{}")
            .expect("model");
        let (template, revision) = storage
            .create_template_with_revision("processing mode", None, br#"{"schemaVersion":2}"#)
            .expect("template");
        let snapshot = storage
            .create_project_snapshot(&ProjectCreationRequest {
                project_name: "可切换处理模式".to_owned(),
                source_id: source.id,
                source_revision: source_revision.revision,
                split_revision: split_revision.revision,
                model_id: model.id,
                template_id: template.id,
                template_revision: revision.revision,
                mode: "semi_automatic".to_owned(),
                concurrency: 1,
                target_characters: 500,
                config_json: "{}".to_owned(),
                idempotency_key: "processing-mode-catalog".to_owned(),
            })
            .expect("creation snapshot");

        let current = storage
            .get_or_create_project_settings(snapshot.project_id)
            .expect("project settings");
        let mut strategy: serde_json::Value =
            serde_json::from_str(&current.strategy_json).expect("strategy JSON");
        strategy["processingMode"] = serde_json::Value::String("automatic".to_owned());
        storage
            .save_project_settings(
                snapshot.project_id,
                current.revision,
                &current.base_json,
                &current.ai_json,
                &strategy.to_string(),
                &current.config_json,
                &[],
            )
            .expect("save processing mode");

        let catalog = storage.list_project_catalog().expect("project catalog");
        assert_eq!(catalog[0].processing_mode.as_deref(), Some("automatic"));
    }

    #[test]
    fn foreign_keys_and_unique_constraints_are_enforced() {
        let (_directory, storage) = storage();
        let project = storage.create_project("一本书").expect("project");
        assert!(storage.create_project("一本书").is_err());
        assert!(matches!(
            storage.create_source(Uuid::new_v4()),
            Err(StorageError::NotFound {
                entity: "projects",
                ..
            })
        ));
        let run = storage.create_run(project.id, "queued", "{}").expect("run");
        assert!(
            storage
                .create_job(run.id, "summary", "queued", "same")
                .is_ok()
        );
        assert!(
            storage
                .create_job(run.id, "summary", "queued", "same")
                .is_err()
        );
    }

    #[test]
    fn blob_hash_is_immutable_and_deduplicated() {
        let (_directory, storage) = storage();
        let first = storage.put_blob(b"content").expect("blob");
        let second = storage.put_blob(b"content").expect("deduplicated blob");
        assert_eq!(first, second);
        assert_eq!(
            storage.read_blob(&first.hash).expect("read blob"),
            b"content"
        );
    }

    #[test]
    fn integrity_check_detects_a_missing_referenced_blob() {
        let (directory, storage) = storage();
        let blob = storage.put_blob(b"content").expect("blob");
        fs::remove_file(directory.path().join("blobs").join(&blob.hash)).expect("remove blob");
        assert!(matches!(
            storage.verify_blob_integrity(),
            Err(StorageError::BlobMissing(hash)) if hash == blob.hash
        ));
    }

    #[test]
    fn source_revision_uses_cas_and_preserves_original() {
        let (_directory, storage) = storage();
        let project = storage.create_project("book").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let first = storage
            .append_source_revision(source.id, 0, b"first", "utf-8")
            .expect("first revision");
        assert_eq!(first.revision, 1);
        let conflict = storage.append_source_revision(source.id, 0, b"second", "utf-8");
        assert!(matches!(conflict, Err(StorageError::CasConflict { .. })));
        let second = storage
            .append_source_revision(source.id, 1, b"second", "utf-8")
            .expect("second revision");
        assert_eq!(second.revision, 2);
        assert_eq!(
            storage.read_blob(&first.blob_hash).expect("first remains"),
            b"first"
        );
    }

    #[test]
    fn project_settings_are_isolated_cas_revisions_and_global_credentials_are_references_only() {
        let (_directory, storage) = storage();
        let first = storage.create_project("first").expect("project");
        let second = storage.create_project("second").expect("project");
        let first_settings = storage
            .get_or_create_project_settings(first.id)
            .expect("first settings");
        let second_settings = storage
            .get_or_create_project_settings(second.id)
            .expect("second settings");
        let saved = storage
            .save_project_settings(
                first.id,
                first_settings.revision,
                r#"{"name":"first"}"#,
                r#"{"model":"a"}"#,
                r#"{"targetCharacters":9000}"#,
                r#"{"schemaVersion":2}"#,
                &[("quality".to_owned(), None, "target changed".to_owned())],
            )
            .expect("settings save");
        assert_eq!(saved.revision, 2);
        assert_eq!(
            storage
                .get_project_settings(second.id)
                .expect("second unchanged")
                .revision,
            second_settings.revision
        );
        assert!(matches!(
            storage.save_project_settings(
                first.id,
                first_settings.revision,
                "{}",
                "{}",
                "{}",
                "{}",
                &[],
            ),
            Err(StorageError::CasConflict {
                entity: "project settings",
                ..
            })
        ));
        assert!(matches!(
            storage.save_global_config(1, r#"{"apiKey":"secret"}"#, "[]"),
            Err(StorageError::InvalidPipelineConfig(_))
        ));
    }

    #[test]
    fn project_operation_lock_blocks_settings_and_reports_reason_until_release() {
        let (_directory, storage) = storage();
        let project = storage.create_project("locked").expect("project");
        let settings = storage
            .get_or_create_project_settings(project.id)
            .expect("settings");
        let lock = storage
            .acquire_project_operation_lock(project.id, "rewrite", "quality repair", 3)
            .expect("lock");
        let result = storage.save_project_settings(
            project.id,
            settings.revision,
            "{}",
            "{}",
            "{}",
            "{}",
            &[],
        );
        assert!(matches!(
            result,
            Err(StorageError::ProjectOperationLocked {
                kind,
                reason,
                affected_chapters: 3,
                ..
            }) if kind == "rewrite" && reason == "quality repair"
        ));
        storage
            .release_project_operation_lock(project.id, lock.lock_id)
            .expect("release");
        storage
            .save_project_settings(project.id, settings.revision, "{}", "{}", "{}", "{}", &[])
            .expect("save after release");
    }

    #[test]
    fn active_summary_run_blocks_settings_until_it_is_stopped() {
        let (_directory, storage) = storage();
        let project = storage.create_project("summary-lock").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let source_revision = storage
            .append_source_revision(source.id, 0, b"chapter", "utf-8")
            .expect("source revision");
        storage
            .append_split_revision(
                source.id,
                source_revision.revision,
                "input",
                "{}",
                br#"{"nodes":[{"type":"chapter"}]}"#,
                1,
                1,
            )
            .expect("split revision");
        let run = storage
            .start_summary_run(
                project.id,
                source.id,
                source_revision.revision,
                1,
                "source-hash",
                "snapshot-hash",
                "{}",
                "summary-lock-run",
                &[SummaryChapterSpec {
                    chapter_id: "chapter-0".to_owned(),
                    chapter_order: 0,
                    source_hash: "chapter-hash".to_owned(),
                }],
            )
            .expect("summary run");
        assert_eq!(run.process_stage, "summary");
        storage
            .mark_summary_run_stage(run.id, "identification")
            .expect("persist identification stage");
        assert_eq!(
            storage
                .get_summary_run(run.id)
                .expect("summary stage")
                .process_stage,
            "identification"
        );
        let visible_lock = storage
            .project_operation_lock(project.id)
            .expect("visible summary lock")
            .expect("active summary lock");
        assert_eq!(visible_lock.kind, "summary");
        assert_eq!(
            visible_lock.reason,
            "summary and scene identification are running"
        );
        assert_eq!(visible_lock.affected_chapters, 1);
        let settings = storage
            .get_or_create_project_settings(project.id)
            .expect("settings");
        let blocked = storage.save_project_settings(
            project.id,
            settings.revision,
            "{}",
            "{}",
            "{}",
            "{}",
            &[],
        );
        assert!(matches!(
            blocked,
            Err(StorageError::ProjectOperationLocked {
                kind,
                reason,
                affected_chapters: 1,
                ..
            }) if kind == "summary" && reason == "summary and scene identification are running"
        ));
        storage.request_summary_stop(run.id).expect("request stop");
        storage.reconcile_summary_run(run.id).expect("reconcile");
        storage
            .save_project_settings(project.id, settings.revision, "{}", "{}", "{}", "{}", &[])
            .expect("save after stop");
    }

    #[test]
    fn stopping_summary_run_keeps_settings_locked_until_worker_lock_releases() {
        let (_directory, storage) = storage();
        let project = storage
            .create_project("summary-stop-lock")
            .expect("project");
        let source = storage.create_source(project.id).expect("source");
        let source_revision = storage
            .append_source_revision(source.id, 0, b"chapter", "utf-8")
            .expect("source revision");
        storage
            .append_split_revision(
                source.id,
                source_revision.revision,
                "input",
                "{}",
                br#"{"nodes":[{"type":"chapter"}]}"#,
                1,
                1,
            )
            .expect("split revision");
        let run = storage
            .start_summary_run(
                project.id,
                source.id,
                source_revision.revision,
                1,
                "source-hash",
                "snapshot-hash",
                "{}",
                "summary-stop-lock-run",
                &[SummaryChapterSpec {
                    chapter_id: "chapter-0".to_owned(),
                    chapter_order: 0,
                    source_hash: "chapter-hash".to_owned(),
                }],
            )
            .expect("summary run");
        let worker_lock = storage
            .acquire_project_operation_lock(
                project.id,
                "summary",
                "summary and scene identification are running",
                1,
            )
            .expect("worker lock");
        let settings = storage
            .get_or_create_project_settings(project.id)
            .expect("settings");

        storage.request_summary_stop(run.id).expect("request stop");
        let stopping = storage
            .reconcile_summary_run(run.id)
            .expect("reconcile while worker drains");
        assert_eq!(stopping.status, "stopping");
        assert!(matches!(
            storage.save_project_settings(
                project.id,
                settings.revision,
                "{}",
                "{}",
                "{}",
                "{}",
                &[],
            ),
            Err(StorageError::ProjectOperationLocked { kind, .. }) if kind == "summary"
        ));

        let paused = storage
            .settle_summary_stop(run.id)
            .expect("settle after worker drains");
        assert_eq!(paused.status, "paused");
        assert!(matches!(
            storage.reconcile_summary_run(run.id),
            Ok(run) if run.status == "paused"
        ));
        assert!(matches!(
            storage.save_project_settings(
                project.id,
                settings.revision,
                "{}",
                "{}",
                "{}",
                "{}",
                &[],
            ),
            Err(StorageError::ProjectOperationLocked { kind, .. }) if kind == "summary"
        ));
        storage
            .release_project_operation_lock(project.id, worker_lock.lock_id)
            .expect("release worker lock");
        storage
            .save_project_settings(project.id, settings.revision, "{}", "{}", "{}", "{}", &[])
            .expect("save after worker lock release");
    }

    #[test]
    fn summary_restart_pauses_inflight_work_and_releases_the_lock() {
        let (_directory, storage) = storage();
        let project = storage.create_project("summary-recovery").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let revision = storage
            .append_source_revision(source.id, 0, b"chapter", "utf-8")
            .expect("revision");
        storage
            .append_split_revision(
                source.id,
                revision.revision,
                "input",
                "{}",
                br#"{"nodes":[{"type":"chapter"}]}"#,
                1,
                1,
            )
            .expect("split");
        let run = storage
            .start_summary_run(
                project.id,
                source.id,
                revision.revision,
                1,
                "source-hash",
                "snapshot-hash",
                "{}",
                "summary-recovery-run",
                &[SummaryChapterSpec {
                    chapter_id: "chapter-0".to_owned(),
                    chapter_order: 0,
                    source_hash: "chapter-hash".to_owned(),
                }],
            )
            .expect("run");
        let task = storage
            .get_summary_chapter_by_id(run.id, "chapter-0")
            .expect("task");
        storage
            .mark_summary_chapter_processing(task.id, "summary")
            .expect("processing");
        assert_eq!(
            storage.recover_interrupted_summary_runs().expect("recover"),
            1
        );
        assert_eq!(
            storage.get_summary_run(run.id).expect("paused run").status,
            "paused"
        );
        assert_eq!(
            storage
                .get_summary_chapter_by_id(run.id, "chapter-0")
                .expect("queued task")
                .summary_status,
            "queued"
        );
        assert!(
            storage
                .project_operation_lock(project.id)
                .expect("lock")
                .is_none()
        );
        assert_eq!(
            storage
                .continue_summary_run(run.id)
                .expect("continue")
                .status,
            "running"
        );
    }

    #[test]
    fn restart_recovery_removes_orphaned_operation_locks() {
        let (_directory, storage) = storage();
        let project = storage.create_project("orphaned-lock").expect("project");
        let lock = storage
            .acquire_project_operation_lock(project.id, "rewrite-publication", "stale", 1)
            .expect("lock");

        assert!(
            storage
                .project_operation_lock(project.id)
                .expect("lock lookup")
                .is_some()
        );
        assert_eq!(
            storage.recover_interrupted_operations().expect("recover"),
            1
        );
        assert!(
            storage
                .project_operation_lock(project.id)
                .expect("lock lookup")
                .is_none()
        );

        // The cleanup is idempotent and does not make a later legitimate lock
        // impossible to acquire.
        let replacement = storage
            .acquire_project_operation_lock(project.id, "rewrite-publication", "new", 1)
            .expect("replacement lock");
        assert_ne!(replacement.lock_id, lock.lock_id);
    }

    #[test]
    fn project_start_recovery_clears_stale_summary_regeneration_lock() {
        let (_directory, storage) = storage();
        let project = storage
            .create_project("summary-regeneration-recovery")
            .expect("project");
        let source = storage.create_source(project.id).expect("source");
        let revision = storage
            .append_source_revision(source.id, 0, b"chapter", "utf-8")
            .expect("source revision");
        storage
            .append_split_revision(
                source.id,
                revision.revision,
                "input",
                "{}",
                br#"{"nodes":[{"type":"chapter"}]}"#,
                1,
                1,
            )
            .expect("split");
        let run = storage
            .start_summary_run(
                project.id,
                source.id,
                revision.revision,
                1,
                "source-hash",
                "snapshot-hash",
                "{}",
                "summary-regeneration-recovery-run",
                &[SummaryChapterSpec {
                    chapter_id: "chapter-0".to_owned(),
                    chapter_order: 0,
                    source_hash: "chapter-hash".to_owned(),
                }],
            )
            .expect("summary run");
        storage.request_summary_stop(run.id).expect("stop");
        storage.settle_summary_stop(run.id).expect("pause");
        storage
            .acquire_project_operation_lock(
                project.id,
                "summary-chapter-regeneration",
                "single chapter regeneration is running: chapter-0",
                1,
            )
            .expect("stale regeneration lock");

        let recovered = storage
            .recover_project_execution_state(project.id, false)
            .expect("recover stale project state");
        assert_eq!(recovered, 1);
        assert!(
            storage
                .project_operation_lock(project.id)
                .expect("lock lookup")
                .is_none()
        );
        assert_eq!(
            storage.get_summary_run(run.id).expect("paused run").status,
            "paused"
        );

        storage.continue_summary_run(run.id).expect("resume run");
        storage
            .acquire_project_operation_lock(
                project.id,
                "summary-chapter-regeneration",
                "orphaned active retry",
                1,
            )
            .expect("active retry lock");
        assert_eq!(
            storage
                .recover_project_execution_state(project.id, false)
                .expect("safe recovery keeps active run"),
            0
        );
        assert!(
            storage
                .project_operation_lock(project.id)
                .expect("active lock lookup")
                .is_some()
        );
        assert!(
            storage
                .recover_project_execution_state(project.id, true)
                .expect("force recovery")
                > 0
        );
        assert_eq!(
            storage.get_summary_run(run.id).expect("forced run").status,
            "paused"
        );
        assert!(
            storage
                .project_operation_lock(project.id)
                .expect("forced lock lookup")
                .is_none()
        );
    }

    #[test]
    fn project_start_recovery_resets_failed_stages_and_retry_counters() {
        let (_directory, storage) = storage();
        let project = storage
            .create_project("summary-retry-reset")
            .expect("project");
        let source = storage.create_source(project.id).expect("source");
        let revision = storage
            .append_source_revision(source.id, 0, b"chapter", "utf-8")
            .expect("source revision");
        storage
            .append_split_revision(
                source.id,
                revision.revision,
                "input",
                "{}",
                br#"{"nodes":[{"type":"chapter"}]}"#,
                1,
                1,
            )
            .expect("split");
        let run = storage
            .start_summary_run(
                project.id,
                source.id,
                revision.revision,
                1,
                "source-hash",
                "snapshot-hash",
                "{}",
                "summary-retry-reset-run",
                &[
                    SummaryChapterSpec {
                        chapter_id: "chapter-0".to_owned(),
                        chapter_order: 0,
                        source_hash: "chapter-hash".to_owned(),
                    },
                    SummaryChapterSpec {
                        chapter_id: "chapter-1".to_owned(),
                        chapter_order: 1,
                        source_hash: "chapter-hash-1".to_owned(),
                    },
                    SummaryChapterSpec {
                        chapter_id: "chapter-reviewed".to_owned(),
                        chapter_order: 2,
                        source_hash: "chapter-hash-reviewed".to_owned(),
                    },
                ],
            )
            .expect("summary run");
        let task = storage
            .get_summary_chapter_by_id(run.id, "chapter-0")
            .expect("task");
        storage
            .append_summary_revision(
                task.id,
                "failed",
                "failed",
                "failed",
                None,
                None,
                Some("provider_error"),
                Some("old failure"),
                true,
            )
            .expect("failed revision");
        storage
            .record_summary_attempt(task.id, "summary", "failed", Some("provider_error"))
            .expect("summary attempt");
        storage
            .record_summary_attempt(task.id, "identification", "failed", Some("provider_error"))
            .expect("identification attempt");
        let partially_completed = storage
            .get_summary_chapter_by_id(run.id, "chapter-1")
            .expect("partially completed task");
        storage
            .append_summary_revision(
                partially_completed.id,
                "succeeded",
                "failed",
                "failed",
                Some(r#"{"plot":"kept"}"#),
                None,
                Some("schema_error"),
                Some("old identification failure"),
                true,
            )
            .expect("partially completed revision");
        storage
            .record_summary_attempt(
                partially_completed.id,
                "identification",
                "failed",
                Some("schema_error"),
            )
            .expect("partial identification attempt");
        let reviewed = storage
            .get_summary_chapter_by_id(run.id, "chapter-reviewed")
            .expect("reviewed task");
        storage
            .append_summary_revision(
                reviewed.id,
                "succeeded",
                "succeeded_with_review",
                "succeeded_with_review",
                Some(r#"{"plot":"reviewed"}"#),
                Some(r#"{"scenes":[{"id":"approved-scene"}]}"#),
                None,
                None,
                true,
            )
            .expect("reviewed identification revision");
        assert_eq!(
            storage
                .list_summary_attempts(task.id)
                .expect("attempts")
                .len(),
            2
        );

        storage
            .restart_project_execution_state(project.id)
            .expect("restart recovery");
        let recovered = storage
            .get_summary_chapter_by_id(run.id, "chapter-0")
            .expect("recovered task");
        assert_eq!(recovered.summary_status, "queued");
        assert_eq!(recovered.identification_status, "queued");
        assert_eq!(recovered.status, "queued");
        assert!(recovered.error_kind.is_none());
        assert!(recovered.error_message.is_none());
        assert!(
            storage
                .list_summary_attempts(task.id)
                .expect("reset attempts")
                .is_empty()
        );
        let partial = storage
            .get_summary_chapter_by_id(run.id, "chapter-1")
            .expect("recovered partial task");
        assert_eq!(partial.summary_status, "succeeded");
        assert_eq!(partial.identification_status, "queued");
        assert_eq!(partial.status, "queued");
        assert!(partial.error_kind.is_none());
        assert!(
            storage
                .list_summary_attempts(partially_completed.id)
                .expect("reset partial attempts")
                .is_empty()
        );
        let reviewed = storage
            .get_summary_chapter_by_id(run.id, "chapter-reviewed")
            .expect("recovered reviewed task");
        assert_eq!(reviewed.summary_status, "succeeded");
        assert_eq!(
            reviewed.identification_status, "succeeded_with_review",
            "a reviewed identification result is an executable checkpoint and must not be requeued on Start",
        );
        assert_eq!(reviewed.status, "succeeded_with_review");
    }

    #[test]
    fn continuing_a_paused_summary_normalizes_legacy_inflight_chapters() {
        let (_directory, storage) = storage();
        let project = storage
            .create_project("summary-paused-retry")
            .expect("project");
        let source = storage.create_source(project.id).expect("source");
        let revision = storage
            .append_source_revision(source.id, 0, b"chapter", "utf-8")
            .expect("revision");
        storage
            .append_split_revision(
                source.id,
                revision.revision,
                "input",
                "{}",
                br#"{"nodes":[{"type":"chapter"}]}"#,
                1,
                1,
            )
            .expect("split");
        let run = storage
            .start_summary_run(
                project.id,
                source.id,
                revision.revision,
                1,
                "source-hash",
                "snapshot-hash",
                "{}",
                "summary-paused-retry-run",
                &[SummaryChapterSpec {
                    chapter_id: "chapter-0".to_owned(),
                    chapter_order: 0,
                    source_hash: "chapter-hash".to_owned(),
                }],
            )
            .expect("run");
        storage.request_summary_stop(run.id).expect("stop");
        storage.settle_summary_stop(run.id).expect("pause");
        let task = storage
            .get_summary_chapter_by_id(run.id, "chapter-0")
            .expect("task");
        // Reproduce the stale row shape written by the old desktop package:
        // the run is paused, but the last provider call still looks active.
        storage
            .mark_summary_chapter_processing(task.id, "summary")
            .expect("legacy processing row");
        storage
            .acquire_project_operation_lock(project.id, "summary", "stale-paused-lock", 1)
            .expect("stale lock");

        storage.continue_summary_run(run.id).expect("continue");

        let resumed = storage
            .get_summary_chapter_by_id(run.id, "chapter-0")
            .expect("resumed task");
        assert_eq!(resumed.status, "queued");
        assert_eq!(resumed.summary_status, "queued");
        assert_eq!(resumed.error_kind, None);
        assert_eq!(resumed.error_message, None);

        // A paused summary does not imply that a different stage's lock is
        // stale. Preserve an active rewrite publication guard so Continue
        // cannot start two writers for the same project.
        storage.request_summary_stop(run.id).expect("stop again");
        storage.settle_summary_stop(run.id).expect("pause again");
        let rewrite_lock = storage
            .acquire_project_operation_lock(project.id, "rewrite-publication", "active", 1)
            .expect("rewrite lock");
        assert!(matches!(
            storage.continue_summary_run(run.id),
            Err(StorageError::ProjectOperationLocked { kind, .. }) if kind == "rewrite-publication"
        ));
        storage
            .release_project_operation_lock(project.id, rewrite_lock.lock_id)
            .expect("release rewrite lock");
        assert_eq!(
            storage
                .continue_summary_run(run.id)
                .expect("continue after release")
                .status,
            "running"
        );
    }

    #[test]
    fn source_revision_keeps_raw_and_working_blobs_and_invalidates_dependents() {
        let (_directory, storage) = storage();
        let project = storage.create_project("book").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let first = storage
            .append_source_revision_with_working_text(
                source.id,
                0,
                &[0x81, 0x40],
                "decoded text\r\n🙂",
                "GB18030",
            )
            .expect("first revision");
        assert_ne!(first.blob_hash, first.working_blob_hash);
        assert_eq!(
            storage
                .read_source_revision_text(source.id, 1)
                .expect("text"),
            "decoded text\r\n🙂"
        );
        let dependent = storage
            .register_source_dependent(source.id, 1, "split-boundary", "input-hash")
            .expect("dependent");
        assert_eq!(dependent.status, "current");
        let second = storage
            .append_source_revision_with_working_text(source.id, 1, b"new", "new", "UTF-8")
            .expect("second revision");
        assert_eq!(second.revision, 2);
        let dependents = storage
            .list_source_dependents(source.id)
            .expect("dependents");
        assert_eq!(dependents[0].status, "stale");
        assert!(matches!(
            storage.register_source_dependent(source.id, 1, "result", "old"),
            Err(StorageError::CasConflict { .. })
        ));
    }

    #[test]
    fn split_revision_is_append_only_and_bound_to_current_source() {
        let (_directory, storage) = storage();
        let project = storage.create_project("book").expect("project");
        let source = storage.create_source(project.id).expect("source");
        storage
            .append_source_revision(source.id, 0, b"Chapter 1\ntext", "UTF-8")
            .expect("source");
        let first = storage
            .append_split_revision(
                source.id,
                1,
                "input-hash-1",
                "{\"preset\":\"auto\"}",
                br#"{"nodes":[]}"#,
                1,
                1,
            )
            .expect("split");
        assert_eq!(first.revision, 1);
        assert_eq!(
            storage.read_split_revision(source.id, 1).expect("blob"),
            br#"{"nodes":[]}"#
        );
        let repeat = storage
            .append_split_revision(
                source.id,
                1,
                "input-hash-1",
                "{\"preset\":\"auto\"}",
                br#"{"nodes":[]}"#,
                1,
                1,
            )
            .expect("idempotent split");
        assert_eq!(repeat.id, first.id);
        let second = storage
            .append_split_revision(
                source.id,
                1,
                "input-hash-2",
                "{\"preset\":\"chinese\"}",
                br#"{"nodes":[1]}"#,
                1,
                1,
            )
            .expect("second split");
        assert_eq!(second.revision, 2);
        assert_eq!(
            storage.list_split_revisions(source.id).expect("list").len(),
            2
        );
        assert_eq!(
            storage
                .current_split_revision(source.id)
                .expect("current split")
                .expect("split")
                .revision,
            2
        );
        storage
            .append_source_revision(source.id, 1, b"Chapter 2\ntext", "UTF-8")
            .expect("new source");
        assert!(
            storage
                .current_split_revision(source.id)
                .expect("current split")
                .is_none()
        );
        assert!(matches!(
            storage.append_split_revision(source.id, 1, "stale", "{}", br#"{"nodes":[]}"#, 1, 1,),
            Err(StorageError::CasConflict { .. })
        ));
    }

    #[test]
    fn concurrent_source_append_has_one_winner() {
        let directory = TempDir::new().expect("temporary directory");
        let db = directory.path().join("renovel.db");
        let blobs = directory.path().join("blobs");
        let _initial = Storage::open(&db, &blobs).expect("initial");
        let project = Storage::open(&db, &blobs)
            .expect("project storage")
            .create_project("book")
            .expect("project");
        let source = Storage::open(&db, &blobs)
            .expect("source storage")
            .create_source(project.id)
            .expect("source");
        let mut handles = Vec::new();
        for content in [b"a".as_slice(), b"b".as_slice()] {
            let db = db.clone();
            let blobs = blobs.clone();
            let source_id = source.id;
            handles.push(thread::spawn(move || {
                let storage = Storage::open(db, blobs).expect("worker open");
                storage.append_source_revision(source_id, 0, content, "utf-8")
            }));
        }
        let outcomes: Vec<_> = handles
            .into_iter()
            .map(|handle| handle.join().expect("join"))
            .collect();
        assert_eq!(outcomes.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(
            outcomes
                .iter()
                .filter(|result| matches!(result, Err(StorageError::CasConflict { .. })))
                .count(),
            1
        );
    }

    #[test]
    fn backup_and_restore_preserve_referenced_blobs() {
        let (directory, storage) = storage();
        let project = storage.create_project("book").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let revision = storage
            .append_source_revision(source.id, 0, "正文🙂".as_bytes(), "utf-8")
            .expect("revision");
        let backup = directory.path().join("backup");
        storage.backup_to(&backup).expect("backup");
        drop(storage);
        let restored = Storage::restore_from(
            &backup,
            directory.path().join("restored.db"),
            directory.path().join("restored-blobs"),
        )
        .expect("restore");
        assert_eq!(restored.schema_version().expect("schema"), SCHEMA_VERSION);
        assert_eq!(
            restored
                .read_blob(&revision.blob_hash)
                .expect("restored blob"),
            "正文🙂".as_bytes()
        );
        assert!(fs::metadata(directory.path().join("restored.db")).is_ok());
    }

    #[test]
    fn failed_blob_publication_does_not_create_database_reference() {
        let directory = TempDir::new().expect("temporary directory");
        let blob_root = directory.path().join("blob-file");
        fs::write(&blob_root, b"not a directory").expect("block blob root");
        let result = Storage::open(directory.path().join("renovel.db"), &blob_root);
        assert!(result.is_err());
    }

    #[test]
    fn result_blob_is_only_created_for_existing_job() {
        let (_directory, storage) = storage();
        let error = storage.create_result(Uuid::new_v4(), "input", "ready", b"result");
        assert!(matches!(
            error,
            Err(StorageError::NotFound { entity: "jobs", .. })
        ));
    }

    fn pipeline_job(key: &str, provider: Option<&str>) -> PipelineJobSpec {
        PipelineJobSpec {
            stage: "mock".to_owned(),
            input_hash: format!("input-{key}"),
            provider_scope: provider.map(str::to_owned),
            payload_json: serde_json::json!({"output": key}).to_string(),
            idempotency_key: format!("job-{key}"),
            position: 0,
        }
    }

    #[test]
    fn pipeline_start_is_idempotent_and_project_lock_is_database_enforced() {
        let (_directory, storage) = storage();
        let project = storage.create_project("pipeline").expect("project");
        let jobs = vec![pipeline_job("one", Some("mock"))];
        let first = storage
            .start_pipeline_run(project.id, "{\"snapshot\":1}", "run-key", &jobs)
            .expect("run");
        let repeated = storage
            .start_pipeline_run(project.id, "{\"snapshot\":changed}", "run-key", &jobs)
            .expect("idempotent run");
        assert_eq!(first.id, repeated.id);
        let locked = storage.start_pipeline_run(project.id, "{}", "other-key", &jobs);
        assert!(matches!(locked, Err(StorageError::ProjectRunLocked { .. })));
        let rename = storage.update_project_name(project.id, 1, "changed");
        assert!(matches!(rename, Err(StorageError::ProjectRunLocked { .. })));
        let events = storage
            .list_pipeline_events(first.id, 0, 20)
            .expect("events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].sequence, 1);
    }

    #[test]
    fn pipeline_run_persists_immutable_project_snapshot_binding() {
        let (_directory, storage) = storage();
        let staging = storage.create_project("snapshot-staging").expect("project");
        let source = storage.create_source(staging.id).expect("source");
        storage
            .append_source_revision(source.id, 0, b"chapter", "utf-8")
            .expect("source");
        storage
            .append_split_revision(
                source.id,
                1,
                "snapshot-split",
                "{}",
                br#"{"nodes":[1]}"#,
                1,
                1,
            )
            .expect("split");
        let model = storage
            .create_model("mock", "snapshot-writer", "Snapshot writer", "{}")
            .expect("model");
        let (template, revision) = storage
            .create_template_with_revision("Snapshot template", None, br#"{"prompt":"neutral"}"#)
            .expect("template");
        let snapshot = storage
            .create_project_snapshot(&ProjectCreationRequest {
                project_name: "snapshot-project".to_owned(),
                source_id: source.id,
                source_revision: 1,
                split_revision: 1,
                model_id: model.id,
                template_id: template.id,
                template_revision: revision.revision,
                mode: "automatic".to_owned(),
                concurrency: 2,
                target_characters: 1_000,
                config_json: r#"{"concurrency":2}"#.to_owned(),
                idempotency_key: "snapshot-create".to_owned(),
            })
            .expect("snapshot");
        let run = storage
            .start_pipeline_run_for_snapshot(
                &snapshot,
                "snapshot-bound-run",
                &[pipeline_job("one", Some("mock"))],
            )
            .expect("run");
        assert_eq!(
            storage.get_pipeline_run(run.id).expect("run").snapshot_id,
            Some(snapshot.id)
        );
        assert_eq!(
            storage.get_pipeline_run(run.id).expect("run").snapshot_hash,
            digest(snapshot.config_json.as_bytes())
        );
        let mut changed = snapshot.clone();
        changed.config_json = "{\"concurrency\":8}".to_owned();
        assert!(matches!(
            storage.start_pipeline_run_for_snapshot(
                &changed,
                "snapshot-bound-other",
                &[pipeline_job("two", Some("mock"))],
            ),
            Err(StorageError::InvalidPipelineConfig(_))
        ));
    }

    #[test]
    fn wizard_project_promotion_preserves_source_revision_after_staging_cleanup() {
        let (_directory, storage) = storage();
        let draft_id = Uuid::new_v4();
        let source = storage
            .ensure_wizard_source(draft_id)
            .expect("wizard source");
        let revision = storage
            .append_source_revision(source.id, 0, b"chapter one", "utf-8")
            .expect("source revision");
        let split = storage
            .append_split_revision(
                source.id,
                revision.revision,
                "split-hash",
                "{}",
                br#"{"chapter_count":1}"#,
                1,
                1,
            )
            .expect("split revision");
        let model = storage
            .create_model("mock", "wizard-model", "Wizard model", "{}")
            .expect("model");
        let (template, template_revision) = storage
            .create_template_with_revision("Wizard template", None, br#"{"schemaVersion":2}"#)
            .expect("template");
        let snapshot = storage
            .create_project_snapshot(&ProjectCreationRequest {
                project_name: "promoted wizard project".to_owned(),
                source_id: source.id,
                source_revision: revision.revision,
                split_revision: split.revision,
                model_id: model.id,
                template_id: template.id,
                template_revision: template_revision.revision,
                mode: "automatic".to_owned(),
                concurrency: 1,
                target_characters: 500,
                config_json: "{}".to_owned(),
                idempotency_key: "wizard-promotion-regression".to_owned(),
            })
            .expect("project snapshot");

        assert_eq!(
            storage
                .read_source_revision_text(source.id, revision.revision)
                .expect("promoted source revision"),
            "chapter one"
        );
        assert_eq!(
            storage
                .get_source_revision(source.id, revision.revision)
                .expect("source metadata")
                .project_id,
            snapshot.project_id
        );
        assert_eq!(storage.list_projects().expect("projects").len(), 1);
        assert!(storage.get_wizard_draft(draft_id).expect("draft").is_none());
        storage
            .delete_project(snapshot.project_id)
            .expect("delete project");
        assert!(
            storage
                .list_projects()
                .expect("projects after delete")
                .is_empty()
        );
        assert!(matches!(
            storage.get_source(source.id),
            Err(StorageError::NotFound { .. })
        ));
    }

    #[test]
    fn deleting_a_staging_project_also_deletes_its_wizard_draft() {
        let (_directory, storage) = storage();
        let draft_id = Uuid::new_v4();
        let source = storage
            .ensure_wizard_source(draft_id)
            .expect("wizard source");
        storage
            .delete_project(source.project_id)
            .expect("delete staging project");
        assert!(storage.get_wizard_draft(draft_id).expect("draft").is_none());
        assert!(storage.list_projects().expect("projects").is_empty());
        assert!(matches!(
            storage.get_source(source.id),
            Err(StorageError::NotFound { .. })
        ));
    }

    #[test]
    fn deleting_project_with_summary_and_snapshot_dependencies_is_atomic() {
        let (_directory, storage) = storage();
        let source = storage
            .ensure_wizard_source(Uuid::new_v4())
            .expect("staging source");
        let source_revision = storage
            .append_source_revision(source.id, 0, b"Chapter 1\nbody", "UTF-8")
            .expect("source revision");
        storage
            .append_split_revision(
                source.id,
                source_revision.revision,
                "split-hash",
                "{}",
                br#"{"chapter_count":1}"#,
                1,
                1,
            )
            .expect("split revision");
        let model = storage
            .create_model("mock", "delete-model", "Delete model", "{}")
            .expect("model");
        let (template, template_revision) = storage
            .create_template_with_revision("Delete template", None, br#"{"schemaVersion":2}"#)
            .expect("template");
        storage
            .create_project_snapshot(&ProjectCreationRequest {
                project_name: "依赖清理".to_owned(),
                source_id: source.id,
                source_revision: source_revision.revision,
                split_revision: 1,
                model_id: model.id,
                template_id: template.id,
                template_revision: template_revision.revision,
                mode: "automatic".to_owned(),
                concurrency: 1,
                target_characters: 500,
                config_json: "{}".to_owned(),
                idempotency_key: "delete-dependency-snapshot".to_owned(),
            })
            .expect("snapshot");
        let project = storage
            .list_projects()
            .expect("projects")
            .into_iter()
            .next()
            .expect("promoted project");
        let run = storage
            .start_summary_run(
                project.id,
                source.id,
                source_revision.revision,
                1,
                "source-hash",
                "snapshot-hash",
                "{}",
                "delete-dependency-summary",
                &[SummaryChapterSpec {
                    chapter_id: "chapter-0".to_owned(),
                    chapter_order: 0,
                    source_hash: "chapter-hash".to_owned(),
                }],
            )
            .expect("summary run");

        storage.delete_project(project.id).expect("delete project");
        assert!(storage.list_projects().expect("projects").is_empty());
        assert!(matches!(
            storage.get_source(source.id),
            Err(StorageError::NotFound { .. })
        ));
        assert!(matches!(
            storage.get_summary_run(run.id),
            Err(StorageError::NotFound { .. })
        ));
        assert!(matches!(
            storage.get_project_snapshot(project.id),
            Err(StorageError::NotFound { .. })
        ));
    }

    #[test]
    fn pipeline_lease_fences_late_publication_after_stop() {
        let (_directory, storage) = storage();
        let project = storage.create_project("pipeline").expect("project");
        let run = storage
            .start_pipeline_run(
                project.id,
                "{}",
                "stop-key",
                &[pipeline_job("one", Some("mock"))],
            )
            .expect("run");
        let lease = storage
            .claim_pipeline_job(run.id, "worker-a", 60)
            .expect("claim")
            .expect("lease");
        let stopping = storage.request_pipeline_stop(run.id).expect("stop");
        assert_eq!(stopping.status, "stopping");
        let late = storage.publish_pipeline_result(&lease, "publication-one", "ready", b"late");
        assert!(matches!(late, Err(StorageError::LeaseFenced)));
        let after = storage
            .fence_expired_pipeline_leases(lease.lease_expires_at)
            .expect("fence");
        assert_eq!(after, 0);
        let paused = storage.reconcile_pipeline_run(run.id).expect("pause");
        assert_eq!(paused.status, "paused");
        assert!(
            storage
                .continue_pipeline_run(run.id)
                .expect("continue")
                .status
                == "running"
        );
    }

    #[test]
    fn pipeline_cancel_fences_attempt_and_keeps_result_history() {
        let (_directory, storage) = storage();
        let project = storage.create_project("pipeline").expect("project");
        let run = storage
            .start_pipeline_run(
                project.id,
                "{}",
                "cancel-key",
                &[pipeline_job("one", Some("mock"))],
            )
            .expect("run");
        let lease = storage
            .claim_pipeline_job(run.id, "worker-a", 60)
            .expect("claim")
            .expect("lease");
        assert_eq!(
            storage.cancel_pipeline_run(run.id).expect("cancel").status,
            "cancelled"
        );
        assert!(matches!(
            storage.publish_pipeline_result(&lease, "publication-cancel", "ready", b"late"),
            Err(StorageError::LeaseFenced)
        ));
        assert_eq!(
            storage
                .list_pipeline_attempts(lease.job_id)
                .expect("attempts")[0]
                .status,
            "cancelled"
        );
    }

    #[test]
    fn expired_lease_is_fenced_before_a_late_publication() {
        let (_directory, storage) = storage();
        let project = storage.create_project("expired-lease").expect("project");
        let run = storage
            .start_pipeline_run(
                project.id,
                "{}",
                "expired-lease-run",
                &[pipeline_job("one", Some("mock"))],
            )
            .expect("run");
        let lease = storage
            .claim_pipeline_job(run.id, "expiring-worker", 1)
            .expect("claim")
            .expect("lease");
        std::thread::sleep(Duration::from_millis(1_100));
        assert_eq!(
            storage.fence_expired_pipeline_leases(now()).expect("fence"),
            1
        );
        assert!(matches!(
            storage.publish_pipeline_result(&lease, "expired-publication", "ready", b"late"),
            Err(StorageError::LeaseFenced | StorageError::LeaseExpired)
        ));
        assert_eq!(
            storage
                .get_pipeline_attempt(lease.attempt_id)
                .expect("attempt")
                .status,
            "fenced"
        );
    }

    #[test]
    fn pipeline_restart_marks_inflight_attempt_interrupted_and_resumable() {
        let (_directory, storage) = storage();
        let project = storage.create_project("pipeline").expect("project");
        let run = storage
            .start_pipeline_run(
                project.id,
                "{}",
                "restart-key",
                &[pipeline_job("one", Some("mock"))],
            )
            .expect("run");
        let lease = storage
            .claim_pipeline_job(run.id, "worker-a", 60)
            .expect("claim")
            .expect("lease");
        assert_eq!(storage.recover_interrupted_runs().expect("recover"), 1);
        let interrupted = storage.get_pipeline_run(run.id).expect("run");
        assert_eq!(interrupted.status, "interrupted");
        assert_eq!(
            storage
                .get_pipeline_attempt(lease.attempt_id)
                .expect("attempt")
                .status,
            "fenced"
        );
        let resumed = storage.continue_pipeline_run(run.id).expect("resume");
        assert_eq!(resumed.status, "running");
        let next = storage
            .claim_pipeline_job(run.id, "worker-b", 60)
            .expect("claim after restart")
            .expect("resumed lease");
        assert_eq!(next.attempt_no, 2);
    }

    #[test]
    fn pipeline_publication_is_idempotent_and_events_replay_in_order() {
        let (_directory, storage) = storage();
        let project = storage.create_project("pipeline").expect("project");
        let run = storage
            .start_pipeline_run(
                project.id,
                "{}",
                "publish-key",
                &[pipeline_job("one", Some("mock"))],
            )
            .expect("run");
        let lease = storage
            .claim_pipeline_job(run.id, "worker-a", 60)
            .expect("claim")
            .expect("lease");
        let first = storage
            .publish_pipeline_result(&lease, "publication-one", "ready", b"result")
            .expect("publish");
        let second = storage
            .publish_pipeline_result(&lease, "publication-one", "ready", b"result")
            .expect("repeat publish");
        assert_eq!(first.id, second.id);
        assert_eq!(
            storage.get_pipeline_run(run.id).expect("run").status,
            "completed"
        );
        let events = storage.list_pipeline_events(run.id, 0, 20).expect("events");
        assert_eq!(
            events
                .iter()
                .map(|event| event.sequence)
                .collect::<Vec<_>>(),
            vec![1, 2, 3, 4]
        );
        let reconnect = storage
            .list_pipeline_events(run.id, 1, 20)
            .expect("reconnect");
        assert_eq!(reconnect.len(), 3);
        assert_eq!(reconnect[0].sequence, 2);
    }

    #[test]
    fn pipeline_limits_bound_global_and_provider_in_flight_work() {
        let (_directory, storage) = storage();
        storage.set_pipeline_global_limit(1).expect("global limit");
        storage
            .set_pipeline_provider_limit("mock", 1, Some(60))
            .expect("provider limit");
        let first_project = storage.create_project("first").expect("project");
        let second_project = storage.create_project("second").expect("project");
        let first = storage
            .start_pipeline_run(
                first_project.id,
                "{}",
                "limit-one",
                &[pipeline_job("one", Some("mock"))],
            )
            .expect("first run");
        let second = storage
            .start_pipeline_run(
                second_project.id,
                "{}",
                "limit-two",
                &[pipeline_job("two", Some("mock"))],
            )
            .expect("second run");
        let first_lease = storage
            .claim_pipeline_job(first.id, "worker-a", 60)
            .expect("claim")
            .expect("first lease");
        assert!(
            storage
                .claim_pipeline_job(second.id, "worker-b", 60)
                .expect("limited claim")
                .is_none()
        );
        storage
            .publish_pipeline_result(&first_lease, "publication-limit-one", "ready", b"one")
            .expect("first result");
        assert!(
            storage
                .claim_pipeline_job(second.id, "worker-b", 60)
                .expect("second claim")
                .is_some()
        );
    }

    #[test]
    fn pipeline_lock_rejects_source_and_split_mutations() {
        let (_directory, storage) = storage();
        let project = storage.create_project("locked-pipeline").expect("project");
        let source = storage.create_source(project.id).expect("source");
        storage
            .append_source_revision(source.id, 0, b"chapter", "utf-8")
            .expect("source revision");
        let run = storage
            .start_pipeline_run(
                project.id,
                "{}",
                "lock-mutation-run",
                &[pipeline_job("one", Some("mock"))],
            )
            .expect("run");
        assert!(matches!(
            storage.append_source_revision(source.id, 1, b"changed", "utf-8"),
            Err(StorageError::ProjectRunLocked { .. })
        ));
        assert!(matches!(
            storage.append_split_revision(
                source.id,
                1,
                "locked-split",
                "{}",
                br#"{"nodes":[1]}"#,
                1,
                1,
            ),
            Err(StorageError::ProjectRunLocked { .. })
        ));
        storage.cancel_pipeline_run(run.id).expect("cancel");
        storage
            .append_source_revision(source.id, 1, b"changed", "utf-8")
            .expect("source mutation after release");
    }

    #[test]
    fn pipeline_retries_are_bounded_and_terminal() {
        let (_directory, storage) = storage();
        let project = storage.create_project("retry-bound").expect("project");
        let run = storage
            .start_pipeline_run(
                project.id,
                "{}",
                "retry-bound-run",
                &[pipeline_job("one", Some("mock"))],
            )
            .expect("run");
        for expected_attempt in 1..=3 {
            let lease = storage
                .claim_pipeline_job(run.id, "retry-worker", 60)
                .expect("claim")
                .expect("lease");
            assert_eq!(lease.attempt_no, expected_attempt);
            storage
                .fail_pipeline_attempt(&lease, "mock_retryable", true, 0)
                .expect("failure");
            if expected_attempt < 3 {
                let wait_ms = 1_100_u64 * (1_u64 << (expected_attempt - 1));
                std::thread::sleep(Duration::from_millis(wait_ms));
            }
        }
        let job = storage
            .list_pipeline_jobs(run.id)
            .expect("jobs")
            .into_iter()
            .next()
            .expect("job");
        assert_eq!(job.status, "failed");
        assert_eq!(
            storage.get_pipeline_run(run.id).expect("run").status,
            "completed_with_issues"
        );
    }

    #[test]
    fn reopening_database_recovers_inflight_run_for_resume() {
        let directory = TempDir::new().expect("temporary directory");
        let db = directory.path().join("renovel.db");
        let blobs = directory.path().join("blobs");
        let (project_id, run_id) = {
            let storage = Storage::open(&db, &blobs).expect("storage");
            let project = storage.create_project("restart-process").expect("project");
            let run = storage
                .start_pipeline_run(
                    project.id,
                    "{}",
                    "restart-process-run",
                    &[pipeline_job("one", Some("mock"))],
                )
                .expect("run");
            storage
                .claim_pipeline_job(run.id, "crashed-worker", 60)
                .expect("claim")
                .expect("lease");
            (project.id, run.id)
        };
        let reopened = Storage::open(&db, &blobs).expect("reopened storage");
        assert_eq!(reopened.recover_interrupted_runs().expect("recover"), 1);
        assert_eq!(
            reopened
                .get_pipeline_run(run_id)
                .expect("interrupted")
                .status,
            "interrupted"
        );
        let resumed = reopened.continue_pipeline_run(run_id).expect("resume");
        assert_eq!(resumed.project_id, project_id);
        assert!(
            reopened
                .claim_pipeline_job(run_id, "restarted-worker", 60)
                .expect("reclaim")
                .is_some()
        );
    }

    #[test]
    fn storage_is_send_sync_for_host_state() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Arc<Storage>>();
    }

    #[test]
    fn rewrite_publication_is_atomic_idempotence_fenced_and_restorable() {
        let (_directory, storage) = storage();
        let project = storage.create_project("rewrite book").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let original = "标题\n原文🙂\n结尾\n";
        let source_revision = storage
            .append_source_revision(source.id, 0, original.as_bytes(), "utf-8")
            .expect("source revision");
        let source_hash = digest(original.as_bytes());
        storage
            .append_split_revision(
                source.id,
                source_revision.revision,
                "split-input",
                "{}",
                br#"{"nodes":[{"type":"chapter"}]}"#,
                1,
                1,
            )
            .expect("split revision");
        let start = original.find("原文").expect("start");
        let end = original.find("结尾").expect("end");
        let original_window = &original[start..end];
        let patch = renovel_domain::RewritePatch {
            window_id: "w1".to_owned(),
            chapter_id: "chapter-1".to_owned(),
            start_byte: start,
            end_byte: end,
            expected_original_hash: digest(original_window.as_bytes()),
            original_text: original_window.to_owned(),
            replacement: "扩写🙂\n".to_owned(),
        };
        let result = "标题\n扩写🙂\n结尾\n";
        let patch_set = PatchSet {
            budget: Some(renovel_domain::RewriteBudgetSnapshot {
                version: 1,
                requested_target_delta: 300,
                min_scene_expansion_characters: 500,
                max_scene_expansion_characters: 0,
                allocation_mode: renovel_domain::RewriteAllocationMode::Model,
                effective_target_delta: 500,
                source: "single_scene".to_owned(),
                windows: vec![renovel_domain::RewriteWindowBudget {
                    window_id: "w1".to_owned(),
                    allocated_target_delta: 300,
                    target_delta: 500,
                }],
            }),
            plan_id: "plan-1".to_owned(),
            chapter_id: "chapter-1".to_owned(),
            source_hash: source_hash.clone(),
            original_hash: source_hash.clone(),
            result_hash: digest(result.as_bytes()),
            quality_status: "passed".to_owned(),
            patches: vec![patch],
        };
        let first = storage
            .append_rewrite_revision(
                project.id,
                source.id,
                source_revision.revision,
                1,
                "chapter-1",
                &source_hash,
                "plan-1",
                "input-1",
                "publication-1",
                &patch_set,
                result,
                "passed",
            )
            .expect("first publication");
        let stored_budget: renovel_domain::RewriteBudgetSnapshot =
            serde_json::from_str(first.budget_snapshot_json.as_deref().unwrap()).unwrap();
        assert_eq!(stored_budget, patch_set.budget.clone().unwrap());
        let compact = storage
            .list_current_rewrite_revisions(source.id, source_revision.revision)
            .unwrap();
        assert_eq!(compact[0].budget_snapshot_json, first.budget_snapshot_json);

        assert_eq!(
            storage
                .current_rewrite_revision(source.id, 1, "chapter-1")
                .expect("current")
                .expect("revision")
                .id,
            first.id
        );
        assert!(matches!(
            storage.append_rewrite_revision(
                project.id,
                source.id,
                source_revision.revision,
                1,
                "chapter-1",
                &source_hash,
                "plan-1",
                "input-1",
                "publication-1",
                &patch_set,
                result,
                "passed",
            ),
            Err(StorageError::DuplicatePublication(_))
        ));
        let mut invalid_patch_set = patch_set.clone();
        invalid_patch_set.result_hash = "stale-result-hash".to_owned();
        assert!(matches!(
            storage.append_rewrite_revision(
                project.id,
                source.id,
                source_revision.revision,
                1,
                "chapter-1",
                &source_hash,
                "plan-1",
                "input-1",
                "publication-2",
                &invalid_patch_set,
                "partial candidate",
                "passed",
            ),
            Err(StorageError::InvalidPipelineConfig(_))
        ));
        assert_eq!(
            storage
                .current_rewrite_revision(source.id, 1, "chapter-1")
                .expect("current after failed publication")
                .expect("old revision remains")
                .id,
            first.id
        );
        assert_eq!(
            storage
                .read_rewrite_revision_text(first.id)
                .expect("candidate text"),
            result
        );
        let restored = storage
            .restore_rewrite_revision(source.id, 1, "chapter-1", first.id)
            .expect("restore");
        assert_eq!(restored.status, "current");
        let settings = storage
            .get_or_create_project_settings(project.id)
            .expect("settings");
        storage
            .save_project_settings(
                project.id,
                settings.revision,
                "{}",
                "{}",
                r#"{"targetCharacters":9000}"#,
                "{}",
                &[("quality".to_owned(), None, "target changed".to_owned())],
            )
            .expect("quality invalidation");
        let current = storage
            .current_rewrite_revision(source.id, 1, "chapter-1")
            .expect("stale current")
            .expect("quality invalidation keeps the selected candidate readable");
        assert_eq!(current.id, first.id);
        assert_eq!(current.status, "current");
        assert_eq!(current.quality_status, "passed");
        assert!(current.quality_config_changed);
        assert_eq!(
            current.quality_config_change_reason.as_deref(),
            Some("target changed")
        );
        assert_eq!(
            storage
                .list_rewrite_revisions(source.id, 1, "chapter-1")
                .expect("history")
                .first()
                .expect("historical candidate")
                .quality_status,
            "passed"
        );
    }

    #[test]
    fn settings_invalidations_preserve_rewrite_pointers_and_results_after_reopen() {
        let (directory, storage) = storage();
        let project = storage
            .create_project("settings preservation")
            .expect("project");
        let source = storage.create_source(project.id).expect("source");
        let source_revision = storage
            .append_source_revision(source.id, 0, b"fixture source", "utf-8")
            .expect("source revision");
        storage
            .append_split_revision(
                source.id,
                source_revision.revision,
                "settings-preservation-split",
                "{}",
                br#"{"nodes":[{"type":"chapter"},{"type":"chapter"}]}"#,
                2,
                2,
            )
            .expect("split revision");
        let result = "fixture result".repeat(100);
        let result_hash = digest(result.as_bytes());
        let mut revisions = Vec::new();
        for chapter_id in ["chapter-0", "chapter-1"] {
            let patch_set = PatchSet {
                budget: None,
                plan_id: chapter_id.to_owned(),
                chapter_id: chapter_id.to_owned(),
                source_hash: source_revision.working_blob_hash.clone(),
                original_hash: source_revision.working_blob_hash.clone(),
                result_hash: result_hash.clone(),
                quality_status: "passed".to_owned(),
                patches: Vec::new(),
            };
            revisions.push(
                storage
                    .append_rewrite_revision(
                        project.id,
                        source.id,
                        source_revision.revision,
                        1,
                        chapter_id,
                        &source_revision.working_blob_hash,
                        chapter_id,
                        chapter_id,
                        chapter_id,
                        &patch_set,
                        &result,
                        "passed",
                    )
                    .expect("completed candidate"),
            );
        }
        let settings = storage
            .get_or_create_project_settings(project.id)
            .expect("settings");
        let saved = storage
            .save_project_settings(
                project.id,
                settings.revision,
                r#"{"name":"renamed fixture"}"#,
                r#"{"modelId":"next-model"}"#,
                &settings.strategy_json,
                &settings.config_json,
                &[
                    (
                        "rewrite_output".to_owned(),
                        None,
                        "model changed".to_owned(),
                    ),
                    (
                        "quality".to_owned(),
                        Some("chapter-0".to_owned()),
                        "target changed".to_owned(),
                    ),
                ],
            )
            .expect("settings save");
        assert_eq!(saved.revision, settings.revision + 1);
        let invalidation_count = storage
            .list_derived_invalidations(project.id)
            .expect("invalidations")
            .len();
        assert_eq!(invalidation_count, 2);
        assert!(matches!(
            storage.save_project_settings(
                project.id,
                settings.revision,
                "{}",
                "{}",
                "{}",
                "{}",
                &[("rewrite_output".to_owned(), None, "failed save".to_owned())],
            ),
            Err(StorageError::CasConflict { .. })
        ));
        assert_eq!(
            storage
                .list_derived_invalidations(project.id)
                .expect("invalidations after rejected save")
                .len(),
            invalidation_count
        );

        // Reproduce the destructive behavior from versions before the fix:
        // settings invalidation marked the selected rows historical and
        // removed their current pointers. Startup should repair only
        // this proven legacy shape.
        {
            let connection = storage.lock().expect("storage lock");
            connection
                .execute(
                    "UPDATE rewrite_revisions SET status = 'historical' WHERE project_id = ?1",
                    [project.id.to_string()],
                )
                .expect("legacy status");
            connection
                .execute(
                    "DELETE FROM rewrite_current WHERE source_id = ?1",
                    [source.id.to_string()],
                )
                .expect("legacy pointer deletion");
        }
        drop(storage);

        let reopened = Storage::open(
            directory.path().join("renovel.db"),
            directory.path().join("blobs"),
        )
        .expect("reopened storage");
        for (index, chapter_id) in ["chapter-0", "chapter-1"].into_iter().enumerate() {
            let current = reopened
                .current_rewrite_revision(source.id, source_revision.revision, chapter_id)
                .expect("current after reopening")
                .expect("completed candidate survives settings save");
            assert_eq!(current.id, revisions[index].id);
            assert_eq!(current.status, "current");
            assert_eq!(current.result_hash, result_hash);
            assert_eq!(current.quality_status, "passed");
            assert_eq!(current.quality_config_changed, index == 0);
            assert_eq!(
                current.quality_config_change_reason.as_deref(),
                if index == 0 {
                    Some("target changed")
                } else {
                    None
                }
            );
            let history = reopened
                .list_rewrite_revisions(source.id, source_revision.revision, chapter_id)
                .expect("history after reopening");
            assert_eq!(history.len(), 1);
            assert_eq!(history[0].id, current.id);
        }
        assert_eq!(
            reopened
                .get_project_settings(project.id)
                .expect("saved settings")
                .revision,
            saved.revision
        );

        // A pointer missing for an obsolete split must not be reconstructed
        // from a historical candidate that belongs to the old split.
        reopened
            .append_split_revision(
                source.id,
                source_revision.revision,
                "settings-preservation-split-v2",
                "{}",
                br#"{"nodes":[{"type":"chapter"},{"type":"chapter"}]}"#,
                2,
                2,
            )
            .expect("new current split revision");
        {
            let connection = reopened.lock().expect("storage lock");
            connection
                .execute(
                    "UPDATE rewrite_revisions SET status = 'historical' WHERE project_id = ?1",
                    [project.id.to_string()],
                )
                .expect("obsolete status");
            connection
                .execute(
                    "DELETE FROM rewrite_current WHERE source_id = ?1",
                    [source.id.to_string()],
                )
                .expect("obsolete pointer deletion");
        }
        assert!(
            reopened
                .current_rewrite_revision(source.id, source_revision.revision, "chapter-0")
                .expect("obsolete split lookup")
                .is_none()
        );
    }

    #[test]
    fn rewrite_window_cache_is_source_bound_and_deduplicated() {
        let (_directory, storage) = storage();
        let project = storage.create_project("cache book").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let revision = storage
            .append_source_revision(source.id, 0, b"chapter", "utf-8")
            .expect("source revision");
        storage
            .append_split_revision(
                source.id,
                revision.revision,
                "input",
                "{}",
                br#"{"nodes":[]}"#,
                1,
                0,
            )
            .expect("split revision");
        let first = storage
            .cache_rewrite_window(
                project.id,
                source.id,
                1,
                1,
                "chapter-1",
                "plan-1",
                "window-1",
                "original-hash",
                "input-hash",
                "response-hash",
                "replacement",
            )
            .expect("cache");
        let second = storage
            .cache_rewrite_window(
                project.id,
                source.id,
                1,
                1,
                "chapter-1",
                "plan-1",
                "window-1",
                "original-hash",
                "input-hash",
                "response-hash",
                "replacement",
            )
            .expect("deduplicated cache");
        assert_eq!(first.id, second.id);
        assert_eq!(
            storage
                .read_rewrite_window_replacement(first.id)
                .expect("replacement"),
            "replacement"
        );
    }

    #[test]
    fn rewrite_checkpoints_are_idempotent_and_preserve_success_on_retry() {
        let (_directory, storage) = storage();
        let project = storage.create_project("checkpoint book").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let revision = storage
            .append_source_revision(source.id, 0, b"chapter", "utf-8")
            .expect("source revision");
        storage
            .append_split_revision(
                source.id,
                revision.revision,
                "checkpoint-input",
                "{}",
                br#"{"nodes":[]}"#,
                1,
                0,
            )
            .expect("split revision");

        let allocation = RewriteCheckpointUpsert {
            project_id: project.id,
            source_id: source.id,
            source_revision: 1,
            split_revision: 1,
            chapter_id: "chapter-1".to_owned(),
            window_id: "__allocation__".to_owned(),
            kind: "allocation".to_owned(),
            status: "succeeded".to_owned(),
            retry_count: 1,
            structural_fingerprint: "source-fingerprint".to_owned(),
            allocation: Some(
                serde_json::json!({"groups":[{"windowIds":["window-1"],"budgets":[{"targetDelta":100}]}]}),
            ),
            replacement: None,
            expected_original_hash: None,
            input_hash: Some("allocation-input".to_owned()),
            response_hash: Some("allocation-response".to_owned()),
            model_id: Some("model-a".to_owned()),
            model_revision: Some(1),
            template_id: Some("template-a".to_owned()),
            template_revision: Some(1),
            generation_context: serde_json::json!({"model":"model-a","template":"template-a"}),
            error: None,
        };
        let saved_allocation = storage
            .upsert_rewrite_checkpoint(&allocation)
            .expect("allocation checkpoint");
        assert_eq!(saved_allocation.kind, "allocation");
        assert_eq!(
            saved_allocation.allocation.as_ref().unwrap()["groups"][0]["windowIds"][0],
            "window-1"
        );

        let scene = RewriteCheckpointUpsert {
            chapter_id: "chapter-1".to_owned(),
            window_id: "window-1".to_owned(),
            kind: "scene".to_owned(),
            status: "succeeded".to_owned(),
            retry_count: 1,
            replacement: Some("model A result".to_owned()),
            expected_original_hash: Some("original".to_owned()),
            input_hash: Some("input-a".to_owned()),
            response_hash: Some("response-a".to_owned()),
            model_id: Some("model-a".to_owned()),
            model_revision: Some(1),
            template_id: Some("template-a".to_owned()),
            template_revision: Some(1),
            generation_context: serde_json::json!({"model":"model-a","template":"template-a"}),
            error: None,
            ..allocation.clone()
        };
        let saved_scene = storage
            .upsert_rewrite_checkpoint(&scene)
            .expect("scene checkpoint");
        assert_eq!(saved_scene.replacement.as_deref(), Some("model A result"));

        // A retry under a different model is not allowed to erase the
        // already-successful product. The caller must explicitly delete it
        // for a user-requested regeneration.
        let failed_retry = RewriteCheckpointUpsert {
            status: "failed".to_owned(),
            retry_count: 4,
            replacement: None,
            model_id: Some("model-b".to_owned()),
            model_revision: Some(2),
            template_id: Some("template-b".to_owned()),
            template_revision: Some(2),
            generation_context: serde_json::json!({"model":"model-b","template":"template-b"}),
            error: Some(serde_json::json!({"code":"provider"})),
            ..scene.clone()
        };
        let preserved = storage
            .upsert_rewrite_checkpoint(&failed_retry)
            .expect("preserved scene");
        assert_eq!(preserved.status, "succeeded");
        assert_eq!(preserved.replacement.as_deref(), Some("model A result"));
        assert_eq!(preserved.model_id.as_deref(), Some("model-a"));

        assert_eq!(
            storage
                .list_rewrite_checkpoints(
                    project.id,
                    source.id,
                    1,
                    1,
                    Some("chapter-1"),
                    None,
                    None,
                )
                .expect("list checkpoints")
                .len(),
            2
        );
        assert_eq!(
            storage
                .delete_rewrite_checkpoints(
                    project.id,
                    source.id,
                    1,
                    1,
                    Some("chapter-1"),
                    Some("window-1"),
                    Some("scene"),
                )
                .expect("delete scene checkpoint"),
            1
        );
        let model_b = RewriteCheckpointUpsert {
            status: "succeeded".to_owned(),
            retry_count: 5,
            replacement: Some("model B result".to_owned()),
            model_id: Some("model-b".to_owned()),
            model_revision: Some(2),
            template_id: Some("template-b".to_owned()),
            template_revision: Some(2),
            generation_context: serde_json::json!({"model":"model-b","template":"template-b"}),
            ..scene
        };
        let replaced = storage
            .upsert_rewrite_checkpoint(&model_b)
            .expect("model B scene");
        assert_eq!(replaced.replacement.as_deref(), Some("model B result"));
        assert_eq!(replaced.model_id.as_deref(), Some("model-b"));
    }
}
