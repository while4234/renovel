use serde::{Deserialize, Serialize};
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{AppHandle, Manager, Runtime};
use thiserror::Error;

#[cfg(any(target_os = "android", target_os = "ios"))]
mod mobile;

#[cfg(any(target_os = "android", target_os = "ios"))]
use mobile::MobileBridge;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
struct MobileBridge;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileDocument {
    pub uri: String,
    pub display_name: String,
    pub byte_len: usize,
    pub persisted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileDocumentContent {
    pub uri: String,
    pub display_name: String,
    pub content_base64: String,
    pub byte_len: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileDocumentWrite {
    pub uri: String,
    pub byte_len: usize,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileCredentialResult {
    pub present: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum MobileAppearanceTone {
    Light,
    Dark,
}

impl MobileAppearanceTone {
    fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

#[derive(Debug, Error)]
pub enum BridgeError {
    #[error("Android bridge is unavailable on this host")]
    Unavailable,
    #[error("mobile bridge failed: {0}")]
    Failed(String),
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn unavailable<T>() -> Result<T, String> {
    Err(BridgeError::Unavailable.to_string())
}

#[tauri::command]
fn mobile_open_document<R: Runtime>(
    app: AppHandle<R>,
    mime_type: Option<String>,
) -> Result<MobileDocument, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    return app
        .state::<MobileBridge<R>>()
        .open_document(mime_type.as_deref())
        .map_err(|e| e.to_string());
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, mime_type);
        unavailable()
    }
}

#[tauri::command]
fn mobile_read_document<R: Runtime>(
    app: AppHandle<R>,
    uri: String,
) -> Result<MobileDocumentContent, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    return app
        .state::<MobileBridge<R>>()
        .read_document(&uri)
        .map_err(|e| e.to_string());
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, uri);
        unavailable()
    }
}

#[tauri::command]
fn mobile_create_document<R: Runtime>(
    app: AppHandle<R>,
    file_name: String,
    mime_type: String,
) -> Result<MobileDocument, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    return app
        .state::<MobileBridge<R>>()
        .create_document(&file_name, &mime_type)
        .map_err(|e| e.to_string());
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, file_name, mime_type);
        unavailable()
    }
}

#[tauri::command]
fn mobile_write_document<R: Runtime>(
    app: AppHandle<R>,
    uri: String,
    content_base64: String,
) -> Result<MobileDocumentWrite, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    return app
        .state::<MobileBridge<R>>()
        .write_document(&uri, &content_base64)
        .map_err(|e| e.to_string());
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, uri, content_base64);
        unavailable()
    }
}

#[tauri::command]
fn mobile_set_credential<R: Runtime>(
    app: AppHandle<R>,
    credential_ref: String,
    secret: String,
) -> Result<(), String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    return app
        .state::<MobileBridge<R>>()
        .set_credential(&credential_ref, &secret)
        .map_err(|e| e.to_string());
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, credential_ref, secret);
        unavailable()
    }
}

#[tauri::command]
fn mobile_get_credential<R: Runtime>(
    app: AppHandle<R>,
    credential_ref: String,
) -> Result<Option<String>, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    return app
        .state::<MobileBridge<R>>()
        .get_credential(&credential_ref)
        .map_err(|e| e.to_string());
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, credential_ref);
        unavailable()
    }
}

#[tauri::command]
fn mobile_delete_credential<R: Runtime>(
    app: AppHandle<R>,
    credential_ref: String,
) -> Result<(), String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    return app
        .state::<MobileBridge<R>>()
        .delete_credential(&credential_ref)
        .map_err(|e| e.to_string());
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, credential_ref);
        unavailable()
    }
}

#[tauri::command]
fn mobile_sync_multicast_lock<R: Runtime>(app: AppHandle<R>, acquire: bool) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        let bridge = app.state::<MobileBridge<R>>();
        if acquire {
            bridge
                .acquire_sync_multicast_lock()
                .map_err(|error| error.to_string())
        } else {
            bridge
                .release_sync_multicast_lock()
                .map_err(|error| error.to_string())
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, acquire);
        unavailable()
    }
}

/// Sets Android system-bar icon contrast for the active skin. `background`,
/// when present, is intentionally limited to an opaque `#RRGGBB` color.
#[tauri::command]
fn mobile_set_appearance<R: Runtime>(
    app: AppHandle<R>,
    tone: MobileAppearanceTone,
    background: Option<String>,
) -> Result<(), String> {
    if let Some(color) = background.as_deref() {
        let valid = color.len() == 7
            && color.starts_with('#')
            && color[1..].bytes().all(|byte| byte.is_ascii_hexdigit());
        if !valid {
            return Err("appearance background must be an opaque #RRGGBB color".to_owned());
        }
    }

    #[cfg(target_os = "android")]
    return app
        .state::<MobileBridge<R>>()
        .set_appearance(tone.as_str(), background.as_deref())
        .map_err(|error| error.to_string());
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, tone, background);
        unavailable()
    }
}

