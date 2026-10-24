//! Controlled interleavings use independent Storage connections to the same
//! SQLite database, so a process-local mutex cannot make these tests pass.
use super::*;
use renovel_sync::SyncScope;
use serde_json::json;
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::thread;
use std::time::Duration;
use tempfile::TempDir;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HookPoint {
    AfterImagePublish,
    BeforeGcDelete,
    AfterBackupSnapshot,
}

type Hook = Arc<dyn Fn(HookPoint) + Send + Sync>;
static HOOKS: OnceLock<Mutex<HashMap<String, Hook>>> = OnceLock::new();

pub(crate) fn notify(hash: &str, point: HookPoint) {
    let hook = HOOKS
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .get(hash)
        .cloned();
    if let Some(hook) = hook {
        hook(point);
    }
}

struct InstalledHook(String);

impl InstalledHook {
    fn new(hash: &str, hook: impl Fn(HookPoint) + Send + Sync + 'static) -> Self {
        assert!(
            HOOKS
                .get_or_init(Default::default)
                .lock()
                .unwrap()
                .insert(hash.to_owned(), Arc::new(hook))
                .is_none()
        );
        Self(hash.to_owned())
    }
}

impl Drop for InstalledHook {
    fn drop(&mut self) {
        HOOKS.get().unwrap().lock().unwrap().remove(&self.0);
    }
}

fn image_request(project: EntityId) -> ImageAssetRequest {
    ImageAssetRequest {
        project_id: project,
        purpose: "cover".into(),
        target_id: None,
        prompt_draft_id: None,
        mime_type: "image/png".into(),
        width: 1,
        height: 1,
        requested_size: None,
        origin_style_group: None,
        provenance: json!({"fixture":"isolated-concurrency"}),
    }
}

fn pending_job(storage: &Storage, project: EntityId) -> EntityId {
    let request: ImageJobRequest = serde_json::from_value(json!({
        "projectId":project,"purpose":"cover","mode":"text_to_image",
        "styleId":"japanese_anime","requestId":EntityId::new_v4().to_string(),
        "modelId":EntityId::new_v4(),"effectivePrompt":"Isolated fixture"
    }))
    .unwrap();
    let job = ImageGenerationJob {
        id: EntityId::new_v4(),
        project_id: project,
        request_id: request.request_id.clone(),
        request_hash: "isolated-intent".into(),
        request,
        status: "sent".into(),
        error: None,
        asset_id: None,
        created_at: now(),
        updated_at: now(),
    };
    storage.create_image_job(&job).unwrap().id
}

fn publish(
    storage: &Storage,
    job: Option<EntityId>,
    request: &ImageAssetRequest,
    bytes: &[u8],
) -> Result<ImageAsset, StorageError> {
    match job {
        Some(id) => storage.complete_image_job(id, request, bytes),
        None => storage.store_image_asset(request, bytes),
    }
}

fn fixture() -> (TempDir, Arc<Storage>, Arc<Storage>, EntityId, Vec<u8>) {
    let directory = TempDir::new().unwrap();
    let db = directory.path().join("images.db");
    let blobs = directory.path().join("blobs");
    let first = Arc::new(Storage::open(&db, &blobs).unwrap());
    let project = first
        .create_project("Image concurrency fixture")
        .unwrap()
        .id;
    let second = Arc::new(Storage::open(&db, &blobs).unwrap());
    let bytes = format!("same-image-{}", EntityId::new_v4()).into_bytes();
    (directory, first, second, project, bytes)
}

