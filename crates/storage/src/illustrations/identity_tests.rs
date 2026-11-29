use super::*;
use renovel_sync::SyncScope;
use serde_json::json;
use tempfile::TempDir;

fn fixture() -> (TempDir, Storage, EntityId) {
    let directory = TempDir::new().unwrap();
    let storage = Storage::open(
        directory.path().join("book.db"),
        directory.path().join("blobs"),
    )
    .unwrap();
    let project = storage
        .create_project("Identity migration fixture")
        .unwrap()
        .id;
    let source = storage.create_source(project).unwrap();
    storage
        .append_source_revision(source.id, 0, b"Source stays unchanged", "UTF-8")
        .unwrap();
    (directory, storage, project)
}

fn old_character(storage: &Storage, project: EntityId, name: &str, edited: bool) -> EntityId {
    let id = EntityId::new_v4();
    storage.lock().unwrap().execute(
        "INSERT INTO illustration_characters(id,project_id,name,name_key,aliases_json,description,first_chapter_order,user_edited) VALUES(?1,?2,?3,?4,'[]',?5,0,?6)",
        params![id.to_string(),project.to_string(),name,name.to_lowercase(),format!("Description of {name}"),edited],
    ).unwrap();
    id
}

fn image_request(project: EntityId, character: EntityId) -> ImageAssetRequest {
    ImageAssetRequest {
        project_id: project,
        purpose: "character".into(),
        target_id: Some(character.to_string()),
        mime_type: "image/png".into(),
        width: 1,
        height: 1,
        requested_size: None,
        origin_style_group: Some("japanese_anime".into()),
        prompt_draft_id: None,
        provenance: json!({"originalCharacterId":character,"frozen":true}),
    }
}

fn observe(name: &str, chapter: i64) -> CharacterObservation {
    CharacterObservation {
        name: name.into(),
        description: "Known character".into(),
        chapter_id: format!("chapter-{chapter}"),
        chapter_order: chapter,
        summary_revision_id: EntityId::new_v4(),
    }
}

fn package(storage: &Storage, project: EntityId) -> super::super::SyncEntityRecord {
    storage
        .list_sync_entities(&[SyncScope::Projects])
        .unwrap()
        .into_iter()
        .find(|row| row.entity_id == project.to_string())
        .unwrap()
}

fn assert_occurrence_foreign_keys(storage: &Storage) {
    let connection = storage.lock().unwrap();
    let violations = connection
        .prepare("PRAGMA foreign_key_check(illustration_character_occurrences)")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(violations.is_empty(), "{violations:?}");
}

