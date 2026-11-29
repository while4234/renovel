//! Native-only lifecycle, filesystem, and credential adapters.
//!
//! The web host deliberately cannot access this module.  All filesystem access
//! is initiated by an explicit native command and the runtime still receives a
//! validated destination path before it writes an export.

use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io,
    net::SocketAddr,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use fs2::FileExt;
use keyring::Entry;
use renovel_providers::{PlatformSecretStore, SecretStore, SecretValue};
use renovel_storage::Storage;
use runtime_contracts::HostKind;
use runtime_core::RuntimeService;
use serde::{Deserialize, Serialize};
use tauri::{Manager, Window};
use thiserror::Error;
use tokio_util::sync::CancellationToken;
use zeroize::Zeroize;

const CREDENTIAL_SERVICE: &str = "com.while4234.renovel";
#[cfg(target_os = "windows")]
const WINDOWS_DATA_DIR_NAME: &str = ".renovel-data";

static PROCESS_LOCKS: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();

#[derive(Debug, Error)]
pub enum NativeHostError {
    #[error("native app data directory is unavailable: {0}")]
    AppData(String),
    #[error("native storage could not be opened: {0}")]
    Storage(String),
    #[error("native instance lock failed: {0}")]
    InstanceLock(String),
    #[error("the native app is already running")]
    AlreadyRunning,
    #[error("native session marker failed: {0}")]
    SessionMarker(String),
    #[error("directory is invalid: {0}")]
    InvalidDirectory(String),
    #[error("directory is not writable: {0}")]
    DirectoryPermission(String),
    #[error("credential store failed: {0}")]
    Credential(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryInfo {
    pub path: String,
    pub writable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSelection {
    pub path: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveFileDialogFilter {
    pub name: Option<String>,
    pub extensions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LifecycleStatus {
    pub recovered_from_crash: bool,
    pub active_tasks: bool,
    pub close_requested: bool,
    pub backgrounded: bool,
    pub low_memory: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseRequestNotice {
    pub active_tasks: bool,
    pub message: &'static str,
}

#[derive(Debug, Serialize, Deserialize)]
struct SessionRecord {
    pid: u32,
    started_at: u64,
    clean_shutdown: bool,
}

/// A process-owned lock.  OS lock release after a crash makes the next launch
/// recoverable without trusting a stale PID file.
pub struct InstanceLock {
    file: File,
    process_key: PathBuf,
}

impl InstanceLock {
    pub fn acquire(path: impl Into<PathBuf>) -> Result<Self, NativeHostError> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| NativeHostError::InstanceLock(error.to_string()))?;
        }
        let process_key = path
            .parent()
            .and_then(|parent| fs::canonicalize(parent).ok())
            .unwrap_or_else(|| path.parent().unwrap_or_else(|| Path::new(".")).to_owned())
            .join(path.file_name().unwrap_or_default());
        let process_locks = PROCESS_LOCKS.get_or_init(|| Mutex::new(HashSet::new()));
        let mut process_locks = process_locks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if process_locks.contains(&process_key) {
            return Err(NativeHostError::AlreadyRunning);
        }
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|error| NativeHostError::InstanceLock(error.to_string()))?;
        if let Err(error) = file.try_lock_exclusive() {
            if error.kind() == io::ErrorKind::WouldBlock
                || matches!(error.raw_os_error(), Some(32 | 33))
            {
                return Err(NativeHostError::AlreadyRunning);
            }
            return Err(NativeHostError::InstanceLock(error.to_string()));
        }

        file.set_len(0)
            .and_then(|_| {
                use std::io::Write;
                let mut handle = &file;
                writeln!(handle, "{}", std::process::id())
            })
            .map_err(|error| NativeHostError::InstanceLock(error.to_string()))?;
        process_locks.insert(process_key.clone());
        Ok(Self { file, process_key })
    }
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
        // Keep the lock path in place after releasing the OS lock.  Removing
        // it creates a race where a second process can lock the old inode and
        // a third process can then create a new inode at the same path,
        // resulting in two native instances using one database.
        if let Some(process_locks) = PROCESS_LOCKS.get() {
            let mut process_locks = process_locks
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            process_locks.remove(&self.process_key);
        }
    }
}

#[derive(Clone)]
pub struct RecoveryMarker {
    path: PathBuf,
}

impl RecoveryMarker {
    pub fn begin(path: impl Into<PathBuf>) -> Result<(Self, bool), NativeHostError> {
        let marker = Self { path: path.into() };
        if let Some(parent) = marker.path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| NativeHostError::SessionMarker(error.to_string()))?;
        }
        let recovered = match fs::read(&marker.path) {
            Ok(bytes) => serde_json::from_slice::<SessionRecord>(&bytes)
                .map(|record| !record.clean_shutdown)
                .unwrap_or(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(NativeHostError::SessionMarker(error.to_string())),
        };
        marker.write(SessionRecord {
            pid: std::process::id(),
            started_at: unix_now(),
            clean_shutdown: false,
        })?;
        Ok((marker, recovered))
    }

