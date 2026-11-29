use super::*;
use renovel_sync::SyncScope;
use serde_json::{Value, json};
use tempfile::TempDir;

fn fixture() -> (TempDir, Storage, EntityId) {
    let directory = TempDir::new().unwrap();
    let storage = Storage::open(
        directory.path().join("book.db"),
        directory.path().join("blobs"),
    )
    .unwrap();
    let project = storage
        .create_project("History deletion fixture")
        .unwrap()
        .id;
    let source = storage.create_source(project).unwrap();
    storage
        .append_source_revision(source.id, 0, b"Original chapter remains unchanged", "UTF-8")
        .unwrap();
    (directory, storage, project)
}

fn draft(storage: &Storage, project: EntityId) -> ImagePromptDraft {
    let source = storage.get_source_for_project(project).unwrap();
    let value:ImagePromptDraft=serde_json::from_value(json!({
        "id":EntityId::new_v4(),"projectId":project,"targetId":"scene-1","draftKey":EntityId::new_v4().to_string(),"revision":1,
        "purpose":"scene","mode":"text_to_image","styleId":"japanese_anime","generatedPrompt":"A quiet landscape","effectivePrompt":"A quiet landscape","effectivePromptHash":"frozen","createdAt":1,
        "context":{"projectId":project,"purpose":"scene","mode":"text_to_image","styleId":"japanese_anime","modelScope":"dedicated_prompt","settingsRevision":1,"sourceId":source.id,"sourceRevision":1,"splitRevision":0,"material":"Original scene","sourceReferences":[],"references":[],"availableChapters":1,"includedChapters":1,"contextHash":"frozen","templateVersion":"illustration-draft-v5"}
    })).unwrap();
    storage.append_image_prompt_draft(&value, 0).unwrap();
    value
}

fn job(
    storage: &Storage,
    project: EntityId,
    status: &str,
    draft: Option<EntityId>,
) -> ImageGenerationJob {
    let request:ImageJobRequest=serde_json::from_value(json!({"projectId":project,"purpose":"scene","targetId":"scene-1","mode":"text_to_image","requestId":EntityId::new_v4().to_string(),"modelId":EntityId::new_v4(),"effectivePrompt":"A quiet landscape","promptDraftId":draft})).unwrap();
    let job = ImageGenerationJob {
        id: EntityId::new_v4(),
        project_id: project,
        request_id: request.request_id.clone(),
        request_hash: request.request_id.clone(),
        request,
        status: status.into(),
        error: None,
        asset_id: None,
        created_at: 10,
        updated_at: 10,
    };
    storage.create_image_job(&job).unwrap()
}

fn selection(job: &ImageGenerationJob) -> ImageHistoryDeleteSelection {
    ImageHistoryDeleteSelection {
        project_id: job.project_id,
        job_id: job.id,
        expected_status: job.status.clone(),
        expected_updated_at: job.updated_at,
    }
}

fn batch_config() -> IllustrationBatchConfig {
    IllustrationBatchConfig {
        style_ids: Vec::new(),
        skip_existing_portraits: false,
        mode: "text_to_image".into(),
        style_id: Some("photorealistic".into()),
        prompt_model_id: None,
        prompt_model_revision: None,
        prompt_template_id: None,
        prompt_template_snapshot: None,
        prompt_template_frozen: true,
        image_model_id: EntityId::new_v4(),
        image_model_revision: 1,
        image_model_config_hash: "test-model".into(),
        requested_size: "1024x1536".into(),
        resolution: None,
        concurrency: 1,
        prompt_max_attempts: 1,
        image_max_attempts: 1,
    }
}

fn batch_selection(batch: &IllustrationBatch) -> IllustrationBatchHistoryDeleteSelection {
    IllustrationBatchHistoryDeleteSelection {
        project_id: batch.project_id,
        batch_id: batch.id,
        expected_status: batch.status.clone(),
        expected_updated_at: batch.updated_at,
    }
}

