//! One merged-body projection for visual reading and native listening.
use renovel_domain::EntityId;
use renovel_storage::{Storage, StorageError};
use serde_json::{Value, json};

pub fn read_chapter(
    storage: &Storage,
    project_id: EntityId,
    chapter_id: &str,
    include_original: bool,
) -> Result<Value, StorageError> {
    let project = storage.get_project(project_id)?;
    let snapshot = storage.get_project_snapshot(project_id)?;
    let split = storage.get_split_revision(snapshot.source_id, snapshot.split_revision)?;
    let index = storage.split_chapter_index(&split.node_blob_hash)?;
    let chapter = index
        .iter()
        .find(|chapter| chapter.id == chapter_id)
        .ok_or_else(|| StorageError::NotFound {
            entity: "chapter",
            id: chapter_id.to_owned(),
        })?;
    let current = storage
        .current_rewrite_revision(snapshot.source_id, snapshot.source_revision, chapter_id)?
        .filter(|revision| revision.split_revision == snapshot.split_revision);
    let rewritten = current
        .as_ref()
        .map(|revision| storage.read_rewrite_revision_text(revision.id))
        .transpose()?
        .unwrap_or_default();
    let use_rewrite = !rewritten.trim().is_empty();
    let original = if include_original || !use_rewrite {
        storage.read_split_chapter_text(chapter)?
    } else {
        String::new()
    };
    let text = if use_rewrite { &rewritten } else { &original };
    Ok(json!({
        "project": project, "chapterId": chapter_id, "title": chapter.title,
        "source": if include_original { json!({"text": original, "hash": chapter.source_hash}) } else { Value::Null },
        "sourceHash": chapter.source_hash,
        "result": current.as_ref().map(|revision| json!({"hash": revision.result_hash, "revisionId": revision.id, "qualityStatus": revision.quality_status})),
        "displayText": text, "contentHash": crate::sha256_hex(text.as_bytes()), "sourceType": if use_rewrite { "rewrite" } else { "original" },
        "wordCount": crate::count_graphemes_non_whitespace(text), "resultHash": current.as_ref().map(|revision| &revision.result_hash),
        "sourceRevision": snapshot.source_revision, "splitRevision": snapshot.split_revision, "textAvailable": true,
    }))
}