    pub fn mark_clean(&self) {
        let _ = self.write(SessionRecord {
            pid: std::process::id(),
            started_at: unix_now(),
            clean_shutdown: true,
        });
    }

    fn write(&self, record: SessionRecord) -> Result<(), NativeHostError> {
        let bytes = serde_json::to_vec(&record)
            .map_err(|error| NativeHostError::SessionMarker(error.to_string()))?;
        let temporary = self.path.with_extension("tmp");
        fs::write(&temporary, bytes)
            .and_then(|_| fs::rename(&temporary, &self.path))
            .map_err(|error| NativeHostError::SessionMarker(error.to_string()))
    }
}

pub struct LifecycleState {
    marker: RecoveryMarker,
    recovered_from_crash: bool,
    active_tasks: AtomicBool,
    close_requested: AtomicBool,
    close_approved: AtomicBool,
    backgrounded: AtomicBool,
    low_memory: AtomicBool,
}

impl LifecycleState {
    fn new(marker: RecoveryMarker, recovered_from_crash: bool) -> Self {
        Self {
            marker,
            recovered_from_crash,
            active_tasks: AtomicBool::new(false),
            close_requested: AtomicBool::new(false),
            close_approved: AtomicBool::new(false),
            backgrounded: AtomicBool::new(false),
            low_memory: AtomicBool::new(false),
        }
    }

    pub fn set_active_tasks(&self, active: bool) {
        self.active_tasks.store(active, Ordering::Release);
        if !active {
            self.close_requested.store(false, Ordering::Release);
        }
    }

    pub fn request_close(&self) -> bool {
        let blocked = self.active_tasks.load(Ordering::Acquire)
            && !self.close_approved.load(Ordering::Acquire);
        self.close_requested.store(blocked, Ordering::Release);
        blocked
    }

    pub fn set_mobile_state(&self, state: &str) {
        match state {
            "background" => self.backgrounded.store(true, Ordering::Release),
            "foreground" => {
                self.backgrounded.store(false, Ordering::Release);
                self.low_memory.store(false, Ordering::Release);
            }
            "low_memory" => self.low_memory.store(true, Ordering::Release),
            _ => {}
        }
    }

    pub fn approve_close(&self) {
        self.close_approved.store(true, Ordering::Release);
        self.close_requested.store(false, Ordering::Release);
    }

    pub fn mark_clean(&self) {
        self.marker.mark_clean();
    }

    pub fn status(&self) -> LifecycleStatus {
        LifecycleStatus {
            recovered_from_crash: self.recovered_from_crash,
            active_tasks: self.active_tasks.load(Ordering::Acquire),
            close_requested: self.close_requested.load(Ordering::Acquire),
            backgrounded: self.backgrounded.load(Ordering::Acquire),
            low_memory: self.low_memory.load(Ordering::Acquire),
        }
    }
}

