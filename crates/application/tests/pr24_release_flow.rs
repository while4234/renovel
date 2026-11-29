//! PR-24 neutral release-flow acceptance.
//!
//! This test is deliberately provider-free. It exercises the same shared
//! application services used by the Web and native hosts from an immutable
//! ten-chapter fixture, then verifies comparison, selected export statistics,
//! hashes, and backup/restore before the temporary data is discarded.

use std::sync::Arc;

use renovel_domain::{RewriteCategoryRule, RewriteChapter, RewritePlanRequest};
use renovel_storage::Storage;
use renovel_text::split::{SplitOptions, preview};
use runtime_core::{
    ExportDestination, ExportMode, ExportRequest, ExportService, InputFilePort, InputFileRequest,
    InputOrigin, ModelWindowReplacements, OwnedBytesInputFilePort, RewritePlanService,
    RewritePublicationRequest, RewriteService, SceneCategoryRule, SceneDecision, SceneReviewQuery,
    SceneReviewRequest, SceneReviewService, SourceIngestionService, SummaryModel,
    SummaryModelError, SummaryModelInput, SummaryModelOutput, SummaryOptions, SummaryRunRequest,
    SummaryService, SummaryTaskKind, WindowReplacement, apply_patch_set,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

fn neutral_fixture() -> String {
    let source = include_str!("../../../docs/rebuild-plan/fixtures/novel-10-chapters.txt");
    let block_start = source.find("```text").expect("fixture code fence");
    let body_start = source[block_start..]
        .find('\n')
        .map(|offset| block_start + offset + 1)
        .expect("fixture body");
    let body_end = source[body_start..]
        .find("```")
        .map(|offset| body_start + offset)
        .expect("fixture closing fence");
    source[body_start..body_end]
        .trim_matches(|character| character == '\r' || character == '\n')
        .to_owned()
}

fn hash(value: &str) -> String {
    Sha256::digest(value.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A deterministic neutral model that emits one source-anchored scene per
/// chapter. The replacement is still supplied by the test, so no provider
/// request or secret is involved.
#[derive(Debug, Default)]
struct ReleaseModel;

impl SummaryModel for ReleaseModel {
    fn generate(&self, input: &SummaryModelInput) -> Result<SummaryModelOutput, SummaryModelError> {
        let lines = input
            .source_text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .collect::<Vec<_>>();
        let body = lines.get(1).copied().unwrap_or(lines[0]);
        let text = match input.task {
            SummaryTaskKind::Summary | SummaryTaskKind::RepairSummary => json!({
                "characters": ["林舟", "周宁"],
                "keyEvents": [body],
                "plot": body,
            })
            .to_string(),
            SummaryTaskKind::Identification
            | SummaryTaskKind::IdentificationAudit
            | SummaryTaskKind::RepairIdentification => json!({
                "scenes": [{
                    "categoryId": "neutral",
                    "startParagraphId": "p2",
                    "endParagraphId": "p2",
                    "startQuote": body,
                    "endQuote": body,
                    "evidence": "中性测试场景证据"
                }]
            })
            .to_string(),
        };
        Ok(SummaryModelOutput {
            text,
            finish_reason: Some("stop".to_owned()),
            refusal: None,
        })
    }
}

fn release_storage() -> (TempDir, Arc<Storage>) {
    let directory = TempDir::new().expect("temporary storage directory");
    let storage = Arc::new(
        Storage::open(
            directory.path().join("renovel.db"),
            directory.path().join("blobs"),
        )
        .expect("storage"),
    );
    (directory, storage)
}

#[test]
fn neutral_release_flow_import_summary_review_rewrite_compare_and_export() {
    let (directory, storage) = release_storage();
    let fixture = neutral_fixture();
    let project = storage
        .create_project("PR-24 neutral flow")
        .expect("project");
    let source = storage.create_source(project.id).expect("source");
    let input = OwnedBytesInputFilePort
        .acquire(InputFileRequest {
            display_name: "neutral-10-chapters.txt".to_owned(),
            bytes: fixture.as_bytes().to_vec(),
            origin: InputOrigin::BrowserUpload,
        })
        .expect("owned input bytes");
    let ingested = SourceIngestionService::new(Arc::clone(&storage))
        .ingest(source.id, 0, input, None, &CancellationToken::new())
        .expect("source ingestion");
    let source_revision = ingested.source_revision;
    assert_eq!(source_revision.working_blob_hash, hash(&fixture));

    let split = preview(&fixture, &SplitOptions::default())
        .expect("split preview")
        .confirm()
        .expect("split confirmation");
    assert_eq!(split.chapter_count, 10);
    assert_eq!(split.reconstruct(), fixture);
    let split_revision = storage
        .append_split_revision(
            source.id,
            source_revision.revision,
            &split.input_hash,
            &serde_json::to_string(&split.options).expect("split options"),
            &serde_json::to_vec(&split).expect("split JSON"),
            split.nodes.len() as i64,
            split.chapter_count as i64,
        )
        .expect("split revision");

    let summary = SummaryService::with_model(Arc::clone(&storage), Arc::new(ReleaseModel));
    let run = summary
        .start(
            project.id,
            SummaryRunRequest {
                source_id: source.id,
                source_revision: source_revision.revision,
                split_revision: split_revision.revision,
                snapshot_json: "{\"provider\":\"mock\"}".to_owned(),
                idempotency_key: "pr24-release-summary".to_owned(),
                options: SummaryOptions {
                    max_chunk_chars: 12_000,
                    overlap_chars: 500,
                    max_context_chars: 16_000,
                    max_output_chars: 100_000,
                },
            },
        )
        .expect("summary start");
    let summary_result = summary.run(run.id).expect("summary run");
    assert_eq!(summary_result.run.status, "completed");
    assert_eq!(summary_result.chapters.len(), 10);

    let review = SceneReviewService::new(Arc::clone(&storage));
    let chapter_id = "chapter-0".to_owned();
    let candidates = review
        .candidates(
            run.id,
            SceneReviewQuery {
                chapter_ids: vec![chapter_id.clone()],
                statuses: Vec::new(),
            },
        )
        .expect("scene candidates");
    assert_eq!(candidates.len(), 1);
    let candidate = candidates[0].clone();
    assert!(!candidate.review_required);
    let approved = review
        .review(
            run.id,
            SceneReviewRequest {
                source_revision: source_revision.revision,
                split_revision: split_revision.revision,
                chapter_ids: vec![chapter_id.clone()],
                categories: vec![SceneCategoryRule {
                    id: "neutral".to_owned(),
                    name: "中性场景".to_owned(),
                    rule: "保持事实并改善表达".to_owned(),
                    enabled: true,
                }],
                decisions: vec![SceneDecision {
                    candidate_id: candidate.id,
                    action: "approve".to_owned(),
                    category_id: Some("neutral".to_owned()),
                    start_paragraph_id: None,
                    end_paragraph_id: None,
                    start_quote: None,
                    end_quote: None,
                }],
            },
        )
        .expect("scene review");
    assert_eq!(approved.scenes.len(), 1);

    let chapters = split
        .nodes
        .iter()
        .filter(|node| node.is_chapter())
        .map(|node| RewriteChapter {
            chapter_id: format!("chapter-{}", node.chapter_index.unwrap_or_default()),
            text: node.text.clone(),
            protected_ranges: Vec::new(),
            preceding_context: String::new(),
            following_context: String::new(),
        })
        .collect::<Vec<_>>();
    let chapter = chapters
        .iter()
        .find(|chapter| chapter.chapter_id == chapter_id)
        .expect("chapter");
    let planner = RewritePlanService::new();
    let plan = planner
        .plan(RewritePlanRequest {
            source_revision: source_revision.revision,
            split_revision: split_revision.revision,
            source_hash: hash(&fixture),
            target_delta: 500,
            approved_scene_set: approved,
            chapters: vec![chapter.clone()],
            rules: vec![RewriteCategoryRule {
                id: "neutral".to_owned(),
                name: "中性场景".to_owned(),
                rule: "保持事实并改善表达".to_owned(),
                enabled: true,
                conflicts_with: Vec::new(),
            }],
            fixed_facts: Default::default(),
            context_chars: 200,
            max_input_tokens: 12_000,
            max_output_tokens: 16_000,
            token_limit: 16_000,
        })
        .expect("rewrite plan");
    assert!(!plan.skipped);
    assert_eq!(plan.windows.len(), 1);
    let window = plan.windows[0].clone();
    let replacement = format!("{}{}", window.original_text, "续".repeat(500));
    let response_json = serde_json::to_string(&ModelWindowReplacements {
        replacements: vec![WindowReplacement {
            window_id: window.window_id.clone(),
            replacement,
        }],
    })
    .expect("rewrite response");
    let rewrite = RewriteService::new(Arc::clone(&storage));
    let publication = rewrite
        .publish(RewritePublicationRequest {
            project_id: project.id,
            source_id: source.id,
            source_revision: source_revision.revision,
            split_revision: split_revision.revision,
            plan,
            chapters: vec![chapter.clone()],
            response_json,
            cancelled: false,
            generation: Some(1),
            response_id: Some("pr24-release-response".to_owned()),
            retry_kind: Default::default(),
            quality_repair_round: 0,
            quality_tolerance: Default::default(),
        })
        .expect("rewrite publication");
    let patch_set = &publication.patch_sets[0];
    let comparison = apply_patch_set(&chapter.text, &patch_set.patches).expect("comparison text");
    assert_ne!(comparison, chapter.text);
    assert_eq!(
        comparison[..window.start_byte],
        chapter.text[..window.start_byte]
    );
    assert_eq!(
        comparison[comparison.len() - (chapter.text.len() - window.end_byte)..],
        chapter.text[window.end_byte..]
    );
    assert_eq!(publication.quality[0].evaluation.actual_delta, 500);

    let export = ExportService::new(Arc::clone(&storage));
    let export_result = export
        .export(&ExportRequest {
            project_id: project.id,
            source_id: source.id,
            source_revision: source_revision.revision,
            split_revision: split_revision.revision,
            mode: ExportMode::Selected,
            chapter_ids: vec![chapter_id],
            include_short_candidates: false,
            merged_txt: true,
            merged_epub: false,
            chapters_zip: false,
            summary_markdown: true,
            summary_json: true,
            filename_stem: "pr24-neutral".to_owned(),
            destination: ExportDestination::BrowserDownload,
            conflict_policy: Default::default(),
        })
        .expect("selected export");
    assert_eq!(export_result.manifest.chapters.len(), 1);
    assert_eq!(export_result.manifest.statistics.actual_delta, 500);
    assert!(
        export_result
            .artifacts
            .iter()
            .all(|artifact| artifact.byte_len > 0 && artifact.sha256.len() == 64)
    );

    let backup = directory.path().join("backup");
    storage.backup_to(&backup).expect("backup");
    let restored_dir = TempDir::new().expect("restored directory");
    let restored = Storage::restore_from(
        &backup,
        restored_dir.path().join("renovel.db"),
        restored_dir.path().join("blobs"),
    )
    .expect("restore");
    restored.verify_blob_integrity().expect("blob integrity");
    assert_eq!(
        restored.schema_version().expect("schema"),
        renovel_storage::SCHEMA_VERSION
    );
    assert_eq!(restored.list_projects().expect("projects").len(), 1);
    println!(
        "PR24 flow: source_sha256={} chapters={} selected_export_delta={} artifacts={}",
        hash(&fixture),
        summary_result.chapters.len(),
        export_result.manifest.statistics.actual_delta,
        export_result.artifacts.len()
    );
}
