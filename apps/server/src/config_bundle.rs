//! Export the same encrypted configuration format used by desktop and Android.
//! Only ciphertext crosses the Web API; provider keys never enter catalog DTOs.

use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, KeyInit},
};
use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use rand_core::{OsRng, RngCore};
use renovel_providers::SecretStore;
use renovel_templates::TemplateManager;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::Sha256;
use zeroize::{Zeroize, Zeroizing};

use crate::AppState;

#[derive(Deserialize)]
pub(crate) struct ExportRequest {
    passphrase: String,
}

pub(crate) async fn export(
    State(state): State<AppState>,
    Json(request): Json<ExportRequest>,
) -> Response {
    let passphrase = Zeroizing::new(request.passphrase);
    if !(8..=1024).contains(&passphrase.chars().count()) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"配置包密码需要 8–1024 个字符"})),
        )
            .into_response();
    }
    match collect(&state).await {
        Ok(payload) => {
            let models = payload["models"].as_array().map_or(0, Vec::len);
            let templates = payload["templates"].as_array().map_or(0, Vec::len);
            match tokio::task::spawn_blocking(move || encrypt(payload, &passphrase)).await {
                Ok(Ok(bundle)) => {
                    Json(json!({"bundle":bundle,"modelCount":models,"templateCount":templates}))
                        .into_response()
                }
                _ => (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"error":"配置包加密失败，请重试"})),
                )
                    .into_response(),
            }
        }
        Err(message) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"error":message})),
        )
            .into_response(),
    }
}

async fn collect(state: &AppState) -> Result<Value, String> {
    let wizard = state.service.wizard().ok_or("配置存储不可用")?;
    let storage = wizard.storage();
    let mut models = Vec::new();
    for record in storage
        .list_model_records()
        .map_err(|_| "读取模型配置失败")?
    {
        let metadata = crate::model_dto(&record);
        let secret = match record.credential_ref.as_deref() {
            Some(reference) => Some(
                state
                    .secrets
                    .get(reference)
                    .await
                    .map_err(|_| "读取模型凭据失败")?
                    .ok_or_else(|| {
                        format!(
                            "模型“{}”的凭据不可用，请先重新保存 API key",
                            record.model.display_name
                        )
                    })?,
            ),
            None => None,
        };
        let mut model = json!({
            "sourceId": record.model.id, "provider": record.model.provider,
            "modelId": record.model.model_id, "displayName": record.model.display_name,
            "protocol":metadata["protocol"],"modelKind":metadata["modelKind"],
            "baseUrl":metadata["baseUrl"].as_str().unwrap_or_default(),
            "temperature":metadata["temperature"].as_f64().unwrap_or(0.7),
            "maxTokens":metadata["maxTokens"].as_u64().unwrap_or(128_000),
            "timeout":metadata["timeoutSeconds"].as_u64().unwrap_or(300),
            "retryDelaySeconds":metadata["retryDelaySeconds"].as_u64().unwrap_or(5),
            "reasoning":metadata["reasoning"],
            "apiKey":secret.as_ref().map(|value|value.as_str()).unwrap_or_default(),
        });
        for key in [
            "generationModelId",
            "editModelId",
            "editModelFollowsGeneration",
            "imageCapability",
        ] {
            if let Some(value) = metadata.get(key).filter(|value| !value.is_null()) {
                model[key] = value.clone();
            }
        }
        models.push(model);
    }
    let manager = TemplateManager::new(storage);
    let mut templates = Vec::new();
    for template in storage
        .list_templates(false)
        .map_err(|_| "读取提示词目录失败")?
    {
        let document = manager.get(template.id).map_err(|_| "读取提示词正文失败")?;
        templates.push(json!({"sourceId":template.id,"name":template.name,
            "content":serde_json::to_string(&document).map_err(|_| "提示词序列化失败")?}));
    }
    let global = storage
        .get_global_config()
        .map_err(|_| "读取默认配置失败")?;
    let config: Value =
        serde_json::from_str(&global.provider_json).map_err(|_| "默认配置格式错误")?;
    let mut defaults = json!({});
    for key in [
        "imageModelId",
        "videoModelId",
        "videoPromptTemplateId",
        "illustrationPromptModelId",
        "visionModelId",
        "summaryModelId",
        "rewriteModelId",
        "illustrationPromptTemplateId",
        "summaryTemplateId",
        "rewriteTemplateId",
    ] {
        if let Some(value) = config["defaults"][key]
            .as_str()
            .filter(|value| !value.is_empty())
        {
            defaults[key] = json!(value);
        }
    }
    let version = if defaults.get("visionModelId").is_some() {
        5
    } else if models.iter().any(|model| model["modelKind"] == "video")
        || defaults.get("videoPromptTemplateId").is_some()
    {
        4
    } else {
        3
    };
    Ok(json!({"version":version,"models":models,"templates":templates,"defaults":defaults}))
}

