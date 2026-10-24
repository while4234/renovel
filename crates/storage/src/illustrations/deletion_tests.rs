use super::*;
use serde_json::json;
use tempfile::TempDir;

fn fixture() -> (TempDir, Storage, EntityId, EntityId, ImageAsset) {
    let dir = TempDir::new().unwrap();
    let storage = Storage::open(dir.path().join("book.db"), dir.path().join("blobs")).unwrap();
    let project = storage.create_project("Deletion fixture").unwrap().id;
    let source = storage.create_source(project).unwrap();
    storage
        .append_source_revision(source.id, 0, b"Unchanged original prose", "UTF-8")
        .unwrap();
    storage
        .refresh_illustration_characters(
            project,
            &[CharacterObservation {
                name: "Hero".into(),
                description: "Character".into(),
                chapter_id: "chapter-0".into(),
                chapter_order: 0,
                summary_revision_id: EntityId::new_v4(),
            }],
            1,
        )
        .unwrap();
    let character = storage.list_illustration_characters(project).unwrap()[0].id;
    let image = storage
        .store_image_asset(
            &ImageAssetRequest {
                project_id: project,
                purpose: "character".into(),
                target_id: Some(character.to_string()),
                mime_type: "image/png".into(),
                width: 1,
                height: 1,
                requested_size: None,
                origin_style_group: None,
                prompt_draft_id: None,
                provenance: json!({"test":true}),
            },
            b"original portrait",
        )
        .unwrap();
    for scene in ["scene-1", "scene-2"] {
        place(&storage, project, &image, scene);
    }
    (dir, storage, project, character, image)
}

fn place(storage: &Storage, project: EntityId, image: &ImageAsset, scene: &str) {
    let source = storage.get_source_for_project(project).unwrap();
    storage
        .save_illustration_placement(&IllustrationPlacement {
            id: EntityId::new_v4(),
            project_id: project,
            scene_id: scene.into(),
            asset_id: image.id,
            source: IllustrationSourceBinding {
                source_id: source.id,
                source_revision: 1,
                split_revision: 1,
                chapter_id: scene.into(),
                chapter_hash: "source-hash".into(),
                summary_revision_id: EntityId::new_v4(),
                candidate_id: scene.into(),
                start_byte: Some(0),
                end_byte: Some(5),
            },
            output_hash: "output-hash".into(),
            rewrite_revision_id: None,
            after_byte: 5,
            manual: false,
            caption: "Caption".into(),
            ordinal: 0,
            status: "resolved".into(),
        })
        .unwrap();
}

fn portrait_state(storage: &Storage, project: EntityId) -> serde_json::Value {
    json!({"characters":storage.list_illustration_characters(project).unwrap(),"assets":storage.list_image_assets(project).unwrap(),"placements":storage.list_illustration_placements(project).unwrap(),"cover":storage.image_cover(project).unwrap()})
}

#[test]
fn asset_deletion_atomically_removes_every_placement_and_primary_while_preserving_other_data() {
    let (dir, storage, project, character, image) = fixture();
    let other = storage
        .store_image_asset(
            &ImageAssetRequest {
                project_id: project,
                purpose: "scene".into(),
                target_id: Some("unrelated".into()),
                mime_type: "image/png".into(),
                width: 1,
                height: 1,
                requested_size: None,
                origin_style_group: None,
                prompt_draft_id: None,
                provenance: json!({"keep":true}),
            },
            b"unrelated original",
        )
        .unwrap();
    place(&storage, project, &other, "unrelated");
    let original_other = storage
        .list_illustration_placements(project)
        .unwrap()
        .into_iter()
        .find(|p| p.asset_id == other.id)
        .unwrap();
    storage.delete_image_asset(project, image.id).unwrap();
    storage.delete_image_asset(project, image.id).unwrap();
    assert!(storage.get_image_asset(project, image.id).is_err());
    assert_eq!(
        storage.list_illustration_placements(project).unwrap(),
        vec![original_other.clone()]
    );
    assert_eq!(
        storage.list_illustration_characters(project).unwrap()[0].primary_portrait_asset_id,
        None
    );
    assert_eq!(storage.get_image_asset(project, other.id).unwrap(), other);
    assert_eq!(
        storage.read_blob(&other.blob_hash).unwrap(),
        b"unrelated original"
    );
    let source = storage.get_source_for_project(project).unwrap();
    assert_eq!(
        storage.read_source_revision_text(source.id, 1).unwrap(),
        "Unchanged original prose"
    );
    assert!(storage.read_blob(&image.blob_hash).is_err());
    drop(storage);
    let reopened = Storage::open(dir.path().join("book.db"), dir.path().join("blobs")).unwrap();
    assert_eq!(
        reopened.list_illustration_characters(project).unwrap()[0].id,
        character
    );
    assert_eq!(
        reopened.list_illustration_characters(project).unwrap()[0].primary_portrait_asset_id,
        None
    );
    assert_eq!(
        reopened.list_illustration_placements(project).unwrap(),
        vec![original_other]
    );
}