#[tauri::command]
fn mobile_bridge_available<R: Runtime>(app: AppHandle<R>) -> bool {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = app;
        true
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = app;
        false
    }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("renovel-mobile-bridge")
        .setup(|app, _api| {
            #[cfg(any(target_os = "android", target_os = "ios"))]
            let bridge = mobile::init(app, _api)
                .map_err(|error| Box::new(error) as Box<dyn std::error::Error>)?;
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            let bridge = MobileBridge;
            app.manage(bridge);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            mobile_open_document,
            mobile_read_document,
            mobile_create_document,
            mobile_write_document,
            mobile_set_credential,
            mobile_get_credential,
            mobile_delete_credential,
            mobile_sync_multicast_lock,
            mobile_set_appearance,
            mobile_bridge_available,
        ])
        .build()
}

#[derive(Deserialize)]
pub struct UpdateInstallStatus {
    pub state: String,
    pub message: String,
}

pub fn host_save_project_archive<R: Runtime>(
    app: &AppHandle<R>,
    url: &str,
    filename: &str,
) -> Result<bool, String> {
    #[cfg(target_os = "android")]
    return app
        .state::<MobileBridge<R>>()
        .save_project_archive(url, filename)
        .map_err(|error| error.to_string());
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, url, filename);
        unavailable()
    }
}

pub fn host_update_status<R: Runtime>(app: &AppHandle<R>) -> Result<UpdateInstallStatus, String> {
    #[cfg(target_os = "android")]
    return app
        .state::<MobileBridge<R>>()
        .update_status()
        .map_err(|e| e.to_string());
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        unavailable()
    }
}

pub fn host_validate_update<R: Runtime>(
    app: &AppHandle<R>,
    path: &str,
    version: &str,
    version_code: u64,
    sha256: &str,
) -> Result<(), String> {
    #[cfg(target_os = "android")]
    return app
        .state::<MobileBridge<R>>()
        .update_package("validateUpdatePackage", path, version, version_code, sha256)
        .map_err(|e| e.to_string());
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, path, version, version_code, sha256);
        unavailable()
    }
}

pub fn host_install_update<R: Runtime>(
    app: &AppHandle<R>,
    path: &str,
    version: &str,
    version_code: u64,
    sha256: &str,
) -> Result<(), String> {
    #[cfg(target_os = "android")]
    return app
        .state::<MobileBridge<R>>()
        .update_package("installUpdatePackage", path, version, version_code, sha256)
        .map_err(|e| e.to_string());
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, path, version, version_code, sha256);
        unavailable()
    }
}

pub fn host_start_listening<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    #[cfg(target_os = "android")]
    return app
        .state::<MobileBridge<R>>()
        .start_listening()
        .map_err(|e| e.to_string());
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        unavailable()
    }
}

pub fn host_open_external_source<R: Runtime>(app: &AppHandle<R>, url: &str) -> Result<(), String> {
    #[cfg(target_os = "android")]
    return app
        .state::<MobileBridge<R>>()
        .open_external_source(url)
        .map_err(|e| e.to_string());
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, url);
        unavailable()
    }
}

/// Native-host bootstrap adapters. They let the Rust server hydrate its
/// process secret store before the local API starts, without exposing a
/// credential through a WebView return value.
pub fn host_get_credential<R: Runtime>(
    app: &AppHandle<R>,
    credential_ref: &str,
) -> Result<Option<String>, String> {
    #[cfg(target_os = "android")]
    return app
        .state::<MobileBridge<R>>()
        .get_credential(credential_ref)
        .map_err(|error| error.to_string());
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, credential_ref);
        unavailable()
    }
}

pub fn host_set_credential<R: Runtime>(
    app: &AppHandle<R>,
    credential_ref: &str,
    secret: &str,
) -> Result<(), String> {
    #[cfg(target_os = "android")]
    return app
        .state::<MobileBridge<R>>()
        .set_credential(credential_ref, secret)
        .map_err(|error| error.to_string());
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, credential_ref, secret);
        unavailable()
    }
}

pub fn host_creation_work<R: Runtime>(app: &AppHandle<R>, count: usize) -> Result<(), String> {
    #[cfg(target_os = "android")]
    return app
        .state::<MobileBridge<R>>()
        .creation_work(count)
        .map_err(|e| e.to_string());
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, count);
        unavailable()
    }
}

pub fn host_creation_action<R: Runtime>(
    app: &AppHandle<R>,
    command: &str,
) -> Result<serde_json::Value, String> {
    #[cfg(target_os = "android")]
    return app
        .state::<MobileBridge<R>>()
        .creation_action(command)
        .map_err(|e| e.to_string());
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, command);
        unavailable()
    }
}
