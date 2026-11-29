//! Opt-in acceptance probe. The caller must prepare an isolated database/blob
//! copy and an explicit marker; this never opens a user's default data path.
use renovel_domain::EntityId;
use renovel_storage::Storage;
use runtime_core::IllustrationService;
use serde_json::{Value, json};
use std::{fs, path::PathBuf, sync::Arc, time::Instant};

#[test]
#[ignore = "requires RENOVEL_IMAGE_MIGRATION_DIR with an authorized isolated copy"]
fn migrate_and_measure_existing_database_copy() {
    let root = PathBuf::from(
        std::env::var_os("RENOVEL_IMAGE_MIGRATION_DIR").expect("isolated copy directory"),
    );
    let marker: Value = serde_json::from_slice(
        &fs::read(root.join("copy-meta.json")).expect("explicit copy marker"),
    )
    .unwrap();
    assert_eq!(marker["authorizedIsolatedCopy"], true);
    let schema_before = marker["schemaBefore"].as_i64().unwrap();
    assert!([22, 23, 24, 25, 26, 27].contains(&schema_before));
    let project: EntityId = marker["projectId"].as_str().unwrap().parse().unwrap();
    let start = Instant::now();
    let storage = Arc::new(Storage::open(root.join("renovel.db"), root.join("blobs")).unwrap());
    let open_ms = start.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(
        storage.schema_version().unwrap(),
        renovel_storage::SCHEMA_VERSION
    );
    let initial_integrity = storage
        .verify_blob_integrity()
        .map_err(|error| error.to_string());
    if marker["missingBlobCount"].as_u64().unwrap_or(0) == 0 {
        initial_integrity.as_ref().unwrap();
    } else {
        assert_eq!(marker["sameMissingAsOriginal"], true);
        assert!(initial_integrity.is_err());
    }
    let service = IllustrationService::new(storage.clone());
    let start = Instant::now();
    let first = service.refresh_characters(project).unwrap();
    let first_ms = start.elapsed().as_secs_f64() * 1000.0;
    let mut repeat_ms = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        let next = service.refresh_characters(project).unwrap();
        repeat_ms.push(start.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(next.total, first.total);
        assert_eq!(next.items[0].id, first.items[0].id);
    }
    let start = Instant::now();
    let scenes = service.list_scenes(project, None).unwrap();
    let scenes_ms = start.elapsed().as_secs_f64() * 1000.0;
    let backup = root.join("backup-schema27");
    storage.backup_to(&backup).unwrap();
    let restored = Arc::new(
        Storage::restore_from(
            &backup,
            root.join("restored/renovel.db"),
            root.join("restored/blobs"),
        )
        .unwrap(),
    );
    assert_eq!(
        restored
            .verify_blob_integrity()
            .map_err(|error| error.to_string()),
        initial_integrity
    );
    assert_eq!(
        restored.schema_version().unwrap(),
        renovel_storage::SCHEMA_VERSION
    );
    let restored_service = IllustrationService::new(restored);
    let start = Instant::now();
    let replay = restored_service.refresh_characters(project).unwrap();
    let restored_refresh_ms = start.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(replay.total, first.total);
    assert_eq!(replay.items[0].id, first.items[0].id);
    let report = json!({"schemaBefore":schema_before,"schemaAfter":27,"openMs":open_ms,"characterCount":first.total,"summarizedChapters":first.summarized_chapters,"firstCharacterRefreshMs":first_ms,"repeatCharacterRefreshMs":repeat_ms,"sceneCount":scenes.len(),"sceneListMs":scenes_ms,"restoredCharacterRefreshMs":restored_refresh_ms,"preexistingMissingBlobCount":marker["missingBlobCount"],"blobIntegrityUnchangedAfterRestore":true,"backupRestore":"passed"});
    fs::write(
        root.join("migration-performance.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    println!("{report}");
}
