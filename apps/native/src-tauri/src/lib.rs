#[cfg(desktop)]
mod host;
#[cfg(mobile)]
mod host_android;
#[cfg(mobile)]
use host_android as host;
mod listening;
mod project_archive;
mod updates;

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
use serde_json::Value;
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

// The workbench shell owns a small custom title bar because the
// desktop window is intentionally undecorated.  Keep these commands behind
// the native boundary instead of letting the iframe call the Tauri window
// plugin directly; this also gives the Android host a stable no-op/error
// contract for the same UI.
#[tauri::command]
fn native_window_start_dragging(window: Window) -> Result<(), String> {
    #[cfg(not(mobile))]
    {
        window.start_dragging().map_err(|error| error.to_string())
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
        window.minimize().map_err(|error| error.to_string())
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
        window.maximize().map_err(|error| error.to_string())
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
        window.unmaximize().map_err(|error| error.to_string())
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
        window.is_maximized().map_err(|error| error.to_string())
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
async fn native_creation_begin(state: State<'_, NativeAppState>, id: String) -> Result<(), String> {
    let work = state.background_work.clone();
    tauri::async_runtime::spawn_blocking(move || work.begin_client(&id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn native_creation_end(state: State<'_, NativeAppState>, id: String) -> Result<(), String> {
    let work = state.background_work.clone();
    tauri::async_runtime::spawn_blocking(move || work.end_client(&id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn native_creation_status(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    #[cfg(target_os = "android")]
    return tauri::async_runtime::spawn_blocking(move || {
        renovel_mobile_bridge::host_creation_action(&app, "creationStatus")
    })
    .await
    .map_err(|e| e.to_string())?;
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        Ok(serde_json::json!({"supported":false}))
    }
}

#[tauri::command]
async fn native_creation_settings(app: tauri::AppHandle, kind: String) -> Result<(), String> {
    let command = match kind.as_str() {
        "battery" => "openCreationBatterySettings",
        "notifications" => "openCreationNotificationSettings",
        _ => return Err("无效的后台设置".into()),
    };
    #[cfg(target_os = "android")]
    return tauri::async_runtime::spawn_blocking(move || {
        renovel_mobile_bridge::host_creation_action(&app, command).map(|_| ())
    })
    .await
    .map_err(|e| e.to_string())?;
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, command);
        Err("仅安卓支持此设置".into())
    }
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

async fn sync_json_request(
    state: &NativeAppState,
    path: &str,
    method: reqwest::Method,
    body: Option<Value>,
) -> Result<Value, String> {
    let url = format!("{}{}", state.api_base(), path);
    let client = reqwest::Client::new();
    let mut request = client.request(method, url);
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request.send().await.map_err(|error| error.to_string())?;
    let status = response.status();
    let payload = response
        .json::<Value>()
        .await
        .unwrap_or_else(|_| serde_json::json!({}));
    if !status.is_success() {
        return Err(payload
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("同步请求失败")
            .to_owned());
    }
    Ok(payload)
}

#[tauri::command]
async fn sync_start_discovery(state: State<'_, NativeAppState>) -> Result<Value, String> {
    sync_json_request(
        &state,
        "/api/sync/discovery/start",
        reqwest::Method::POST,
        None,
    )
    .await
}

#[tauri::command]
async fn sync_stop_discovery(state: State<'_, NativeAppState>) -> Result<Value, String> {
    sync_json_request(
        &state,
        "/api/sync/discovery/stop",
        reqwest::Method::POST,
        None,
    )
    .await
}

#[tauri::command]
async fn sync_list_devices(state: State<'_, NativeAppState>) -> Result<Value, String> {
    sync_json_request(&state, "/api/sync/devices", reqwest::Method::GET, None).await
}

#[tauri::command]
async fn sync_pair(state: State<'_, NativeAppState>, payload: Value) -> Result<Value, String> {
    sync_json_request(
        &state,
        "/api/sync/pair",
        reqwest::Method::POST,
        Some(payload),
    )
    .await
}

#[tauri::command]
async fn sync_preview(state: State<'_, NativeAppState>, payload: Value) -> Result<Value, String> {
    sync_json_request(
        &state,
        "/api/sync/preview",
        reqwest::Method::POST,
        Some(payload),
    )
    .await
}

#[tauri::command]
async fn sync_execute(state: State<'_, NativeAppState>, payload: Value) -> Result<Value, String> {
    sync_json_request(
        &state,
        "/api/sync/execute",
        reqwest::Method::POST,
        Some(payload),
    )
    .await
}

#[tauri::command]
async fn sync_cancel(state: State<'_, NativeAppState>) -> Result<Value, String> {
    sync_json_request(
        &state,
        "/api/sync/discovery/stop",
        reqwest::Method::POST,
        None,
    )
    .await
}

#[tauri::command]
async fn sync_status(state: State<'_, NativeAppState>) -> Result<Value, String> {
    sync_json_request(&state, "/api/sync/state", reqwest::Method::GET, None).await
}

#[tauri::command]
async fn sync_revoke_device(
    state: State<'_, NativeAppState>,
    device_id: String,
) -> Result<Value, String> {
    if device_id.is_empty()
        || device_id
            .chars()
            .any(|character| !character.is_ascii_hexdigit() && character != '-')
    {
        return Err("设备 ID 无效".to_owned());
    }
    sync_json_request(
        &state,
        &format!("/api/sync/devices/{device_id}"),
        reqwest::Method::DELETE,
        None,
    )
    .await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(feature = "emulator-ui")]
    eprintln!(
        "RENOVEL_EMULATOR_UI_ONLY: speech synthesis is disabled for Android emulator acceptance"
    );
    let builder = tauri::Builder::default();
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    #[cfg(mobile)]
    let builder = builder.plugin(init_mobile_bridge());
    builder
        .setup(|app| {
            app.manage(updates::UpdateManager::new(app)?);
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
            updates::app_update_status,
            updates::app_update_set_source,
            updates::app_update_check,
            updates::app_update_download,
            updates::app_update_cancel,
            updates::app_update_install,
            listening::listening_command,
            listening::listening_snapshot,
            listening::listening_history,
            listening::listening_models,
            listening::listening_open_source,
            listening::listening_model_action,
            listening::listening_package,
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
            project_archive::native_save_project_archive,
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
            native_creation_begin,
            native_creation_end,
            native_creation_status,
            native_creation_settings,
            native_confirm_close,
            native_cancel_close,
            native_credential_store_available,
            native_set_credential,
            native_get_credential,
            native_delete_credential,
            sync_start_discovery,
            sync_stop_discovery,
            sync_list_devices,
            sync_pair,
            sync_preview,
            sync_execute,
            sync_cancel,
            sync_status,
            sync_revoke_device
        ])
        .build(tauri::generate_context!())
        .expect("error while building Renovel")
        .run(|app_handle, event| {
            if matches!(event, tauri::RunEvent::ExitRequested { .. })
                && let Some(state) = app_handle.try_state::<NativeAppState>()
            {
                state.lifecycle.mark_clean();
                #[cfg(desktop)]
                let _ = state
                    .listening
                    .command(renovel_listening::ListeningCommand::Stop);
            }
        });
}
