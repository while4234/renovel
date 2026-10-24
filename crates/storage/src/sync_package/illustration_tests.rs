use super::*;
use renovel_domain::{IllustrationInput, IllustrationPromptContext, ImagePromptDraft};
use renovel_sync::SyncScope;
use tempfile::TempDir;

fn database(directory: &TempDir) -> Storage {
    Storage::open(
        directory.path().join("book.db"),
        directory.path().join("blobs"),
    )
    .unwrap()
}

fn prompt_context(
    project: EntityId,
    source: EntityId,
    template: EntityId,
) -> IllustrationPromptContext {
    let before = "Preserve the story details";
    let after = "Return a drawing prompt";
    let template_hash = sync_sha256_hex(
        json!({
            "snapshotVersion":"illustration-system-template-v1",
            "systemPrompt":before,"systemPromptAfter":after,
        })
        .to_string()
        .as_bytes(),
    );
    serde_json::from_value(json!({
        "projectId":project,"purpose":"cover","mode":"text_to_image","styleId":"japanese_anime",
        "modelScope":"illustration_prompt_default","settingsRevision":1,
        "sourceId":source,"sourceRevision":1,"splitRevision":0,"material":"Neutral source material",
        "sourceReferences":[],"references":[],"availableChapters":1,"includedChapters":1,
        "contextHash":"frozen-source-hash","templateVersion":"illustration-draft-v5",
        "promptTemplate":{"id":template,"revision":1,"hash":template_hash,"systemPrompt":before,"systemPromptAfter":after},
    })).unwrap()
}

fn project_entity(
    storage: &Storage,
    project: EntityId,
    include_templates: bool,
) -> SyncEntityRecord {
    let scopes = if include_templates {
        vec![SyncScope::Projects, SyncScope::ProjectTemplates]
    } else {
        vec![SyncScope::Projects]
    };
    storage
        .list_sync_entities(&scopes)
        .unwrap()
        .into_iter()
        .find(|row| row.entity_id == project.to_string())
        .unwrap()
}

#[test]
fn v5_drawing_only_template_dependencies_roundtrip_without_including_unrelated_ids() {
    let source_dir = TempDir::new().unwrap();
    let storage = database(&source_dir);
    let project = storage
        .create_project("Drawing template dependencies")
        .unwrap()
        .id;
    let source = storage.create_source(project).unwrap();
    storage
        .append_source_revision(source.id, 0, b"Original source", "UTF-8")
        .unwrap();
    let first_bytes = br#"{"systemPrompt":"Preserve the story details","systemPromptAfter":"Return a drawing prompt"}"#;
    let second_bytes = br#"{"systemPrompt":"New selected template revision"}"#;
    let (selected, _) = storage
        .create_template_with_revision("Only in drawing draft", None, first_bytes)
        .unwrap();
    storage
        .append_template_revision(selected.id, 1, second_bytes)
        .unwrap();
    let (task_template, _) = storage
        .create_template_with_revision("Only in terminal drawing task", None, first_bytes)
        .unwrap();
    let (unrelated, _) = storage
        .create_template_with_revision("Unrelated record ID", None, b"{}")
        .unwrap();
    let mut draft = ImagePromptDraft {
        // A generic record id must not be treated as a template reference.
        id: unrelated.id,
        project_id: project,
        target_id: None,
        draft_key: "drawing-draft".into(),
        revision: 1,
        purpose: "cover".into(),
        mode: "text_to_image".into(),
        style_id: Some("japanese_anime".into()),
        generated_prompt: "A neutral illustrated cover".into(),
        effective_prompt: "A neutral illustrated cover".into(),
        effective_prompt_hash: sync_sha256_hex(b"A neutral illustrated cover"),
        context: prompt_context(project, source.id, selected.id),
        created_at: 1,
    };
    draft.context.material = json!({"context":{"promptTemplate":{"id":unrelated.id}}}).to_string();
    storage.append_image_prompt_draft(&draft, 0).unwrap();
    let input: IllustrationInput = serde_json::from_value(json!({
        "projectId":project,"purpose":"cover","mode":"text_to_image","styleId":"japanese_anime",
    }))
    .unwrap();
    let task = storage
        .begin_illustration_prompt_task(project, "terminal-prompt-attempt", "frozen-intent", &input)
        .unwrap();
    storage
        .freeze_illustration_prompt_task(
            task.id,
            &prompt_context(project, source.id, task_template.id),
            false,
        )
        .unwrap();
    let task = storage
        .finish_illustration_prompt_task(task.id, "failed", None, Some("TEST_TERMINAL"), None)
        .unwrap();

    let entity = project_entity(&storage, project, true);
    let package: Value = serde_json::from_str(entity.payload_json.as_ref().unwrap()).unwrap();
    let ids = package["tables"]["templates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap().to_owned())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        ids,
        BTreeSet::from([selected.id.to_string(), task_template.id.to_string()])
    );
    assert_eq!(
        package["tables"]["template_revisions"]
            .as_array()
            .unwrap()
            .len(),
        3
    );

    let peer_dir = TempDir::new().unwrap();
    let peer = database(&peer_dir);
    peer.apply_sync_entity(&entity).unwrap();
    assert_eq!(
        peer.read_template_revision(selected.id, 1).unwrap(),
        first_bytes
    );
    assert_eq!(
        peer.read_template_revision(selected.id, 2).unwrap(),
        second_bytes
    );
    assert_eq!(
        peer.read_template_revision(task_template.id, 1).unwrap(),
        first_bytes
    );
    assert!(peer.get_template(unrelated.id).is_err());
    assert_eq!(
        serde_json::to_value(peer.get_image_prompt_draft(draft.id).unwrap()).unwrap(),
        serde_json::to_value(&draft).unwrap()
    );
    assert_eq!(
        serde_json::to_value(peer.get_illustration_prompt_task(task.id).unwrap()).unwrap(),
        serde_json::to_value(&task).unwrap()
    );

    // Projects-only synchronization keeps the frozen system sections and uses
    // hidden empty placeholders; it must not import the global template catalog.
    let scoped = project_entity(&storage, project, false);
    let scoped_payload: Value =
        serde_json::from_str(scoped.payload_json.as_ref().unwrap()).unwrap();
    assert!(scoped_payload["tables"].get("templates").is_none());
    let scoped_dir = TempDir::new().unwrap();
    let scoped_peer = database(&scoped_dir);
    scoped_peer.apply_sync_entity(&scoped).unwrap();
    assert_eq!(
        scoped_peer
            .get_template(selected.id)
            .unwrap()
            .current_revision,
        0
    );
    assert!(scoped_peer.read_template_revision(selected.id, 1).is_err());
    assert_eq!(
        serde_json::to_value(scoped_peer.get_image_prompt_draft(draft.id).unwrap()).unwrap(),
        serde_json::to_value(&draft).unwrap()
    );
    assert_eq!(
        serde_json::to_value(scoped_peer.get_illustration_prompt_task(task.id).unwrap()).unwrap(),
        serde_json::to_value(&task).unwrap()
    );
}