pub struct NativeAppState {
    pub(crate) background_work: Arc<renovel_server::background_work::BackgroundWork>,
    pub(crate) listening: Arc<renovel_listening::session::ListeningManager>,
    pub(crate) service: RuntimeService,
    pub(crate) lifecycle: Arc<LifecycleState>,
    api_base: String,
    shutdown: CancellationToken,
    _instance_lock: InstanceLock,
}

#[cfg(target_os = "windows")]
fn copy_directory_if_missing(source: &Path, destination: &Path) -> io::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        if source_path.is_dir() {
            copy_directory_if_missing(&source_path, &destination_path)?;
        } else if source_path.is_file() && !destination_path.exists() {
            fs::copy(source_path, destination_path)?;
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn migrate_legacy_database_if_missing(target: &Path, legacy: &Path) -> io::Result<()> {
    let target_db = target.join("renovel.db");
    if target_db.exists() {
        return Ok(());
    }

    // Stage the complete SQLite family before publishing anything. Publish
    // the database last so a failed copy can never leave a visible new DB
    // paired with missing legacy WAL pages.
    let staging = target.join(".legacy-database-migration");
    fs::create_dir_all(&staging)?;
    for name in ["renovel.db", "renovel.db-wal", "renovel.db-shm"] {
        let source = legacy.join(name);
        let staged = staging.join(name);
        if source.is_file() {
            fs::copy(source, staged)?;
        } else if staged.exists() {
            fs::remove_file(staged)?;
        }
    }
    for name in ["renovel.db-wal", "renovel.db-shm"] {
        let staged = staging.join(name);
        let destination = target.join(name);
        if staged.is_file() {
            fs::copy(staged, destination)?;
        } else if destination.exists() {
            // A previous interrupted attempt may have left only sidecars.
            // They cannot belong to a target DB because none exists yet.
            fs::remove_file(destination)?;
        }
    }
    fs::rename(staging.join("renovel.db"), target_db)?;
    for name in ["renovel.db-wal", "renovel.db-shm"] {
        let staged = staging.join(name);
        if staged.exists() {
            fs::remove_file(staged)?;
        }
    }
    fs::remove_dir(staging)?;
    Ok(())
}

#[cfg(target_os = "windows")]
fn migrate_legacy_data_dir(target: &Path, legacy: &Path) -> io::Result<bool> {
    let legacy_db = legacy.join("renovel.db");
    if !legacy_db.is_file() {
        return Ok(false);
    }
    fs::create_dir_all(target)?;
    // WAL/SHM belong to one exact SQLite file. After the target has its own
    // database, copying an old WAL into it can replay unrelated legacy pages
    // and make newer projects/configuration disappear on the next reopen.
    migrate_legacy_database_if_missing(target, legacy)?;
    let legacy_auth = legacy.join("web-auth.json");
    let target_auth = target.join("web-auth.json");
    if legacy_auth.is_file() && !target_auth.exists() {
        fs::copy(legacy_auth, target_auth)?;
    }
    let source_blobs = legacy.join("blobs");
    if source_blobs.is_dir() {
        copy_directory_if_missing(&source_blobs, &target.join("blobs"))?;
    }
    Ok(true)
}

fn native_data_dir<R: tauri::Runtime>(app: &tauri::App<R>) -> Result<PathBuf, NativeHostError> {
    #[cfg(target_os = "windows")]
    {
        return app
            .path()
            .home_dir()
            .map(|home| home.join(WINDOWS_DATA_DIR_NAME))
            .map_err(|error| NativeHostError::AppData(error.to_string()));
    }

    #[cfg(not(target_os = "windows"))]
    app.path()
        .app_data_dir()
        .map_err(|error| NativeHostError::AppData(error.to_string()))
}

impl NativeAppState {
    pub fn initialize<R: tauri::Runtime>(
        app: &tauri::App<R>,
    ) -> Result<Option<Self>, NativeHostError> {
        let data_dir = native_data_dir(app)?;
        fs::create_dir_all(&data_dir)
            .map_err(|error| NativeHostError::AppData(error.to_string()))?;
        let instance_lock = match InstanceLock::acquire(data_dir.join("instance.lock")) {
            Ok(lock) => lock,
            Err(NativeHostError::AlreadyRunning) => return Ok(None),
            Err(error) => return Err(error),
        };
        #[cfg(target_os = "windows")]
        {
            // Migration also writes the shared data directory, so it must
            // be protected by the same lock as normal database startup.
            let legacy = app
                .path()
                .app_data_dir()
                .map_err(|error| NativeHostError::AppData(error.to_string()))?;
            migrate_legacy_data_dir(&data_dir, &legacy)
                .map_err(|error| NativeHostError::AppData(error.to_string()))?;
        }
        let (marker, recovered_from_crash) = RecoveryMarker::begin(data_dir.join("session.json"))?;
        let storage = Arc::new(
            Storage::open(data_dir.join("renovel.db"), data_dir.join("blobs"))
                .map_err(|error| NativeHostError::Storage(error.to_string()))?,
        );
        if recovered_from_crash {
            storage
                .recover_interrupted_summary_runs()
                .map_err(|error| NativeHostError::Storage(error.to_string()))?;
        }
        let service = RuntimeService::with_storage(HostKind::Native, Arc::clone(&storage));
        let listening = crate::listening::initialize(app, Arc::clone(&storage), data_dir.clone())
            .map_err(NativeHostError::Storage)?;
        let secrets = Arc::new(PlatformSecretStore::with_persistent_writer(
            |reference, secret| {
                set_credential(reference, secret)
                    .map_err(|_| renovel_providers::SecretStoreError::Unavailable)
            },
        ));
        let sync_identity_ref = renovel_server::sync_identity_reference(
            &storage
                .sync_device_id()
                .map_err(|error| NativeHostError::Storage(error.to_string()))?,
        );
        if let Ok(Some(identity)) = get_credential(&sync_identity_ref) {
            let _ = secrets.put_sync_secret(&sync_identity_ref, SecretValue::new(identity));
        }
        if let Ok(records) = storage.list_model_records() {
            for record in records {
                let Some(reference) = record.credential_ref.as_deref() else {
                    continue;
                };
                if let Ok(Some(secret)) = get_credential(reference) {
                    let _ = tauri::async_runtime::block_on(
                        secrets.put(reference, SecretValue::new(secret)),
                    );
                }
            }
        }
        let listener = tauri::async_runtime::block_on(bind_local_api())
            .map_err(|error| NativeHostError::Storage(error.to_string()))?;
        let address = listener
            .local_addr()
            .map_err(|error| NativeHostError::Storage(error.to_string()))?;
        let shutdown = CancellationToken::new();
        let shutdown_signal = shutdown.clone();
        let background_work = Arc::new(renovel_server::background_work::BackgroundWork::default());
        let api_router = tauri::async_runtime::block_on(async {
            renovel_server::router_with_background_work(
                service.clone(),
                storage,
                Arc::clone(&secrets),
                Arc::clone(&background_work),
            )
        });
        if let Ok(Some(identity)) = secrets.get_sync_secret(&sync_identity_ref) {
            let _ = set_credential(&sync_identity_ref, identity.as_str());
        }
        tauri::async_runtime::spawn(async move {
            let _ = axum::serve(listener, api_router)
                .with_graceful_shutdown(shutdown_signal.cancelled_owned())
                .await;
        });
        Ok(Some(Self {
            background_work,
            listening,
            service,
            lifecycle: Arc::new(LifecycleState::new(marker, recovered_from_crash)),
            api_base: format!("http://{address}"),
            shutdown,
            _instance_lock: instance_lock,
        }))
    }

    pub(crate) fn api_base(&self) -> &str {
        &self.api_base
    }
}

impl Drop for NativeAppState {
    fn drop(&mut self) {
        self.lifecycle.mark_clean();
        self.shutdown.cancel();
    }
}

async fn bind_local_api() -> io::Result<tokio::net::TcpListener> {
    tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await
}

pub async fn choose_directory(window: &Window, initial: Option<String>) -> Option<DirectoryInfo> {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title("选择 Renovel 文件夹")
        .set_parent(window);
    if let Some(path) = initial.filter(|value| !value.trim().is_empty()) {
        let candidate = PathBuf::from(path);
        if candidate.is_dir() {
            dialog = dialog.set_directory(candidate);
        }
    }
    dialog
        .pick_folder()
        .await
        .and_then(|file| validate_directory(file.path()).ok())
}

pub async fn choose_file(window: &Window) -> Option<FileSelection> {
    rfd::AsyncFileDialog::new()
        .set_title("选择 Renovel 电子书")
        .set_parent(window)
        .add_filter("电子书", &["txt", "json", "epub", "mobi", "azw3"])
        .pick_file()
        .await
        .map(|path| FileSelection {
            name: path.file_name(),
            path: path.path().to_string_lossy().into_owned(),
        })
}

/// Show the native Save As dialog and return the user-selected destination.
///
/// The workbench UI uses Tauri's `plugin:dialog|save` command for
/// template and novel exports. Returning the actual path here lets the
/// follow-up `plugin:fs|write_text_file` call write to the location chosen by
/// the user instead of falling back to a browser download.
pub async fn choose_save_file(
    window: &Window,
    title: Option<String>,
    default_path: Option<String>,
    file_name: Option<String>,
    filters: Option<Vec<SaveFileDialogFilter>>,
) -> Option<FileSelection> {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title(
            title
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| "另存为".to_owned()),
        )
        .set_parent(window);

    let mut valid_filters = false;
    for filter in filters.unwrap_or_default() {
        let extensions = filter
            .extensions
            .into_iter()
            .map(|extension| {
                extension
                    .trim()
                    .trim_start_matches("*.")
                    .trim_start_matches('.')
                    .to_owned()
            })
            .filter(|extension| !extension.is_empty())
            .collect::<Vec<_>>();
        if extensions.is_empty() {
            continue;
        }
        let name = filter
            .name
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "文件".to_owned());
        dialog = dialog.add_filter(name, &extensions);
        valid_filters = true;
    }
    if !valid_filters {
        // Keep the historical template-export behavior when callers only pass
        // the old `fileName` field and omit filter metadata.
        dialog = dialog.add_filter("JSON", &["json"]);
    }

    let requested_name = default_path.or(file_name);
    if let Some(requested_name) = requested_name.filter(|value| !value.trim().is_empty()) {
        let requested_path = PathBuf::from(&requested_name);
        if requested_path.is_absolute() {
            if let Some(parent) = requested_path.parent().filter(|path| path.is_dir()) {
                dialog = dialog.set_directory(parent);
            }
            if let Some(name) = requested_path.file_name() {
                dialog = dialog.set_file_name(name.to_string_lossy());
            }
        } else {
            dialog = dialog.set_file_name(requested_name);
        }
    }
    dialog.save_file().await.map(|file| FileSelection {
        name: file.file_name(),
        path: file.path().to_string_lossy().into_owned(),
    })
}

