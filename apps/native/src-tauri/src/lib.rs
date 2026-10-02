#[cfg(desktop)]
mod host;
#[cfg(mobile)]
mod host_android;
#[cfg(mobile)]
use host_android as host;

#[cfg(mobile)]
use renovel_mobile_bridge::init as init_mobile_bridge;

use host::{
    CloseRequestNotice, DirectoryInfo, FileSelection, LifecycleStatus, NativeAppState,
    SaveFileDialogFilter, choose_directory, choose_file, choose_save_file,
    credential_store_available, delete_credential, get_credential, open_directory, read_file,
    set_credential, validate_directory, write_file,
};
use renovel_domain::{EntityId, ProjectSettings};
use renovel_text::EncodingKind;
use renovel_text::split::{SplitOptions, SplitPreview};
use runtime_contracts::{HealthResponse, RuntimePort, RuntimeResponse};
use runtime_core::{
    ExportPreview, ExportRequest, ExportResult, InputFilePort, InputFileRequest, InputOrigin,
    OwnedBytesInputFilePort, ProjectSettingsPayload, SettingsImpactPreview,
};
use tauri::{Emitter, Manager, State, Window, WindowEvent};
use tokio_util::sync::CancellationToken;

#[tauri::command]
fn health(state: State<'_, NativeAppState>) -> HealthResponse {
    state.service.health()
}

#[tauri::command]
fn runtime(state: State<'_, NativeAppState>) -> RuntimeResponse {
    state.service.runtime()
}