#[test]
fn schema_26_merges_legacy_libraries_without_rewriting_frozen_history_and_completes_old_job() {
    let (directory, storage, project) = fixture();
    let names = [
        "梵真诀（别名路人一）",
        "路人一",
        "梵真诀",
        "梵真诀（又名路人一）",
        "梵真诀（化名“路人一”）",
        "梵真诀（化名路人一）",
    ];
    let ids = names
        .iter()
        .enumerate()
        .map(|(i, name)| old_character(&storage, project, name, i == 2))
        .collect::<Vec<_>>();
    let canonical = ids[2];
    let images = ids
        .iter()
        .enumerate()
        .map(|(i, id)| {
            storage
                .store_image_asset(
                    &image_request(project, *id),
                    format!("original-image-{i}").as_bytes(),
                )
                .unwrap()
        })
        .collect::<Vec<_>>();
    let source = storage.get_source_for_project(project).unwrap();
    let scene = IllustrationSceneDraft {
        project_id: project,
        scene_id: "existing-scene".into(),
        source: IllustrationSourceBinding {
            source_id: source.id,
            source_revision: 1,
            split_revision: 1,
            chapter_id: "chapter-0".into(),
            chapter_hash: "source-hash".into(),
            summary_revision_id: EntityId::new_v4(),
            candidate_id: "existing-scene".into(),
            start_byte: Some(0),
            end_byte: Some(5),
        },
        description: "Keep this drawing requirement".into(),
        character_ids: vec![canonical, ids[1]],
        characters_confirmed: true,
        revision: 1,
    };
    storage.save_illustration_scene_draft(&scene, 0).unwrap();
    let binding = ImageReferenceBinding {
        ordinal: 1,
        character_id: Some(ids[1]),
        asset_id: images[1].id,
        blob_hash: images[1].blob_hash.clone(),
    };
    let draft = ImagePromptDraft {
        id: EntityId::new_v4(),
        project_id: project,
        target_id: Some(ids[1].to_string()),
        draft_key: format!("character:{}", ids[1]),
        revision: 1,
        purpose: "character".into(),
        mode: "image_to_image".into(),
        style_id: None,
        generated_prompt: "Keep the existing identity".into(),
        effective_prompt: "Keep the existing identity".into(),
        effective_prompt_hash: "frozen-prompt-hash".into(),
        created_at: now(),
        context: IllustrationPromptContext {
            project_id: project,
            purpose: "character".into(),
            mode: "image_to_image".into(),
            style_id: None,
            model_scope: "project".into(),
            model_id: None,
            model_revision: None,
            settings_revision: 0,
            source_id: source.id,
            source_revision: 1,
            split_revision: 1,
            material: "Frozen original summary".into(),
            source_references: vec![],
            references: vec![binding.clone()],
            available_chapters: 2,
            included_chapters: 1,
            context_hash: "frozen-context".into(),
            template_version: "illustration-prompt-v4".into(),
            prompt_template: None,
            material_budget: None,
            material_coverage: None,
        },
    };
    storage.append_image_prompt_draft(&draft, 0).unwrap();
    let request:ImageJobRequest=serde_json::from_value(json!({
        "projectId":project,"purpose":"character","targetId":ids[1],"mode":"image_to_image",
        "requestId":"legacy-running-request","modelId":EntityId::new_v4(),"effectivePrompt":"Keep the existing identity",
        "promptDraftId":draft.id,"referenceAssetIds":[images[1].id],"referenceBindings":[binding],
        "parameters":{"remoteModelId":"frozen-remote-model"}
    })).unwrap();
    let job = ImageGenerationJob {
        id: EntityId::new_v4(),
        project_id: project,
        request_id: request.request_id.clone(),
        request_hash: "frozen-intent".into(),
        request,
        status: "sent".into(),
        error: None,
        asset_id: None,
        created_at: now(),
        updated_at: now(),
    };
    storage.create_image_job(&job).unwrap();
    {
        let connection = storage.lock().unwrap();
        connection
            .execute(
                "INSERT INTO illustration_project_state VALUES(?1,2)",
                [project.to_string()],
            )
            .unwrap();
        for (i, id) in ids.iter().enumerate() {
            connection.execute("INSERT INTO illustration_character_occurrences VALUES(?1,?2,?3,?4,?5,'observed')",params![project.to_string(),id.to_string(),format!("chapter-{}",i%2),EntityId::new_v4().to_string(),(i%2) as i64]).unwrap();
        }
        connection.execute_batch("DROP TABLE illustration_character_redirects; DELETE FROM schema_migrations WHERE version>=26;").unwrap();
    }
    let frozen_request = serde_json::to_value(&job.request).unwrap();
    let frozen_draft = serde_json::to_value(&draft).unwrap();
    drop(storage);
    let upgraded = Storage::open(
        directory.path().join("book.db"),
        directory.path().join("blobs"),
    )
    .unwrap();
    assert_eq!(upgraded.schema_version().unwrap(), crate::SCHEMA_VERSION);
    // Assert immediately after the FK-disabled migration. A refresh would
    // rebuild occurrences and hide the old-ID rows left by early schema26.
    assert_occurrence_foreign_keys(&upgraded);
    let characters = upgraded.list_illustration_characters(project).unwrap();
    assert_eq!(characters.len(), 1);
    assert_eq!(characters[0].id, canonical);
    assert_eq!(characters[0].name, "梵真诀");
    assert_eq!(characters[0].appearance_chapters, 2);
    assert_eq!(characters[0].appearance_probability, 1.0);
    assert_eq!(characters[0].primary_portrait_asset_id, Some(images[2].id));
    assert_eq!(
        upgraded
            .illustration_character_redirects(project)
            .unwrap()
            .len(),
        5
    );
    for (i, id) in ids.iter().enumerate() {
        assert_eq!(
            upgraded
                .canonical_illustration_character_id(project, *id)
                .unwrap(),
            canonical
        );
        let image = upgraded.get_image_asset(project, images[i].id).unwrap();
        assert_eq!(image.target_id, Some(canonical.to_string()));
        assert_eq!(image.provenance, images[i].provenance);
        assert_eq!(
            upgraded.read_blob(&image.blob_hash).unwrap(),
            format!("original-image-{i}").as_bytes()
        );
    }
    assert_eq!(
        serde_json::to_value(upgraded.get_image_prompt_draft(draft.id).unwrap()).unwrap(),
        frozen_draft
    );
    assert_eq!(
        serde_json::to_value(upgraded.get_image_job(job.id).unwrap().request).unwrap(),
        frozen_request
    );
    let scene = upgraded
        .illustration_scene_draft(project, "existing-scene")
        .unwrap()
        .unwrap();
    assert_eq!(scene.character_ids, vec![canonical]);
    assert!(!scene.characters_confirmed);
    assert_eq!(scene.description, "Keep this drawing requirement");
    let mut publication = image_request(project, ids[1]);
    publication.prompt_draft_id = Some(draft.id);
    let completed = upgraded
        .complete_image_job(job.id, &publication, b"late-real-output")
        .unwrap();
    assert_eq!(completed.target_id, Some(canonical.to_string()));
    assert_eq!(
        serde_json::to_value(upgraded.get_image_job(job.id).unwrap().request).unwrap(),
        frozen_request
    );
    assert_eq!(
        upgraded.get_image_job(job.id).unwrap().request_hash,
        "frozen-intent"
    );
    assert_eq!(upgraded.list_image_assets(project).unwrap().len(), 7);

    let immediate_peer_dir = TempDir::new().unwrap();
    let immediate_peer = Storage::open(
        immediate_peer_dir.path().join("peer.db"),
        immediate_peer_dir.path().join("blobs"),
    )
    .unwrap();
    immediate_peer
        .apply_sync_entity(&package(&upgraded, project))
        .unwrap();
    assert_occurrence_foreign_keys(&immediate_peer);
    assert_eq!(
        immediate_peer
            .list_illustration_characters(project)
            .unwrap(),
        upgraded.list_illustration_characters(project).unwrap()
    );

    let observations = names
        .iter()
        .enumerate()
        .map(|(i, name)| observe(name, (i % 2) as i64))
        .collect::<Vec<_>>();
    upgraded
        .refresh_illustration_characters(project, &observations, 2)
        .unwrap();
    let first = upgraded.list_illustration_characters(project).unwrap();
    upgraded
        .refresh_illustration_characters(project, &observations, 2)
        .unwrap();
    assert_eq!(
        upgraded.list_illustration_characters(project).unwrap(),
        first
    );
    assert_eq!(first[0].id, canonical);
    assert_eq!(first[0].appearance_chapters, 2);
    let other = upgraded.create_project("Other project").unwrap().id;
    assert!(
        upgraded
            .canonical_illustration_character_id(other, ids[1])
            .is_err()
    );
    assert_eq!(
        upgraded.read_source_revision_text(source.id, 1).unwrap(),
        "Source stays unchanged"
    );

    upgraded
        .backup_to(directory.path().join("backup26"))
        .unwrap();
    let restored = Storage::restore_from(
        directory.path().join("backup26"),
        directory.path().join("restored.db"),
        directory.path().join("restored-blobs"),
    )
    .unwrap();
    assert_eq!(
        restored.illustration_character_redirects(project).unwrap(),
        upgraded.illustration_character_redirects(project).unwrap()
    );
    assert_eq!(
        restored.list_illustration_characters(project).unwrap(),
        first
    );
    assert_eq!(
        restored.read_blob(&completed.blob_hash).unwrap(),
        b"late-real-output"
    );
    let peer_dir = TempDir::new().unwrap();
    let peer = Storage::open(
        peer_dir.path().join("peer.db"),
        peer_dir.path().join("blobs"),
    )
    .unwrap();
    peer.import_sync_project_package(&package(&upgraded, project))
        .unwrap();
    assert_eq!(
        peer.illustration_character_redirects(project).unwrap(),
        upgraded.illustration_character_redirects(project).unwrap()
    );
    assert_eq!(peer.list_illustration_characters(project).unwrap(), first);
    assert_eq!(
        serde_json::to_value(peer.get_image_prompt_draft(draft.id).unwrap()).unwrap(),
        frozen_draft
    );
    assert_eq!(
        serde_json::to_value(peer.get_image_job(job.id).unwrap().request).unwrap(),
        frozen_request
    );
    assert_eq!(
        peer.read_blob(&completed.blob_hash).unwrap(),
        b"late-real-output"
    );
    peer.delete_project(project).unwrap();
    while peer.collect_pending_project_blobs(32).unwrap() == 32 {}
    assert!(
        peer.illustration_character_redirects(project)
            .unwrap()
            .is_empty()
    );
    assert!(peer.read_blob(&completed.blob_hash).is_err());
}