fn batch_with_scene(
    storage: &Storage,
    project: EntityId,
    job_id: Option<EntityId>,
    status: &str,
) -> (IllustrationBatch, IllustrationBatchScene) {
    let batch = IllustrationBatch {
        purpose: "scene".into(),
        request_id: None,
        request_hash: None,
        skipped: 0,
        character_items: Vec::new(),

        id: EntityId::new_v4(),
        project_id: project,
        config: batch_config(),
        status: "completed_with_failures".into(),
        total: 1,
        succeeded: 0,
        failed: 1,
        cancelled: 0,
        created_at: 10,
        updated_at: 20,
        cancel_requested: false,
        scenes: Vec::new(),
    };
    let scene = IllustrationBatchScene {
        progress: IllustrationBatchProgress {
            id: EntityId::new_v4(),
            batch_id: batch.id,
            project_id: project,
            status: status.into(),
            prompt_attempts: 1,
            image_attempts: 1,
            prompt_task_id: None,
            image_job_id: job_id,
            prompt_draft_id: None,
            asset_id: None,
            error: Some("outcome pending review".into()),
            created_at: 10,
            updated_at: 20,
        },
        scene_id: "scene-1".into(),
        chapter_id: "chapter-1".into(),
        chapter_order: 0,
        participant_character_ids: Vec::new(),
        reference_asset_ids: Vec::new(),
        placement_id: None,
    };
    storage
        .create_illustration_batch(&batch, std::slice::from_ref(&scene))
        .unwrap();
    (batch, scene)
}

#[test]
fn reviewed_batch_scene_is_released_by_abandonment_job_cleanup_or_batch_cleanup() {
    for action in ["abandon", "job", "batch"] {
        let (_directory, storage, project) = fixture();
        let pending = job(&storage, project, "unknown", None);
        let (batch, stale_scene) = batch_with_scene(&storage, project, Some(pending.id), "unknown");
        assert!(
            storage
                .illustration_batch_for_scene(project, "scene-1")
                .unwrap()
                .is_some()
        );
        match action {
            "abandon" => {
                storage
                    .abandon_image_job_and_delete_history(pending.id)
                    .unwrap();
            }
            "job" => {
                storage
                    .delete_image_history(&[selection(&pending)])
                    .unwrap();
            }
            _ => {
                storage
                    .delete_image_history_with_batches(&[], &[batch_selection(&batch)])
                    .unwrap();
            }
        }
        assert!(
            storage
                .illustration_batch_for_scene(project, "scene-1")
                .unwrap()
                .is_none(),
            "{action}"
        );
        assert_eq!(
            storage.get_image_job(pending.id).unwrap().status,
            "abandoned"
        );
        let released = storage.list_illustration_batch_scenes(batch.id).unwrap();
        assert_eq!(released[0].status, "cancelled");
        if action != "batch" {
            let summary = storage.get_illustration_batch(batch.id).unwrap();
            assert_eq!((summary.failed, summary.cancelled), (0, 1));
        }
        // The unique reservation must be released, not merely hidden in the UI.
        let (_, retry) = batch_with_scene(&storage, project, None, "queued");
        assert_eq!(
            storage
                .illustration_batch_for_scene(project, "scene-1")
                .unwrap()
                .unwrap()
                .id,
            retry.id
        );
        // A delayed write from the previous worker cannot resurrect the lock.
        assert_eq!(
            storage
                .update_illustration_batch_scene(&stale_scene)
                .unwrap()
                .status,
            "cancelled"
        );
        assert_eq!(
            storage
                .illustration_batch_for_scene(project, "scene-1")
                .unwrap()
                .unwrap()
                .id,
            retry.id
        );
    }
}

#[test]
fn startup_repairs_legacy_reviewed_reservations_without_releasing_unreviewed_or_active_jobs() {
    for action in [
        "abandoned",
        "deleted_job",
        "deleted_batch",
        "unreviewed",
        "active",
    ] {
        let (directory, storage, project) = fixture();
        let pending = job(
            &storage,
            project,
            if action == "active" {
                "running"
            } else {
                "unknown"
            },
            None,
        );
        let (batch, _) = batch_with_scene(&storage, project, Some(pending.id), "unknown");
        // Simulate an old build that wrote review/tombstone state without
        // updating the separate batch-scene reservation.
        {
            let connection = storage.lock().unwrap();
            if action == "abandoned" {
                connection.execute("UPDATE image_generation_jobs SET status='abandoned',payload_json=json_set(payload_json,'$.status','abandoned') WHERE id=?1", [pending.id.to_string()]).unwrap();
            } else if action == "deleted_job" {
                connection
                    .execute(
                        "INSERT INTO illustration_deleted_image_jobs VALUES(?1,?2,20)",
                        params![project.to_string(), pending.id.to_string()],
                    )
                    .unwrap();
            } else if action == "deleted_batch" || action == "active" {
                connection
                    .execute(
                        "INSERT INTO illustration_deleted_batches VALUES(?1,?2,20)",
                        params![project.to_string(), batch.id.to_string()],
                    )
                    .unwrap();
            }
        }
        drop(storage);
        let reopened = Storage::open(
            directory.path().join("book.db"),
            directory.path().join("blobs"),
        )
        .unwrap();
        let should_remain_locked = matches!(action, "unreviewed" | "active");
        assert_eq!(
            reopened
                .illustration_batch_for_scene(project, "scene-1")
                .unwrap()
                .is_some(),
            should_remain_locked,
            "{action}"
        );
        if !should_remain_locked {
            batch_with_scene(&reopened, project, None, "queued");
        }
    }
}

