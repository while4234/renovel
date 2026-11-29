use serde::de::DeserializeOwned;
use tauri::plugin::{PluginApi, PluginHandle};
use tauri::{AppHandle, Runtime};

use crate::{
    BridgeError, MobileCredentialResult, MobileDocument, MobileDocumentContent, MobileDocumentWrite,
};

#[cfg(target_os = "android")]
const PLUGIN_IDENTIFIER: &str = "com.while4234.renovel.mobilebridge";

pub fn init<R: Runtime, C: DeserializeOwned>(
    _app: &AppHandle<R>,
    api: PluginApi<R, C>,
) -> Result<MobileBridge<R>, BridgeError> {
    #[cfg(target_os = "android")]
    let handle = api
        .register_android_plugin(PLUGIN_IDENTIFIER, "RenovelMobileBridgePlugin")
        .map_err(|error| BridgeError::Failed(error.to_string()))?;
    #[cfg(target_os = "ios")]
    return Err(BridgeError::Unavailable);
    #[cfg(target_os = "android")]
    Ok(MobileBridge(handle))
}

pub struct MobileBridge<R: Runtime>(PluginHandle<R>);

impl<R: Runtime> MobileBridge<R> {
    pub fn save_project_archive(&self, url: &str, filename: &str) -> Result<bool, BridgeError> {
        let result: serde_json::Value = self
            .0
            .run_mobile_plugin(
                "saveProjectArchive",
                serde_json::json!({ "url": url, "fileName": filename }),
            )
            .map_err(|error| BridgeError::Failed(error.to_string()))?;
        result["saved"]
            .as_bool()
            .ok_or_else(|| BridgeError::Failed("未收到项目包保存结果。".into()))
    }

    pub fn creation_work(&self, count: usize) -> Result<(), BridgeError> {
        self.0
            .run_mobile_plugin::<serde_json::Value>(
                "setCreationWork",
                serde_json::json!({"count":count}),
            )
            .map(|_| ())
            .map_err(|e| BridgeError::Failed(e.to_string()))
    }
    pub fn creation_action(&self, command: &str) -> Result<serde_json::Value, BridgeError> {
        self.0
            .run_mobile_plugin(command, serde_json::json!({}))
            .map_err(|e| BridgeError::Failed(e.to_string()))
    }

    pub fn update_package(
        &self,
        command: &str,
        path: &str,
        version: &str,
        version_code: u64,
        sha256: &str,
    ) -> Result<(), BridgeError> {
        self.0
            .run_mobile_plugin::<serde_json::Value>(
                command,
                serde_json::json!({
                    "path":path,"version":version,"versionCode":version_code,"sha256":sha256
                }),
            )
            .map(|_| ())
            .map_err(|e| BridgeError::Failed(e.to_string()))
    }
    pub fn update_status(&self) -> Result<crate::UpdateInstallStatus, BridgeError> {
        self.0
            .run_mobile_plugin("getUpdateInstallStatus", serde_json::json!({}))
            .map_err(|e| BridgeError::Failed(e.to_string()))
    }
    pub fn open_external_source(&self, url: &str) -> Result<(), BridgeError> {
        self.0
            .run_mobile_plugin::<serde_json::Value>(
                "openExternalSource",
                serde_json::json!({"uri":url}),
            )
            .map(|_| ())
            .map_err(|e| BridgeError::Failed(e.to_string()))
    }
    pub fn start_listening(&self) -> Result<(), BridgeError> {
        self.0
            .run_mobile_plugin::<serde_json::Value>("startListening", serde_json::json!({}))
            .map(|_| ())
            .map_err(|e| BridgeError::Failed(e.to_string()))
    }
    pub fn open_document(&self, mime_type: Option<&str>) -> Result<MobileDocument, BridgeError> {
        self.0
            .run_mobile_plugin(
                "openDocument",
                serde_json::json!({ "mimeType": mime_type.unwrap_or("text/plain") }),
            )
            .map_err(|e| BridgeError::Failed(e.to_string()))
    }

    pub fn read_document(&self, uri: &str) -> Result<MobileDocumentContent, BridgeError> {
        self.0
            .run_mobile_plugin("readDocument", serde_json::json!({ "uri": uri }))
            .map_err(|e| BridgeError::Failed(e.to_string()))
    }

    pub fn create_document(
        &self,
        file_name: &str,
        mime_type: &str,
    ) -> Result<MobileDocument, BridgeError> {
        self.0
            .run_mobile_plugin(
                "createDocument",
                serde_json::json!({ "fileName": file_name, "mimeType": mime_type }),
            )
            .map_err(|e| BridgeError::Failed(e.to_string()))
    }

    pub fn write_document(
        &self,
        uri: &str,
        content_base64: &str,
    ) -> Result<MobileDocumentWrite, BridgeError> {
        self.0
            .run_mobile_plugin(
                "writeDocument",
                serde_json::json!({ "uri": uri, "contentBase64": content_base64 }),
            )
            .map_err(|e| BridgeError::Failed(e.to_string()))
    }

    pub fn set_credential(&self, credential_ref: &str, secret: &str) -> Result<(), BridgeError> {
        let result: MobileCredentialResult = self
            .0
            .run_mobile_plugin(
                "setCredential",
                serde_json::json!({ "credentialRef": credential_ref, "secret": secret }),
            )
            .map_err(|e| BridgeError::Failed(e.to_string()))?;
        if result.present {
            Ok(())
        } else {
            Err(BridgeError::Failed(
                "Android Keystore did not persist credential".to_owned(),
            ))
        }
    }

    pub fn get_credential(&self, credential_ref: &str) -> Result<Option<String>, BridgeError> {
        self.0
            .run_mobile_plugin(
                "getCredential",
                serde_json::json!({ "credentialRef": credential_ref }),
            )
            .map_err(|e| BridgeError::Failed(e.to_string()))
    }

    pub fn delete_credential(&self, credential_ref: &str) -> Result<(), BridgeError> {
        let _: MobileCredentialResult = self
            .0
            .run_mobile_plugin(
                "deleteCredential",
                serde_json::json!({ "credentialRef": credential_ref }),
            )
            .map_err(|e| BridgeError::Failed(e.to_string()))?;
        Ok(())
    }

    pub fn acquire_sync_multicast_lock(&self) -> Result<(), BridgeError> {
        self.0
            .run_mobile_plugin::<serde_json::Value>(
                "acquireSyncMulticastLock",
                serde_json::json!({}),
            )
            .map(|_| ())
            .map_err(|e| BridgeError::Failed(e.to_string()))
    }

    pub fn release_sync_multicast_lock(&self) -> Result<(), BridgeError> {
        self.0
            .run_mobile_plugin::<serde_json::Value>(
                "releaseSyncMulticastLock",
                serde_json::json!({}),
            )
            .map(|_| ())
            .map_err(|e| BridgeError::Failed(e.to_string()))
    }

    pub fn set_appearance(&self, tone: &str, background: Option<&str>) -> Result<(), BridgeError> {
        self.0
            .run_mobile_plugin::<()>(
                "setAppearance",
                serde_json::json!({ "tone": tone, "background": background }),
            )
            .map_err(|error| BridgeError::Failed(error.to_string()))
    }
}
