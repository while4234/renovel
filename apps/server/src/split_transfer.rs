//! Metadata-only chapter previews keep remote imports independent of book size
//! after upload. Native and web clients still use the same lossless splitter.

use renovel_domain::EntityId;
use renovel_storage::Storage;
use renovel_text::split::SplitPreview;
use runtime_core::SplitServiceError;
use runtime_core::count_graphemes_non_whitespace;
use serde_json::{Value, json};

pub fn preview_json(mut preview: SplitPreview, compact: bool) -> Value {
    if !compact {
        return json!(preview);
    }
    let mut line_number = 1;
    let metadata: Vec<_> = preview
        .nodes
        .iter_mut()
        .map(|node| {
            let result = (line_number, count_graphemes_non_whitespace(&node.text));
            line_number += node.text.bytes().filter(|byte| *byte == b'\n').count();
            node.text.clear();
            result
        })
        .collect();
    let mut value = json!(preview);
    if let Some(nodes) = value["nodes"].as_array_mut() {
        for (node, (line_number, word_count)) in nodes.iter_mut().zip(metadata) {
            node["line_number"] = json!(line_number);
            node["word_count"] = json!(word_count);
        }
    }
    value
}

/// Resolve web-confirmed boundaries against the stored revision. The shared
/// confirmation service subsequently validates its hash, options and content.
pub fn hydrate_preview(
    mut preview: SplitPreview,
    storage: &Storage,
    source_id: EntityId,
    source_revision: i64,
) -> Result<SplitPreview, SplitServiceError> {
    let text = storage.read_source_revision_text(source_id, source_revision)?;
    let mut offset = 0;
    for node in &mut preview.nodes {
        if !node.text.is_empty() || node.byte_start != offset || node.byte_end <= offset {
            return Err(SplitServiceError::PreviewStale);
        }
        node.text = text
            .get(node.byte_start..node.byte_end)
            .ok_or(SplitServiceError::PreviewStale)?
            .to_owned();
        offset = node.byte_end;
    }
    if offset != text.len() {
        return Err(SplitServiceError::PreviewStale);
    }
    Ok(preview)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::{
        Router,
        body::{Body, to_bytes},
        http::{Request, StatusCode},
    };
    use renovel_text::split::{SplitDocument, SplitOptions};
    use runtime_contracts::HostKind;
    use runtime_core::RuntimeService;
    use tempfile::TempDir;
    use tower::ServiceExt;

    use super::*;

    async fn post(app: &Router, path: &str, body: Vec<u8>) -> (StatusCode, Value, usize) {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(path)
                    .header("content-type", "application/json")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap(), bytes.len())
    }

    #[tokio::test]
    async fn compact_web_import_preserves_utf16_source_and_confirmed_boundaries() {
        let directory = TempDir::new().unwrap();
        let storage = Arc::new(
            Storage::open(
                directory.path().join("book.db"),
                directory.path().join("blobs"),
            )
            .unwrap(),
        );
        let app =
            crate::router_with_storage(RuntimeService::new(HostKind::Web), Arc::clone(&storage));
        // Repeat source-shaped metadata without including any private book text.
        let text = format!(
            "前言\r\n第一节 开始\r\n作者：甲\r\n第一节 开始\r\n{}\r\n十一节 继续\r\n{}",
            "正文🙂e\u{301}\r\n".repeat(20_000),
            "结尾\r\n".repeat(20_000)
        );
        let bytes: Vec<u8> = [0xff, 0xfe]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        let draft_id = uuid::Uuid::new_v4();
        let (status, upload, upload_size) = post(
            &app,
            &format!("/api/project-wizard/drafts/{draft_id}/source?compact=true"),
            bytes,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{upload}");
        assert_eq!(upload["decode"]["working_text"], "");
        assert!(upload_size < 10_000, "upload response repeated source text");
        let source_id = upload["source_revision"]["source_id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(
            storage.read_source_revision_text(source_id, 1).unwrap(),
            text
        );

        let options = SplitOptions::default();
        let preview_path = format!("/api/sources/{source_id}/split/preview?source_revision=1");
        let (_, full, full_size) =
            post(&app, &preview_path, serde_json::to_vec(&options).unwrap()).await;
        let (status, compact, compact_size) = post(
            &app,
            &format!("{preview_path}&compact=true"),
            serde_json::to_vec(&options).unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(compact["chapter_count"], 2);
        assert!(compact_size * 50 < full_size);
        for (original, metadata) in full["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .zip(compact["nodes"].as_array().unwrap())
        {
            assert_eq!(metadata["text"], "");
            assert_eq!(metadata["title"], original["title"]);
            assert_eq!(metadata["byte_start"], original["byte_start"]);
            let start = original["byte_start"].as_u64().unwrap() as usize;
            assert_eq!(
                metadata["line_number"],
                json!(text[..start].bytes().filter(|b| *b == b'\n').count() + 1)
            );
            assert_eq!(
                metadata["word_count"],
                json!(count_graphemes_non_whitespace(
                    original["text"].as_str().unwrap()
                ))
            );
        }

        let confirm_path =
            format!("/api/sources/{source_id}/split/confirm?source_revision=1&compact=true");
        // Invalid offsets, a stale hash, and supplied body text must never save.
        for alteration in ["gap", "overlap", "utf8", "hash", "text"] {
            let mut invalid = compact.clone();
            match alteration {
                "gap" => invalid["nodes"][0]["byte_start"] = json!(1),
                "overlap" => invalid["nodes"][1]["byte_start"] = json!(0),
                "utf8" => {
                    invalid["nodes"][0]["byte_end"] = json!(1);
                    invalid["nodes"][1]["byte_start"] = json!(1);
                }
                "hash" => invalid["input_hash"] = json!("wrong"),
                _ => invalid["nodes"][0]["text"] = json!("injected"),
            }
            let (status, _, _) = post(
                &app,
                &confirm_path,
                serde_json::to_vec(&json!({"options": options, "preview": invalid})).unwrap(),
            )
            .await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{alteration}");
        }
        assert!(storage.list_split_revisions(source_id).unwrap().is_empty());
        let (status, saved, saved_size) = post(
            &app,
            &confirm_path,
            serde_json::to_vec(&json!({"options": options, "preview": compact})).unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{saved}");
        assert!(saved.get("document").is_none());
        assert!(saved_size < 5_000);
        let document: SplitDocument =
            serde_json::from_slice(&storage.read_split_revision(source_id, 1).unwrap()).unwrap();
        let original: SplitPreview = serde_json::from_value(full).unwrap();
        assert_eq!(document.nodes, original.nodes);
        assert_eq!(document.reconstruct(), text);
    }
}