#[test]
fn review_racing_with_worker_completion_cannot_recreate_a_reservation() {
    let (_directory, storage, project) = fixture();
    let pending = job(&storage, project, "running", None);
    let (_, mut scene) = batch_with_scene(&storage, project, Some(pending.id), "generating");
    // The job reaches an uncertain outcome before the worker publishes its scene state.
    storage
        .transition_image_job(pending.id, &["running"], "unknown", Some("timeout"), None)
        .unwrap();
    storage
        .abandon_image_job_and_delete_history(pending.id)
        .unwrap();
    scene.status = "unknown".into();
    assert_eq!(
        storage
            .update_illustration_batch_scene(&scene)
            .unwrap()
            .status,
        "cancelled"
    );
    assert!(
        storage
            .illustration_batch_for_scene(project, "scene-1")
            .unwrap()
            .is_none()
    );
}

#[test]
fn deleting_pending_placement_batch_releases_scene_without_removing_generated_asset() {
    let (_directory, storage, project) = fixture();
    let asset = storage
        .store_image_asset(&image_request(project, None), b"kept image")
        .unwrap();
    let (batch, _) = batch_with_scene(&storage, project, None, "placement_pending");
    storage
        .delete_image_history_with_batches(&[], &[batch_selection(&batch)])
        .unwrap();
    assert!(
        storage
            .illustration_batch_for_scene(project, "scene-1")
            .unwrap()
            .is_none()
    );
    assert_eq!(
        storage.get_image_asset(project, asset.id).unwrap().id,
        asset.id
    );
}

fn image_request(project: EntityId, draft: Option<EntityId>) -> ImageAssetRequest {
    ImageAssetRequest {
        project_id: project,
        purpose: "scene".into(),
        target_id: Some("scene-1".into()),
        mime_type: "image/png".into(),
        width: 1,
        height: 1,
        requested_size: None,
        origin_style_group: Some("japanese_anime".into()),
        prompt_draft_id: draft,
        provenance: json!({"origin":"generation","immutable":"receipt"}),
    }
}

#[test]
fn batch_history_deletion_hides_batch_and_linked_terminal_jobs_but_preserves_assets() {
    let (_directory, storage, project) = fixture();
    let draft = draft(&storage, project);
    let linked_job = job(&storage, project, "failed", Some(draft.id));
    let batch_id = EntityId::new_v4();
    let batch = IllustrationBatch {
        purpose: "scene".into(),
        request_id: None,
        request_hash: None,
        skipped: 0,
        character_items: Vec::new(),

        id: batch_id,
        project_id: project,
        config: batch_config(),
        status: "completed_with_failures".into(),
        total: 1,
        succeeded: 0,
        failed: 1,
        cancelled: 0,
        created_at: 10,
        updated_at: 20,
        cancel_requested: false,
        scenes: Vec::new(),
    };
    let scene = IllustrationBatchScene {
        progress: IllustrationBatchProgress {
            id: EntityId::new_v4(),
            batch_id,
            project_id: project,
            status: "failed".into(),
            prompt_attempts: 1,
            image_attempts: 1,
            prompt_task_id: None,
            image_job_id: Some(linked_job.id),
            prompt_draft_id: Some(draft.id),
            asset_id: None,
            error: Some("provider failed".into()),
            created_at: 10,
            updated_at: 20,
        },
        scene_id: "scene-1".into(),
        chapter_id: "chapter-1".into(),
        chapter_order: 0,
        participant_character_ids: Vec::new(),
        reference_asset_ids: Vec::new(),
        placement_id: None,
    };
    storage.create_illustration_batch(&batch, &[scene]).unwrap();

    let result = storage
        .delete_image_history_with_batches(&[], &[batch_selection(&batch)])
        .unwrap();
    assert_eq!(result.deleted_batch_ids, vec![batch_id]);
    assert_eq!(result.deleted_job_ids, vec![linked_job.id]);
    assert_eq!(result.deleted_prompt_draft_ids, vec![draft.id]);
    assert!(result.skipped.is_empty());
    assert!(
        storage
            .list_illustration_batches(project)
            .unwrap()
            .is_empty()
    );
    assert!(storage.list_visible_image_jobs(project).unwrap().is_empty());
    assert!(
        storage
            .is_illustration_batch_deleted(project, batch_id)
            .unwrap()
    );
    assert!(storage.get_image_job(linked_job.id).is_ok());
    assert!(storage.get_image_prompt_draft(draft.id).is_ok());

    // A second cleanup is idempotent and does not resurrect the receipt.
    let repeated = storage
        .delete_image_history_with_batches(&[], &[batch_selection(&batch)])
        .unwrap();
    assert_eq!(repeated.deleted_batch_ids, vec![batch_id]);
    assert!(repeated.deleted_job_ids.is_empty());
}