#[test]
fn exact_names_and_explicit_aliases_merge_but_occupations_and_similar_names_stay_separate() {
    let (_directory, storage, project) = fixture();
    let observations = [
        "梵真诀（路人一）",
        "路人一",
        "梵真诀 / 路人一",
        "梵真诀（化名“路人一”）",
        "梵真诀（化名路人一）",
        "李明（医生）",
        "李鸣（医生）",
        "医生",
        "Ａｄａ　Ｌｏｖｅｌａｃｅ",
        "ada lovelace",
        "陌生人（短发）",
    ]
    .iter()
    .enumerate()
    .map(|(i, name)| observe(name, (i % 2) as i64))
    .collect::<Vec<_>>();
    storage
        .refresh_illustration_characters(project, &observations, 2)
        .unwrap();
    let characters = storage.list_illustration_characters(project).unwrap();
    assert_eq!(characters.len(), 8);
    let hero = characters.iter().find(|c| c.name == "梵真诀").unwrap();
    assert_eq!(hero.appearance_chapters, 2);
    assert!(hero.aliases.iter().any(|name| name == "路人一"));
    assert_eq!(
        characters.iter().filter(|c| c.name.contains("李")).count(),
        2
    );
    assert!(characters.iter().any(|c| c.name == "医生"));
    let stranger = characters
        .iter()
        .find(|c| c.name == "陌生人(短发)")
        .unwrap();
    assert!(!stranger.aliases.iter().any(|name| name == "短发"));
    storage
        .refresh_illustration_characters(project, &observations, 2)
        .unwrap();
    assert_eq!(
        storage.list_illustration_characters(project).unwrap(),
        characters
    );
}