#[test]
fn active_image_and_prompt_references_reject_deletion_without_partial_unbinding() {
    for status in ["queued", "sent", "running", "unknown"] {
        let (_dir, storage, project, _character, image) = fixture();
        let request:ImageJobRequest=serde_json::from_value(json!({"projectId":project,"purpose":"cover","mode":"image_to_image","requestId":"active-ref","modelId":EntityId::new_v4(),"effectivePrompt":"Keep the original","referenceAssetIds":[image.id],"referenceBindings":[{"ordinal":1,"characterId":null,"assetId":image.id,"blobHash":image.blob_hash}]})).unwrap();
        let job = ImageGenerationJob {
            id: EntityId::new_v4(),
            project_id: project,
            request_id: request.request_id.clone(),
            request_hash: "frozen".into(),
            request,
            status: status.into(),
            error: None,
            asset_id: None,
            created_at: now(),
            updated_at: now(),
        };
        storage.create_image_job(&job).unwrap();
        let before = portrait_state(&storage, project);
        assert!(
            storage
                .delete_image_asset(project, image.id)
                .unwrap_err()
                .to_string()
                .contains("ILLUSTRATION_ASSET_IN_USE")
        );
        assert_eq!(portrait_state(&storage, project), before);
        assert_eq!(
            storage.read_blob(&image.blob_hash).unwrap(),
            b"original portrait"
        );
        storage
            .transition_image_job(
                job.id,
                &[status],
                if status == "unknown" {
                    "abandoned"
                } else {
                    "cancelled"
                },
                None,
                None,
            )
            .unwrap();
        storage.delete_image_asset(project, image.id).unwrap();
        assert!(
            storage
                .list_illustration_placements(project)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            serde_json::to_value(storage.get_image_job(job.id).unwrap().request).unwrap(),
            serde_json::to_value(&job.request).unwrap()
        );
    }
    for status in ["queued", "running"] {
        let (_dir, storage, project, _character, image) = fixture();
        let input:IllustrationInput=serde_json::from_value(json!({"projectId":project,"purpose":"cover","mode":"image_to_image","referenceAssetIds":[image.id]})).unwrap();
        let task = storage
            .begin_illustration_prompt_task(project, "prompt-ref", "frozen", &input)
            .unwrap();
        if status == "running" {
            let context = IllustrationPromptContext {
                project_id: project,
                purpose: "cover".into(),
                mode: "image_to_image".into(),
                style_id: None,
                model_scope: "dedicated_prompt".into(),
                model_id: None,
                model_revision: None,
                settings_revision: 0,
                source_id: storage.get_source_for_project(project).unwrap().id,
                source_revision: 1,
                split_revision: 1,
                material: "Frozen".into(),
                source_references: vec![],
                references: vec![],
                available_chapters: 1,
                included_chapters: 1,
                context_hash: "frozen".into(),
                template_version: "illustration-draft-v5".into(),
                prompt_template: None,
                material_budget: None,
                material_coverage: None,
            };
            storage
                .freeze_illustration_prompt_task(task.id, &context, true)
                .unwrap();
        }
        let before = portrait_state(&storage, project);
        assert!(
            storage
                .delete_image_asset(project, image.id)
                .unwrap_err()
                .to_string()
                .contains("ILLUSTRATION_ASSET_IN_USE")
        );
        assert_eq!(portrait_state(&storage, project), before);
        storage
            .finish_illustration_prompt_task(task.id, "cancelled", None, None, None)
            .unwrap();
        storage.delete_image_asset(project, image.id).unwrap();
        assert_eq!(
            storage
                .get_illustration_prompt_task(task.id)
                .unwrap()
                .input
                .reference_asset_ids,
            vec![image.id]
        );
    }
}

#[test]
fn cover_deletion_is_scoped_and_foreign_current_references_block_every_local_change() {
    let (_dir, storage, project, _character, image) = fixture();
    let other = storage.create_project("Other project").unwrap().id;
    assert!(matches!(
        storage.delete_image_asset(other, image.id),
        Err(StorageError::NotFound { .. })
    ));
    let before = portrait_state(&storage, project);
    // A legacy/corrupt cross-project placement must never be silently removed.
    place(&storage, project, &image, "foreign-guard");
    storage
        .lock()
        .unwrap()
        .execute(
            "UPDATE illustration_placements SET project_id=?1 WHERE scene_id='foreign-guard'",
            [other.to_string()],
        )
        .unwrap();
    assert!(
        storage
            .delete_image_asset(project, image.id)
            .unwrap_err()
            .to_string()
            .contains("其他项目")
    );
    assert_eq!(portrait_state(&storage, project), before);
    assert_eq!(
        storage
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM illustration_placements WHERE project_id=?1",
                [other.to_string()],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
    storage
        .lock()
        .unwrap()
        .execute(
            "DELETE FROM illustration_placements WHERE project_id=?1",
            [other.to_string()],
        )
        .unwrap();
    let cover = storage
        .store_image_asset(
            &ImageAssetRequest {
                project_id: project,
                purpose: "cover".into(),
                target_id: None,
                mime_type: "image/png".into(),
                width: 1,
                height: 1,
                requested_size: None,
                origin_style_group: None,
                prompt_draft_id: None,
                provenance: json!({}),
            },
            b"cover image",
        )
        .unwrap();
    storage.set_image_cover(project, Some(cover.id)).unwrap();
    storage.delete_image_asset(project, cover.id).unwrap();
    assert!(storage.image_cover(project).unwrap().is_none());
    storage.delete_image_asset(project, cover.id).unwrap();
    assert_eq!(portrait_state(&storage, project), before);
}