pub fn read_file(path: &Path) -> Result<Vec<u8>, NativeHostError> {
    const MAX_UPLOAD_BYTES: u64 = 50 * 1024 * 1024;
    let metadata = fs::metadata(path).map_err(|error| {
        NativeHostError::Storage(format!("selected file is unavailable: {error}"))
    })?;
    if !metadata.is_file() {
        return Err(NativeHostError::Storage(
            "selected path is not a file".to_owned(),
        ));
    }
    if metadata.len() > MAX_UPLOAD_BYTES {
        return Err(NativeHostError::Storage(
            "selected file exceeds the 50MB upload limit".to_owned(),
        ));
    }
    fs::read(path).map_err(|error| {
        NativeHostError::Storage(format!("selected file could not be read: {error}"))
    })
}

pub fn write_file(path: &Path, bytes: &[u8]) -> Result<(), NativeHostError> {
    const MAX_EXPORT_BYTES: usize = 50 * 1024 * 1024;
    if bytes.len() > MAX_EXPORT_BYTES {
        return Err(NativeHostError::Storage(
            "export file exceeds the 50MB limit".to_owned(),
        ));
    }
    let parent = path.parent().ok_or_else(|| {
        NativeHostError::Storage("export destination has no parent directory".to_owned())
    })?;
    if !parent.is_dir() {
        return Err(NativeHostError::Storage(
            "export destination directory is unavailable".to_owned(),
        ));
    }
    fs::write(path, bytes).map_err(|error| {
        NativeHostError::Storage(format!("export file could not be written: {error}"))
    })
}