#[test]
fn automatic_canonical_name_uses_distinct_chapters_and_survives_refresh() {
    let (_directory, storage, project) = fixture();
    let mut observations = (0..8)
        .map(|_| observe("旧名（别名常用名）", 0))
        .chain((1..4).map(|chapter| observe("常用名", chapter)))
        .collect::<Vec<_>>();
    storage
        .refresh_illustration_characters(project, &observations, 4)
        .unwrap();
    let characters = storage.list_illustration_characters(project).unwrap();
    assert_eq!(characters.len(), 1);
    assert_eq!(characters[0].name, "常用名");
    assert_eq!(characters[0].aliases, vec!["旧名"]);
    assert_eq!(characters[0].appearance_chapters, 4);

    // Repeated rows in one chapter must not outweigh a name used across chapters.
    // A later index refresh must also keep the existing character ID.
    observations.reverse();
    storage
        .refresh_illustration_characters(project, &observations, 4)
        .unwrap();
    let refreshed = storage.list_illustration_characters(project).unwrap();
    assert_eq!(refreshed[0].id, characters[0].id);
    assert_eq!(refreshed[0].name, "常用名");
    assert_eq!(refreshed[0].appearance_chapters, 4);
}

#[test]
fn redirect_sync_rejects_legacy_overwrites_mislabeled_tables_and_invalid_targets() {
    let (_directory, storage, project) = fixture();
    let keeper = old_character(&storage, project, "Hero", true);
    let old = old_character(&storage, project, "Mask", false);
    storage
        .refresh_illustration_characters(project, &[observe("Hero（别名Mask）", 0)], 1)
        .unwrap();
    assert_eq!(
        storage
            .canonical_illustration_character_id(project, old)
            .unwrap(),
        keeper
    );
    let mut entity = package(&storage, project);
    let baseline: serde_json::Value =
        serde_json::from_str(entity.payload_json.as_ref().unwrap()).unwrap();
    let peer_dir = TempDir::new().unwrap();
    let peer = Storage::open(
        peer_dir.path().join("peer.db"),
        peer_dir.path().join("blobs"),
    )
    .unwrap();
    for schema in [24, 25] {
        let mut value = baseline.clone();
        value["schemaVersion"] = schema.into();
        entity.payload_json = Some(value.to_string());
        assert!(
            peer.import_sync_project_package(&entity)
                .unwrap_err()
                .to_string()
                .contains("SYNC_PACKAGE_VERSION")
        );
        assert!(peer.get_project(project).is_err());
    }
    let mut value = baseline.clone();
    value["tables"]["illustration_character_redirects"][0]["canonical_character_id"] =
        EntityId::new_v4().to_string().into();
    entity.payload_json = Some(value.to_string());
    assert!(
        peer.import_sync_project_package(&entity)
            .unwrap_err()
            .to_string()
            .contains("SYNC_CHARACTER_REFERENCE")
    );
    entity.payload_json = Some(baseline.to_string());
    peer.import_sync_project_package(&entity).unwrap();
    let mut older = baseline;
    older["schemaVersion"] = 25.into();
    older["tables"]
        .as_object_mut()
        .unwrap()
        .remove("illustration_character_redirects");
    entity.payload_json = Some(older.to_string());
    assert!(
        peer.import_sync_project_package(&entity)
            .unwrap_err()
            .to_string()
            .contains("SYNC_PACKAGE_VERSION")
    );
    assert_eq!(
        peer.canonical_illustration_character_id(project, old)
            .unwrap(),
        keeper
    );
}

