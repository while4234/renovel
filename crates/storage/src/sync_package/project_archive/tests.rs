use renovel_domain::{ImageAssetRequest, ProjectCreationRequest};
use tempfile::TempDir;

use super::*;
use crate::{RewriteCheckpointUpsert, SummaryChapterSpec};

fn database(root: &TempDir, name: &str) -> Storage {
    let root = root.path().join(name);
    Storage::open(root.join("book.db"), root.join("blobs")).unwrap()
}

#[test]
fn project_metadata_budget_allows_two_gib_per_project_with_a_separate_expanded_limit() {
    let two_gib = 2 * 1024 * 1024 * 1024;
    let mut budget = EntryBudget {
        bytes: 0,
        entries: 0,
    };
    assert!(matches!(
        budget.add_project_metadata(two_gib + 1),
        Err(ProjectArchiveError::ProjectMetadataTooLarge)
    ));
    for _ in 0..2 {
        budget.add_project_metadata(two_gib).unwrap();
    }
    assert!(matches!(
        budget.add_project_metadata(1),
        Err(ProjectArchiveError::TooLarge)
    ));
}

#[test]
fn project_archive_round_trips_selected_content_and_reopens_without_sync() {
    let root = TempDir::new().unwrap();
    let origin = database(&root, "from");
    let target = database(&root, "to");
    let source = origin.ensure_wizard_source(EntityId::new_v4()).unwrap();
    let raw = "第一章 出发\n向导带上地图。";
    let revision = origin
        .append_source_revision(source.id, 0, raw.as_bytes(), "UTF-8")
        .unwrap();
    let split = br#"{"nodes":[{"id":"chapter-1","kind":"chapter","text":"Chapter one"}]}"#;
    origin
        .append_split_revision(source.id, 1, "split", "{}", split, 1, 1)
        .unwrap();
    let inactive_copy = target.create_project("地图").unwrap();
    let local_model = origin.create_model(
        "mock", "story-model", "故事模型",
        r#"{"baseUrl":"https://original.invalid","credentialRef":"local-only","temperature":0.7}"#,
    ).unwrap();
    let summary_model = origin
        .create_model(
            "mock-summary",
            "summary-model",
            "总结模型",
            r#"{"baseUrl":"https://summary.invalid","credentialRef":"summary-only"}"#,
        )
        .unwrap();
    let (template, _) = origin
        .create_template_with_revision("章节模板", None, b"{}")
        .unwrap();
    origin
        .create_template_with_revision("其他模板", None, b"{}")
        .unwrap();
    let project = origin
        .create_project_snapshot(&ProjectCreationRequest {
            project_name: "地图".into(),
            source_id: source.id,
            source_revision: 1,
            split_revision: 1,
            model_id: local_model.id,
            template_id: template.id,
            template_revision: 1,
            mode: "automatic".into(),
            concurrency: 2,
            target_characters: 300,
            config_json: r#"{"apiKey":"never-archive-this"}"#.into(),
            idempotency_key: "original-wizard".into(),
        })
        .unwrap()
        .project_id;
    let settings = origin.get_or_create_project_settings(project).unwrap();
    let mut ai = serde_json::from_str::<Value>(&settings.ai_json).unwrap();
    ai["summaryModelId"] = json!(summary_model.id);
    origin
        .save_project_settings(
            project,
            settings.revision,
            &settings.base_json,
            &ai.to_string(),
            &settings.strategy_json,
            &settings.config_json,
            &[],
        )
        .unwrap();
    let other = origin.create_project("选中的空项目").unwrap().id;
    origin.create_project("未选中的项目").unwrap();
    let image = origin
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
                provenance: json!({ "kind": "test" }),
            },
            b"cover bytes",
        )
        .unwrap();
    origin.set_image_cover(project, Some(image.id)).unwrap();
    origin
        .store_image_asset(
            &ImageAssetRequest {
                project_id: other,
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
            b"cover bytes",
        )
        .unwrap();
    origin
        .upsert_rewrite_checkpoint(&RewriteCheckpointUpsert {
            project_id: project,
            source_id: source.id,
            source_revision: 1,
            split_revision: 1,
            chapter_id: "chapter-1".into(),
            window_id: "window-1".into(),
            kind: "scene".into(),
            status: "succeeded".into(),
            retry_count: 1,
            structural_fingerprint: json!({"source":{"id":source.id}}).to_string(),
            allocation: None,
            replacement: Some("已有创作成果".into()),
            expected_original_hash: Some("original".into()),
            input_hash: Some("input".into()),
            response_hash: Some("response".into()),
            model_id: Some(local_model.id.to_string()),
            model_revision: Some(1),
            template_id: Some(template.id.to_string()),
            template_revision: Some(1),
            generation_context: json!({}),
            error: None,
        })
        .unwrap();
    let run = origin
        .start_summary_run(
            project,
            source.id,
            1,
            1,
            &revision.blob_hash,
            "test-snapshot",
            "{}",
            "running-summary",
            &[SummaryChapterSpec {
                chapter_id: "chapter-1".into(),
                chapter_order: 0,
                source_hash: "test-chapter".into(),
            }],
        )
        .unwrap();
    let task = &origin.list_summary_chapters(run.id).unwrap()[0];
    let summary = origin
        .append_summary_revision(
            task.id,
            "succeeded",
            "succeeded",
            "succeeded",
            Some("{}"),
            Some("{}"),
            None,
            None,
            true,
        )
        .unwrap();
    let bindings = [("chapter-1".into(), summary.id)];
    for _ in 0..2 {
        origin
            .append_approved_scene_set(
                project,
                source.id,
                1,
                1,
                run.id,
                &revision.blob_hash,
                r#"{"scenes":[],"reviewed":[],"categoryRules":[]}"#,
                &json!([summary.id]).to_string(),
                &bindings,
            )
            .unwrap();
    }

    for result in ["早期改写", "当前改写"] {
        let patch_set = renovel_domain::PatchSet {
            plan_id: "plan".into(),
            chapter_id: "chapter-1".into(),
            source_hash: revision.blob_hash.clone(),
            original_hash: revision.blob_hash.clone(),
            result_hash: sync_sha256_hex(result.as_bytes()),
            quality_status: "passed".into(),
            patches: Vec::new(),
            budget: None,
        };
        origin
            .append_rewrite_revision(
                project,
                source.id,
                1,
                1,
                "chapter-1",
                &revision.blob_hash,
                "plan",
                "input",
                result,
                &patch_set,
                result,
                "passed",
            )
            .unwrap();
    }
    origin
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO export_snapshots(id, project_id, source_id, source_revision, split_revision,
                source_hash, mode, snapshot_hash, snapshot_json, created_at)
             VALUES (?1, ?2, ?3, 1, 1, ?4, 'selected', 'previous-export', '{}', 1)",
            params![EntityId::new_v4().to_string(), project.to_string(), source.id.to_string(), revision.blob_hash],
        )
        .unwrap();
    let position = ProjectReaderProgress {
        chapter_id: "chapter-1".into(),
        index: Some(0),
    };
    let archive = origin.project_archive_file().unwrap();
    let mut contents = origin
        .write_project_archive(
            &[project, other],
            &BTreeMap::from([(project, position.clone())]),
            archive.reopen().unwrap(),
        )
        .unwrap();
    let mut zip = ZipArchive::new(&mut contents).unwrap();
    let mut metadata = String::new();
    zip.by_name(&project_path(project))
        .unwrap()
        .read_to_string(&mut metadata)
        .unwrap();
    assert!(!metadata.contains("never-archive-this"));
    assert!(!metadata.contains("local-only"));
    assert!(!metadata.contains("original.invalid"));
    assert!(!metadata.contains("其他模板"));
    assert!(!metadata.contains("syncKey"));
    assert_eq!(
        zip.file_names()
            .filter(|name| name.ends_with(&image.blob_hash))
            .count(),
        1
    );
    assert_eq!(
        zip.file_names()
            .filter(|name| name.starts_with("projects/"))
            .count(),
        2
    );

    let cases = target
        .import_project_archive(archive.reopen().unwrap())
        .unwrap();
    let imported = cases[0].project_id;
    assert_eq!(cases[0].reader_progress, Some(position));
    assert_eq!(cases[0].name, "地图（导入）");
    assert!(cases[0].models_need_setup);
    assert!(target.get_model_record(local_model.id).is_ok());
    assert!(target.get_model_record(summary_model.id).is_ok());
    assert!(target.list_model_records().unwrap().is_empty());
    assert_eq!(target.get_project(inactive_copy.id).unwrap().name, "地图");
    assert_eq!(target.list_projects().unwrap().len(), 3);
    assert_ne!(imported, project);
    let replay = target
        .import_project_archive(archive.reopen().unwrap())
        .unwrap();
    assert!(replay.iter().all(|project| project.already_imported));
    assert_eq!(target.list_projects().unwrap().len(), 3);
    assert_eq!(
        origin.list_summary_runs(project).unwrap()[0].status,
        "running"
    );
    drop(target);

    let target = database(&root, "to");
    let source = target.get_source_for_project(imported).unwrap();
    assert_eq!(target.read_source_revision_text(source.id, 1).unwrap(), raw);
    assert_eq!(target.read_split_revision(source.id, 1).unwrap(), split);
    let run = &target.list_summary_runs(imported).unwrap()[0];
    let approvals = target.list_approved_scene_sets(run.id).unwrap();
    assert_eq!(approvals.len(), 1);
    assert_eq!(approvals[0].revision, 2);
    assert_eq!(approvals[0].status, "current");
    assert_eq!(approvals[0].summary_revision_ids.len(), 1);
    let revisions = target
        .list_rewrite_revisions(source.id, 1, "chapter-1")
        .unwrap();
    assert_eq!(revisions.len(), 1);
    assert_eq!(
        target.read_rewrite_revision_text(revisions[0].id).unwrap(),
        "当前改写"
    );
    assert!(target.list_export_snapshots(imported).unwrap().is_empty());
    assert_eq!(origin.list_export_snapshots(project).unwrap().len(), 1);
    let snapshot = target.get_project_snapshot(imported).unwrap();
    assert_eq!(
        target
            .read_template_revision(snapshot.template_id, 1)
            .unwrap(),
        b"{}"
    );
    assert_eq!(
        target.list_summary_runs(imported).unwrap()[0].status,
        "paused"
    );
    let product = target
        .list_rewrite_checkpoints(imported, source.id, 1, 1, None, None, None)
        .unwrap()
        .remove(0);
    assert_eq!(product.replacement.as_deref(), Some("已有创作成果"));
    assert_eq!(
        serde_json::from_str::<Value>(&product.structural_fingerprint).unwrap()["source"]["id"],
        source.id.to_string()
    );
    let cover = target.image_cover(imported).unwrap().unwrap();
    assert_ne!(cover.id, image.id);
    assert_eq!(target.read_blob(&cover.blob_hash).unwrap(), b"cover bytes");
    assert!(
        target
            .lock()
            .unwrap()
            .query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM sync_project_keys)",
                [],
                |row| row.get::<_, bool>(0),
            )
            .unwrap()
    );
}

