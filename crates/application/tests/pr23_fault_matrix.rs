//! PR-23 neutral fault matrix.
//!
//! This test deliberately stays provider-free.  It combines the repository's
//! ten-chapter neutral fixture with the durable mock worker and backup APIs so
//! the regression gate exercises a whole queue rather than one happy-path job.

use std::{sync::Arc, thread, time::Duration};

use renovel_storage::Storage;
use renovel_text::split::{SplitOptions, preview};
use runtime_core::{MockTask, PipelineRunRequest, PipelineService, compute_export_statistics};
use tempfile::TempDir;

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

fn storage_fixture() -> (TempDir, Arc<Storage>, renovel_domain::EntityId) {
    let directory = TempDir::new().expect("temporary storage directory");
    let storage = Arc::new(
        Storage::open(
            directory.path().join("renovel.db"),
            directory.path().join("blobs"),
        )
        .expect("storage"),
    );
    let project = storage
        .create_project("PR-23 neutral fixture")
        .expect("project");
    (directory, storage, project.id)
}

#[test]
fn ten_chapter_fixture_is_lossless_and_fault_matrix_is_durable() {
    let text = neutral_fixture();
    let chapters = text
        .lines()
        .filter(|line| {
            let trimmed = line.trim_start();
            trimmed.starts_with('第') && trimmed.contains('章')
        })
        .collect::<Vec<_>>();
    assert_eq!(
        chapters.len(),
        10,
        "the neutral fixture must stay ten chapters"
    );
    assert!(
        chapters
            .iter()
            .enumerate()
            .all(|(index, line)| { line.contains(&format!("第{}章", index + 1)) })
    );

    let split = preview(&text, &SplitOptions::default()).expect("split preview");
    assert_eq!(split.chapter_count, 10);
    assert_eq!(
        split.reconstruct(),
        text,
        "splitting must preserve every byte"
    );

    let (_directory, storage, project_id) = storage_fixture();
    let service = PipelineService::new(Arc::clone(&storage));
    let tasks = (1..=10)
        .map(|chapter| MockTask {
            key: format!("chapter-{chapter}"),
            stage: "neutral-fault-matrix".to_owned(),
            provider_scope: Some("mock".to_owned()),
            output: format!("neutral output {chapter}"),
            // Chapter 3 exercises a retryable network/provider failure.
            fail_attempts: if chapter == 3 { 1 } else { 0 },
            // Chapter 8 exercises an in-flight response that can be fenced.
            delay_ms: if chapter == 8 { 1 } else { 0 },
            retry_after_seconds: 0,
        })
        .collect();
    let run = service
        .start_mock_run(
            project_id,
            PipelineRunRequest {
                project_snapshot_id: None,
                snapshot_json: r#"{"concurrency":2}"#.to_owned(),
                idempotency_key: "pr23-ten-chapter".to_owned(),
                tasks,
            },
        )
        .expect("run");
    let summary = service
        .run_mock_worker(run.id, "pr23-worker")
        .expect("worker");
    assert_eq!(summary.succeeded, 10);
    assert_eq!(summary.failed, 0);
    assert_eq!(
        storage
            .list_pipeline_results(run.id)
            .expect("results")
            .len(),
        10
    );

    // A completed run is immutable from a duplicate/late worker invocation.
    let duplicate = service
        .run_mock_worker(run.id, "late-worker")
        .expect("late worker");
    assert_eq!(duplicate.run.status, "completed");
    assert_eq!(
        storage
            .list_pipeline_results(run.id)
            .expect("results")
            .len(),
        10
    );

    let backup = TempDir::new().expect("backup directory");
    storage.backup_to(backup.path()).expect("backup");
    let restore_dir = TempDir::new().expect("restore directory");
    let restored = Storage::restore_from(
        backup.path(),
        restore_dir.path().join("renovel.db"),
        restore_dir.path().join("blobs"),
    )
    .expect("restore");
    restored
        .verify_blob_integrity()
        .expect("restored blob integrity");
    assert_eq!(
        restored.schema_version().expect("schema"),
        renovel_storage::SCHEMA_VERSION
    );
    assert_eq!(
        restored
            .list_pipeline_results(run.id)
            .expect("restored results")
            .len(),
        10
    );
}

#[test]
fn stop_fences_a_delayed_response_without_marking_it_complete() {
    let (_directory, storage, project_id) = storage_fixture();
    let service = PipelineService::new(Arc::clone(&storage));
    let run = service
        .start_mock_run_and_spawn_worker(
            project_id,
            PipelineRunRequest {
                project_snapshot_id: None,
                snapshot_json: "{}".to_owned(),
                idempotency_key: "pr23-delayed-response".to_owned(),
                tasks: vec![MockTask {
                    key: "delayed".to_owned(),
                    stage: "neutral-fault-matrix".to_owned(),
                    provider_scope: Some("mock".to_owned()),
                    output: "late output".to_owned(),
                    fail_attempts: 0,
                    delay_ms: 500,
                    retry_after_seconds: 0,
                }],
            },
        )
        .expect("run");
    thread::sleep(Duration::from_millis(25));
    service.stop(run.id).expect("stop");
    thread::sleep(Duration::from_millis(650));
    assert!(
        storage
            .list_pipeline_results(run.id)
            .expect("results")
            .is_empty()
    );
    assert_eq!(
        storage.get_pipeline_run(run.id).expect("run").status,
        "paused"
    );
}

#[test]
fn export_arithmetic_remains_same_scope() {
    let selected = compute_export_statistics(
        &"o".repeat(40_000),
        &"o".repeat(12_000),
        &"o".repeat(15_000),
    );
    assert_eq!(selected.net_added, 3_000);
    assert_eq!(selected.growth_rate, Some(0.25));
    let full = compute_export_statistics(
        &"o".repeat(40_000),
        &"o".repeat(40_000),
        &"o".repeat(43_000),
    );
    assert_eq!(full.net_added, 3_000);
    assert_eq!(full.growth_rate, Some(0.075));
}