#[test]
fn active_batch_history_cleanup_is_cas_safe() {
    let (_directory, storage, project) = fixture();
    let batch = IllustrationBatch {
        purpose: "scene".into(),
        request_id: None,
        request_hash: None,
        skipped: 0,
        character_items: Vec::new(),

        id: EntityId::new_v4(),
        project_id: project,
        config: batch_config(),
        status: "running".into(),
        total: 0,
        succeeded: 0,
        failed: 0,
        cancelled: 0,
        created_at: 10,
        updated_at: 10,
        cancel_requested: false,
        scenes: Vec::new(),
    };
    storage.create_illustration_batch(&batch, &[]).unwrap();
    let result = storage
        .delete_image_history_with_batches(&[], &[batch_selection(&batch)])
        .unwrap();
    assert!(result.deleted_batch_ids.is_empty());
    assert_eq!(
        result.skipped_batches,
        vec![IllustrationBatchHistoryDeleteSkipped {
            batch_id: batch.id,
            reason: "active".into()
        }]
    );
    assert_eq!(storage.list_illustration_batches(project).unwrap().len(), 1);
}

fn entity(storage: &Storage, project: EntityId) -> crate::SyncEntityRecord {
    storage
        .list_sync_entities(&[SyncScope::Projects])
        .unwrap()
        .into_iter()
        .find(|row| row.entity_id == project.to_string())
        .unwrap()
}

fn assert_hidden(
    storage: &Storage,
    project: EntityId,
    job: &ImageGenerationJob,
    draft: &ImagePromptDraft,
) {
    assert!(storage.list_visible_image_jobs(project).unwrap().is_empty());
    assert!(storage.get_visible_image_job(project, job.id).is_err());
    assert!(storage.get_visible_image_prompt_draft(draft.id).is_err());
    assert!(
        storage
            .list_visible_image_prompt_drafts(project)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        serde_json::to_value(storage.get_image_job(job.id).unwrap().request).unwrap(),
        serde_json::to_value(&job.request).unwrap()
    );
    assert_eq!(
        serde_json::to_value(storage.get_image_prompt_draft(draft.id).unwrap()).unwrap(),
        serde_json::to_value(draft).unwrap()
    );
}

#[test]
fn terminal_history_deletion_keeps_generated_image_placements_and_frozen_receipts() {
    let (_directory, storage, project) = fixture();
    let draft = draft(&storage, project);
    let pending = job(&storage, project, "sent", Some(draft.id));
    let image = storage
        .complete_image_job(
            pending.id,
            &image_request(project, Some(draft.id)),
            b"generated immutable bytes",
        )
        .unwrap();
    let source = storage.get_source_for_project(project).unwrap();
    let placement = IllustrationPlacement {
        id: EntityId::new_v4(),
        project_id: project,
        scene_id: "scene-1".into(),
        asset_id: image.id,
        source: IllustrationSourceBinding {
            source_id: source.id,
            source_revision: 1,
            split_revision: 0,
            chapter_id: "chapter-0".into(),
            chapter_hash: "original".into(),
            summary_revision_id: EntityId::new_v4(),
            candidate_id: "scene-1".into(),
            start_byte: Some(0),
            end_byte: Some(5),
        },
        output_hash: "output".into(),
        rewrite_revision_id: None,
        after_byte: 5,
        manual: false,
        caption: "Landscape".into(),
        ordinal: 1,
        status: "resolved".into(),
    };
    storage.save_illustration_placement(&placement).unwrap();
    let completed = storage.get_image_job(pending.id).unwrap();
    let deleted = storage
        .delete_image_history(&[selection(&completed)])
        .unwrap();
    assert_eq!(deleted.deleted_job_ids, vec![completed.id]);
    assert_eq!(deleted.deleted_prompt_draft_ids, vec![draft.id]);
    assert!(deleted.skipped.is_empty());
    assert_hidden(&storage, project, &completed, &draft);
    assert_eq!(storage.get_image_asset(project, image.id).unwrap(), image);
    assert_eq!(
        storage.list_illustration_placements(project).unwrap(),
        vec![placement]
    );
    assert_eq!(
        storage.read_blob(&image.blob_hash).unwrap(),
        b"generated immutable bytes"
    );
    assert_eq!(
        storage.read_source_revision_text(source.id, 1).unwrap(),
        "Original chapter remains unchanged"
    );
    assert_eq!(
        storage
            .delete_image_history(&[selection(&completed)])
            .unwrap(),
        deleted
    );
    assert!(
        storage
            .create_image_job(&completed)
            .unwrap_err()
            .to_string()
            .contains("ILLUSTRATION_HISTORY_DELETED")
    );
    let mut reuse = completed.clone();
    reuse.id = EntityId::new_v4();
    reuse.request_id = "new-request".into();
    reuse.request.request_id = reuse.request_id.clone();
    assert!(
        storage
            .create_image_job(&reuse)
            .unwrap_err()
            .to_string()
            .contains("ILLUSTRATION_HISTORY_DELETED")
    );
}