#[test]
fn project_archive_reuses_matching_template_and_model_records() {
    let root = TempDir::new().unwrap();
    let origin = database(&root, "origin-matching");
    let target = database(&root, "target-matching");
    let source = origin.ensure_wizard_source(EntityId::new_v4()).unwrap();
    origin
        .append_source_revision(source.id, 0, "第一章\n正文".as_bytes(), "UTF-8")
        .unwrap();
    origin
        .append_split_revision(
            source.id,
            1,
            "matching-split",
            "{}",
            br#"{"nodes":[{"id":"chapter-1","kind":"chapter"}]}"#,
            1,
            1,
        )
        .unwrap();
    let model_config =
        r#"{"provider":"custom","modelId":"matching-model","modelName":"matching-model"}"#;
    let model = origin
        .create_model("custom", "matching-model", "同名模型", model_config)
        .unwrap();
    let (template, revision) = origin
        .create_template_with_revision("同名模板", None, br#"{"prompt":"same"}"#)
        .unwrap();
    let project = origin
        .create_project_snapshot(&ProjectCreationRequest {
            project_name: "匹配依赖项目".into(),
            source_id: source.id,
            source_revision: 1,
            split_revision: 1,
            model_id: model.id,
            template_id: template.id,
            template_revision: revision.revision,
            mode: "automatic".into(),
            concurrency: 1,
            target_characters: 300,
            config_json: "{}".into(),
            idempotency_key: "matching-dependencies".into(),
        })
        .unwrap()
        .project_id;

    let local_model = target
        .create_model("custom", "matching-model", "同名模型", model_config)
        .unwrap();
    let (local_template, _) = target
        .create_template_with_revision("同名模板", None, br#"{"prompt":"same"}"#)
        .unwrap();
    let archive = origin
        .write_project_archive(&[project], &BTreeMap::new(), tempfile::tempfile().unwrap())
        .unwrap();

    let imported = target.import_project_archive(archive).unwrap();
    let snapshot = target.get_project_snapshot(imported[0].project_id).unwrap();
    assert_eq!(snapshot.model_id, local_model.id);
    assert_eq!(snapshot.template_id, local_template.id);
    assert_eq!(
        target
            .list_model_records()
            .unwrap()
            .iter()
            .filter(|record| record.model.display_name == "同名模型")
            .count(),
        1
    );
    assert_eq!(
        target
            .list_templates(false)
            .unwrap()
            .iter()
            .filter(|template| template.name == "同名模板")
            .count(),
        1
    );
}

#[test]
fn archive_skips_unavailable_unbound_template_history_and_keeps_used_revisions() {
    let root = TempDir::new().unwrap();
    let origin = database(&root, "legacy");
    let target = database(&root, "receiver");
    let project = origin.create_project("Book with older templates").unwrap();
    let shared_external_id = "template-from-synced-settings";
    let (template, unused) = origin
        .create_template_with_revision("Project template", Some(shared_external_id), b"old")
        .unwrap();
    let (local, _) = target
        .create_template_with_revision("Project template", Some(shared_external_id), b"local")
        .unwrap();
    let bound = origin
        .append_template_revision(template.id, 1, b"project prompt")
        .unwrap();
    let current = origin
        .append_template_revision(template.id, 2, b"current prompt")
        .unwrap();
    origin
        .create_template_snapshot(project.id, template.id, bound.revision)
        .unwrap();
    fs::remove_file(origin.blobs.path_for(&unused.blob_hash)).unwrap();

    let export = || {
        origin.write_project_archive(
            &[project.id],
            &BTreeMap::new(),
            tempfile::tempfile().unwrap(),
        )
    };
    let imported = target.import_project_archive(export().unwrap()).unwrap();
    let snapshots = target
        .list_template_snapshots(imported[0].project_id)
        .unwrap();
    assert_eq!(snapshots.len(), 1);
    let imported_template = snapshots[0].template_id;
    assert_eq!(imported_template, local.id);
    assert_eq!(
        target.read_template_revision(local.id, 1).unwrap(),
        b"local"
    );
    let local_current: i64 = target
        .lock()
        .unwrap()
        .query_row(
            "SELECT current_revision FROM templates WHERE id = ?1",
            [local.id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(local_current, 1);
    assert_eq!(
        target.read_template_revision(imported_template, 2).unwrap(),
        b"project prompt"
    );
    assert_eq!(
        target.read_template_revision(imported_template, 3).unwrap(),
        b"current prompt"
    );

    fs::remove_file(origin.blobs.path_for(&current.blob_hash)).unwrap();
    assert!(matches!(export(), Err(ProjectArchiveError::Invalid(_))));
    origin.put_blob(b"current prompt").unwrap();
    fs::remove_file(origin.blobs.path_for(&bound.blob_hash)).unwrap();
    assert!(matches!(export(), Err(ProjectArchiveError::Invalid(_))));
}

#[test]
fn project_archive_restores_a_soft_deleted_same_name_template_without_copy() {
    let root = TempDir::new().unwrap();
    let origin = database(&root, "deleted-origin");
    let target = database(&root, "deleted-target");
    let project = origin.create_project("Deleted dependency project").unwrap();
    let (source_template, source_revision) = origin
        .create_template_with_revision("same name", None, b"imported content")
        .unwrap();
    origin
        .create_template_snapshot(project.id, source_template.id, source_revision.revision)
        .unwrap();
    let (local_template, _) = target
        .create_template_with_revision("same name", None, b"local content")
        .unwrap();
    target.soft_delete_template(local_template.id, 1).unwrap();

    let archive = origin
        .write_project_archive(
            &[project.id],
            &BTreeMap::new(),
            tempfile::tempfile().unwrap(),
        )
        .unwrap();
    let imported = target.import_project_archive(archive).unwrap();
    let snapshot = target
        .list_template_snapshots(imported[0].project_id)
        .unwrap()
        .remove(0);
    assert_eq!(snapshot.template_id, local_template.id);
    assert_eq!(
        target
            .list_templates(false)
            .unwrap()
            .iter()
            .filter(|t| t.name == "same name")
            .count(),
        1
    );
    assert_eq!(
        target
            .read_template_revision(local_template.id, snapshot.template_revision)
            .unwrap(),
        b"imported content"
    );
    assert!(!target.template_is_deleted(local_template.id).unwrap());
}

#[test]
fn malformed_second_project_rolls_back_the_archive() {
    let root = TempDir::new().unwrap();
    let origin = database(&root, "before");
    let target = database(&root, "after");
    let existing = target.create_project("Local work").unwrap();
    let first = origin.create_project("First book").unwrap();
    let original = origin.create_source(first.id).unwrap();
    let bytes = b"first book contents";
    let blob = origin
        .append_source_revision(original.id, 0, bytes, "UTF-8")
        .unwrap();
    let second = origin.create_project("Second book").unwrap();
    let package = origin
        .write_project_archive(
            &[first.id, second.id],
            &BTreeMap::new(),
            tempfile::tempfile().unwrap(),
        )
        .unwrap();
    let mut source = ZipArchive::new(package).unwrap();
    let mut altered = ZipWriter::new(tempfile::tempfile().unwrap());
    for index in 0..source.len() {
        let mut entry = source.by_index(index).unwrap();
        altered
            .start_file(entry.name(), SimpleFileOptions::default())
            .unwrap();
        if entry.name() == project_path(second.id) {
            let mut document: Value = serde_json::from_reader(entry).unwrap();
            document["project"]["tables"]["projects"][0]["unexpected"] = json!(true);
            serde_json::to_writer(&mut altered, &document).unwrap();
        } else {
            io::copy(&mut entry, &mut altered).unwrap();
        }
    }
    assert!(
        target
            .import_project_archive(altered.finish().unwrap())
            .is_err()
    );
    assert_eq!(
        target
            .list_projects()
            .unwrap()
            .into_iter()
            .map(|project| project.id)
            .collect::<Vec<_>>(),
        vec![existing.id]
    );
    assert!(!target.blobs.path_for(&blob.blob_hash).exists());
}