fn encrypt(mut payload: Value, passphrase: &str) -> Result<Value, ()> {
    let version = payload["version"].as_u64().ok_or(())?;
    let plaintext = serde_json::to_vec(&payload)
        .map(Zeroizing::new)
        .map_err(|_| ())?;
    if let Some(models) = payload["models"].as_array_mut() {
        for model in models {
            if let Some(Value::String(secret)) = model.get_mut("apiKey") {
                secret.zeroize();
            }
        }
    }
    let mut salt = [0_u8; 16];
    let mut iv = [0_u8; 12];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut iv);
    let mut key = Zeroizing::new([0_u8; 32]);
    pbkdf2::pbkdf2_hmac::<Sha256>(passphrase.as_bytes(), &salt, 210_000, key.as_mut());
    let cipher = Aes256Gcm::new_from_slice(key.as_ref()).map_err(|_| ())?;
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&iv), plaintext.as_slice())
        .map_err(|_| ())?;
    Ok(
        json!({"kind":"renovel-desktop-bundle","version":version,"kdf":"PBKDF2-SHA-256","iterations":210_000,
        "salt":STANDARD.encode(salt),"iv":STANDARD.encode(iv),"ciphertext":STANDARD.encode(ciphertext)}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Router,
        body::{Body, to_bytes},
        http::Request,
    };
    use renovel_providers::PlatformSecretStore;
    use renovel_storage::Storage;
    use runtime_contracts::HostKind;
    use runtime_core::RuntimeService;
    use std::sync::Arc;
    use tower::ServiceExt;

    async fn post(
        app: &Router,
        path: &str,
        body: Value,
        session: Option<&(String, String)>,
    ) -> (StatusCode, Value, String) {
        let mut request = Request::builder()
            .method("POST")
            .uri(path)
            .header("content-type", "application/json")
            .header("origin", "http://localhost:5173");
        if let Some((cookie, csrf)) = session {
            request = request
                .header("cookie", cookie)
                .header("x-csrf-token", csrf);
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::from(body.to_string())).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let cookie = response
            .headers()
            .get("set-cookie")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap()
            .to_owned();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap(), cookie)
    }

    fn decrypt(bundle: &Value, passphrase: &str) -> Result<Value, ()> {
        let salt = STANDARD.decode(bundle["salt"].as_str().unwrap()).unwrap();
        let iv = STANDARD.decode(bundle["iv"].as_str().unwrap()).unwrap();
        let ciphertext = STANDARD
            .decode(bundle["ciphertext"].as_str().unwrap())
            .unwrap();
        let mut key = [0_u8; 32];
        pbkdf2::pbkdf2_hmac::<Sha256>(
            passphrase.as_bytes(),
            &salt,
            bundle["iterations"].as_u64().unwrap() as u32,
            &mut key,
        );
        let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
        let plaintext = cipher
            .decrypt(Nonce::from_slice(&iv), ciphertext.as_slice())
            .map_err(|_| ())?;
        serde_json::from_slice(&plaintext).map_err(|_| ())
    }

    #[tokio::test]
    async fn web_export_authenticates_and_encrypts_full_model_configuration() {
        let temp = tempfile::tempdir().unwrap();
        let storage = Arc::new(Storage::open_in_memory(temp.path().join("blobs")).unwrap());
        let secrets = Arc::new(PlatformSecretStore::default());
        let auth =
            crate::file_auth(temp.path().join("auth.json"), "http://localhost:5173", None).unwrap();
        let app = crate::secure_router_with_secrets(
            RuntimeService::with_storage(HostKind::Web, storage),
            auth,
            Arc::clone(&secrets),
        );
        let request = json!({"passphrase":"fixture-passphrase"});
        assert_eq!(
            post(&app, "/api/config-bundle/export", request.clone(), None)
                .await
                .0,
            StatusCode::UNAUTHORIZED
        );
        let (initialized, _, _) = post(
            &app,
            "/api/auth/initialize",
            json!({"password":"test-only-password"}),
            None,
        )
        .await;
        assert_eq!(initialized, StatusCode::CREATED);
        let (_, login, cookie) = post(
            &app,
            "/api/auth/session",
            json!({"password":"test-only-password"}),
            None,
        )
        .await;
        let session = (cookie, login["csrfToken"].as_str().unwrap().to_owned());
        let bad_csrf = (session.0.clone(), "invalid".to_owned());
        assert_eq!(
            post(
                &app,
                "/api/config-bundle/export",
                request.clone(),
                Some(&bad_csrf)
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
        let (status, saved, _) = post(&app, "/api/models", json!({
            "provider":"custom", "modelId":"fixture-model", "displayName":"Web fixture",
            "apiKey":"fixture-secret", "baseUrl":"https://example.com/v1",
            "configJson":json!({"protocol":"openai_responses", "temperature":0.3, "maxTokens":42000, "timeoutSeconds":600, "retryDelaySeconds":9, "promptCacheCapability":"ai2api_codex", "promptCacheLayout":"stable_system_v2", "promptCacheScopeId":"codex-pool-a"}).to_string()
        }), Some(&session)).await;
        assert_eq!(status, StatusCode::CREATED, "{saved}");
        assert!(!saved.to_string().contains("fixture-secret"));
        let (status, exported, _) = post(
            &app,
            "/api/config-bundle/export",
            request.clone(),
            Some(&session),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{exported}");
        assert_eq!(exported["modelCount"], 1);
        assert!(!exported.to_string().contains("fixture-secret"));
        assert!(!exported.to_string().contains("fixture-model"));
        let payload = decrypt(&exported["bundle"], "fixture-passphrase").unwrap();
        assert_eq!(payload["models"][0]["apiKey"], "fixture-secret");
        assert_eq!(payload["models"][0]["sourceId"], saved["model"]["id"]);
        assert_eq!(payload["models"][0]["temperature"], 0.3);
        assert_eq!(payload["models"][0]["maxTokens"], 42000);
        assert_eq!(payload["models"][0]["timeout"], 600);
        assert!(payload["models"][0].get("promptCacheCapability").is_none());
        assert!(payload["models"][0].get("promptCacheLayout").is_none());
        assert!(payload["models"][0].get("promptCacheScopeId").is_none());
        assert!(decrypt(&exported["bundle"], "wrong-password").is_err());
        assert_eq!(
            post(
                &app,
                "/api/config-bundle/export",
                json!({"passphrase":"short"}),
                Some(&session)
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
        let reference = saved["model"]["credentialRef"].as_str().unwrap();
        secrets.delete(reference).await.unwrap();
        assert_eq!(
            post(&app, "/api/config-bundle/export", request, Some(&session))
                .await
                .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
}
