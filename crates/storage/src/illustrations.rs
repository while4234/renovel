//! Durable project image assets and explicit blob references.

use super::{Storage, StorageError, now, parse_id};
use renovel_domain::*;
use rusqlite::{OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};
use std::{collections::HashMap, io};

mod batch_history;
pub(super) mod character_batches;
pub(super) mod character_merges;
mod image_recovery;
pub(super) use batch_history::reconcile_reviewed_batch_scenes;
#[cfg(test)]
pub(super) mod concurrency_tests;
#[cfg(test)]
mod deletion_tests;
mod history;
#[cfg(test)]
mod history_tests;
mod identities;
mod identity_recovery;
#[cfg(test)]
mod identity_recovery_tests;
#[cfg(test)]
mod identity_tests;
pub(super) use history::backfill_abandoned_history;
pub(crate) use history::require_prompt_draft_visible;
use identities::{canonical_asset_target, canonical_character_id, merge_character_identity};
pub(super) use identities::{
    reconcile_all_character_identities, reconcile_character_identities,
    repair_redirected_character_occurrences,
};
use identity_recovery::record_asset_character_origin;
pub(super) use identity_recovery::repair_legacy_character_identities;

pub(super) const MIGRATION_24: &str = r#"
CREATE TABLE IF NOT EXISTS illustration_project_state (
 project_id TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
 summarized_chapters INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS illustration_character_index_cache (
 project_id TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
 source_signature TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS illustration_characters (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 name TEXT NOT NULL, name_key TEXT NOT NULL, aliases_json TEXT NOT NULL,
 description TEXT NOT NULL, first_chapter_order INTEGER NOT NULL,
 revision INTEGER NOT NULL DEFAULT 1, user_edited INTEGER NOT NULL DEFAULT 0,
 UNIQUE(project_id,name_key));
CREATE TABLE IF NOT EXISTS illustration_character_occurrences (
 project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 character_id TEXT NOT NULL REFERENCES illustration_characters(id) ON DELETE CASCADE,
 chapter_id TEXT NOT NULL, summary_revision_id TEXT NOT NULL,
 chapter_order INTEGER NOT NULL, description TEXT NOT NULL,
 PRIMARY KEY(character_id,chapter_id));
CREATE TABLE IF NOT EXISTS illustration_scene_drafts (
 project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 scene_id TEXT NOT NULL, chapter_id TEXT NOT NULL, revision INTEGER NOT NULL,
 payload_json TEXT NOT NULL, PRIMARY KEY(project_id,scene_id));
CREATE TABLE IF NOT EXISTS illustration_scene_characters (
 project_id TEXT NOT NULL, scene_id TEXT NOT NULL, ordinal INTEGER NOT NULL,
 character_id TEXT NOT NULL REFERENCES illustration_characters(id) ON DELETE CASCADE,
 PRIMARY KEY(project_id,scene_id,character_id),
 FOREIGN KEY(project_id,scene_id) REFERENCES illustration_scene_drafts(project_id,scene_id) ON DELETE CASCADE);
CREATE TABLE IF NOT EXISTS image_prompt_drafts (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 draft_key TEXT NOT NULL, revision INTEGER NOT NULL, payload_json TEXT NOT NULL,
 UNIQUE(project_id,draft_key,revision));
CREATE TABLE IF NOT EXISTS image_assets (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 purpose TEXT NOT NULL, target_id TEXT, blob_hash TEXT NOT NULL REFERENCES blobs(hash),
 prompt_draft_id TEXT REFERENCES image_prompt_drafts(id) ON DELETE SET NULL,
 payload_json TEXT NOT NULL, created_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS image_assets_target ON image_assets(project_id,purpose,target_id);
CREATE TABLE IF NOT EXISTS image_asset_references (
 asset_id TEXT NOT NULL REFERENCES image_assets(id) ON DELETE CASCADE,
 ordinal INTEGER NOT NULL, reference_asset_id TEXT REFERENCES image_assets(id) ON DELETE SET NULL,
 blob_hash TEXT NOT NULL REFERENCES blobs(hash), PRIMARY KEY(asset_id,ordinal));
CREATE TABLE IF NOT EXISTS image_generation_jobs (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 request_id TEXT NOT NULL, request_hash TEXT NOT NULL, status TEXT NOT NULL,
 asset_id TEXT REFERENCES image_assets(id) ON DELETE SET NULL,
 payload_json TEXT NOT NULL, updated_at INTEGER NOT NULL,
 UNIQUE(project_id,request_id));
CREATE TRIGGER IF NOT EXISTS image_job_deleted_asset
 AFTER UPDATE OF asset_id ON image_generation_jobs
 WHEN NEW.asset_id IS NULL AND OLD.asset_id IS NOT NULL
 BEGIN
  UPDATE image_generation_jobs SET payload_json=json_set(payload_json,'$.assetId',NULL) WHERE id=NEW.id;
 END;
CREATE TABLE IF NOT EXISTS image_job_references (
 job_id TEXT NOT NULL REFERENCES image_generation_jobs(id) ON DELETE CASCADE,
 ordinal INTEGER NOT NULL, asset_id TEXT NOT NULL REFERENCES image_assets(id),
 blob_hash TEXT NOT NULL REFERENCES blobs(hash),
 PRIMARY KEY(job_id,ordinal));
CREATE TABLE IF NOT EXISTS project_cover_images (
 project_id TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
 asset_id TEXT NOT NULL REFERENCES image_assets(id),
 thumbnail_crop_json TEXT NOT NULL DEFAULT '{"x":0.5,"y":0.5,"scale":1}');
CREATE TABLE IF NOT EXISTS illustration_placements (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 scene_id TEXT NOT NULL, chapter_id TEXT NOT NULL,
 asset_id TEXT NOT NULL REFERENCES image_assets(id), ordinal INTEGER NOT NULL,
 payload_json TEXT NOT NULL, UNIQUE(project_id,scene_id,asset_id));
CREATE TABLE IF NOT EXISTS export_snapshot_images (
 snapshot_id TEXT NOT NULL REFERENCES export_snapshots(id) ON DELETE CASCADE,
 image_key TEXT NOT NULL, blob_hash TEXT NOT NULL REFERENCES blobs(hash),
 payload_json TEXT NOT NULL, PRIMARY KEY(snapshot_id,image_key));
-- Durable runtime state for one-click illustration generation. This is
-- additive runtime state and intentionally does not change the package schema
-- version used by older project exports.
CREATE TABLE IF NOT EXISTS illustration_batches (
 id TEXT PRIMARY KEY,
 project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 status TEXT NOT NULL,
 payload_json TEXT NOT NULL,
 updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS illustration_batches_project
 ON illustration_batches(project_id,updated_at DESC,id);
CREATE TABLE IF NOT EXISTS illustration_batch_scenes (
 id TEXT PRIMARY KEY,
 batch_id TEXT NOT NULL REFERENCES illustration_batches(id) ON DELETE CASCADE,
 project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 scene_id TEXT NOT NULL,
 status TEXT NOT NULL,
 payload_json TEXT NOT NULL,
 updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS illustration_batch_scenes_batch
 ON illustration_batch_scenes(batch_id,updated_at,id);
CREATE UNIQUE INDEX IF NOT EXISTS illustration_batch_active_scene
 ON illustration_batch_scenes(project_id,scene_id)
 WHERE status IN ('queued','prompting','generating','placing','unknown','placement_pending');
"#;

pub(super) const MIGRATION_25: &str = r#"
CREATE TABLE IF NOT EXISTS illustration_primary_portraits (
 project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 character_id TEXT PRIMARY KEY REFERENCES illustration_characters(id) ON DELETE CASCADE,
 asset_id TEXT REFERENCES image_assets(id));
"#;

pub(super) const MIGRATION_26: &str = r#"
CREATE TABLE IF NOT EXISTS illustration_character_redirects (
 project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 source_character_id TEXT PRIMARY KEY,
 canonical_character_id TEXT NOT NULL REFERENCES illustration_characters(id) ON DELETE CASCADE,
 source_name TEXT NOT NULL, source_aliases_json TEXT NOT NULL,
 source_description TEXT NOT NULL, merged_at INTEGER NOT NULL,
 CHECK(source_character_id <> canonical_character_id));
CREATE INDEX IF NOT EXISTS illustration_character_redirect_target
 ON illustration_character_redirects(project_id,canonical_character_id);
"#;

pub(super) const MIGRATION_27: &str = r#"
CREATE TABLE IF NOT EXISTS illustration_character_manual_merges (
 project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 source_character_id TEXT PRIMARY KEY, target_character_id TEXT NOT NULL,
 source_names_json TEXT NOT NULL, confirmed_at INTEGER NOT NULL,
 CHECK(source_character_id <> target_character_id));
CREATE TABLE IF NOT EXISTS illustration_asset_character_origins (
 project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 asset_id TEXT PRIMARY KEY REFERENCES image_assets(id) ON DELETE CASCADE,
 character_id TEXT NOT NULL, identity_name TEXT NOT NULL, evidence TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS illustration_identity_recovery (
 project_id TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
 recovery_version INTEGER NOT NULL, payload_json TEXT NOT NULL);
"#;

pub(super) const MIGRATION_28: &str = r#"
CREATE TABLE IF NOT EXISTS illustration_deleted_image_jobs (
 project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 job_id TEXT PRIMARY KEY REFERENCES image_generation_jobs(id) ON DELETE CASCADE,
 deleted_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS illustration_deleted_prompt_drafts (
 project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 draft_id TEXT PRIMARY KEY REFERENCES image_prompt_drafts(id) ON DELETE CASCADE,
 deleted_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS illustration_deleted_batches (
 project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 batch_id TEXT PRIMARY KEY,
 deleted_at INTEGER NOT NULL);
"#;

/// Backfill only unambiguous historical single portraits. A NULL row records an
/// explicit/no-default decision and must survive reads, restart, and sync.
pub(super) fn backfill_primary_portraits(
    connection: &rusqlite::Connection,
    project_id: Option<EntityId>,
) -> Result<(), StorageError> {
    connection.execute(
        "INSERT OR IGNORE INTO illustration_primary_portraits(project_id,character_id,asset_id)
         SELECT c.project_id,c.id,CASE WHEN COUNT(a.id)=1 THEN MIN(a.id) ELSE NULL END
         FROM illustration_characters c JOIN image_assets a
           ON a.project_id=c.project_id AND a.purpose='character' AND a.target_id=c.id
         WHERE (?1 IS NULL OR c.project_id=?1) GROUP BY c.id",
        [project_id.map(|id| id.to_string())],
    )?;
    Ok(())
}

fn record_first_portrait(
    connection: &rusqlite::Connection,
    asset: &ImageAsset,
) -> Result<(), StorageError> {
    if asset.purpose != "character" {
        return Ok(());
    }
    let target = asset
        .target_id
        .as_deref()
        .ok_or_else(|| invalid("Character portrait target is required"))?;
    let owned: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM illustration_characters WHERE id=?1 AND project_id=?2)",
        params![target, asset.project_id.to_string()],
        |row| row.get(0),
    )?;
    if !owned {
        return Err(invalid(
            "Character portrait must target a character in this project",
        ));
    }
    connection.execute(
        "INSERT OR IGNORE INTO illustration_primary_portraits(project_id,character_id,asset_id) VALUES(?1,?2,?3)",
        params![asset.project_id.to_string(), target, asset.id.to_string()],
    )?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct CharacterObservation {
    pub name: String,
    pub description: String,
    pub chapter_id: String,
    pub chapter_order: i64,
    pub summary_revision_id: EntityId,
}

fn observation_description(observation: &CharacterObservation) -> String {
    if !observation.description.trim().is_empty() {
        return observation.description.trim().to_owned();
    }
    // Some summaries place their entire first description in the name's
    // parentheses. Keep that description as prose, never as alias evidence.
    let raw = observation.name.trim();
    let open = raw.find(['（', '(']);
    let close = raw.rfind(['）', ')']);
    if let (Some(open), Some(close)) = (open, close) {
        if close > open {
            let start = open + raw[open..].chars().next().unwrap().len_utf8();
            let body = &raw[start..close];
            if body.contains(['，', ',', '。', '；', ';']) {
                return body.trim().to_owned();
            }
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use renovel_sync::SyncScope;
    use tempfile::TempDir;
    fn fixture() -> (TempDir, Storage, EntityId) {
        let dir = TempDir::new().unwrap();
        let storage = Storage::open(dir.path().join("book.db"), dir.path().join("blobs")).unwrap();
        let project = storage.create_project("Illustration fixture").unwrap();
        let source = storage.create_source(project.id).unwrap();
        storage
            .append_source_revision(source.id, 0, b"Source text", "UTF-8")
            .unwrap();
        (dir, storage, project.id)
    }
    fn asset(storage: &Storage, project: EntityId) -> ImageAsset {
        storage
            .store_image_asset(
                &ImageAssetRequest {
                    project_id: project,
                    purpose: "cover".into(),
                    target_id: None,
                    mime_type: "image/png".into(),
                    width: 1,
                    height: 1,
                    requested_size: Some("1536x1024".into()),
                    origin_style_group: None,
                    prompt_draft_id: None,
                    provenance: serde_json::json!({"origin":"test"}),
                },
                b"immutable image bytes",
            )
            .unwrap()
    }
    fn package(storage: &Storage, project: EntityId) -> super::super::SyncEntityRecord {
        storage
            .list_sync_entities(&[SyncScope::Projects])
            .unwrap()
            .into_iter()
            .find(|e| e.entity_id == project.to_string())
            .unwrap()
    }

    fn portrait_characters(storage: &Storage, project: EntityId) -> Vec<IllustrationCharacter> {
        storage
            .refresh_illustration_characters(
                project,
                &["Alpha", "Beta"].map(|name| CharacterObservation {
                    name: name.into(),
                    description: "Character".into(),
                    chapter_id: "chapter-0".into(),
                    chapter_order: 0,
                    summary_revision_id: EntityId::new_v4(),
                }),
                1,
            )
            .unwrap();
        storage.list_illustration_characters(project).unwrap()
    }
    fn portrait(storage: &Storage, project: EntityId, character: EntityId) -> ImageAsset {
        storage
            .store_image_asset(
                &ImageAssetRequest {
                    project_id: project,
                    purpose: "character".into(),
                    target_id: Some(character.to_string()),
                    mime_type: "image/png".into(),
                    width: 1,
                    height: 1,
                    requested_size: None,
                    origin_style_group: Some("japanese_anime".into()),
                    prompt_draft_id: None,
                    provenance: serde_json::json!({"origin":"test"}),
                },
                b"portrait bytes",
            )
            .unwrap()
    }
    fn primary(storage: &Storage, project: EntityId, character: EntityId) -> Option<EntityId> {
        storage
            .list_illustration_characters(project)
            .unwrap()
            .into_iter()
            .find(|c| c.id == character)
            .unwrap()
            .primary_portrait_asset_id
    }

    #[test]
    fn illustration_batches_round_trip_and_lock_active_scenes() {
        let (dir, storage, project) = fixture();
        let batch_id = EntityId::new_v4();
        let scene = IllustrationBatchScene {
            progress: IllustrationBatchProgress {
                id: EntityId::new_v4(),
                batch_id,
                project_id: project,
                status: "queued".to_owned(),
                prompt_attempts: 0,
                image_attempts: 0,
                prompt_task_id: None,
                image_job_id: None,
                prompt_draft_id: None,
                asset_id: None,
                error: None,
                created_at: 1,
                updated_at: 1,
            },
            scene_id: "scene-1".to_owned(),
            chapter_id: "chapter-1".to_owned(),
            chapter_order: 0,
            participant_character_ids: Vec::new(),
            reference_asset_ids: Vec::new(),
            placement_id: None,
        };
        let batch = IllustrationBatch {
            purpose: "scene".into(),
            request_id: None,
            request_hash: None,
            skipped: 0,
            character_items: Vec::new(),

            id: batch_id,
            project_id: project,
            config: IllustrationBatchConfig {
                style_ids: Vec::new(),
                skip_existing_portraits: false,
                mode: "text_to_image".to_owned(),
                style_id: Some("photorealistic".to_owned()),
                prompt_model_id: None,
                prompt_model_revision: None,
                prompt_template_id: None,
                prompt_template_snapshot: None,
                prompt_template_frozen: true,
                image_model_id: EntityId::new_v4(),
                image_model_revision: 1,
                image_model_config_hash: "hash".to_owned(),
                requested_size: "1024x1536".to_owned(),
                resolution: None,
                concurrency: 2,
                prompt_max_attempts: 2,
                image_max_attempts: 2,
            },
            status: "queued".to_owned(),
            total: 1,
            succeeded: 0,
            failed: 0,
            cancelled: 0,
            created_at: 1,
            updated_at: 1,
            cancel_requested: false,
            scenes: vec![scene.clone()],
        };
        storage.create_illustration_batch(&batch, &[scene]).unwrap();
        assert_eq!(
            storage
                .get_illustration_batch(batch_id)
                .unwrap()
                .scenes
                .len(),
            1
        );
        assert!(
            storage
                .illustration_batch_for_scene(project, "scene-1")
                .unwrap()
                .is_some()
        );
        drop(storage);
        let reopened = Storage::open(dir.path().join("book.db"), dir.path().join("blobs")).unwrap();
        assert_eq!(
            reopened.list_illustration_batches(project).unwrap()[0]
                .config
                .concurrency,
            2
        );
    }

    #[test]
    fn primary_portrait_deletion_clears_selection_and_preserves_explicit_clear_on_restart() {
        let (dir, storage, project) = fixture();
        let characters = portrait_characters(&storage, project);
        let hero = characters[0].id;
        let first = portrait(&storage, project, hero);
        let second = portrait(&storage, project, hero);
        let other = portrait(&storage, project, characters[1].id);
        assert_eq!(primary(&storage, project, hero), Some(first.id));
        assert!(
            storage
                .set_character_primary_portrait(project, hero, Some(other.id))
                .is_err()
        );
        let cover = asset(&storage, project);
        assert!(
            storage
                .set_character_primary_portrait(project, hero, Some(cover.id))
                .is_err()
        );
        storage.delete_image_asset(project, first.id).unwrap();
        assert_eq!(primary(&storage, project, hero), None);
        storage
            .set_character_primary_portrait(project, hero, Some(second.id))
            .unwrap();
        storage.delete_image_asset(project, first.id).unwrap();
        storage
            .set_character_primary_portrait(project, hero, None)
            .unwrap();
        storage.delete_image_asset(project, second.id).unwrap();
        let later = portrait(&storage, project, hero);
        assert_eq!(primary(&storage, project, hero), None);
        drop(storage);
        let reopened = Storage::open(dir.path().join("book.db"), dir.path().join("blobs")).unwrap();
        assert_eq!(primary(&reopened, project, hero), None);
        reopened.delete_image_asset(project, later.id).unwrap();
        // Project deletion clears restrictive primary references before assets.
        reopened.delete_project(project).unwrap();
    }

    #[test]
    fn schema_24_backfills_only_single_portraits_and_never_repeats_cleared_defaults() {
        let (dir, storage, project) = fixture();
        let characters = portrait_characters(&storage, project);
        let sole = portrait(&storage, project, characters[0].id);
        portrait(&storage, project, characters[1].id);
        portrait(&storage, project, characters[1].id);
        storage.lock().unwrap().execute_batch("DROP TABLE illustration_character_redirects; DROP TABLE illustration_primary_portraits; DELETE FROM schema_migrations WHERE version>=25;").unwrap();
        drop(storage);
        let migrated = Storage::open(dir.path().join("book.db"), dir.path().join("blobs")).unwrap();
        assert_eq!(migrated.schema_version().unwrap(), crate::SCHEMA_VERSION);
        assert_eq!(primary(&migrated, project, characters[0].id), Some(sole.id));
        assert_eq!(primary(&migrated, project, characters[1].id), None);
        migrated
            .set_character_primary_portrait(project, characters[0].id, None)
            .unwrap();
        drop(migrated);
        let reopened = Storage::open(dir.path().join("book.db"), dir.path().join("blobs")).unwrap();
        assert_eq!(primary(&reopened, project, characters[0].id), None);
    }

    #[test]
    fn primary_portraits_survive_backup_sync_and_reject_wrong_targets_or_older_overwrites() {
        let (dir, storage, project) = fixture();
        let characters = portrait_characters(&storage, project);
        let first = portrait(&storage, project, characters[0].id);
        let chosen = portrait(&storage, project, characters[0].id);
        let other = portrait(&storage, project, characters[1].id);
        storage
            .set_character_primary_portrait(project, characters[0].id, Some(chosen.id))
            .unwrap();
        storage
            .set_character_primary_portrait(project, characters[1].id, None)
            .unwrap();
        storage.backup_to(dir.path().join("backup")).unwrap();
        let restored = Storage::restore_from(
            dir.path().join("backup"),
            dir.path().join("restored.db"),
            dir.path().join("restored-blobs"),
        )
        .unwrap();
        assert_eq!(
            primary(&restored, project, characters[0].id),
            Some(chosen.id)
        );
        assert_eq!(primary(&restored, project, characters[1].id), None);
        assert_eq!(
            restored.read_blob(&chosen.blob_hash).unwrap(),
            storage.read_blob(&chosen.blob_hash).unwrap()
        );
        let entity = package(&storage, project);
        let targetdir = TempDir::new().unwrap();
        let target = Storage::open(
            targetdir.path().join("peer.db"),
            targetdir.path().join("blobs"),
        )
        .unwrap();
        target.import_sync_project_package(&entity).unwrap();
        assert_eq!(primary(&target, project, characters[0].id), Some(chosen.id));
        assert_eq!(primary(&target, project, characters[1].id), None);
        let mut tampered = entity.clone();
        let mut value: serde_json::Value =
            serde_json::from_str(entity.payload_json.as_ref().unwrap()).unwrap();
        for row in value["tables"]["illustration_primary_portraits"]
            .as_array_mut()
            .unwrap()
        {
            if row["character_id"] == characters[0].id.to_string() {
                row["asset_id"] = other.id.to_string().into();
            }
        }
        tampered.payload_json = Some(value.to_string());
        assert!(
            target
                .import_sync_project_package(&tampered)
                .unwrap_err()
                .to_string()
                .contains("SYNC_PRIMARY_PORTRAIT_TARGET")
        );
        assert_eq!(primary(&target, project, characters[0].id), Some(chosen.id));
        let mut old: serde_json::Value =
            serde_json::from_str(entity.payload_json.as_ref().unwrap()).unwrap();
        old["schemaVersion"] = 24.into();
        old["tables"]
            .as_object_mut()
            .unwrap()
            .remove("illustration_primary_portraits");
        old["tables"]
            .as_object_mut()
            .unwrap()
            .remove("illustration_character_redirects");
        for table in [
            "illustration_character_manual_merges",
            "illustration_asset_character_origins",
            "illustration_identity_recovery",
        ] {
            old["tables"].as_object_mut().unwrap().remove(table);
        }
        for table in [
            "illustration_deleted_image_jobs",
            "illustration_deleted_prompt_drafts",
        ] {
            old["tables"].as_object_mut().unwrap().remove(table);
        }
        tampered.payload_json = Some(old.to_string());
        assert!(
            target
                .import_sync_project_package(&tampered)
                .unwrap_err()
                .to_string()
                .contains("SYNC_PACKAGE_VERSION")
        );
        let legacy_dir = TempDir::new().unwrap();
        let legacy_target = Storage::open(
            legacy_dir.path().join("peer.db"),
            legacy_dir.path().join("blobs"),
        )
        .unwrap();
        legacy_target
            .import_sync_project_package(&tampered)
            .unwrap();
        assert_eq!(primary(&legacy_target, project, characters[0].id), None);
        assert_eq!(
            primary(&legacy_target, project, characters[1].id),
            Some(other.id)
        );
        assert!(legacy_target.get_image_asset(project, first.id).is_ok());
    }

    fn referenced_job(
        storage: &Storage,
        project: EntityId,
        reference: &ImageAsset,
    ) -> ImageGenerationJob {
        let request: ImageJobRequest = serde_json::from_value(serde_json::json!({
            "projectId":project,"purpose":"cover","mode":"image_to_image",
            "requestId":EntityId::new_v4(),"modelId":EntityId::new_v4(),
            "effectivePrompt":"Keep the mountain landscape",
            "referenceAssetIds":[reference.id],"unknownStyleConfirmed":true,
            "referenceBindings":[{"ordinal":1,"characterId":null,"assetId":reference.id,"blobHash":reference.blob_hash}]
        })).unwrap();
        let job = ImageGenerationJob {
            id: EntityId::new_v4(),
            project_id: project,
            request_id: request.request_id.clone(),
            request_hash: request.request_id.clone(),
            request,
            status: "queued".into(),
            error: None,
            asset_id: None,
            created_at: now(),
            updated_at: now(),
        };
        storage.create_image_job(&job).unwrap()
    }

    #[test]
    fn sync_overwrite_preserves_unknown_image_jobs_until_explicit_abandonment() {
        let (_dir, storage, project) = fixture();
        let incoming = package(&storage, project);
        let reference = asset(&storage, project);
        let job = referenced_job(&storage, project, &reference);
        storage
            .transition_image_job(job.id, &["queued"], "sent", None, None)
            .unwrap();
        let unknown = storage
            .transition_image_job(
                job.id,
                &["sent"],
                "unknown",
                Some("Connection interrupted"),
                None,
            )
            .unwrap();
        assert!(
            storage
                .import_sync_project_package(&incoming)
                .unwrap_err()
                .to_string()
                .contains("SYNC_PACKAGE_RUNNING_PROJECT")
        );
        assert_eq!(
            serde_json::to_value(storage.get_image_job(job.id).unwrap()).unwrap(),
            serde_json::to_value(&unknown).unwrap()
        );
        assert!(storage.delete_image_asset(project, reference.id).is_err());
        assert_eq!(
            storage.read_blob(&reference.blob_hash).unwrap(),
            b"immutable image bytes"
        );

        // Exporting the frozen unknown outcome remains supported; it never replays it.
        let exported = package(&storage, project);
        let value: serde_json::Value =
            serde_json::from_str(exported.payload_json.as_ref().unwrap()).unwrap();
        assert_eq!(
            value["tables"]["image_generation_jobs"][0]["status"],
            "unknown"
        );
        assert_eq!(
            value["tables"]["image_job_references"]
                .as_array()
                .unwrap()
                .len(),
            1
        );

        storage
            .transition_image_job(job.id, &["unknown"], "abandoned", None, None)
            .unwrap();
        storage.import_sync_project_package(&incoming).unwrap();
        assert!(storage.get_image_job(job.id).is_err());
        assert!(storage.get_image_asset(project, reference.id).is_err());
    }

    #[test]
    fn saved_original_survives_failed_binding_and_restart_without_duplicate_assets() {
        let (dir, storage, project) = fixture();
        let reference = asset(&storage, project);
        let job = referenced_job(&storage, project, &reference);
        storage.checkpoint_image_job(job.id, &serde_json::json!({"recovery":{
            "protocol":"jobs","operation":"edit","idempotencyKey":job.id,"jobId":"original-remote-job","state":"completed"
        }})).unwrap();
        storage
            .transition_image_job(job.id, &["queued"], "running", None, None)
            .unwrap();
        let bytes = b"retained original image bytes";
        storage.retain_image_job_result(job.id, bytes).unwrap();
        let request = ImageAssetRequest {
            project_id: project,
            purpose: "cover".into(),
            target_id: None,
            mime_type: "image/png".into(),
            width: 1,
            height: 1,
            requested_size: None,
            origin_style_group: None,
            prompt_draft_id: None,
            provenance: serde_json::json!({"operationId":job.id}),
        };
        storage.lock().unwrap().execute_batch("CREATE TEMP TRIGGER fail_asset_binding BEFORE INSERT ON image_assets BEGIN SELECT RAISE(ABORT,'simulated disk transaction failure'); END;").unwrap();
        assert!(storage.complete_image_job(job.id, &request, bytes).is_err());
        assert_eq!(
            storage.retained_image_job_result(job.id).unwrap().unwrap(),
            bytes
        );
        drop(storage);
        let reopened = Storage::open(dir.path().join("book.db"), dir.path().join("blobs")).unwrap();
        reopened.recover_image_jobs().unwrap();
        assert_eq!(reopened.get_image_job(job.id).unwrap().status, "running");
        let original = reopened.retained_image_job_result(job.id).unwrap().unwrap();
        let first = reopened
            .complete_image_job(job.id, &request, &original)
            .unwrap();
        let repeated = reopened
            .complete_image_job(job.id, &request, &original)
            .unwrap();
        assert_eq!(first.id, repeated.id);
        let count: i64 = reopened
            .lock()
            .unwrap()
            .query_row("SELECT count(*) FROM image_assets", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 2); // one reference and exactly one recovered asset
        reopened.clear_retained_image_job_result(job.id).unwrap();
        assert!(
            reopened
                .retained_image_job_result(job.id)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn old_schema_sync_packages_reject_primary_portrait_tables_before_import() {
        let (_dir, storage, project) = fixture();
        let characters = portrait_characters(&storage, project);
        portrait(&storage, project, characters[0].id);
        let mut entity = package(&storage, project);
        let baseline: serde_json::Value =
            serde_json::from_str(entity.payload_json.as_ref().unwrap()).unwrap();
        let targetdir = TempDir::new().unwrap();
        let target = Storage::open(
            targetdir.path().join("peer.db"),
            targetdir.path().join("blobs"),
        )
        .unwrap();
        for (package_version, schema_version) in [(1, 22), (2, 22), (3, 24)] {
            for table_is_empty in [false, true] {
                let mut value = baseline.clone();
                value["packageVersion"] = package_version.into();
                value["schemaVersion"] = schema_version.into();
                if table_is_empty {
                    value["tables"]["illustration_primary_portraits"] = serde_json::json!([]);
                }
                entity.payload_json = Some(value.to_string());
                assert!(
                    target
                        .import_sync_project_package(&entity)
                        .unwrap_err()
                        .to_string()
                        .contains("SYNC_PACKAGE_VERSION")
                );
                assert!(target.get_project(project).is_err());
            }
        }
    }

    #[test]
    fn restart_fails_unsent_images_but_retains_dispatched_outcomes_and_references() {
        let (directory, storage, project) = fixture();
        let queued_reference = asset(&storage, project);
        let sent_reference = asset(&storage, project);
        let running_reference = asset(&storage, project);
        let queued = referenced_job(&storage, project, &queued_reference);
        let sent = referenced_job(&storage, project, &sent_reference);
        let running = referenced_job(&storage, project, &running_reference);
        let terminal = referenced_job(&storage, project, &queued_reference);
        storage
            .transition_image_job(sent.id, &["queued"], "sent", None, None)
            .unwrap();
        storage
            .transition_image_job(running.id, &["queued"], "running", None, None)
            .unwrap();
        let terminal = storage
            .transition_image_job(
                terminal.id,
                &["queued"],
                "failed",
                Some("Earlier failure"),
                None,
            )
            .unwrap();
        drop(storage);

        let reopened = Storage::open(
            directory.path().join("book.db"),
            directory.path().join("blobs"),
        )
        .unwrap();
        assert_eq!(reopened.recover_image_jobs().unwrap(), 3);
        let recovered_queued = reopened.get_image_job(queued.id).unwrap();
        assert_eq!(recovered_queued.status, "failed");
        assert!(
            recovered_queued
                .error
                .as_deref()
                .unwrap()
                .contains("before this image request was sent")
        );
        assert!(
            recovered_queued
                .error
                .as_deref()
                .unwrap()
                .contains("manually")
        );
        for dispatched in [&sent, &running] {
            let recovered = reopened.get_image_job(dispatched.id).unwrap();
            assert_eq!(recovered.status, "unknown");
            assert!(
                recovered
                    .error
                    .as_deref()
                    .unwrap()
                    .contains("may have been sent")
            );
            assert!(recovered.asset_id.is_none());
        }
        assert_eq!(
            serde_json::to_value(reopened.get_image_job(terminal.id).unwrap()).unwrap(),
            serde_json::to_value(terminal).unwrap()
        );
        assert_eq!(reopened.list_image_jobs(project).unwrap().len(), 4);
        assert_eq!(reopened.list_image_assets(project).unwrap().len(), 3);
        reopened
            .delete_image_asset(project, queued_reference.id)
            .unwrap();
        assert!(
            reopened
                .delete_image_asset(project, sent_reference.id)
                .unwrap_err()
                .to_string()
                .contains("ILLUSTRATION_ASSET_IN_USE")
        );
        assert!(
            reopened
                .delete_image_asset(project, running_reference.id)
                .unwrap_err()
                .to_string()
                .contains("ILLUSTRATION_ASSET_IN_USE")
        );
        // A lost response cannot turn the old request ID into another generation.
        let replay = reopened.create_image_job(&queued).unwrap();
        assert_eq!(replay.id, queued.id);
        assert_eq!(replay.status, "failed");
        assert_eq!(reopened.recover_image_jobs().unwrap(), 0);
    }

    #[test]
    fn image_package_roundtrip_keeps_cover_crop_characters_and_blobs() {
        let (_dir, storage, project) = fixture();
        let image = asset(&storage, project);
        storage.set_image_cover(project, Some(image.id)).unwrap();
        storage
            .set_image_cover_crop(project, &serde_json::json!({"x":0.2,"y":0.7,"scale":1.5}))
            .unwrap();
        storage
            .refresh_illustration_characters(
                project,
                &[CharacterObservation {
                    name: "Hero".into(),
                    description: "Traveler".into(),
                    chapter_id: "chapter-0".into(),
                    chapter_order: 0,
                    summary_revision_id: EntityId::new_v4(),
                }],
                1,
            )
            .unwrap();
        let entity = package(&storage, project);
        let value: serde_json::Value =
            serde_json::from_str(entity.payload_json.as_ref().unwrap()).unwrap();
        assert_eq!(value["packageVersion"], 3);
        assert_eq!(value["schemaVersion"], 30);
        assert!(value["blobs"].get(&image.blob_hash).is_some());
        let targetdir = TempDir::new().unwrap();
        let target = Storage::open(
            targetdir.path().join("peer.db"),
            targetdir.path().join("blobs"),
        )
        .unwrap();
        target.apply_sync_entity(&entity).unwrap();
        assert_eq!(target.image_cover(project).unwrap().unwrap().id, image.id);
        assert_eq!(target.image_cover_crop(project).unwrap()["scale"], 1.5);
        assert_eq!(
            target.list_illustration_characters(project).unwrap()[0].appearance_probability,
            1.0
        );
        assert_eq!(
            target.read_blob(&image.blob_hash).unwrap(),
            b"immutable image bytes"
        );
        target.verify_blob_integrity().unwrap();
    }
    #[test]
    fn legacy_package_cannot_erase_new_illustration_data() {
        let (_dir, storage, project) = fixture();
        let mut entity = package(&storage, project);
        let mut value: serde_json::Value =
            serde_json::from_str(entity.payload_json.as_ref().unwrap()).unwrap();
        value["packageVersion"] = 2.into();
        value["schemaVersion"] = 22.into();
        value["tables"].as_object_mut().unwrap().retain(|name, _| {
            !name.starts_with("image_")
                && !name.starts_with("illustration_")
                && name != "project_cover_images"
                && name != "export_snapshot_images"
        });
        entity.payload_json = Some(value.to_string());
        let targetdir = TempDir::new().unwrap();
        let target = Storage::open(
            targetdir.path().join("peer.db"),
            targetdir.path().join("blobs"),
        )
        .unwrap();
        target.import_sync_project_package(&entity).unwrap();
        let image = asset(&target, project);
        assert!(
            target
                .import_sync_project_package(&entity)
                .unwrap_err()
                .to_string()
                .contains("SYNC_PACKAGE_VERSION")
        );
        assert_eq!(
            target.get_image_asset(project, image.id).unwrap().blob_hash,
            image.blob_hash
        );
    }
    #[test]
    fn malformed_image_payload_and_missing_blob_roll_back_project_import() {
        let (_dir, storage, project) = fixture();
        let image = asset(&storage, project);
        let entity = package(&storage, project);
        let targetdir = TempDir::new().unwrap();
        let target = Storage::open(
            targetdir.path().join("peer.db"),
            targetdir.path().join("blobs"),
        )
        .unwrap();
        target.import_sync_project_package(&entity).unwrap();
        let mut corrupt = entity.clone();
        let mut value: serde_json::Value =
            serde_json::from_str(entity.payload_json.as_ref().unwrap()).unwrap();
        let payload = &mut value["tables"]["image_assets"][0]["payload_json"];
        let mut asset_payload: serde_json::Value =
            serde_json::from_str(payload.as_str().unwrap()).unwrap();
        asset_payload["projectId"] = EntityId::new_v4().to_string().into();
        *payload = asset_payload.to_string().into();
        corrupt.payload_json = Some(value.to_string());
        assert!(
            target
                .import_sync_project_package(&corrupt)
                .unwrap_err()
                .to_string()
                .contains("SYNC_IMAGE_PAYLOAD")
        );
        assert!(target.get_image_asset(project, image.id).is_ok());
        let mut value: serde_json::Value =
            serde_json::from_str(entity.payload_json.as_ref().unwrap()).unwrap();
        value["blobs"]
            .as_object_mut()
            .unwrap()
            .remove(&image.blob_hash);
        corrupt.payload_json = Some(value.to_string());
        assert!(
            target
                .import_sync_project_package(&corrupt)
                .unwrap_err()
                .to_string()
                .contains("SYNC_PACKAGE_BLOB_REFERENCE")
        );
        assert!(target.get_image_asset(project, image.id).is_ok());
    }
    #[test]
    fn backup_restore_and_project_deletion_preserve_then_release_images() {
        let (dir, storage, project) = fixture();
        let image = asset(&storage, project);
        storage.set_image_cover(project, Some(image.id)).unwrap();
        let backup = dir.path().join("backup");
        storage.backup_to(&backup).unwrap();
        let restored = Storage::restore_from(
            &backup,
            dir.path().join("restored.db"),
            dir.path().join("restored-blobs"),
        )
        .unwrap();
        assert_eq!(restored.schema_version().unwrap(), crate::SCHEMA_VERSION);
        assert_eq!(restored.image_cover(project).unwrap().unwrap().id, image.id);
        assert_eq!(
            restored.read_blob(&image.blob_hash).unwrap(),
            b"immutable image bytes"
        );
        restored.delete_project(project).unwrap();
        assert!(restored.collect_pending_project_blobs(32).unwrap() > 0);
        assert!(restored.read_blob(&image.blob_hash).is_err());
        assert!(storage.read_blob(&image.blob_hash).is_ok());
    }
    #[test]
    fn concurrent_character_refreshes_keep_one_stable_identity() {
        let (directory, storage, project) = fixture();
        let observation = CharacterObservation {
            name: "Hero".into(),
            description: "Traveler".into(),
            chapter_id: "chapter-0".into(),
            chapter_order: 0,
            summary_revision_id: EntityId::new_v4(),
        };
        let mut workers = Vec::new();
        for _ in 0..4 {
            let db = directory.path().join("book.db");
            let blobs = directory.path().join("blobs");
            let observation = observation.clone();
            workers.push(std::thread::spawn(move || {
                let storage = Storage::open(db, blobs).unwrap();
                storage
                    .refresh_illustration_characters(project, &[observation], 1)
                    .unwrap();
                storage.list_illustration_characters(project).unwrap()[0].id
            }));
        }
        let ids = workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect::<Vec<_>>();
        assert!(ids.iter().all(|id| *id == ids[0]));
        assert_eq!(
            storage.list_illustration_characters(project).unwrap().len(),
            1
        );
    }
    #[test]
    fn schema_22_source_data_survives_additive_illustration_migration() {
        let (dir, storage, project) = fixture();
        let source = storage.get_source_for_project(project).unwrap();
        let revision = storage.get_source_revision(source.id, 1).unwrap();
        {
            let connection = storage.lock().unwrap();
            connection
                .execute_batch(
                    "DROP TABLE illustration_character_redirects;
                 DROP TABLE illustration_primary_portraits;
                 DROP TABLE export_snapshot_images;
                 DROP TABLE illustration_placements;
                 DROP TABLE project_cover_images;
                 DROP TABLE image_job_references;
                 DROP TABLE image_generation_jobs;
                 DROP TABLE image_asset_references;
                 DROP TABLE image_assets;
                 DROP TABLE illustration_prompt_tasks;
                 DROP TABLE image_prompt_drafts;
                 DROP TABLE illustration_scene_characters;
                 DROP TABLE illustration_scene_drafts;
                 DROP TABLE illustration_character_occurrences;
                 DROP TABLE illustration_characters;
                 DROP TABLE illustration_character_index_cache;
                 DROP TABLE illustration_project_state;
                 DELETE FROM schema_migrations WHERE version > 22;",
                )
                .unwrap();
        }
        drop(storage);
        let migrated = Storage::open(dir.path().join("book.db"), dir.path().join("blobs")).unwrap();
        assert_eq!(migrated.schema_version().unwrap(), crate::SCHEMA_VERSION);
        assert_eq!(
            migrated
                .get_source_revision(source.id, 1)
                .unwrap()
                .working_blob_hash,
            revision.working_blob_hash
        );
        assert_eq!(
            migrated.read_source_revision_text(source.id, 1).unwrap(),
            "Source text"
        );
        assert!(migrated.image_cover(project).unwrap().is_none());
        assert!(
            migrated
                .list_illustration_characters(project)
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn prompt_tasks_sync_only_terminal_state_and_keep_project_ownership() {
        let (_dir, storage, project) = fixture();
        let input: IllustrationInput = serde_json::from_value(serde_json::json!({
            "projectId":project,"purpose":"cover","mode":"text_to_image","styleId":"japanese_anime"
        }))
        .unwrap();
        let task = storage
            .begin_illustration_prompt_task(project, "sync-prompt", "intent-hash", &input)
            .unwrap();
        assert!(
            storage
                .export_sync_project_package(project, false, false)
                .unwrap_err()
                .to_string()
                .contains("SYNC_PACKAGE_RUNNING_PROJECT")
        );
        storage
            .finish_illustration_prompt_task(
                task.id,
                "failed",
                None,
                Some("provider_unavailable"),
                Some("Temporary test failure"),
            )
            .unwrap();
        let entity = package(&storage, project);
        let dir = TempDir::new().unwrap();
        let peer = Storage::open(dir.path().join("peer.db"), dir.path().join("blobs")).unwrap();
        peer.apply_sync_entity(&entity).unwrap();
        assert_eq!(
            peer.get_illustration_prompt_task(task.id).unwrap().status,
            "failed"
        );
        let mut value: serde_json::Value =
            serde_json::from_str(entity.payload_json.as_ref().unwrap()).unwrap();
        value["tables"]["illustration_prompt_tasks"][0]["project_id"] =
            EntityId::new_v4().to_string().into();
        let mut corrupt = entity.clone();
        corrupt.payload_json = Some(value.to_string());
        assert!(
            peer.import_sync_project_package(&corrupt)
                .unwrap_err()
                .to_string()
                .contains("SYNC_IMAGE_PROJECT")
        );
        assert_eq!(
            peer.get_illustration_prompt_task(task.id)
                .unwrap()
                .project_id,
            project
        );
    }
}

fn invalid(message: impl Into<String>) -> StorageError {
    StorageError::InvalidPipelineConfig(message.into())
}
fn encode(value: &impl Serialize) -> Result<String, StorageError> {
    serde_json::to_string(value).map_err(|e| StorageError::Io(io::Error::other(e)))
}
fn decode<T: DeserializeOwned>(value: &str) -> Result<T, StorageError> {
    serde_json::from_str(value).map_err(|e| StorageError::Io(io::Error::other(e)))
}
fn missing(entity: &'static str, id: impl ToString) -> StorageError {
    StorageError::NotFound {
        entity,
        id: id.to_string(),
    }
}

/// Only immutable revision identifiers and current pointers participate. Neither
/// chapter text nor potentially large summary JSON is read on a cache hit.
fn character_source_signature(
    connection: &rusqlite::Connection,
    project_id: EntityId,
) -> Result<String, StorageError> {
    let mut statement = connection.prepare(
        "SELECT s.id,s.current_revision,s.current_split_revision,COALESCE(sr.working_blob_hash,''),COALESCE(sp.node_blob_hash,''),COALESCE(r.id,''),COALESCE(r.source_hash,''),COALESCE(c.id,''),COALESCE(c.chapter_id,''),COALESCE(c.source_hash,''),COALESCE(c.current_revision_id,''),COALESCE(v.source_hash,''),COALESCE(v.summary_status,'')
         FROM sources s
         LEFT JOIN source_revisions sr ON sr.source_id=s.id AND sr.revision=s.current_revision
         LEFT JOIN split_revisions sp ON sp.source_id=s.id AND sp.revision=s.current_split_revision
         LEFT JOIN summary_runs r ON r.project_id=s.project_id AND r.source_id=s.id AND r.source_revision=s.current_revision AND r.split_revision=s.current_split_revision
         LEFT JOIN summary_chapters c ON c.run_id=r.id
         LEFT JOIN summary_revisions v ON v.id=c.current_revision_id
         WHERE s.project_id=?1 ORDER BY s.id,r.id,c.id",
    )?;
    let rows = statement
        .query_map([project_id.to_string()], |row| {
            let mut values = vec![row.get::<_, String>(0)?];
            values.push(row.get::<_, i64>(1)?.to_string());
            values.push(row.get::<_, i64>(2)?.to_string());
            for index in 3..13 {
                values.push(row.get::<_, String>(index)?);
            }
            Ok(values)
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(super::sync_sha256_hex(
        encode(&("character-identities-v3-conservative", rows))?.as_bytes(),
    ))
}

impl Storage {
    pub fn canonical_illustration_character_id(
        &self,
        project_id: EntityId,
        id: EntityId,
    ) -> Result<EntityId, StorageError> {
        let connection = self.read_lock()?;
        canonical_character_id(&connection, project_id, id)
    }

    pub fn illustration_character_redirects(
        &self,
        project_id: EntityId,
    ) -> Result<HashMap<EntityId, EntityId>, StorageError> {
        let connection = self.read_lock()?;
        let mut statement=connection.prepare("SELECT source_character_id,canonical_character_id FROM illustration_character_redirects WHERE project_id=?1")?;
        let rows = statement
            .query_map([project_id.to_string()], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter()
            .map(|(from, to)| Ok((parse_id(&from)?, parse_id(&to)?)))
            .collect()
    }

    pub fn illustration_source(&self, project_id: EntityId) -> Result<Source, StorageError> {
        let connection = self.read_lock()?;
        let id: String = connection
            .query_row(
                "SELECT id FROM sources WHERE project_id=?1 ORDER BY id LIMIT 1",
                [project_id.to_string()],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| missing("project source", project_id))?;
        drop(connection);
        self.get_source(parse_id(&id)?)
    }

    pub fn refresh_illustration_characters(
        &self,
        project_id: EntityId,
        observations: &[CharacterObservation],
        summarized_chapters: usize,
    ) -> Result<(), StorageError> {
        self.refresh_illustration_character_index(
            project_id,
            observations,
            summarized_chapters,
            None,
        )
    }

    pub fn illustration_character_source_signature(
        &self,
        project_id: EntityId,
    ) -> Result<String, StorageError> {
        let connection = self.read_lock()?;
        character_source_signature(&connection, project_id)
    }

    pub fn illustration_character_index_signature(
        &self,
        project_id: EntityId,
    ) -> Result<Option<String>, StorageError> {
        Ok(self.read_lock()?.query_row(
            "SELECT source_signature FROM illustration_character_index_cache WHERE project_id=?1",
            [project_id.to_string()], |row| row.get(0),
        ).optional()?)
    }

    pub fn refresh_illustration_character_index(
        &self,
        project_id: EntityId,
        observations: &[CharacterObservation],
        summarized_chapters: usize,
        expected_source_signature: Option<&str>,
    ) -> Result<(), StorageError> {
        let mut connection = self.lock()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if let Some(expected) = expected_source_signature {
            if character_source_signature(&transaction, project_id)? != expected {
                return Err(invalid(
                    "ILLUSTRATION_CONFLICT: summaries changed while updating the character index",
                ));
            }
        }
        let identities = reconcile_character_identities(&transaction, project_id, observations)?;
        transaction.execute("INSERT INTO illustration_project_state(project_id,summarized_chapters) VALUES(?1,?2) ON CONFLICT(project_id) DO UPDATE SET summarized_chapters=excluded.summarized_chapters",params![project_id.to_string(),summarized_chapters as i64])?;
        transaction.execute(
            "DELETE FROM illustration_character_occurrences WHERE project_id=?1",
            [project_id.to_string()],
        )?;
        for observation in observations {
            let key = normalize_character_name(&observation.name);
            let Some(id) = identities.get(&key) else {
                continue;
            };
            transaction.execute("INSERT OR IGNORE INTO illustration_character_occurrences(project_id,character_id,chapter_id,summary_revision_id,chapter_order,description) VALUES(?1,?2,?3,?4,?5,?6)",params![project_id.to_string(),id.to_string(),observation.chapter_id,observation.summary_revision_id.to_string(),observation.chapter_order,observation_description(observation)])?;
        }
        match expected_source_signature {
            Some(signature) => {
                transaction.execute("INSERT INTO illustration_character_index_cache(project_id,source_signature) VALUES(?1,?2) ON CONFLICT(project_id) DO UPDATE SET source_signature=excluded.source_signature",params![project_id.to_string(),signature])?;
            }
            None => {
                transaction.execute(
                    "DELETE FROM illustration_character_index_cache WHERE project_id=?1",
                    [project_id.to_string()],
                )?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn list_illustration_characters(
        &self,
        project_id: EntityId,
    ) -> Result<Vec<IllustrationCharacter>, StorageError> {
        let connection = self.read_lock()?;
        let mut statement=connection.prepare("SELECT c.id,c.name,c.aliases_json,c.description,c.first_chapter_order,c.revision,COUNT(o.chapter_id),COALESCE(s.summarized_chapters,0),p.asset_id FROM illustration_characters c LEFT JOIN illustration_character_occurrences o ON o.character_id=c.id LEFT JOIN illustration_project_state s ON s.project_id=c.project_id LEFT JOIN illustration_primary_portraits p ON p.character_id=c.id AND p.project_id=c.project_id WHERE c.project_id=?1 GROUP BY c.id ORDER BY COUNT(o.chapter_id) DESC,c.first_chapter_order,c.id")?;
        let rows = statement.query_map([project_id.to_string()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, Option<String>>(8)?,
            ))
        })?;
        rows.map(|r| {
            let (
                id,
                name,
                aliases,
                description,
                first_chapter_order,
                revision,
                count,
                total,
                primary,
            ) = r?;
            Ok(IllustrationCharacter {
                id: parse_id(&id)?,
                project_id,
                name,
                aliases: decode(&aliases)?,
                description,
                first_chapter_order,
                revision,
                primary_portrait_asset_id: primary.as_deref().map(parse_id).transpose()?,
                appearance_chapters: count as usize,
                summarized_chapters: total as usize,
                appearance_probability: if total > 0 {
                    count as f64 / total as f64
                } else {
                    0.0
                },
            })
        })
        .collect()
    }

    pub fn set_character_primary_portrait(
        &self,
        project_id: EntityId,
        character_id: EntityId,
        asset_id: Option<EntityId>,
    ) -> Result<(), StorageError> {
        let mut connection = self.lock()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let character_id = canonical_character_id(&transaction, project_id, character_id)?;
        let exists: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM illustration_characters WHERE id=?1 AND project_id=?2)",
            params![character_id.to_string(), project_id.to_string()],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(missing("character", character_id));
        }
        if let Some(id) = asset_id {
            let owned: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM image_assets WHERE id=?1 AND project_id=?2 AND purpose='character' AND target_id=?3)",
                params![id.to_string(),project_id.to_string(),character_id.to_string()], |row| row.get(0),
            )?;
            if !owned {
                return Err(invalid(
                    "Primary portrait must belong to this project and character",
                ));
            }
        }
        transaction.execute(
            "INSERT INTO illustration_primary_portraits(project_id,character_id,asset_id) VALUES(?1,?2,?3) ON CONFLICT(character_id) DO UPDATE SET asset_id=excluded.asset_id",
            params![project_id.to_string(), character_id.to_string(), asset_id.map(|id| id.to_string())],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub fn update_illustration_character(
        &self,
        project_id: EntityId,
        id: EntityId,
        request: &CharacterUpdate,
    ) -> Result<(), StorageError> {
        if !request.merge_character_ids.is_empty() {
            return Err(invalid(
                "ILLUSTRATION_CONFLICT: 请使用角色合并操作，确认双方当前版本与更高出现概率的目标",
            ));
        }
        let characters = self.list_illustration_characters(project_id)?;
        let current = characters
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| missing("character", id))?;
        if current.revision != request.expected_revision {
            return Err(invalid("ILLUSTRATION_CONFLICT: character revision changed"));
        }
        let mut aliases = request.aliases.clone();
        if current.name != request.name {
            aliases.push(current.name.clone());
        }
        for merge_id in &request.merge_character_ids {
            if *merge_id == id {
                return Err(invalid("cannot merge a character into itself"));
            }
            let merged = characters
                .iter()
                .find(|c| c.id == *merge_id)
                .ok_or_else(|| missing("character", merge_id))?;
            aliases.push(merged.name.clone());
            aliases.extend(merged.aliases.clone());
        }
        aliases.sort();
        aliases.dedup();
        let mut connection = self.lock()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let other_identities = {
            let mut statement = transaction.prepare(
                "SELECT id,name,aliases_json FROM illustration_characters WHERE project_id=?1",
            )?;
            statement
                .query_map([project_id.to_string()], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?
        };
        let requested = std::iter::once(request.name.as_str())
            .chain(aliases.iter().map(String::as_str))
            .map(normalize_character_name)
            .collect::<std::collections::HashSet<_>>();
        for (other_id, name, other_aliases) in other_identities {
            let other_id = parse_id(&other_id)?;
            if other_id == id || request.merge_character_ids.contains(&other_id) {
                continue;
            }
            if std::iter::once(name)
                .chain(decode::<Vec<String>>(&other_aliases)?.into_iter())
                .any(|name| requested.contains(&normalize_character_name(&name)))
            {
                return Err(invalid(
                    "ILLUSTRATION_CONFLICT: character alias is already assigned",
                ));
            }
        }
        for merge_id in &request.merge_character_ids {
            identity_recovery::record_manual_merge(&transaction, project_id, *merge_id, id)?;
            merge_character_identity(&transaction, project_id, id, *merge_id)?;
        }
        let changed=transaction.execute("UPDATE illustration_characters SET name=?1,name_key=?2,aliases_json=?3,description=?4,revision=revision+1,user_edited=1 WHERE id=?5 AND project_id=?6 AND revision=?7",params![request.name.trim(),normalize_character_name(&request.name),encode(&aliases)?,request.description,id.to_string(),project_id.to_string(),request.expected_revision])?;
        if changed != 1 {
            return Err(invalid("ILLUSTRATION_CONFLICT: character revision changed"));
        }
        transaction.execute(
            "DELETE FROM illustration_character_index_cache WHERE project_id=?1",
            [project_id.to_string()],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub fn illustration_scene_draft(
        &self,
        project_id: EntityId,
        scene_id: &str,
    ) -> Result<Option<IllustrationSceneDraft>, StorageError> {
        let connection = self.read_lock()?;
        let payload:Option<String>=connection.query_row("SELECT payload_json FROM illustration_scene_drafts WHERE project_id=?1 AND scene_id=?2",params![project_id.to_string(),scene_id],|r|r.get(0)).optional()?;
        payload.map(|p| decode(&p)).transpose()
    }
    pub fn save_illustration_scene_draft(
        &self,
        draft: &IllustrationSceneDraft,
        expected_revision: i64,
    ) -> Result<(), StorageError> {
        let mut connection = self.lock()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let current:i64=transaction.query_row("SELECT revision FROM illustration_scene_drafts WHERE project_id=?1 AND scene_id=?2",params![draft.project_id.to_string(),draft.scene_id],|r|r.get(0)).optional()?.unwrap_or(0);
        if current != expected_revision {
            return Err(invalid("ILLUSTRATION_CONFLICT: scene draft changed"));
        }
        transaction.execute("INSERT INTO illustration_scene_drafts(project_id,scene_id,chapter_id,revision,payload_json) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(project_id,scene_id) DO UPDATE SET chapter_id=excluded.chapter_id,revision=excluded.revision,payload_json=excluded.payload_json",params![draft.project_id.to_string(),draft.scene_id,draft.source.chapter_id,draft.revision,encode(draft)?])?;
        transaction.execute(
            "DELETE FROM illustration_scene_characters WHERE project_id=?1 AND scene_id=?2",
            params![draft.project_id.to_string(), draft.scene_id],
        )?;
        for (index, id) in draft.character_ids.iter().enumerate() {
            transaction.execute(
                "INSERT INTO illustration_scene_characters VALUES(?1,?2,?3,?4)",
                params![
                    draft.project_id.to_string(),
                    draft.scene_id,
                    index as i64,
                    id.to_string()
                ],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn append_image_prompt_draft(
        &self,
        draft: &ImagePromptDraft,
        expected_revision: i64,
    ) -> Result<(), StorageError> {
        let mut connection = self.lock()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let current:i64=transaction.query_row("SELECT COALESCE(MAX(revision),0) FROM image_prompt_drafts WHERE project_id=?1 AND draft_key=?2",params![draft.project_id.to_string(),draft.draft_key],|r|r.get(0))?;
        let previous: Option<String> = transaction.query_row("SELECT id FROM image_prompt_drafts WHERE project_id=?1 AND draft_key=?2 AND revision=?3",params![draft.project_id.to_string(),draft.draft_key,current],|row|row.get(0)).optional()?;
        if let Some(id) = previous {
            require_prompt_draft_visible(&transaction, draft.project_id, parse_id(&id)?)?;
        }
        if current != expected_revision {
            return Err(invalid("ILLUSTRATION_CONFLICT: prompt draft changed"));
        }
        transaction.execute(
            "INSERT INTO image_prompt_drafts VALUES(?1,?2,?3,?4,?5)",
            params![
                draft.id.to_string(),
                draft.project_id.to_string(),
                draft.draft_key,
                draft.revision,
                encode(draft)?
            ],
        )?;
        transaction.commit()?;
        Ok(())
    }
    pub fn get_image_prompt_draft(&self, id: EntityId) -> Result<ImagePromptDraft, StorageError> {
        let connection = self.read_lock()?;
        let payload: String = connection
            .query_row(
                "SELECT payload_json FROM image_prompt_drafts WHERE id=?1",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| missing("image prompt draft", id))?;
        decode(&payload)
    }
    pub fn list_image_prompt_drafts(
        &self,
        project_id: EntityId,
    ) -> Result<Vec<ImagePromptDraft>, StorageError> {
        self.illustration_payloads("SELECT payload_json FROM image_prompt_drafts WHERE project_id=?1 ORDER BY revision DESC,id",project_id)
    }

    pub fn store_image_asset(
        &self,
        request: &ImageAssetRequest,
        bytes: &[u8],
    ) -> Result<ImageAsset, StorageError> {
        let mut published_hash = None;
        let result = (|| -> Result<ImageAsset, StorageError> {
            let mut connection = self.lock()?;
            let transaction =
                connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let target_id = canonical_asset_target(&transaction, request)?;
            // The SQLite write lock also excludes GC through another Storage
            // connection until the published bytes acquire their asset reference.
            let blob = self.blobs.publish(bytes)?;
            published_hash = Some(blob.hash.clone());
            #[cfg(test)]
            concurrency_tests::notify(&blob.hash, concurrency_tests::HookPoint::AfterImagePublish);
            transaction.execute(
                "INSERT OR IGNORE INTO blobs(hash,byte_len,created_at) VALUES(?1,?2,?3)",
                params![blob.hash, blob.byte_len, now()],
            )?;
            let asset = ImageAsset {
                id: uuid::Uuid::new_v4(),
                project_id: request.project_id,
                purpose: request.purpose.clone(),
                target_id,
                blob_hash: blob.hash,
                mime_type: request.mime_type.clone(),
                width: request.width,
                height: request.height,
                requested_size: request.requested_size.clone(),
                byte_len: bytes.len(),
                origin_style_group: request.origin_style_group.clone(),
                prompt_draft_id: request.prompt_draft_id,
                provenance: request.provenance.clone(),
                created_at: now(),
            };
            transaction.execute(
                "INSERT INTO image_assets VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                params![
                    asset.id.to_string(),
                    asset.project_id.to_string(),
                    asset.purpose,
                    asset.target_id,
                    asset.blob_hash,
                    asset.prompt_draft_id.map(|v| v.to_string()),
                    encode(&asset)?,
                    asset.created_at
                ],
            )?;
            record_first_portrait(&transaction, &asset)?;
            record_asset_character_origin(
                &transaction,
                &asset,
                request.target_id.as_deref(),
                "asset_submission",
            )?;
            transaction.commit()?;
            Ok(asset)
        })();
        if result.is_err()
            && let Some(hash) = published_hash
        {
            self.cleanup_unreferenced_blob(&hash);
        }
        result
    }
    pub fn get_image_asset(
        &self,
        project_id: EntityId,
        id: EntityId,
    ) -> Result<ImageAsset, StorageError> {
        let connection = self.read_lock()?;
        let payload: String = connection
            .query_row(
                "SELECT payload_json FROM image_assets WHERE project_id=?1 AND id=?2",
                params![project_id.to_string(), id.to_string()],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| missing("image asset", id))?;
        decode(&payload)
    }
    pub fn list_image_assets(&self, project_id: EntityId) -> Result<Vec<ImageAsset>, StorageError> {
        self.illustration_payloads(
            "SELECT payload_json FROM image_assets WHERE project_id=?1 ORDER BY created_at DESC,id",
            project_id,
        )
    }
    pub fn delete_image_asset(
        &self,
        project_id: EntityId,
        id: EntityId,
    ) -> Result<(), StorageError> {
        let mut connection = self.lock()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let asset: Option<(String, String, String, Option<String>)> = transaction
            .query_row(
                "SELECT project_id,blob_hash,purpose,target_id FROM image_assets WHERE id=?1",
                [id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let Some((owner, blob_hash, purpose, target_id)) = asset else {
            let project_exists: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
                [project_id.to_string()],
                |row| row.get(0),
            )?;
            return if project_exists {
                Ok(())
            } else {
                Err(missing("project", project_id))
            };
        };
        if owner != project_id.to_string() {
            return Err(missing("image asset", id));
        }
        if purpose == "video_first_frame" && transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM video_jobs WHERE id=?1 AND frame_blob_hash IS NULL AND status IN ('queued','generating_frame','frame_unknown'))",
            [target_id], |row| row.get::<_, bool>(0),
        )? {
            return Err(invalid("ILLUSTRATION_ASSET_IN_USE: 首帧正在保存到视频任务，请稍后删除。"));
        }
        // Validate every blocker before changing current uses. Unknown image
        // outcomes keep their references until explicitly abandoned.
        let pending:bool=transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM image_job_references WHERE asset_id=?1)
             OR EXISTS(SELECT 1 FROM illustration_prompt_tasks t,json_each(t.payload_json,'$.input.referenceAssetIds') r
                WHERE t.status IN ('queued','running') AND r.value=?1)
             OR EXISTS(SELECT 1 FROM illustration_prompt_tasks t,json_each(t.payload_json,'$.context.references') r
                WHERE t.status IN ('queued','running') AND json_extract(r.value,'$.assetId')=?1)",
            [id.to_string()],|row|row.get(0))?;
        if pending {
            return Err(invalid(
                "ILLUSTRATION_ASSET_IN_USE: 此图片仍被进行中或结果未确认的生成任务引用，请先结束任务；结果未知时请先明确放弃。",
            ));
        }
        let foreign_use: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM project_cover_images WHERE asset_id=?1 AND project_id<>?2)
             OR EXISTS(SELECT 1 FROM illustration_placements WHERE asset_id=?1 AND project_id<>?2)
             OR EXISTS(SELECT 1 FROM illustration_primary_portraits WHERE asset_id=?1 AND project_id<>?2)",
            params![id.to_string(),project_id.to_string()], |row| row.get(0),
        )?;
        if foreign_use {
            return Err(invalid(
                "ILLUSTRATION_ASSET_IN_USE: 此图片还被其他项目引用，未执行删除，请先检查引用关系。",
            ));
        }
        let reference_hashes = {
            let mut statement = transaction
                .prepare("SELECT blob_hash FROM image_asset_references WHERE asset_id=?1")?;
            statement
                .query_map([id.to_string()], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?
        };
        transaction.execute(
            "DELETE FROM illustration_placements WHERE project_id=?1 AND asset_id=?2",
            params![project_id.to_string(), id.to_string()],
        )?;
        transaction.execute(
            "DELETE FROM project_cover_images WHERE project_id=?1 AND asset_id=?2",
            params![project_id.to_string(), id.to_string()],
        )?;
        // Preserve the explicit-null row so later imports/generation do not
        // silently select a different primary portrait after this deletion.
        transaction.execute("UPDATE illustration_primary_portraits SET asset_id=NULL WHERE project_id=?1 AND asset_id=?2",params![project_id.to_string(),id.to_string()])?;
        transaction.execute(
            "DELETE FROM image_assets WHERE project_id=?1 AND id=?2",
            params![project_id.to_string(), id.to_string()],
        )?;
        transaction.commit()?;
        drop(connection);
        self.cleanup_unreferenced_blob(&blob_hash);
        for hash in reference_hashes {
            self.cleanup_unreferenced_blob(&hash);
        }
        Ok(())
    }
    pub fn image_cover(&self, project_id: EntityId) -> Result<Option<ImageAsset>, StorageError> {
        let connection = self.read_lock()?;
        let id: Option<String> = connection
            .query_row(
                "SELECT asset_id FROM project_cover_images WHERE project_id=?1",
                [project_id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        drop(connection);
        id.map(|id| self.get_image_asset(project_id, parse_id(&id)?))
            .transpose()
    }
    pub fn set_image_cover(
        &self,
        project_id: EntityId,
        id: Option<EntityId>,
    ) -> Result<(), StorageError> {
        self.set_image_cover_with_crop(project_id, id, None)
    }

    pub fn set_image_cover_with_crop(
        &self,
        project_id: EntityId,
        id: Option<EntityId>,
        crop: Option<&serde_json::Value>,
    ) -> Result<(), StorageError> {
        let mut connection = self.lock()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        match id {
            Some(id) => {
                let purpose: Option<String> = transaction
                    .query_row(
                        "SELECT purpose FROM image_assets WHERE id=?1 AND project_id=?2",
                        params![id.to_string(), project_id.to_string()],
                        |row| row.get(0),
                    )
                    .optional()?;
                match purpose.as_deref() {
                    Some("cover") => {}
                    Some(_) => return Err(invalid("Select a cover asset")),
                    None => return Err(missing("image asset", id)),
                }
                transaction.execute("INSERT INTO project_cover_images(project_id,asset_id,thumbnail_crop_json) VALUES(?1,?2,COALESCE(?3,'{\"x\":0.5,\"y\":0.5,\"scale\":1}')) ON CONFLICT(project_id) DO UPDATE SET asset_id=excluded.asset_id,thumbnail_crop_json=COALESCE(?3,project_cover_images.thumbnail_crop_json)",params![project_id.to_string(),id.to_string(),crop.map(encode).transpose()?])?;
            }
            None => {
                transaction.execute(
                    "DELETE FROM project_cover_images WHERE project_id=?1",
                    [project_id.to_string()],
                )?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn create_image_job(
        &self,
        job: &ImageGenerationJob,
    ) -> Result<ImageGenerationJob, StorageError> {
        let mut connection = self.lock()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let existing:Option<String>=transaction.query_row("SELECT payload_json FROM image_generation_jobs WHERE project_id=?1 AND request_id=?2",params![job.project_id.to_string(),job.request_id],|r|r.get(0)).optional()?;
        if let Some(payload) = existing {
            let existing: ImageGenerationJob = decode(&payload)?;
            history::require_job_history_visible(&transaction, existing.project_id, existing.id)?;
            if existing.request_hash != job.request_hash {
                return Err(invalid(
                    "ILLUSTRATION_CONFLICT: requestId reused with different input",
                ));
            }
            return Ok(existing);
        }
        if let Some(id) = job.request.prompt_draft_id {
            require_prompt_draft_visible(&transaction, job.project_id, id)?;
        }
        transaction.execute(
            "INSERT INTO image_generation_jobs VALUES(?1,?2,?3,?4,?5,NULL,?6,?7)",
            params![
                job.id.to_string(),
                job.project_id.to_string(),
                job.request_id,
                job.request_hash,
                job.status,
                encode(job)?,
                job.updated_at
            ],
        )?;
        for reference in &job.request.reference_bindings {
            transaction.execute(
                "INSERT INTO image_job_references VALUES(?1,?2,?3,?4)",
                params![
                    job.id.to_string(),
                    reference.ordinal as i64,
                    reference.asset_id.to_string(),
                    reference.blob_hash
                ],
            )?;
        }
        transaction.commit()?;
        Ok(job.clone())
    }
    pub fn image_cover_crop(
        &self,
        project_id: EntityId,
    ) -> Result<serde_json::Value, StorageError> {
        let connection = self.read_lock()?;
        let payload: Option<String> = connection
            .query_row(
                "SELECT thumbnail_crop_json FROM project_cover_images WHERE project_id=?1",
                [project_id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        payload
            .map(|p| decode(&p))
            .transpose()
            .map(|p| p.unwrap_or_else(|| serde_json::json!({"x":0.5,"y":0.5,"scale":1})))
    }
    pub fn set_image_cover_crop(
        &self,
        project_id: EntityId,
        crop: &serde_json::Value,
    ) -> Result<(), StorageError> {
        let connection = self.lock()?;
        if connection.execute(
            "UPDATE project_cover_images SET thumbnail_crop_json=?1 WHERE project_id=?2",
            params![encode(crop)?, project_id.to_string()],
        )? != 1
        {
            return Err(missing("project cover", project_id));
        }
        Ok(())
    }
    /// Publish the asset and terminal job state in one transaction, preventing
    /// a cancellation race from leaking a visible orphan image.
    pub fn complete_image_job(
        &self,
        id: EntityId,
        request: &ImageAssetRequest,
        bytes: &[u8],
    ) -> Result<ImageAsset, StorageError> {
        let mut published_hash = None;
        let result = (|| {
            let mut connection = self.lock()?;
            let transaction =
                connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let payload: String = transaction
                .query_row(
                    "SELECT payload_json FROM image_generation_jobs WHERE id=?1",
                    [id.to_string()],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or_else(|| missing("image job", id))?;
            let mut job: ImageGenerationJob = decode(&payload)?;
            if let Some(asset_id) = job.asset_id {
                let payload: String = transaction.query_row(
                    "SELECT payload_json FROM image_assets WHERE id=?1",
                    [asset_id.to_string()],
                    |r| r.get(0),
                )?;
                return decode(&payload);
            }
            if !matches!(job.status.as_str(), "sent" | "running") {
                return Err(invalid(
                    "ILLUSTRATION_CONFLICT: job no longer awaits publication",
                ));
            }
            let target_id = canonical_asset_target(&transaction, request)?;
            let blob = self.blobs.publish(bytes)?;
            published_hash = Some(blob.hash.clone());
            #[cfg(test)]
            concurrency_tests::notify(&blob.hash, concurrency_tests::HookPoint::AfterImagePublish);
            transaction.execute(
                "INSERT OR IGNORE INTO blobs(hash,byte_len,created_at) VALUES(?1,?2,?3)",
                params![blob.hash, blob.byte_len, now()],
            )?;
            let asset = ImageAsset {
                id: uuid::Uuid::new_v4(),
                project_id: request.project_id,
                purpose: request.purpose.clone(),
                target_id,
                blob_hash: blob.hash.clone(),
                mime_type: request.mime_type.clone(),
                width: request.width,
                height: request.height,
                requested_size: request.requested_size.clone(),
                byte_len: bytes.len(),
                origin_style_group: request.origin_style_group.clone(),
                prompt_draft_id: request.prompt_draft_id,
                provenance: request.provenance.clone(),
                created_at: now(),
            };
            transaction.execute(
                "INSERT INTO image_assets VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                params![
                    asset.id.to_string(),
                    asset.project_id.to_string(),
                    asset.purpose,
                    asset.target_id,
                    asset.blob_hash,
                    asset.prompt_draft_id.map(|v| v.to_string()),
                    encode(&asset)?,
                    asset.created_at
                ],
            )?;
            if asset.purpose == "character" {
                let batch_owned: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM illustration_batch_characters WHERE project_id=?1 AND json_extract(payload_json,'$.imageJobId')=?2)",params![job.project_id.to_string(),job.id.to_string()], |row| row.get(0))?;
                if batch_owned {
                    transaction.execute("INSERT OR IGNORE INTO illustration_primary_portraits(project_id,character_id,asset_id) VALUES(?1,?2,NULL)",params![asset.project_id.to_string(),asset.target_id])?;
                }
            }
            record_first_portrait(&transaction, &asset)?;
            let uncertain_legacy_target:bool=transaction.query_row("SELECT EXISTS(SELECT 1 FROM illustration_identity_recovery r,json_each(r.payload_json,'$.uncertainJobIds') j WHERE r.project_id=?1 AND j.value=?2)",params![job.project_id.to_string(),job.id.to_string()],|row|row.get(0))?;
            record_asset_character_origin(
                &transaction,
                &asset,
                job.request.input.target_id.as_deref(),
                if uncertain_legacy_target {
                    "legacy_target_identity_uncertain"
                } else {
                    "generation_request"
                },
            )?;
            transaction.execute("INSERT INTO image_asset_references(asset_id,ordinal,reference_asset_id,blob_hash) SELECT ?1,ordinal,asset_id,blob_hash FROM image_job_references WHERE job_id=?2",params![asset.id.to_string(),id.to_string()])?;
            job.status = "succeeded".into();
            job.asset_id = Some(asset.id);
            job.error = None;
            job.updated_at = now();
            transaction.execute("UPDATE image_generation_jobs SET status='succeeded',asset_id=?1,payload_json=?2,updated_at=?3 WHERE id=?4",params![asset.id.to_string(),encode(&job)?,job.updated_at,id.to_string()])?;
            transaction.execute(
                "DELETE FROM image_job_references WHERE job_id=?1",
                [id.to_string()],
            )?;
            transaction.commit()?;
            Ok(asset)
        })();
        if result.is_err()
            && let Some(hash) = published_hash
        {
            self.cleanup_unreferenced_blob(&hash);
        }
        result
    }
    pub fn get_image_job(&self, id: EntityId) -> Result<ImageGenerationJob, StorageError> {
        let connection = self.read_lock()?;
        let payload: String = connection
            .query_row(
                "SELECT payload_json FROM image_generation_jobs WHERE id=?1",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| missing("image job", id))?;
        decode(&payload)
    }
    pub fn list_image_jobs(
        &self,
        project_id: EntityId,
    ) -> Result<Vec<ImageGenerationJob>, StorageError> {
        self.illustration_payloads("SELECT payload_json FROM image_generation_jobs WHERE project_id=?1 ORDER BY updated_at DESC,id",project_id)
    }
    pub fn transition_image_job(
        &self,
        id: EntityId,
        allowed: &[&str],
        status: &str,
        error: Option<&str>,
        asset_id: Option<EntityId>,
    ) -> Result<ImageGenerationJob, StorageError> {
        let mut connection = self.lock()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let payload: String = transaction
            .query_row(
                "SELECT payload_json FROM image_generation_jobs WHERE id=?1",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| missing("image job", id))?;
        let mut job: ImageGenerationJob = decode(&payload)?;
        if !allowed.contains(&job.status.as_str()) {
            return Err(invalid(format!(
                "ILLUSTRATION_CONFLICT: cannot transition {} to {status}",
                job.status
            )));
        }
        job.status = status.to_owned();
        job.error = error.map(str::to_owned);
        job.asset_id = asset_id.or(job.asset_id);
        job.updated_at = now();
        transaction.execute("UPDATE image_generation_jobs SET status=?1,asset_id=?2,payload_json=?3,updated_at=?4 WHERE id=?5",params![job.status,job.asset_id.map(|v|v.to_string()),encode(&job)?,job.updated_at,id.to_string()])?;
        if matches!(status, "succeeded" | "failed" | "cancelled" | "abandoned") {
            transaction.execute(
                "DELETE FROM image_job_references WHERE job_id=?1",
                [id.to_string()],
            )?;
        }
        transaction.commit()?;
        Ok(job)
    }
    /// Startup recovery never sends a request. Queued work was not dispatched;
    /// sent/running work may have completed upstream and must keep its references.
    pub fn recover_image_jobs(&self) -> Result<usize, StorageError> {
        let mut connection = self.lock()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let payloads = {
            let mut statement = transaction.prepare(
                "SELECT payload_json FROM image_generation_jobs WHERE status IN ('queued','sent','running')",
            )?;
            statement
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?
        };
        let timestamp = now();
        for payload in &payloads {
            let mut job: ImageGenerationJob = decode(payload)?;
            let was_queued = job.status == "queued";
            let resumable = job.request.parameters.get("recovery").is_some();
            let (status, error) = if resumable {
                ("running", "应用已重新打开，正在恢复原图片任务")
            } else if was_queued {
                (
                    "failed",
                    "Application stopped before this image request was sent. Start a new generation manually.",
                )
            } else {
                (
                    "unknown",
                    "Process restarted after the request may have been sent",
                )
            };
            job.status = status.to_owned();
            job.error = Some(error.to_owned());
            job.updated_at = timestamp;
            transaction.execute(
                "UPDATE image_generation_jobs SET status=?1,payload_json=?2,updated_at=?3 WHERE id=?4",
                params![job.status, encode(&job)?, job.updated_at, job.id.to_string()],
            )?;
            if was_queued && !resumable {
                transaction.execute(
                    "DELETE FROM image_job_references WHERE job_id=?1",
                    [job.id.to_string()],
                )?;
            }
        }
        transaction.commit()?;
        Ok(payloads.len())
    }

    pub fn save_illustration_placement(
        &self,
        placement: &IllustrationPlacement,
    ) -> Result<IllustrationPlacement, StorageError> {
        let mut connection = self.lock()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let existing:Option<String>=transaction.query_row("SELECT payload_json FROM illustration_placements WHERE project_id=?1 AND scene_id=?2 AND asset_id=?3",params![placement.project_id.to_string(),placement.scene_id,placement.asset_id.to_string()],|r|r.get(0)).optional()?;
        if let Some(payload) = existing {
            let previous: IllustrationPlacement = decode(&payload)?;
            let mut replacement = placement.clone();
            replacement.id = previous.id;
            replacement.ordinal = previous.ordinal;
            if replacement != previous {
                transaction.execute(
                    "UPDATE illustration_placements SET chapter_id=?1,payload_json=?2 WHERE id=?3",
                    params![
                        replacement.source.chapter_id,
                        encode(&replacement)?,
                        replacement.id.to_string()
                    ],
                )?;
                transaction.commit()?;
            }
            return Ok(replacement);
        }
        let mut placement = placement.clone();
        placement.ordinal = transaction.query_row(
            "SELECT COALESCE(MAX(ordinal),0)+1 FROM illustration_placements WHERE project_id=?1",
            [placement.project_id.to_string()],
            |r| r.get(0),
        )?;
        transaction.execute(
            "INSERT INTO illustration_placements VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                placement.id.to_string(),
                placement.project_id.to_string(),
                placement.scene_id,
                placement.source.chapter_id,
                placement.asset_id.to_string(),
                placement.ordinal,
                encode(&placement)?
            ],
        )?;
        transaction.commit()?;
        Ok(placement)
    }
    pub fn list_illustration_placements(
        &self,
        project_id: EntityId,
    ) -> Result<Vec<IllustrationPlacement>, StorageError> {
        self.illustration_payloads("SELECT payload_json FROM illustration_placements WHERE project_id=?1 ORDER BY ordinal,id",project_id)
    }
    pub fn remove_illustration_placement(
        &self,
        project_id: EntityId,
        id: EntityId,
    ) -> Result<(), StorageError> {
        let connection = self.lock()?;
        connection.execute(
            "DELETE FROM illustration_placements WHERE project_id=?1 AND id=?2",
            params![project_id.to_string(), id.to_string()],
        )?;
        Ok(())
    }

    pub fn create_illustration_batch(
        &self,
        batch: &IllustrationBatch,
        scenes: &[IllustrationBatchScene],
    ) -> Result<IllustrationBatch, StorageError> {
        let mut connection = self.lock()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        reconcile_reviewed_batch_scenes(&transaction, Some(batch.project_id))?;
        transaction.execute(
            "INSERT INTO illustration_batches(id,project_id,status,payload_json,updated_at) VALUES(?1,?2,?3,?4,?5)",
            params![
                batch.id.to_string(),
                batch.project_id.to_string(),
                batch.status,
                encode(batch)?,
                batch.updated_at,
            ],
        )?;
        for scene in scenes {
            transaction.execute(
                "INSERT INTO illustration_batch_scenes(id,batch_id,project_id,scene_id,status,payload_json,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![
                    scene.id.to_string(),
                    scene.batch_id.to_string(),
                    scene.project_id.to_string(),
                    scene.scene_id,
                    scene.status,
                    encode(scene)?,
                    scene.updated_at,
                ],
            )?;
        }
        transaction.commit()?;
        Ok(batch.clone())
    }

    pub fn get_illustration_batch(&self, id: EntityId) -> Result<IllustrationBatch, StorageError> {
        let connection = self.read_lock()?;
        let payload: String = connection
            .query_row(
                "SELECT b.payload_json FROM illustration_batches b
                 WHERE b.id=?1 AND NOT EXISTS(
                   SELECT 1 FROM illustration_deleted_batches d
                   WHERE d.project_id=b.project_id AND d.batch_id=b.id
                 )",
                [id.to_string()],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| missing("illustration batch", id))?;
        drop(connection);
        let mut batch: IllustrationBatch = decode(&payload)?;
        batch.scenes = self.list_illustration_batch_scenes(id)?;
        batch.character_items = self.list_illustration_batch_characters(id)?;
        Ok(batch)
    }

    pub fn list_illustration_batches(
        &self,
        project_id: EntityId,
    ) -> Result<Vec<IllustrationBatch>, StorageError> {
        let connection = self.read_lock()?;
        let mut statement = connection.prepare(
            "SELECT b.payload_json FROM illustration_batches b
             WHERE b.project_id=?1 AND NOT EXISTS(
               SELECT 1 FROM illustration_deleted_batches d
               WHERE d.project_id=b.project_id AND d.batch_id=b.id
             )
             ORDER BY b.updated_at DESC,b.id DESC",
        )?;
        let payloads = statement
            .query_map([project_id.to_string()], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(statement);
        drop(connection);
        payloads
            .into_iter()
            .map(|payload| {
                let mut batch: IllustrationBatch = decode(&payload)?;
                batch.scenes = self.list_illustration_batch_scenes(batch.id)?;
                batch.character_items = self.list_illustration_batch_characters(batch.id)?;
                Ok(batch)
            })
            .collect()
    }

    pub fn list_illustration_batch_scenes(
        &self,
        batch_id: EntityId,
    ) -> Result<Vec<IllustrationBatchScene>, StorageError> {
        let connection = self.read_lock()?;
        let mut statement = connection.prepare(
            "SELECT payload_json FROM illustration_batch_scenes WHERE batch_id=?1 ORDER BY CAST(json_extract(payload_json,'$.chapterOrder') AS INTEGER),scene_id,id",
        )?;
        statement
            .query_map([batch_id.to_string()], |row| row.get::<_, String>(0))?
            .map(|row| {
                row.map_err(StorageError::from)
                    .and_then(|payload| decode(&payload))
            })
            .collect()
    }

    pub fn update_illustration_batch(
        &self,
        batch: &IllustrationBatch,
    ) -> Result<IllustrationBatch, StorageError> {
        let mut connection = self.lock()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let previous: Option<String> = transaction
            .query_row(
                "SELECT payload_json FROM illustration_batches WHERE id=?1 AND project_id=?2",
                params![batch.id.to_string(), batch.project_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        let mut saved = batch.clone();
        if let Some(previous) = previous {
            let previous: IllustrationBatch = decode(&previous)?;
            if previous.cancel_requested {
                saved.cancel_requested = true;
                saved.status = if matches!(
                    saved.status.as_str(),
                    "completed" | "completed_with_failures" | "cancelled"
                ) {
                    "cancelled"
                } else {
                    "cancelling"
                }
                .into();
            }
        }
        if transaction.execute(
            "UPDATE illustration_batches SET status=?1,payload_json=?2,updated_at=?3 WHERE id=?4 AND project_id=?5",
            params![saved.status, encode(&saved)?, saved.updated_at, saved.id.to_string(), saved.project_id.to_string()],
        )? != 1 {
            return Err(missing("illustration batch", batch.id));
        }
        transaction.commit()?;
        Ok(saved)
    }

    pub fn update_illustration_batch_scene(
        &self,
        scene: &IllustrationBatchScene,
    ) -> Result<IllustrationBatchScene, StorageError> {
        let mut connection = self.lock()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        // A worker may still hold its pre-review snapshot. It must not reclaim
        // a scene that the user released (possibly acquired by a newer batch).
        let cancelled: Option<String> = transaction.query_row(
            "SELECT payload_json FROM illustration_batch_scenes WHERE id=?1 AND batch_id=?2 AND project_id=?3 AND status='cancelled'",
            params![scene.id.to_string(), scene.batch_id.to_string(), scene.project_id.to_string()],
            |row| row.get(0),
        ).optional()?;
        if let Some(payload) = cancelled {
            return decode(&payload);
        }
        if transaction.execute(
            "UPDATE illustration_batch_scenes SET scene_id=?1,status=?2,payload_json=?3,updated_at=?4 WHERE id=?5 AND batch_id=?6 AND project_id=?7",
            params![scene.scene_id, scene.status, encode(scene)?, scene.updated_at, scene.id.to_string(), scene.batch_id.to_string(), scene.project_id.to_string()],
        )? != 1 {
            return Err(missing("illustration batch scene", scene.id));
        }
        reconcile_reviewed_batch_scenes(&transaction, Some(scene.project_id))?;
        let payload: String = transaction.query_row(
            "SELECT payload_json FROM illustration_batch_scenes WHERE id=?1",
            [scene.id.to_string()],
            |row| row.get(0),
        )?;
        let stored = decode(&payload)?;
        transaction.commit()?;
        Ok(stored)
    }

    pub fn refresh_illustration_batch_summary(
        &self,
        batch_id: EntityId,
    ) -> Result<IllustrationBatch, StorageError> {
        let mut batch = self.get_illustration_batch(batch_id)?;
        batch.total = batch.progress_items().count();
        batch.succeeded = batch
            .progress_items()
            .filter(|scene| scene.status == "succeeded")
            .count();
        batch.failed = batch
            .progress_items()
            .filter(|scene| {
                matches!(
                    scene.status.as_str(),
                    "failed" | "unknown" | "placement_pending"
                )
            })
            .count();
        batch.cancelled = batch
            .progress_items()
            .filter(|scene| scene.status == "cancelled")
            .count();
        batch.skipped = batch
            .progress_items()
            .filter(|item| item.status == "skipped")
            .count();
        batch.updated_at = now();
        self.update_illustration_batch(&batch)
    }

    pub fn illustration_batch_for_scene(
        &self,
        project_id: EntityId,
        scene_id: &str,
    ) -> Result<Option<IllustrationBatchScene>, StorageError> {
        let connection = self.read_lock()?;
        let payload: Option<String> = connection
            .query_row(
                "SELECT payload_json FROM illustration_batch_scenes WHERE project_id=?1 AND scene_id=?2 AND status IN ('queued','prompting','generating','placing','unknown','placement_pending') ORDER BY updated_at DESC LIMIT 1",
                params![project_id.to_string(), scene_id],
                |row| row.get(0),
            )
            .optional()?;
        payload.map(|value| decode(&value)).transpose()
    }

    pub fn retain_export_image(
        &self,
        snapshot_id: EntityId,
        key: &str,
        asset: &ImageAsset,
    ) -> Result<(), StorageError> {
        let connection = self.lock()?;
        connection.execute(
            "INSERT OR IGNORE INTO export_snapshot_images VALUES(?1,?2,?3,?4)",
            params![
                snapshot_id.to_string(),
                key,
                asset.blob_hash,
                encode(asset)?
            ],
        )?;
        Ok(())
    }
    pub fn export_snapshot_images(
        &self,
        snapshot_id: EntityId,
    ) -> Result<Vec<ImageAsset>, StorageError> {
        self.illustration_payloads("SELECT payload_json FROM export_snapshot_images WHERE snapshot_id=?1 ORDER BY image_key",snapshot_id)
    }

    fn illustration_payloads<T: DeserializeOwned>(
        &self,
        sql: &str,
        id: EntityId,
    ) -> Result<Vec<T>, StorageError> {
        let connection = self.read_lock()?;
        let mut statement = connection.prepare(sql)?;
        let rows = statement.query_map([id.to_string()], |r| r.get::<_, String>(0))?;
        rows.map(|r| decode(&r?)).collect()
    }
}