pub fn validate_directory(path: &Path) -> Result<DirectoryInfo, NativeHostError> {
    if path.as_os_str().is_empty() {
        return Err(NativeHostError::InvalidDirectory(
            "directory path is empty".to_owned(),
        ));
    }
    let metadata = fs::metadata(path).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            NativeHostError::InvalidDirectory("directory does not exist".to_owned())
        } else {
            NativeHostError::InvalidDirectory(error.to_string())
        }
    })?;
    if !metadata.is_dir() {
        return Err(NativeHostError::InvalidDirectory(
            "selected path is a file, not a directory".to_owned(),
        ));
    }
    probe_writable(path)?;
    Ok(DirectoryInfo {
        path: path.to_string_lossy().into_owned(),
        writable: true,
    })
}

pub fn open_directory(path: &Path) -> Result<(), NativeHostError> {
    validate_directory(path)?;
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("explorer.exe");
        command.arg(path);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        command.arg(path);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(path);
        command
    };
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| NativeHostError::InvalidDirectory(error.to_string()))
}

fn probe_writable(path: &Path) -> Result<(), NativeHostError> {
    let probe = path.join(format!(
        ".renovel-write-test-{}-{}",
        std::process::id(),
        unix_now()
    ));
    match OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(file) => {
            drop(file);
            fs::remove_file(&probe)
                .map_err(|error| NativeHostError::DirectoryPermission(error.to_string()))?;
            Ok(())
        }
        Err(error) => Err(NativeHostError::DirectoryPermission(error.to_string())),
    }
}