#[test]
fn explicit_primary_clear_survives_a_merge_and_redirect_chains_remain_flat() {
    let (_directory, storage, project) = fixture();
    let first = old_character(&storage, project, "First", true);
    let second = old_character(&storage, project, "Second", false);
    let third = old_character(&storage, project, "Third", false);
    storage
        .store_image_asset(&image_request(project, first), b"first")
        .unwrap();
    let second_image = storage
        .store_image_asset(&image_request(project, second), b"second")
        .unwrap();
    storage
        .set_character_primary_portrait(project, first, None)
        .unwrap();
    storage
        .refresh_illustration_characters(project, &[observe("First（别名Second）", 0)], 1)
        .unwrap();
    let first_record = storage
        .list_illustration_characters(project)
        .unwrap()
        .into_iter()
        .find(|c| c.id == first)
        .unwrap();
    assert_eq!(first_record.primary_portrait_asset_id, None);
    storage
        .delete_image_asset(project, second_image.id)
        .unwrap();
    storage
        .refresh_illustration_characters(
            project,
            &[
                observe("First（别名Second）", 0),
                observe("Third", 0),
                observe("Third", 1),
            ],
            2,
        )
        .unwrap();
    let characters = storage.list_illustration_characters(project).unwrap();
    let source_revision = characters.iter().find(|c| c.id == first).unwrap().revision;
    let target_revision = characters.iter().find(|c| c.id == third).unwrap().revision;
    storage
        .merge_illustration_character_into(project, first, third, source_revision, target_revision)
        .unwrap();
    let redirects = storage.illustration_character_redirects(project).unwrap();
    assert_eq!(redirects.get(&first), Some(&third));
    assert_eq!(redirects.get(&second), Some(&third));
    assert_eq!(
        storage
            .canonical_illustration_character_id(project, second)
            .unwrap(),
        third
    );
}