#[tauri::command]
fn ingest_source(
    state: State<'_, NativeAppState>,
    source_id: EntityId,
    expected_revision: i64,
    display_name: String,
    bytes: Vec<u8>,
    encoding: Option<EncodingKind>,
) -> Result<runtime_core::IngestedSource, String> {
    let service = state
        .service
        .source_ingestion()
        .ok_or_else(|| "source ingestion storage is not configured".to_owned())?;
    let input = OwnedBytesInputFilePort
        .acquire(InputFileRequest {
            display_name,
            bytes,
            origin: InputOrigin::NativeFilePicker,
        })
        .map_err(|error| error.to_string())?;
    service
        .ingest(
            source_id,
            expected_revision,
            input,
            encoding,
            &CancellationToken::new(),
        )
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn preview_split(
    state: State<'_, NativeAppState>,
    source_id: EntityId,
    source_revision: i64,
    options: SplitOptions,
) -> Result<SplitPreview, String> {
    let service = state
        .service
        .splitter()
        .ok_or_else(|| "split storage is not configured".to_owned())?;
    service
        .preview(
            source_id,
            source_revision,
            options,
            &CancellationToken::new(),
        )
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn confirm_split(
    state: State<'_, NativeAppState>,
    source_id: EntityId,
    source_revision: i64,
    options: SplitOptions,
    preview: SplitPreview,
) -> Result<runtime_core::SavedSplit, String> {
    let service = state
        .service
        .splitter()
        .ok_or_else(|| "split storage is not configured".to_owned())?;
    service
        .save_confirmed(
            source_id,
            source_revision,
            &options,
            preview,
            &CancellationToken::new(),
        )
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn get_project_settings(
    state: State<'_, NativeAppState>,
    project_id: EntityId,
) -> Result<ProjectSettings, String> {
    state
        .service
        .settings()
        .ok_or_else(|| "project settings storage is not configured".to_owned())?
        .get(project_id)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn preview_project_settings(
    state: State<'_, NativeAppState>,
    project_id: EntityId,
    payload: ProjectSettingsPayload,
) -> Result<SettingsImpactPreview, String> {
    state
        .service
        .settings()
        .ok_or_else(|| "project settings storage is not configured".to_owned())?
        .preview(project_id, &payload)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn save_project_settings(
    state: State<'_, NativeAppState>,
    project_id: EntityId,
    payload: ProjectSettingsPayload,
) -> Result<ProjectSettings, String> {
    state
        .service
        .settings()
        .ok_or_else(|| "project settings storage is not configured".to_owned())?
        .save(project_id, &payload)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn preview_export(
    state: State<'_, NativeAppState>,
    request: ExportRequest,
) -> Result<ExportPreview, String> {
    state
        .service
        .export()
        .ok_or_else(|| "export storage is not configured".to_owned())?
        .preview(&request)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn create_export(
    state: State<'_, NativeAppState>,
    request: ExportRequest,
) -> Result<ExportResult, String> {
    state
        .service
        .export()
        .ok_or_else(|| "export storage is not configured".to_owned())?
        .export(&request)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn native_api_base(state: State<'_, NativeAppState>) -> String {
    state.api_base().to_owned()
}

#[tauri::command]
async fn native_choose_directory(window: Window, initial: Option<String>) -> Option<DirectoryInfo> {
    choose_directory(&window, initial).await
}

#[tauri::command]
async fn native_choose_file(window: Window) -> Option<FileSelection> {
    choose_file(&window).await
}

#[tauri::command]
async fn native_choose_save_file(
    window: Window,
    title: Option<String>,
    default_path: Option<String>,
    file_name: Option<String>,
    filters: Option<Vec<SaveFileDialogFilter>>,
) -> Option<FileSelection> {
    choose_save_file(&window, title, default_path, file_name, filters).await
}

#[tauri::command]
fn native_read_file(path: String) -> Result<Vec<u8>, String> {
    read_file(std::path::Path::new(&path)).map_err(|error| error.to_string())
}

#[tauri::command]
fn native_write_file(path: String, bytes: Vec<u8>) -> Result<(), String> {
    write_file(std::path::Path::new(&path), &bytes).map_err(|error| error.to_string())
}

#[tauri::command]
fn native_validate_directory(path: String) -> Result<DirectoryInfo, String> {
    validate_directory(std::path::Path::new(&path)).map_err(|error| error.to_string())
}

#[tauri::command]
fn native_open_directory(path: String) -> Result<(), String> {
    open_directory(std::path::Path::new(&path)).map_err(|error| error.to_string())
}

// The recovered FleshOut shell owns a small custom title bar because the
// desktop window is intentionally undecorated.  Keep these commands behind
// the native boundary instead of letting the iframe call the Tauri window
// plugin directly; this also gives the Android host a stable no-op/error
// contract for the same UI.
#[tauri::command]
fn native_window_start_dragging(window: Window) -> Result<(), String> {
    #[cfg(not(mobile))]
    {
        return window.start_dragging().map_err(|error| error.to_string());
    }
    #[cfg(mobile)]
    {
        let _ = window;
        Err("窗口拖拽在 Android 上不可用".to_owned())
    }
}

#[tauri::command]
fn native_window_minimize(window: Window) -> Result<(), String> {
    #[cfg(not(mobile))]
    {
        return window.minimize().map_err(|error| error.to_string());
    }
    #[cfg(mobile)]
    {
        let _ = window;
        Err("窗口最小化在 Android 上不可用".to_owned())
    }
}

#[tauri::command]
fn native_window_maximize(window: Window) -> Result<(), String> {
    #[cfg(not(mobile))]
    {
        return window.maximize().map_err(|error| error.to_string());
    }
    #[cfg(mobile)]
    {
        let _ = window;
        Err("窗口最大化在 Android 上不可用".to_owned())
    }
}

#[tauri::command]
fn native_window_unmaximize(window: Window) -> Result<(), String> {
    #[cfg(not(mobile))]
    {
        return window.unmaximize().map_err(|error| error.to_string());
    }
    #[cfg(mobile)]
    {
        let _ = window;
        Err("窗口还原在 Android 上不可用".to_owned())
    }
}

#[tauri::command]
fn native_window_is_maximized(window: Window) -> Result<bool, String> {
    #[cfg(not(mobile))]
    {
        return window.is_maximized().map_err(|error| error.to_string());
    }
    #[cfg(mobile)]
    {
        let _ = window;
        Ok(false)
    }
}

#[tauri::command]
fn native_window_close(window: Window) -> Result<(), String> {
    window.close().map_err(|error| error.to_string())
}

#[tauri::command]
fn native_lifecycle_status(state: State<'_, NativeAppState>) -> LifecycleStatus {
    state.lifecycle.status()
}

#[tauri::command]
fn native_set_task_activity(state: State<'_, NativeAppState>, active: bool) {
    state.lifecycle.set_active_tasks(active);
}

#[tauri::command]
fn native_mobile_lifecycle(state: State<'_, NativeAppState>, lifecycle: String) {
    state.lifecycle.set_mobile_state(&lifecycle);
}

#[tauri::command]
fn native_confirm_close(window: Window, state: State<'_, NativeAppState>) -> Result<(), String> {
    state.lifecycle.approve_close();
    window.close().map_err(|error| error.to_string())
}

#[tauri::command]
fn native_cancel_close(state: State<'_, NativeAppState>) {
    state.lifecycle.set_active_tasks(true);
}

#[tauri::command]
fn native_credential_store_available() -> bool {
    credential_store_available()
}

#[tauri::command]
fn native_set_credential(credential_ref: String, secret: String) -> Result<(), String> {
    set_credential(&credential_ref, &secret).map_err(|error| error.to_string())
}

#[tauri::command]
fn native_get_credential(credential_ref: String) -> Result<Option<String>, String> {
    get_credential(&credential_ref).map_err(|error| error.to_string())
}

#[tauri::command]
fn native_delete_credential(credential_ref: String) -> Result<(), String> {
    delete_credential(&credential_ref).map_err(|error| error.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(mobile)]
    let builder = builder.plugin(init_mobile_bridge());
    builder
        .setup(|app| {
            match NativeAppState::initialize(app) {
                Ok(Some(state)) => {
                    app.manage(state);
                }
                Ok(None) => {
                    app.handle().exit(0);
                }
                Err(error) => return Err(Box::new(error)),
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let Some(state) = window.app_handle().try_state::<NativeAppState>() else {
                    return;
                };
                if state.lifecycle.request_close() {
                    api.prevent_close();
                    let _ = window.app_handle().emit(
                        "native-close-requested",
                        CloseRequestNotice {
                            active_tasks: true,
                            message: "仍有任务正在运行，关闭会保留任务并在下次启动时恢复。",
                        },
                    );
                } else {
                    state.lifecycle.mark_clean();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            health,
            runtime,
            ingest_source,
            preview_split,
            confirm_split,
            get_project_settings,
            preview_project_settings,
            save_project_settings,
            preview_export,
            create_export,
            native_api_base,
            native_choose_directory,
            native_choose_file,
            native_choose_save_file,
            native_read_file,
            native_write_file,
            native_validate_directory,
            native_open_directory,
            native_window_start_dragging,
            native_window_minimize,
            native_window_maximize,
            native_window_unmaximize,
            native_window_is_maximized,
            native_window_close,
            native_lifecycle_status,
            native_set_task_activity,
            native_mobile_lifecycle,
            native_confirm_close,
            native_cancel_close,
            native_credential_store_available,
            native_set_credential,
            native_get_credential,
            native_delete_credential
        ])
        .build(tauri::generate_context!())
        .expect("error while building Renovel")
        .run(|app_handle, event| {
            if matches!(event, tauri::RunEvent::ExitRequested { .. })
                && let Some(state) = app_handle.try_state::<NativeAppState>()
            {
                state.lifecycle.mark_clean();
            }
        });
}
