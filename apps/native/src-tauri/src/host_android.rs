//! Android host state.
//!
//! Android document providers return `content://` URIs.  This host never
//! converts those URIs into `std::fs` paths; the mobile bridge reads or writes
//! through the provider and the Rust core receives owned bytes only.

use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use renovel_providers::{PlatformSecretStore, SecretStore, SecretValue};
use renovel_storage::Storage;
use runtime_contracts::HostKind;
use runtime_core::RuntimeService;
use serde::{Deserialize, Serialize};
use tauri::{Manager, Window};
use thiserror::Error;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Error)]
pub enum NativeHostError {
    #[error("Android app data directory is unavailable: {0}")]
    AppData(String),
    #[error("Android storage could not be opened: {0}")]
    Storage(String),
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
    clean_shutdown: bool,
}

struct RecoveryMarker {
    path: PathBuf,
}

impl RecoveryMarker {
    fn begin(path: impl Into<PathBuf>) -> Result<(Self, bool), NativeHostError> {
        let path = path.into();
        let recovered = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice::<SessionRecord>(&bytes)
                .map(|record| !record.clean_shutdown)
                .unwrap_or(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(NativeHostError::AppData(error.to_string())),
        };
        let marker = Self { path };
        marker.write(false)?;
        Ok((marker, recovered))
    }

    fn write(&self, clean_shutdown: bool) -> Result<(), NativeHostError> {
        let bytes = serde_json::to_vec(&SessionRecord { clean_shutdown })
            .map_err(|error| NativeHostError::AppData(error.to_string()))?;
        fs::write(&self.path, bytes).map_err(|error| NativeHostError::AppData(error.to_string()))
    }

    fn mark_clean(&self) {
        let _ = self.write(true);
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

    pub fn request_close(&self) -> bool {
        let blocked = self.active_tasks.load(Ordering::Acquire)
            && !self.close_approved.load(Ordering::Acquire);
        self.close_requested.store(blocked, Ordering::Release);
        blocked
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
}

impl NativeAppState {
    pub fn initialize<R: tauri::Runtime>(
        app: &tauri::App<R>,
    ) -> Result<Option<Self>, NativeHostError> {
        let data_dir = app
            .path()
            .app_data_dir()
            .map_err(|error| NativeHostError::AppData(error.to_string()))?;
        fs::create_dir_all(&data_dir)
            .map_err(|error| NativeHostError::AppData(error.to_string()))?;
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
        let credential_app = app.handle().clone();
        let secrets = Arc::new(PlatformSecretStore::with_persistent_writer(
            move |reference, secret| {
                renovel_mobile_bridge::host_set_credential(&credential_app, reference, secret)
                    .map_err(|_| renovel_providers::SecretStoreError::Unavailable)
            },
        ));
        let sync_identity_ref = renovel_server::sync_identity_reference(
            &storage
                .sync_device_id()
                .map_err(|error| NativeHostError::Storage(error.to_string()))?,
        );
        if let Ok(Some(identity)) =
            renovel_mobile_bridge::host_get_credential(&app.handle(), &sync_identity_ref)
        {
            let _ = secrets.put_sync_secret(&sync_identity_ref, SecretValue::new(identity));
        }
        if let Ok(records) = storage.list_model_records() {
            for record in records {
                let Some(reference) = record.credential_ref.as_deref() else {
                    continue;
                };
                if let Ok(Some(secret)) =
                    renovel_mobile_bridge::host_get_credential(&app.handle(), reference)
                {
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
        let app_handle = app.handle().clone();
        let background_work = Arc::new(renovel_server::background_work::BackgroundWork::new(
            move |count| renovel_mobile_bridge::host_creation_work(&app_handle, count),
        ));
        let api_router = tauri::async_runtime::block_on(async {
            renovel_server::router_with_background_work(
                service.clone(),
                storage,
                Arc::clone(&secrets),
                Arc::clone(&background_work),
            )
        });
        if let Ok(Some(identity)) = secrets.get_sync_secret(&sync_identity_ref) {
            let _ = renovel_mobile_bridge::host_set_credential(
                &app.handle(),
                &sync_identity_ref,
                identity.as_str(),
            );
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

async fn bind_local_api() -> std::io::Result<tokio::net::TcpListener> {
    tokio::net::TcpListener::bind(std::net::SocketAddr::from(([127, 0, 0, 1], 0))).await
}

pub async fn choose_directory(_window: &Window, _initial: Option<String>) -> Option<DirectoryInfo> {
    None
}

pub async fn choose_file(_window: &Window) -> Option<FileSelection> {
    None
}

pub async fn choose_save_file(
    _window: &Window,
    _title: Option<String>,
    _default_path: Option<String>,
    _file_name: Option<String>,
    _filters: Option<Vec<SaveFileDialogFilter>>,
) -> Option<FileSelection> {
    None
}

pub fn read_file(_path: &std::path::Path) -> Result<Vec<u8>, NativeHostError> {
    Err(NativeHostError::Storage(
        "Android uses the system Documents provider".to_owned(),
    ))
}

pub fn write_file(_path: &std::path::Path, _bytes: &[u8]) -> Result<(), NativeHostError> {
    Err(NativeHostError::Storage(
        "Android uses the system Documents provider".to_owned(),
    ))
}

pub fn validate_directory(_path: &std::path::Path) -> Result<DirectoryInfo, NativeHostError> {
    Err(NativeHostError::Storage(
        "Android uses a SAF content URI; directory paths are not accepted".to_owned(),
    ))
}

pub fn open_directory(_path: &std::path::Path) -> Result<(), NativeHostError> {
    Err(NativeHostError::Storage(
        "Android uses the system Documents provider".to_owned(),
    ))
}

pub fn credential_store_available() -> bool {
    true
}

pub fn set_credential(_credential_ref: &str, _secret: &str) -> Result<(), NativeHostError> {
    Err(NativeHostError::Storage(
        "use the Android Keystore mobile bridge".to_owned(),
    ))
}

pub fn get_credential(_credential_ref: &str) -> Result<Option<String>, NativeHostError> {
    Err(NativeHostError::Storage(
        "use the Android Keystore mobile bridge".to_owned(),
    ))
}

pub fn delete_credential(_credential_ref: &str) -> Result<(), NativeHostError> {
    Err(NativeHostError::Storage(
        "use the Android Keystore mobile bridge".to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mobile_state_marks_background_and_low_memory_without_paths() {
        let directory = tempfile::tempdir().expect("directory");
        let (marker, recovered) =
            RecoveryMarker::begin(directory.path().join("session.json")).expect("marker");
        assert!(!recovered);
        let state = LifecycleState::new(marker, recovered);
        state.set_mobile_state("background");
        state.set_mobile_state("low_memory");
        let status = state.status();
        assert!(status.backgrounded);
        assert!(status.low_memory);
        assert!(validate_directory(std::path::Path::new("content://example/tree/doc")).is_err());
    }
}