pub fn credential_store_available() -> bool {
    Entry::store_status().is_ok()
}

pub fn set_credential(credential_ref: &str, secret: &str) -> Result<(), NativeHostError> {
    validate_credential_ref(credential_ref)?;
    if secret.is_empty() {
        return Err(NativeHostError::Credential(
            "credential value cannot be empty".to_owned(),
        ));
    }
    let entry = Entry::new(CREDENTIAL_SERVICE, credential_ref)
        .map_err(|error| NativeHostError::Credential(error.to_string()))?;
    let mut secret = secret.to_owned();
    let result = entry
        .set_password(&secret)
        .map_err(|error| NativeHostError::Credential(error.to_string()));
    secret.zeroize();
    result
}

pub fn get_credential(credential_ref: &str) -> Result<Option<String>, NativeHostError> {
    validate_credential_ref(credential_ref)?;
    let entry = Entry::new(CREDENTIAL_SERVICE, credential_ref)
        .map_err(|error| NativeHostError::Credential(error.to_string()))?;
    match entry.get_password() {
        Ok(secret) => Ok(Some(secret)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(NativeHostError::Credential(error.to_string())),
    }
}

pub fn delete_credential(credential_ref: &str) -> Result<(), NativeHostError> {
    validate_credential_ref(credential_ref)?;
    let entry = Entry::new(CREDENTIAL_SERVICE, credential_ref)
        .map_err(|error| NativeHostError::Credential(error.to_string()))?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(NativeHostError::Credential(error.to_string())),
    }
}