#[test]
fn shared_drafts_and_other_revisions_stay_visible_until_their_exact_consumers_are_deleted() {
    let (_directory, storage, project) = fixture();
    let first = draft(&storage, project);
    let mut revision = first.clone();
    revision.id = EntityId::new_v4();
    revision.revision = 2;
    storage.append_image_prompt_draft(&revision, 1).unwrap();
    let failed = job(&storage, project, "failed", Some(first.id));
    let active = job(&storage, project, "running", Some(first.id));
    let completed_shared = job(&storage, project, "succeeded", Some(first.id));
    let other = job(&storage, project, "succeeded", Some(revision.id));
    let result = storage
        .delete_image_history(&[selection(&failed), selection(&active)])
        .unwrap();
    assert_eq!(result.deleted_job_ids, vec![failed.id]);
    assert!(result.deleted_prompt_draft_ids.is_empty());
    assert_eq!(
        result.skipped,
        vec![ImageHistoryDeleteSkipped {
            job_id: active.id,
            reason: "active".into()
        }]
    );
    assert!(storage.get_visible_image_prompt_draft(first.id).is_ok());
    let cancelled = storage
        .transition_image_job(active.id, &["running"], "cancelled", None, None)
        .unwrap();
    let result = storage
        .delete_image_history(&[selection(&cancelled)])
        .unwrap();
    assert!(result.deleted_prompt_draft_ids.is_empty());
    assert!(storage.get_visible_image_prompt_draft(first.id).is_ok());
    let result = storage
        .delete_image_history(&[selection(&completed_shared)])
        .unwrap();
    assert_eq!(result.deleted_prompt_draft_ids, vec![first.id]);
    assert_eq!(
        storage.list_visible_image_jobs(project).unwrap()[0].id,
        other.id
    );
    assert_eq!(
        storage.list_visible_image_prompt_drafts(project).unwrap()[0].id,
        revision.id
    );
    let mut next = revision.clone();
    next.id = EntityId::new_v4();
    next.revision = 3;
    storage.append_image_prompt_draft(&next, 2).unwrap();
}

#[test]
fn cleanup_cas_skips_new_events_active_work_and_wrong_project_ids() {
    let (_directory, storage, project) = fixture();
    let old = job(&storage, project, "failed", None);
    let changed = storage
        .transition_image_job(old.id, &["failed"], "succeeded", None, None)
        .unwrap();
    let queued = job(&storage, project, "queued", None);
    let sent = job(&storage, project, "sent", None);
    let running = job(&storage, project, "running", None);
    let missing = ImageHistoryDeleteSelection {
        project_id: EntityId::new_v4(),
        ..selection(&changed)
    };
    let result = storage
        .delete_image_history(&[
            selection(&old),
            selection(&queued),
            selection(&sent),
            selection(&running),
            missing,
        ])
        .unwrap();
    assert!(result.deleted_job_ids.is_empty());
    assert_eq!(
        result
            .skipped
            .iter()
            .map(|row| row.reason.as_str())
            .collect::<Vec<_>>(),
        vec!["changed", "active", "active", "active", "missing"]
    );
    assert_eq!(storage.list_visible_image_jobs(project).unwrap().len(), 4);
}

