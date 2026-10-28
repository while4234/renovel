use crate::host::NativeAppState;
use renovel_listening::{
    ListeningCommand, ListeningSnapshot, TtsModelStatus, session::ListeningManager,
};
use renovel_storage::Storage;
use std::{path::PathBuf, sync::Arc};
use tauri::{Emitter, Manager};

#[cfg(target_os = "android")]
pub mod android;
include!(concat!(env!("OUT_DIR"), "/bundled_voice.rs"));

pub fn initialize<R: tauri::Runtime>(
    app: &tauri::App<R>,
    storage: Arc<Storage>,
    data: PathBuf,
) -> Result<Arc<ListeningManager>, String> {
    debug_assert!(!PACKAGE_MARKER.is_empty());
    #[cfg(target_os = "android")]
    if let Some(manager) = android::manager() {
        return Ok(manager);
    }
    let handle = app.handle().clone();
    let manager = ListeningManager::new(
        storage,
        data,
        Box::new(|| {
            #[cfg(target_os = "windows")]
            {
                Ok(Box::new(renovel_listening::audio::WindowsAudio::new()?))
            }
            #[cfg(target_os = "android")]
            {
                Ok(Box::new(android::AndroidAudio::default()))
            }
            #[cfg(not(any(target_os = "windows", target_os = "android")))]
            {
                Ok(Box::new(renovel_listening::audio::UnavailableAudio))
            }
        }),
        Arc::new(move |snapshot| {
            #[cfg(target_os = "android")]
            android::publish(snapshot);
            let _ = handle.emit("listening-state", snapshot);
        }),
    )?;
    #[cfg(target_os = "android")]
    android::set_manager(Arc::clone(&manager));
    manager.models.install_bundle(BUNDLED_VOICE);
    Ok(manager)
}

#[tauri::command]
pub async fn listening_command<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    command: ListeningCommand,
) -> Result<ListeningSnapshot, String> {
    let manager = Arc::clone(&app.state::<NativeAppState>().listening);
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(target_os = "android")]
        if matches!(
            command,
            ListeningCommand::Start { .. }
                | ListeningCommand::Resume
                | ListeningCommand::Preview { .. }
        ) {
            renovel_mobile_bridge::host_start_listening(&app)?;
            android::wait_ready()?;
        }
        manager.command(command)?;
        Ok(manager.snapshot())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn listening_snapshot(state: tauri::State<'_, NativeAppState>) -> ListeningSnapshot {
    state.listening.snapshot()
}
#[tauri::command]
pub fn listening_history(
    state: tauri::State<'_, NativeAppState>,
    project_id: String,
) -> Result<Option<serde_json::Value>, String> {
    state.listening.history(&project_id)
}
#[tauri::command]
pub fn listening_models(state: tauri::State<'_, NativeAppState>) -> Vec<TtsModelStatus> {
    state.listening.models.statuses()
}
#[tauri::command]
pub fn listening_package() -> &'static str {
    PACKAGE_MARKER
}
#[tauri::command]
pub async fn listening_open_source(app: tauri::AppHandle, model_id: String) -> Result<(), String> {
    // Accept catalog identity, never an arbitrary command or URL from the page.
    let url = renovel_listening::catalog::model(&model_id)?
        .source_url
        .clone();
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(target_os = "android")]
        {
            renovel_mobile_bridge::host_open_external_source(&app, &url)
        }
        #[cfg(target_os = "windows")]
        {
            let _ = app;
            std::process::Command::new("rundll32.exe")
                .args(["url.dll,FileProtocolHandler", &url])
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("无法打开系统浏览器：{e}"))
        }
        #[cfg(not(any(target_os = "windows", target_os = "android")))]
        {
            let _ = (app, url);
            Err("当前平台不支持打开系统浏览器".into())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn listening_model_action(
    app: tauri::AppHandle,
    action: String,
    model_id: String,
) -> Result<(), String> {
    let manager = Arc::clone(&app.state::<NativeAppState>().listening);
    tauri::async_runtime::spawn_blocking(move || match action.as_str() {
        "install" => manager.models.download(&model_id),
        "repair" => {
            if manager.snapshot().model_id == model_id {
                manager.command(ListeningCommand::Stop)?;
            }
            manager.models.download(&model_id)
        }
        "cancel" => {
            manager.models.cancel();
            Ok(())
        }
        "delete" => {
            let snapshot = manager.snapshot();
            if snapshot.model_id == model_id {
                return Err("这是当前音色的模型，请先切换到其他模型".into());
            }
            manager.models.delete(&model_id)
        }
        _ => Err("未知的模型操作".into()),
    })
    .await
    .map_err(|e| e.to_string())?
}