fn validate_credential_ref(credential_ref: &str) -> Result<(), NativeHostError> {
    let value = credential_ref.trim();
    if value.is_empty() || value.len() > 255 || value.chars().any(char::is_control) {
        return Err(NativeHostError::Credential(
            "credential reference must be a non-empty, short opaque identifier".to_owned(),
        ));
    }
    Ok(())
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn instance_lock_blocks_a_second_owner_and_recovers_after_drop() {
        let directory = TempDir::new().expect("temp directory");
        let path = directory.path().join("instance.lock");
        let first = InstanceLock::acquire(&path).expect("first lock");
        assert!(matches!(
            InstanceLock::acquire(&path),
            Err(NativeHostError::AlreadyRunning)
        ));
        drop(first);
        assert!(path.is_file(), "the lock path remains stable after release");
        let _second = InstanceLock::acquire(&path).expect("lock after release");
    }

    #[test]
    fn recovery_marker_reports_unclean_previous_session() {
        let directory = TempDir::new().expect("temp directory");
        let path = directory.path().join("session.json");
        fs::write(
            &path,
            serde_json::to_vec(&SessionRecord {
                pid: 99,
                started_at: 1,
                clean_shutdown: false,
            })
            .expect("session JSON"),
        )
        .expect("write marker");
        let (marker, recovered) = RecoveryMarker::begin(&path).expect("begin");
        assert!(recovered);
        marker.mark_clean();
        let record: SessionRecord =
            serde_json::from_slice(&fs::read(&path).expect("read marker")).expect("record");
        assert!(record.clean_shutdown);
    }

    #[test]
    fn directory_validation_distinguishes_file_and_folder() {
        let directory = TempDir::new().expect("temp directory");
        let file = directory.path().join("occupied.txt");
        fs::write(&file, b"fixture").expect("fixture");
        assert!(matches!(
            validate_directory(&file),
            Err(NativeHostError::InvalidDirectory(message)) if message.contains("file")
        ));
        assert!(
            validate_directory(directory.path())
                .expect("writable directory")
                .writable
        );
    }

    #[test]
    fn credential_reference_never_accepts_secret_like_invalid_values() {
        assert!(validate_credential_ref("").is_err());
        assert!(validate_credential_ref("provider\nsecret").is_err());
        assert!(validate_credential_ref("provider/demo").is_ok());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_credential_round_trip_uses_the_os_store() {
        if !credential_store_available() {
            return;
        }
        let credential_ref = format!("pr20-test/{}", std::process::id());
        let secret = "pr20-neutral-secret";
        let _ = delete_credential(&credential_ref);
        set_credential(&credential_ref, secret).expect("store credential");
        let loaded = get_credential(&credential_ref).expect("read credential");
        delete_credential(&credential_ref).expect("delete credential");
        assert_eq!(loaded.as_deref(), Some(secret));
        assert_eq!(
            get_credential(&credential_ref).expect("read deleted credential"),
            None
        );
    }

    #[test]
    fn lifecycle_requires_explicit_confirmation_before_closing_active_tasks() {
        let directory = TempDir::new().expect("temp directory");
        let (marker, recovered) =
            RecoveryMarker::begin(directory.path().join("session.json")).expect("marker");
        let state = LifecycleState::new(marker, recovered);
        state.set_active_tasks(true);
        assert!(state.request_close());
        assert!(state.status().close_requested);
        state.approve_close();
        assert!(!state.request_close());
    }

    #[test]
    fn invalid_directory_does_not_spawn_a_process() {
        let missing = PathBuf::from("this-directory-does-not-exist-for-renovel");
        assert!(open_directory(&missing).is_err());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn legacy_data_migration_preserves_existing_target_files() {
        let legacy = TempDir::new().expect("legacy directory");
        let target = TempDir::new().expect("target directory");
        fs::create_dir_all(legacy.path().join("blobs")).expect("legacy blobs");
        fs::write(legacy.path().join("renovel.db"), b"legacy").expect("legacy db");
        fs::write(legacy.path().join("blobs/item"), b"blob").expect("legacy blob");
        assert!(migrate_legacy_data_dir(target.path(), legacy.path()).expect("migration"));
        assert_eq!(
            fs::read(target.path().join("renovel.db")).expect("db"),
            b"legacy"
        );
        assert_eq!(
            fs::read(target.path().join("blobs/item")).expect("blob"),
            b"blob"
        );

        fs::write(target.path().join("renovel.db"), b"new").expect("new db");
        assert!(migrate_legacy_data_dir(target.path(), legacy.path()).expect("repeat"));
        assert_eq!(
            fs::read(target.path().join("renovel.db")).expect("db"),
            b"new"
        );
        fs::write(target.path().join("blobs/item"), b"new blob").expect("new blob");
        fs::write(legacy.path().join("blobs/second"), b"second blob").expect("second blob");
        assert!(migrate_legacy_data_dir(target.path(), legacy.path()).expect("third migration"));
        assert_eq!(
            fs::read(target.path().join("blobs/item")).expect("existing blob"),
            b"new blob"
        );
        assert_eq!(
            fs::read(target.path().join("blobs/second")).expect("new blob"),
            b"second blob"
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn legacy_migration_never_attaches_an_old_wal_to_an_existing_database() {
        let legacy = TempDir::new().expect("legacy directory");
        let target = TempDir::new().expect("target directory");
        fs::write(legacy.path().join("renovel.db"), b"old database").expect("legacy db");
        fs::write(legacy.path().join("renovel.db-wal"), b"old pages").expect("legacy wal");
        fs::write(legacy.path().join("renovel.db-shm"), b"old index").expect("legacy shm");
        fs::write(target.path().join("renovel.db"), b"current database").expect("target db");

        assert!(migrate_legacy_data_dir(target.path(), legacy.path()).expect("migration"));

        assert_eq!(
            fs::read(target.path().join("renovel.db")).expect("current database"),
            b"current database"
        );
        assert!(!target.path().join("renovel.db-wal").exists());
        assert!(!target.path().join("renovel.db-shm").exists());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn first_legacy_migration_publishes_database_and_sidecars_as_one_family() {
        let legacy = TempDir::new().expect("legacy directory");
        let target = TempDir::new().expect("target directory");
        for (name, bytes) in [
            ("renovel.db", b"legacy database".as_slice()),
            ("renovel.db-wal", b"legacy pages".as_slice()),
            ("renovel.db-shm", b"legacy index".as_slice()),
        ] {
            fs::write(legacy.path().join(name), bytes).expect("legacy file");
        }

        assert!(migrate_legacy_data_dir(target.path(), legacy.path()).expect("migration"));

        for name in ["renovel.db", "renovel.db-wal", "renovel.db-shm"] {
            assert_eq!(
                fs::read(target.path().join(name)).expect("target file"),
                fs::read(legacy.path().join(name)).expect("legacy file"),
                "{name} must come from the same legacy database family"
            );
        }
        assert!(!target.path().join(".legacy-database-migration").exists());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn failed_legacy_staging_does_not_publish_a_partial_database() {
        let legacy = TempDir::new().expect("legacy directory");
        let target = TempDir::new().expect("target directory");
        fs::write(legacy.path().join("renovel.db"), b"legacy database").expect("legacy db");
        fs::write(legacy.path().join("renovel.db-wal"), b"legacy pages").expect("legacy wal");
        // A destination directory makes the second staged copy fail after
        // the database has been staged, before any target file is published.
        fs::create_dir_all(
            target
                .path()
                .join(".legacy-database-migration/renovel.db-wal"),
        )
        .expect("blocked staging file");

        assert!(migrate_legacy_data_dir(target.path(), legacy.path()).is_err());

        assert!(!target.path().join("renovel.db").exists());
        assert!(!target.path().join("renovel.db-wal").exists());
        assert!(!target.path().join("renovel.db-shm").exists());
    }
}