#[test]
fn unknown_cleanup_and_explicit_abandon_release_pins_without_accepting_late_results() {
    for explicit in [false, true] {
        let (_directory, storage, project) = fixture();
        let draft = draft(&storage, project);
        let reference = storage
            .store_image_asset(&image_request(project, None), b"reference")
            .unwrap();
        let mut pending = job(&storage, project, "unknown", Some(draft.id));
        // Add the same explicit pin used by an in-flight image-to-image job.
        storage
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO image_job_references VALUES(?1,1,?2,?3)",
                params![
                    pending.id.to_string(),
                    reference.id.to_string(),
                    reference.blob_hash
                ],
            )
            .unwrap();
        assert!(storage.delete_image_asset(project, reference.id).is_err());
        if explicit {
            storage
                .abandon_image_job_and_delete_history(pending.id)
                .unwrap();
        } else {
            storage
                .delete_image_history(&[selection(&pending)])
                .unwrap();
        }
        assert_hidden(&storage, project, &pending, &draft);
        pending = storage.get_image_job(pending.id).unwrap();
        assert_eq!(pending.status, "abandoned");
        storage
            .abandon_image_job_and_delete_history(pending.id)
            .unwrap();
        assert!(
            storage
                .complete_image_job(
                    pending.id,
                    &image_request(project, Some(draft.id)),
                    b"late result"
                )
                .is_err()
        );
        storage.delete_image_asset(project, reference.id).unwrap();
        assert!(storage.list_image_assets(project).unwrap().is_empty());
    }
}

#[test]
fn deleted_prompt_attempt_cannot_be_replayed_or_edited_after_cleanup() {
    let (_directory, storage, project) = fixture();
    let draft = draft(&storage, project);
    let input:IllustrationInput=serde_json::from_value(json!({"projectId":project,"purpose":"scene","targetId":"scene-1","mode":"text_to_image","styleId":"japanese_anime"})).unwrap();
    let task = storage
        .begin_illustration_prompt_task(project, &draft.draft_key, "frozen", &input)
        .unwrap();
    storage
        .freeze_illustration_prompt_task(task.id, &draft.context, true)
        .unwrap();
    storage
        .finish_illustration_prompt_task(task.id, "succeeded", Some(draft.id), None, None)
        .unwrap();
    let failed = job(&storage, project, "failed", Some(draft.id));
    storage.delete_image_history(&[selection(&failed)]).unwrap();
    assert!(
        storage
            .begin_illustration_prompt_task(project, &draft.draft_key, "frozen", &input)
            .unwrap_err()
            .to_string()
            .contains("ILLUSTRATION_HISTORY_DELETED")
    );
    let mut edited = draft.clone();
    edited.id = EntityId::new_v4();
    edited.revision = 2;
    assert!(
        storage
            .append_image_prompt_draft(&edited, 1)
            .unwrap_err()
            .to_string()
            .contains("ILLUSTRATION_HISTORY_DELETED")
    );
    assert_eq!(
        storage
            .get_illustration_prompt_task(task.id)
            .unwrap()
            .draft_id,
        Some(draft.id)
    );
}

#[test]
fn schema28_backfills_old_abandonment_and_keeps_shared_drafts() {
    let (directory, storage, project) = fixture();
    let exclusive = draft(&storage, project);
    let shared = draft(&storage, project);
    let abandoned = job(&storage, project, "abandoned", Some(exclusive.id));
    let old_shared = job(&storage, project, "abandoned", Some(shared.id));
    let visible = job(&storage, project, "succeeded", Some(shared.id));
    storage.lock().unwrap().execute_batch("DROP TABLE illustration_deleted_image_jobs;DROP TABLE illustration_deleted_prompt_drafts;DELETE FROM schema_migrations WHERE version=28;").unwrap();
    drop(storage);
    let reopened = Storage::open(
        directory.path().join("book.db"),
        directory.path().join("blobs"),
    )
    .unwrap();
    assert_eq!(reopened.schema_version().unwrap(), crate::SCHEMA_VERSION);
    assert!(
        reopened
            .is_image_job_deleted(project, abandoned.id)
            .unwrap()
    );
    assert!(
        reopened
            .is_image_job_deleted(project, old_shared.id)
            .unwrap()
    );
    assert!(
        reopened
            .is_image_prompt_draft_deleted(project, exclusive.id)
            .unwrap()
    );
    assert!(
        !reopened
            .is_image_prompt_draft_deleted(project, shared.id)
            .unwrap()
    );
    assert_eq!(
        reopened.list_visible_image_jobs(project).unwrap()[0].id,
        visible.id
    );
}