#[test]
fn already_schema26_open_repairs_redirected_occurrences_before_sync_without_refresh() {
    let (directory, storage, project) = fixture();
    let canonical = old_character(&storage, project, "Hero", true);
    let obsolete = old_character(&storage, project, "Mask", false);
    let portrait = storage
        .store_image_asset(&image_request(project, obsolete), b"original portrait")
        .unwrap();
    storage
        .refresh_illustration_characters(project, &[observe("Hero（别名Mask）", 0)], 2)
        .unwrap();
    let before_asset = storage.get_image_asset(project, portrait.id).unwrap();
    let before_redirects = storage.illustration_character_redirects(project).unwrap();
    {
        let connection = storage.lock().unwrap();
        // Reproduce persisted early-e state, including an already-copied chapter
        // and another chapter that must be transferred rather than discarded.
        connection
            .execute_batch("PRAGMA foreign_keys=OFF;")
            .unwrap();
        for chapter in 0..2 {
            connection.execute("INSERT INTO illustration_character_occurrences VALUES(?1,?2,?3,?4,?5,'original observation')",
                params![project.to_string(),obsolete.to_string(),format!("chapter-{chapter}"),EntityId::new_v4().to_string(),chapter]).unwrap();
        }
        connection.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    }
    drop(storage);
    let repaired = Storage::open(
        directory.path().join("book.db"),
        directory.path().join("blobs"),
    )
    .unwrap();
    assert_eq!(repaired.schema_version().unwrap(), crate::SCHEMA_VERSION);
    assert_occurrence_foreign_keys(&repaired);
    let characters = repaired.list_illustration_characters(project).unwrap();
    assert_eq!(characters.len(), 1);
    assert_eq!(characters[0].id, canonical);
    assert_eq!(characters[0].appearance_chapters, 2);
    assert_eq!(characters[0].primary_portrait_asset_id, Some(portrait.id));
    assert_eq!(
        repaired.get_image_asset(project, portrait.id).unwrap(),
        before_asset
    );
    assert_eq!(
        repaired.illustration_character_redirects(project).unwrap(),
        before_redirects
    );
    let rows: Vec<(String, String)> = repaired.lock().unwrap()
        .prepare("SELECT chapter_id,description FROM illustration_character_occurrences WHERE project_id=?1 ORDER BY chapter_id").unwrap()
        .query_map([project.to_string()], |row| Ok((row.get(0)?,row.get(1)?))).unwrap()
        .collect::<Result<_,_>>().unwrap();
    assert_eq!(
        rows,
        vec![
            ("chapter-0".into(), "Known character".into()),
            ("chapter-1".into(), "original observation".into())
        ]
    );
    let peer_dir = TempDir::new().unwrap();
    let peer = Storage::open(
        peer_dir.path().join("peer.db"),
        peer_dir.path().join("blobs"),
    )
    .unwrap();
    peer.apply_sync_entity(&package(&repaired, project))
        .unwrap();
    assert_occurrence_foreign_keys(&peer);
    assert_eq!(
        peer.list_illustration_characters(project).unwrap(),
        characters
    );
    assert_eq!(
        peer.read_blob(&portrait.blob_hash).unwrap(),
        b"original portrait"
    );
    drop(repaired);
    let reopened = Storage::open(
        directory.path().join("book.db"),
        directory.path().join("blobs"),
    )
    .unwrap();
    assert_occurrence_foreign_keys(&reopened);
    assert_eq!(
        reopened.list_illustration_characters(project).unwrap(),
        characters
    );
    assert_eq!(
        reopened.get_image_asset(project, portrait.id).unwrap(),
        before_asset
    );
}

#[test]
fn schema26_compensation_does_not_guess_unknown_or_cross_project_orphans() {
    let (directory, storage, project) = fixture();
    let other = storage.create_project("Other canonical owner").unwrap().id;
    let foreign_character = old_character(&storage, other, "Other hero", false);
    let unknown = EntityId::new_v4();
    let incorrect_redirect = EntityId::new_v4();
    {
        let connection = storage.lock().unwrap();
        connection
            .execute_batch("PRAGMA foreign_keys=OFF;")
            .unwrap();
        for id in [unknown, incorrect_redirect] {
            connection.execute("INSERT INTO illustration_character_occurrences VALUES(?1,?2,'chapter-0',?3,0,'preserve unrelated evidence')",
                params![project.to_string(),id.to_string(),EntityId::new_v4().to_string()]).unwrap();
        }
        connection.execute("INSERT INTO illustration_character_redirects VALUES(?1,?2,?3,'Unknown','[]','unrelated corruption',0)",
            params![project.to_string(),incorrect_redirect.to_string(),foreign_character.to_string()]).unwrap();
        connection.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    }
    drop(storage);
    let reopened = Storage::open(
        directory.path().join("book.db"),
        directory.path().join("blobs"),
    )
    .unwrap();
    let remaining: Vec<String> = reopened.lock().unwrap()
        .prepare("SELECT character_id FROM illustration_character_occurrences WHERE project_id=?1 ORDER BY character_id").unwrap()
        .query_map([project.to_string()], |row| row.get(0)).unwrap()
        .collect::<Result<_,_>>().unwrap();
    let mut expected = vec![unknown.to_string(), incorrect_redirect.to_string()];
    expected.sort();
    assert_eq!(remaining, expected);
    assert!(
        reopened
            .list_illustration_characters(project)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        reopened.list_illustration_characters(other).unwrap()[0].appearance_chapters,
        0
    );
}