#[test]
fn a_published_image_holds_the_database_write_lock_until_its_reference_is_committed() {
    for complete_job in [false, true] {
        let (_directory, writer, deleter, project, bytes) = fixture();
        let request = image_request(project);
        let previous = writer.store_image_asset(&request, &bytes).unwrap();
        let job = complete_job.then(|| pending_job(&writer, project));
        let (published_tx, published_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let release_rx = Mutex::new(release_rx);
        let _hook = InstalledHook::new(&previous.blob_hash, move |point| {
            if point == HookPoint::AfterImagePublish {
                published_tx.send(()).unwrap();
                release_rx.lock().unwrap().recv().unwrap();
            }
        });
        let writer_thread = {
            let writer = writer.clone();
            let bytes = bytes.clone();
            thread::spawn(move || publish(&writer, job, &request, &bytes))
        };
        published_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let (deleted_tx, deleted_rx) = mpsc::channel();
        let deletion_thread = thread::spawn(move || {
            let result = deleter.delete_image_asset(project, previous.id);
            deleted_tx.send(()).unwrap();
            result
        });
        let deletion_finished_early = deleted_rx.recv_timeout(Duration::from_millis(150)).is_ok();
        // Always release the worker before asserting, even on regression.
        release_tx.send(()).unwrap();
        let current = writer_thread.join().unwrap().unwrap();
        deletion_thread.join().unwrap().unwrap();
        assert!(!deletion_finished_early);
        assert_eq!(current.blob_hash, previous.blob_hash);
        assert_eq!(writer.read_blob(&current.blob_hash).unwrap(), bytes);
        assert!(writer.get_image_asset(project, previous.id).is_err());
        assert_eq!(writer.list_image_assets(project).unwrap(), vec![current]);
    }
}

#[test]
fn gc_blocks_new_image_publication_before_removing_shared_bytes() {
    for complete_job in [false, true] {
        let (_directory, deleter, writer, project, bytes) = fixture();
        let request = image_request(project);
        let previous = deleter.store_image_asset(&request, &bytes).unwrap();
        let job = complete_job.then(|| pending_job(&writer, project));
        let (gc_tx, gc_rx) = mpsc::channel();
        let (published_tx, published_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let release_rx = Mutex::new(release_rx);
        let _hook = InstalledHook::new(&previous.blob_hash, move |point| match point {
            HookPoint::BeforeGcDelete => {
                gc_tx.send(()).unwrap();
                release_rx.lock().unwrap().recv().unwrap();
            }
            HookPoint::AfterImagePublish => published_tx.send(()).unwrap(),
            HookPoint::AfterBackupSnapshot => {}
        });
        let deletion_thread = {
            let deleter = deleter.clone();
            thread::spawn(move || deleter.delete_image_asset(project, previous.id))
        };
        gc_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let writer_thread = {
            let writer = writer.clone();
            let bytes = bytes.clone();
            thread::spawn(move || publish(&writer, job, &request, &bytes))
        };
        let published_during_gc = published_rx
            .recv_timeout(Duration::from_millis(150))
            .is_ok();
        release_tx.send(()).unwrap();
        deletion_thread.join().unwrap().unwrap();
        let current = writer_thread.join().unwrap().unwrap();
        assert!(!published_during_gc);
        assert_eq!(current.blob_hash, previous.blob_hash);
        assert_eq!(writer.read_blob(&current.blob_hash).unwrap(), bytes);
        assert_eq!(writer.list_image_assets(project).unwrap(), vec![current]);
    }
}

#[test]
fn gc_keeps_bytes_when_the_blob_row_cannot_be_deleted() {
    let (_directory, storage, _peer, project, bytes) = fixture();
    let image = storage
        .store_image_asset(&image_request(project), &bytes)
        .unwrap();
    {
        let connection = storage.lock().unwrap();
        connection
            .execute_batch("CREATE TABLE isolated_blob_pin(hash TEXT REFERENCES blobs(hash));")
            .unwrap();
        connection
            .execute(
                "INSERT INTO isolated_blob_pin VALUES(?1)",
                [&image.blob_hash],
            )
            .unwrap();
    }
    storage.delete_image_asset(project, image.id).unwrap();
    assert!(storage.get_image_asset(project, image.id).is_err());
    assert_eq!(storage.read_blob(&image.blob_hash).unwrap(), bytes);
    storage
        .lock()
        .unwrap()
        .execute("DELETE FROM isolated_blob_pin", [])
        .unwrap();
    storage.cleanup_unreferenced_blob(&image.blob_hash);
    assert!(storage.read_blob(&image.blob_hash).is_err());
}

#[test]
fn terminal_job_replays_and_deleted_results_never_publish_unreferenced_bytes() {
    let (_directory, storage, _peer, project, bytes) = fixture();
    let request = image_request(project);
    let job = pending_job(&storage, project);
    let image = storage.complete_image_job(job, &request, &bytes).unwrap();
    let frozen_request = storage.get_image_job(job).unwrap().request;
    let replay_bytes = format!("unused-replay-{}", EntityId::new_v4()).into_bytes();
    assert_eq!(
        storage
            .complete_image_job(job, &request, &replay_bytes)
            .unwrap(),
        image
    );
    assert!(
        !storage
            .blobs
            .path_for(&crate::digest(&replay_bytes))
            .exists()
    );
    storage.delete_image_asset(project, image.id).unwrap();
    storage.delete_image_asset(project, image.id).unwrap();
    assert!(storage.complete_image_job(job, &request, &bytes).is_err());
    assert!(!storage.blobs.path_for(&image.blob_hash).exists());
    assert_eq!(
        serde_json::to_value(storage.get_image_job(job).unwrap().request).unwrap(),
        serde_json::to_value(frozen_request).unwrap()
    );
    let failed_job = pending_job(&storage, project);
    storage
        .transition_image_job(
            failed_job,
            &["sent"],
            "failed",
            Some("isolated failure"),
            None,
        )
        .unwrap();
    assert!(
        storage
            .complete_image_job(failed_job, &request, &bytes)
            .is_err()
    );
    assert!(!storage.blobs.path_for(&image.blob_hash).exists());
}

#[test]
fn failed_image_insert_cleans_new_bytes_without_removing_an_existing_deduplicated_asset() {
    let (_directory, storage, _peer, project, bytes) = fixture();
    let valid = image_request(project);
    let existing = storage.store_image_asset(&valid, &bytes).unwrap();
    let mut invalid = valid.clone();
    invalid.prompt_draft_id = Some(EntityId::new_v4());
    assert!(storage.store_image_asset(&invalid, &bytes).is_err());
    assert_eq!(storage.read_blob(&existing.blob_hash).unwrap(), bytes);
    let distinct = format!("failed-insert-{}", EntityId::new_v4()).into_bytes();
    assert!(storage.store_image_asset(&invalid, &distinct).is_err());
    assert!(!storage.blobs.path_for(&crate::digest(&distinct)).exists());
    assert_eq!(storage.list_image_assets(project).unwrap(), vec![existing]);
}

fn image_sync_entity(bytes: &[u8]) -> (crate::SyncEntityRecord, ImageAsset) {
    let directory = TempDir::new().unwrap();
    let source = Storage::open(
        directory.path().join("peer.db"),
        directory.path().join("blobs"),
    )
    .unwrap();
    let project = source
        .create_project(&format!("Imported image {}", EntityId::new_v4()))
        .unwrap()
        .id;
    let manuscript = source.create_source(project).unwrap();
    source
        .append_source_revision(manuscript.id, 0, b"Isolated sync source", "UTF-8")
        .unwrap();
    let image = source
        .store_image_asset(&image_request(project), bytes)
        .unwrap();
    let entity = source
        .list_sync_entities(&[SyncScope::Projects])
        .unwrap()
        .into_iter()
        .find(|row| row.entity_id == project.to_string())
        .unwrap();
    (entity, image)
}

#[test]
fn sync_import_holds_the_writer_lock_from_image_publication_through_reference_commit() {
    let (_directory, importer, deleter, local_project, bytes) = fixture();
    let previous = deleter
        .store_image_asset(&image_request(local_project), &bytes)
        .unwrap();
    let (entity, incoming) = image_sync_entity(&bytes);
    deleter
        .lock()
        .unwrap()
        .busy_timeout(Duration::ZERO)
        .unwrap();
    let (published_tx, published_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let release_rx = Mutex::new(release_rx);
    let _hook = InstalledHook::new(&previous.blob_hash, move |point| {
        if point == HookPoint::AfterImagePublish {
            published_tx.send(()).unwrap();
            release_rx.lock().unwrap().recv().unwrap();
        }
    });
    let worker = {
        let importer = importer.clone();
        thread::spawn(move || importer.apply_sync_entity(&entity))
    };
    published_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    let blocked = deleter.delete_image_asset(local_project, previous.id);
    release_tx.send(()).unwrap();
    worker.join().unwrap().unwrap();
    assert!(matches!(blocked, Err(ref error) if crate::is_storage_busy(error)));
    deleter
        .delete_image_asset(local_project, previous.id)
        .unwrap();
    assert_eq!(
        importer
            .get_image_asset(incoming.project_id, incoming.id)
            .unwrap(),
        incoming
    );
    assert_eq!(importer.read_blob(&incoming.blob_hash).unwrap(), bytes);
    assert!(
        importer
            .get_image_asset(local_project, previous.id)
            .is_err()
    );
}

#[test]
fn gc_blocks_sync_import_before_any_same_hash_image_is_published() {
    let (_directory, deleter, importer, local_project, bytes) = fixture();
    let previous = deleter
        .store_image_asset(&image_request(local_project), &bytes)
        .unwrap();
    let (entity, incoming) = image_sync_entity(&bytes);
    importer
        .lock()
        .unwrap()
        .busy_timeout(Duration::ZERO)
        .unwrap();
    let (gc_tx, gc_rx) = mpsc::channel();
    let (published_tx, published_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let release_rx = Mutex::new(release_rx);
    let _hook = InstalledHook::new(&previous.blob_hash, move |point| match point {
        HookPoint::BeforeGcDelete => {
            gc_tx.send(()).unwrap();
            release_rx.lock().unwrap().recv().unwrap();
        }
        HookPoint::AfterImagePublish => published_tx.send(()).unwrap(),
        HookPoint::AfterBackupSnapshot => {}
    });
    let worker = {
        let deleter = deleter.clone();
        thread::spawn(move || deleter.delete_image_asset(local_project, previous.id))
    };
    gc_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    let blocked = importer.apply_sync_entity(&entity);
    let published_before_lock = published_rx.try_recv().is_ok();
    release_tx.send(()).unwrap();
    worker.join().unwrap().unwrap();
    assert!(matches!(blocked, Err(ref error) if crate::is_storage_busy(error)));
    assert!(!published_before_lock);
    assert!(importer.get_project(incoming.project_id).is_err());
    importer.apply_sync_entity(&entity).unwrap();
    assert_eq!(
        importer
            .get_image_asset(incoming.project_id, incoming.id)
            .unwrap(),
        incoming
    );
    assert_eq!(importer.read_blob(&incoming.blob_hash).unwrap(), bytes);
}

#[test]
fn invalid_sync_package_never_publishes_new_image_bytes() {
    let (_directory, importer, _peer, _local_project, bytes) = fixture();
    let (mut entity, incoming) = image_sync_entity(&bytes);
    let mut package: serde_json::Value =
        serde_json::from_str(entity.payload_json.as_ref().unwrap()).unwrap();
    // The indexed asset and its frozen payload must identify the same project.
    package["tables"]["image_assets"][0]["project_id"] = json!(EntityId::new_v4());
    entity.payload_json = Some(package.to_string());
    assert!(importer.apply_sync_entity(&entity).is_err());
    assert!(!importer.blobs.path_for(&incoming.blob_hash).exists());
    assert!(importer.get_project(incoming.project_id).is_err());
}

#[test]
fn sync_export_repair_keeps_current_image_references_locked_until_bytes_are_captured() {
    let (_directory, exporter, deleter, project, bytes) = fixture();
    let source = exporter.create_source(project).unwrap();
    exporter
        .append_source_revision(source.id, 0, b"Isolated repair source", "UTF-8")
        .unwrap();
    let image = exporter
        .store_image_asset(&image_request(project), &bytes)
        .unwrap();
    // Cache a real exported package, then simulate the missing-file repair path.
    exporter.list_sync_entities(&[SyncScope::Projects]).unwrap();
    std::fs::remove_file(exporter.blobs.path_for(&image.blob_hash)).unwrap();
    deleter
        .lock()
        .unwrap()
        .busy_timeout(Duration::ZERO)
        .unwrap();
    let (published_tx, published_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let release_rx = Mutex::new(release_rx);
    let _hook = InstalledHook::new(&image.blob_hash, move |point| {
        if point == HookPoint::AfterImagePublish {
            published_tx.send(()).unwrap();
            release_rx.lock().unwrap().recv().unwrap();
        }
    });
    let worker = {
        let exporter = exporter.clone();
        thread::spawn(move || exporter.export_sync_project_package(project, false, false))
    };
    published_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    let blocked = deleter.delete_image_asset(project, image.id);
    release_tx.send(()).unwrap();
    let package = worker.join().unwrap().unwrap();
    assert!(matches!(blocked, Err(ref error) if crate::is_storage_busy(error)));
    assert_eq!(exporter.read_blob(&image.blob_hash).unwrap(), bytes);
    deleter.delete_image_asset(project, image.id).unwrap();
    let recovered = base64::Engine::decode(
        &base64::engine::general_purpose::STANDARD,
        package["blobs"][&image.blob_hash].as_str().unwrap(),
    )
    .unwrap();
    assert_eq!(recovered, bytes);
}

#[test]
fn sqlite_backup_uses_a_separate_writer_guard_and_excludes_uncommitted_rows() {
    use rusqlite::{
        Connection, TransactionBehavior,
        backup::{Backup, StepResult},
    };
    let directory = TempDir::new().unwrap();
    let path = directory.path().join("backup-api-proof.db");
    let mut source = Connection::open(&path).unwrap();
    source.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE proof(value TEXT); INSERT INTO proof VALUES('committed');").unwrap();
    let mut target = Connection::open_in_memory().unwrap();
    {
        let transaction = source
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        let backup = Backup::new(&transaction, &mut target).unwrap();
        // A bounded step proves why the source itself cannot own the guard;
        // run_to_completion here would repeatedly receive Busy/Locked.
        let outcome = backup.step(-1).unwrap();
        assert!(
            matches!(outcome, StepResult::Busy | StepResult::Locked),
            "same-source outcome: {outcome:?}"
        );
    }
    let mut guard = Connection::open(&path).unwrap();
    let guard_transaction = guard
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    guard_transaction
        .execute("INSERT INTO proof VALUES('uncommitted')", [])
        .unwrap();
    {
        let backup = Backup::new(&source, &mut target).unwrap();
        assert!(matches!(backup.step(-1).unwrap(), StepResult::Done));
    }
    let values: Vec<String> = target
        .prepare("SELECT value FROM proof")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(values, vec!["committed"]);
    guard_transaction.rollback().unwrap();
}

#[test]
fn backup_keeps_image_files_protected_after_the_database_snapshot_until_copy_finishes() {
    let (directory, storage, deleter, project, bytes) = fixture();
    let image = storage
        .store_image_asset(&image_request(project), &bytes)
        .unwrap();
    deleter
        .lock()
        .unwrap()
        .busy_timeout(Duration::ZERO)
        .unwrap();
    let key = storage.lock().unwrap().path().unwrap().to_owned();
    let destination = directory.path().join("backup");
    let (snapshot_tx, snapshot_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let release_rx = Mutex::new(release_rx);
    let _hook = InstalledHook::new(&key, move |point| {
        if point == HookPoint::AfterBackupSnapshot {
            snapshot_tx.send(()).unwrap();
            release_rx.lock().unwrap().recv().unwrap();
        }
    });
    let worker = {
        let storage = storage.clone();
        let destination = destination.clone();
        thread::spawn(move || storage.backup_to(destination))
    };
    snapshot_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    let blocked = deleter.delete_image_asset(project, image.id);
    release_tx.send(()).unwrap();
    worker.join().unwrap().unwrap();
    assert!(matches!(blocked, Err(ref error) if crate::is_storage_busy(error)));
    deleter.delete_image_asset(project, image.id).unwrap();
    assert!(storage.read_blob(&image.blob_hash).is_err());
    let restored = Storage::restore_from(
        &destination,
        directory.path().join("restored.db"),
        directory.path().join("restored-blobs"),
    )
    .unwrap();
    assert_eq!(restored.get_image_asset(project, image.id).unwrap(), image);
    assert_eq!(restored.read_blob(&image.blob_hash).unwrap(), bytes);
}

#[test]
fn failed_backup_blob_copy_releases_the_guard_and_leaves_live_images_untouched() {
    let (directory, storage, deleter, project, bytes) = fixture();
    let image = storage
        .store_image_asset(&image_request(project), &bytes)
        .unwrap();
    deleter
        .lock()
        .unwrap()
        .busy_timeout(Duration::ZERO)
        .unwrap();
    let destination = directory.path().join("failed-backup");
    let (_, blob_destination) = crate::backup_paths(&destination).unwrap();
    std::fs::create_dir_all(blob_destination.parent().unwrap()).unwrap();
    std::fs::write(&blob_destination, b"block blob directory creation").unwrap();
    assert!(storage.backup_to(&destination).is_err());
    assert_eq!(storage.get_image_asset(project, image.id).unwrap(), image);
    assert_eq!(storage.read_blob(&image.blob_hash).unwrap(), bytes);
    deleter.delete_image_asset(project, image.id).unwrap();
    assert!(storage.read_blob(&image.blob_hash).is_err());
}