#[test]
fn deleted_history_survives_backup_and_offline_sync_and_stale_packages_cannot_resurrect_it() {
    let (directory, storage, project) = fixture();
    let draft = draft(&storage, project);
    let pending = job(&storage, project, "sent", Some(draft.id));
    let image = storage
        .complete_image_job(
            pending.id,
            &image_request(project, Some(draft.id)),
            b"preserved image and provenance",
        )
        .unwrap();
    let failed = storage.get_image_job(pending.id).unwrap();
    let before = entity(&storage, project);
    storage.delete_image_history(&[selection(&failed)]).unwrap();
    let package = entity(&storage, project);
    let value: Value = serde_json::from_str(package.payload_json.as_deref().unwrap()).unwrap();
    assert_eq!(value["schemaVersion"], crate::SCHEMA_VERSION);
    assert_eq!(
        value["tables"]["illustration_deleted_image_jobs"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        value["tables"]["illustration_deleted_prompt_drafts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let peer = Storage::open(
        directory.path().join("peer.db"),
        directory.path().join("peer-blobs"),
    )
    .unwrap();
    peer.apply_sync_entity(&package).unwrap();
    assert_hidden(&peer, project, &failed, &draft);
    assert_eq!(peer.get_image_asset(project, image.id).unwrap(), image);
    assert_eq!(
        peer.read_blob(&image.blob_hash).unwrap(),
        b"preserved image and provenance"
    );
    peer.import_sync_project_package(&before).unwrap();
    assert_hidden(&peer, project, &failed, &draft);
    let mut legacy = before.clone();
    let mut value: Value = serde_json::from_str(legacy.payload_json.as_deref().unwrap()).unwrap();
    value["schemaVersion"] = json!(27);
    for name in [
        "illustration_deleted_image_jobs",
        "illustration_deleted_prompt_drafts",
    ] {
        value["tables"].as_object_mut().unwrap().remove(name);
    }
    legacy.payload_json = Some(value.to_string());
    assert!(
        peer.import_sync_project_package(&legacy)
            .unwrap_err()
            .to_string()
            .contains("SYNC_IMAGE_HISTORY_RESURRECTION")
    );
    storage.backup_to(directory.path().join("backup")).unwrap();
    let restored = Storage::restore_from(
        directory.path().join("backup"),
        directory.path().join("restored.db"),
        directory.path().join("restored-blobs"),
    )
    .unwrap();
    assert_hidden(&restored, project, &failed, &draft);
    assert_eq!(restored.get_image_asset(project, image.id).unwrap(), image);
    assert_eq!(
        restored.read_blob(&image.blob_hash).unwrap(),
        b"preserved image and provenance"
    );
    restored.delete_project(project).unwrap();
    assert_eq!(
        restored
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM illustration_deleted_image_jobs",
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    assert_eq!(
        restored
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM illustration_deleted_prompt_drafts",
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
}

#[test]
fn independent_peer_deletions_converge_without_resurrecting_unknown_jobs_or_drafts() {
    let (directory, left, project) = fixture();
    let first_draft = draft(&left, project);
    let second_draft = draft(&left, project);
    let first = job(&left, project, "unknown", Some(first_draft.id));
    let second = job(&left, project, "unknown", Some(second_draft.id));
    let initial = entity(&left, project);
    let right = Storage::open(
        directory.path().join("right.db"),
        directory.path().join("right-blobs"),
    )
    .unwrap();
    right.apply_sync_entity(&initial).unwrap();
    left.delete_image_history(&[selection(&first)]).unwrap();
    right.delete_image_history(&[selection(&second)]).unwrap();
    // Capture both sides before either learns about the other deletion.
    let left_package = entity(&left, project);
    let right_package = entity(&right, project);
    left.import_sync_project_package(&right_package).unwrap();
    right.import_sync_project_package(&left_package).unwrap();
    for store in [&left, &right] {
        assert!(store.list_visible_image_jobs(project).unwrap().is_empty());
        assert!(
            store
                .list_visible_image_prompt_drafts(project)
                .unwrap()
                .is_empty()
        );
        for old in [&first, &second] {
            assert_eq!(store.get_image_job(old.id).unwrap().status, "abandoned");
            assert!(
                store
                    .create_image_job(old)
                    .unwrap_err()
                    .to_string()
                    .contains("ILLUSTRATION_HISTORY_DELETED")
            );
            assert_eq!(
                serde_json::to_value(store.get_image_job(old.id).unwrap().request).unwrap(),
                serde_json::to_value(&old.request).unwrap()
            );
        }
    }
    let merged = entity(&left, project);
    right.import_sync_project_package(&merged).unwrap();
    left.import_sync_project_package(&entity(&right, project))
        .unwrap();
    let l: Value =
        serde_json::from_str(entity(&left, project).payload_json.as_deref().unwrap()).unwrap();
    let r: Value =
        serde_json::from_str(entity(&right, project).payload_json.as_deref().unwrap()).unwrap();
    for table in [
        "illustration_deleted_image_jobs",
        "illustration_deleted_prompt_drafts",
    ] {
        assert_eq!(l["tables"][table], r["tables"][table]);
        assert_eq!(l["tables"][table].as_array().unwrap().len(), 2);
    }
}

#[test]
fn concurrently_created_visible_consumer_retains_the_exact_shared_draft_during_sync() {
    let (directory, left, project) = fixture();
    let shared = draft(&left, project);
    let first = job(&left, project, "failed", Some(shared.id));
    let right = Storage::open(
        directory.path().join("right.db"),
        directory.path().join("right-blobs"),
    )
    .unwrap();
    right.apply_sync_entity(&entity(&left, project)).unwrap();
    left.delete_image_history(&[selection(&first)]).unwrap();
    assert!(
        left.is_image_prompt_draft_deleted(project, shared.id)
            .unwrap()
    );
    let concurrent = job(&right, project, "succeeded", Some(shared.id));
    left.import_sync_project_package(&entity(&right, project))
        .unwrap();
    assert!(left.is_image_job_deleted(project, first.id).unwrap());
    assert_eq!(
        left.list_visible_image_jobs(project).unwrap()[0].id,
        concurrent.id
    );
    assert!(left.get_visible_image_prompt_draft(shared.id).is_ok());
    let result = left
        .delete_image_history(&[selection(&concurrent)])
        .unwrap();
    assert_eq!(result.deleted_prompt_draft_ids, vec![shared.id]);
}

#[test]
fn sync_still_rejects_lost_or_changed_internal_idempotency_rows_and_never_cancels_active_work() {
    let (directory, storage, project) = fixture();
    let draft = draft(&storage, project);
    let finished = job(&storage, project, "failed", Some(draft.id));
    let before = entity(&storage, project);
    storage
        .delete_image_history(&[selection(&finished)])
        .unwrap();
    let baseline: Value = serde_json::from_str(before.payload_json.as_deref().unwrap()).unwrap();
    for changed in [false, true] {
        let mut value = baseline.clone();
        if changed {
            value["tables"]["image_generation_jobs"][0]["request_hash"] =
                json!("different-attempt");
        } else {
            value["tables"]["image_generation_jobs"] = json!([]);
        }
        let mut incoming = before.clone();
        incoming.payload_json = Some(value.to_string());
        assert!(
            storage
                .import_sync_project_package(&incoming)
                .unwrap_err()
                .to_string()
                .contains("SYNC_IMAGE_HISTORY_RESURRECTION")
        );
        assert_hidden(&storage, project, &finished, &draft);
    }
    let receiver = Storage::open(
        directory.path().join("receiver.db"),
        directory.path().join("receiver-blobs"),
    )
    .unwrap();
    receiver.apply_sync_entity(&before).unwrap();
    receiver
        .transition_image_job(finished.id, &["failed"], "running", None, None)
        .unwrap();
    assert!(
        receiver
            .import_sync_project_package(&entity(&storage, project))
            .unwrap_err()
            .to_string()
            .contains("SYNC_PACKAGE_RUNNING_PROJECT")
    );
    assert_eq!(
        receiver.get_image_job(finished.id).unwrap().status,
        "running"
    );
    assert!(!receiver.is_image_job_deleted(project, finished.id).unwrap());
}

#[test]
fn sync_rejects_old_schema_with_tombstones_and_invalid_hidden_job_ownership_or_state() {
    let (directory, storage, project) = fixture();
    let draft = draft(&storage, project);
    let failed = job(&storage, project, "failed", Some(draft.id));
    storage.delete_image_history(&[selection(&failed)]).unwrap();
    let package = entity(&storage, project);
    let original: Value = serde_json::from_str(package.payload_json.as_deref().unwrap()).unwrap();
    let peer = Storage::open(
        directory.path().join("peer.db"),
        directory.path().join("peer-blobs"),
    )
    .unwrap();
    for case in ["old", "missing", "foreign", "active"] {
        let mut value = original.clone();
        let expected = match case {
            "old" => {
                value["schemaVersion"] = json!(27);
                "SYNC_PACKAGE_VERSION"
            }
            "missing" => {
                value["tables"]
                    .as_object_mut()
                    .unwrap()
                    .remove("illustration_deleted_image_jobs");
                "SYNC_IMAGE_HISTORY_TABLE"
            }
            "foreign" => {
                value["tables"]["illustration_deleted_image_jobs"][0]["job_id"] =
                    json!(EntityId::new_v4());
                "SYNC_IMAGE_HISTORY_REFERENCE"
            }
            _ => {
                value["tables"]["image_generation_jobs"][0]["status"] = json!("unknown");
                "SYNC_IMAGE_HISTORY_REFERENCE"
            }
        };
        let mut invalid = package.clone();
        invalid.payload_json = Some(value.to_string());
        assert!(
            peer.import_sync_project_package(&invalid)
                .unwrap_err()
                .to_string()
                .contains(expected),
            "{case}"
        );
        assert!(peer.list_projects().unwrap().is_empty());
    }
}
