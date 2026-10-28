mod manifest;
mod sources;

use crate::host::NativeAppState;
use manifest::{Candidate, ReleaseInfo};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sources::{Source, SourcePreference};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{Emitter, Manager};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    current_version: String,
    platform: String,
    state: String,
    release: Option<ReleaseInfo>,
    downloaded_bytes: u64,
    last_checked_at: u64,
    message: String,
    source: SourcePreference,
    active_source: Option<Source>,
}

struct Inner {
    status: UpdateStatus,
    candidate: Option<Candidate>,
    cancellation: Option<CancellationToken>,
}

pub struct UpdateManager {
    inner: Mutex<Inner>,
    operation: tokio::sync::Mutex<()>,
    cache: PathBuf,
    checked_file: PathBuf,
    source_file: PathBuf,
}

impl UpdateManager {
    pub fn new(app: &tauri::App) -> Result<Self, Box<dyn std::error::Error>> {
        #[cfg(feature = "update-test-source")]
        eprintln!("RENOVEL_UPDATE_TEST_BUILD");
        let cache = app.path().app_cache_dir()?.join("app-updates");
        let settings = app.path().app_config_dir()?.join("app-updates");
        fs::create_dir_all(&cache)?;
        fs::create_dir_all(&settings)?;
        let source_file = settings.join("source.json");
        let source = SourcePreference::load(&source_file);
        let checked_file = settings.join("last-check");
        let last_checked_at = fs::read_to_string(&checked_file)
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        Ok(Self {
            inner: Mutex::new(Inner {
                status: UpdateStatus {
                    current_version: app.package_info().version.to_string(),
                    platform: manifest::platform().into(),
                    state: "idle".into(),
                    release: None,
                    downloaded_bytes: 0,
                    last_checked_at,
                    message: String::new(),
                    source,
                    active_source: None,
                },
                candidate: None,
                cancellation: None,
            }),
            operation: tokio::sync::Mutex::new(()),
            cache,
            checked_file,
            source_file,
        })
    }
    fn snapshot(&self) -> UpdateStatus {
        self.inner.lock().unwrap().status.clone()
    }
    fn change(&self, app: &tauri::AppHandle, change: impl FnOnce(&mut Inner)) -> UpdateStatus {
        let status = {
            let mut inner = self.inner.lock().unwrap();
            change(&mut inner);
            inner.status.clone()
        };
        let _ = app.emit("app-update-state", &status);
        status
    }
    fn phase(&self, app: &tauri::AppHandle, phase: &str, message: &str) -> UpdateStatus {
        self.change(app, |inner| {
            inner.status.state = phase.into();
            inner.status.message = message.into();
        })
    }
    fn package(&self) -> PathBuf {
        self.cache.join(if cfg!(target_os = "android") {
            "update.apk"
        } else {
            "update.exe"
        })
    }
    fn candidate(&self) -> Result<Candidate, String> {
        self.inner
            .lock()
            .unwrap()
            .candidate
            .clone()
            .ok_or_else(|| "请先检查更新".into())
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
#[tauri::command]
pub async fn app_update_status(app: tauri::AppHandle) -> Result<UpdateStatus, String> {
    let manager = app.state::<UpdateManager>();
    #[cfg(target_os = "android")]
    if manager.snapshot().state == "installing" {
        let handle = app.clone();
        let status = tauri::async_runtime::spawn_blocking(move || {
            renovel_mobile_bridge::host_update_status(&handle)
        })
        .await
        .map_err(|e| e.to_string())??;
        if status.state != "installing" {
            manager.phase(&app, "ready", &status.message);
        }
    }
    Ok(manager.snapshot())
}

#[tauri::command]
pub async fn app_update_set_source(
    app: tauri::AppHandle,
    source: SourcePreference,
) -> Result<UpdateStatus, String> {
    let manager = app.state::<UpdateManager>();
    let _operation = manager
        .operation
        .try_lock()
        .map_err(|_| "更新操作正在进行，请稍候")?;
    let status = manager.snapshot();
    if status.state == "installing" {
        return Err("安装期间不能切换更新源".into());
    }
    if status.source == source {
        return Ok(status);
    }
    source.save(&manager.source_file)?;
    fs::write(&manager.checked_file, "0").map_err(|_| "无法重置更新检查时间")?;
    Ok(manager.change(&app, |inner| {
        inner.status.source = source;
        inner.status.active_source = None;
        inner.status.last_checked_at = 0;
        inner.status.downloaded_bytes = 0;
        inner.status.release = None;
        inner.status.state = "idle".into();
        inner.status.message = "更新源已保存，请检查更新".into();
        inner.candidate = None;
    }))
}

#[tauri::command]
pub async fn app_update_check(
    app: tauri::AppHandle,
    background: Option<bool>,
) -> Result<UpdateStatus, String> {
    let manager = app.state::<UpdateManager>();
    let _operation = manager
        .operation
        .try_lock()
        .map_err(|_| "更新操作正在进行，请稍候")?;
    let status = manager.snapshot();
    if status.state == "installing" {
        return Err("安装期间不能检查或切换更新源".into());
    }
    if status.platform == "unsupported" {
        return Err("此平台暂不支持应用内更新".into());
    }
    if background.unwrap_or(false)
        && (now().saturating_sub(status.last_checked_at) < 86_400 || status.state == "ready")
    {
        return Ok(status);
    }
    let checked = now();
    fs::write(&manager.checked_file, checked.to_string()).map_err(|_| "无法保存更新检查时间")?;
    manager.change(&app, |inner| {
        inner.status.last_checked_at = checked;
        inner.status.state = "checking".into();
        inner.status.message.clear();
    });
    let result = async {
        let mut failures = Vec::new();
        for &source in status.source.sources() {
            manager.change(&app, |inner| {
                inner.status.active_source = Some(source);
            });
            let checked = async {
                let raw = sources::fetch_manifest(source, &status.platform).await?;
                manifest::parse(raw, &status.platform, &status.current_version, source)
            }
            .await;
            match checked {
                Ok(candidate) => return Ok(candidate),
                Err(error) => failures.push(format!("{}：{}", source.label(), error)),
            }
        }
        Err(failures.join("；"))
    }
    .await;
    match result {
        Ok(candidate) => Ok(manager.change(&app, |inner| {
            let same_ready = status.state == "ready"
                && inner
                    .candidate
                    .as_ref()
                    .zip(candidate.as_ref())
                    .is_some_and(|(a, b)| {
                        a.info.version == b.info.version && a.info.sha256 == b.info.sha256
                    });
            inner.status.state = if same_ready {
                "ready"
            } else if candidate.is_some() {
                "available"
            } else {
                "up_to_date"
            }
            .into();
            inner.status.release = candidate.as_ref().map(|c| c.info.clone());
            if !same_ready {
                inner.status.downloaded_bytes = 0;
            }
            inner.candidate = candidate;
        })),
        Err(error) => {
            manager.phase(
                &app,
                if status.state == "ready" {
                    "ready"
                } else {
                    "failed"
                },
                &error,
            );
            Err(error)
        }
    }
}

fn verify_hash(bytes: &[u8], candidate: &Candidate) -> Result<(), String> {
    if bytes.len() as u64 != candidate.info.size
        || format!("{:x}", Sha256::digest(bytes)) != candidate.info.sha256
    {
        return Err("更新包校验失败，请重新下载".into());
    }
    Ok(())
}

#[cfg(windows)]
fn windows_update(
    app: &tauri::AppHandle,
    candidate: &Candidate,
) -> Result<tauri_plugin_updater::Update, String> {
    use tauri_plugin_updater::UpdaterExt;
    let handle = app.clone();
    app.updater_builder()
        .target("windows-x86_64")
        .on_before_exit(move || {
            // The updater exits the process directly, bypassing Tauri's normal
            // exit event. Preparation already saved state before installation.
            handle.state::<NativeAppState>().lifecycle.mark_clean();
        })
        .build()
        .map_err(|e| e.to_string())?
        .restore_update(candidate.raw.clone())
        .map_err(|e| format!("更新签名信息无效：{e}"))?
        .ok_or_else(|| "更新版本必须高于当前版本".into())
}

fn verify_package(
    app: &tauri::AppHandle,
    candidate: &Candidate,
    path: &std::path::Path,
) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|_| "更新包缓存不可读，请重新下载")?;
    verify_hash(&bytes, candidate)?;
    #[cfg(windows)]
    windows_update(app, candidate)?
        .verify(&bytes)
        .map_err(|_| "更新包签名验证失败，已拒绝安装")?;
    #[cfg(target_os = "android")]
    renovel_mobile_bridge::host_validate_update(
        app,
        &path.to_string_lossy(),
        &candidate.info.version,
        candidate.info.version_code.ok_or("缺少 Android 版本代码")?,
        &candidate.info.sha256,
    )?;
    let _ = app;
    Ok(())
}

enum TransferError {
    Network(String),
    Validation(String),
}

impl From<&str> for TransferError {
    fn from(message: &str) -> Self {
        Self::Validation(message.into())
    }
}

async fn download_file(
    app: &tauri::AppHandle,
    manager: &UpdateManager,
    candidate: &Candidate,
) -> Result<u64, TransferError> {
    let mut response = sources::client(candidate.source)
        .map_err(TransferError::Validation)?
        .get(candidate.url.clone())
        .send()
        .await
        .map_err(|_| TransferError::Network("无法下载更新，请检查网络或切换更新源".into()))?;
    if !response.status().is_success() {
        return Err(TransferError::Network(format!(
            "更新包下载失败（HTTP {}）",
            response.status().as_u16()
        )));
    }
    if response
        .content_length()
        .is_some_and(|len| len != candidate.info.size)
    {
        return Err("更新包大小与发布信息不一致".into());
    }
    let mut file = fs::File::create(manager.cache.join("download.part"))
        .map_err(|_| "无法创建更新缓存，请检查可用空间")?;
    let mut downloaded = 0u64;
    let mut last_emit = Instant::now();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| TransferError::Network("更新下载中断，可以重试".into()))?
    {
        downloaded += chunk.len() as u64;
        if downloaded > candidate.info.size {
            return Err("更新包超出声明大小".into());
        }
        file.write_all(&chunk)
            .map_err(|_| "更新包写入失败，请检查可用空间")?;
        if last_emit.elapsed() >= Duration::from_millis(100) {
            manager.change(app, |inner| inner.status.downloaded_bytes = downloaded);
            last_emit = Instant::now();
        }
    }
    file.sync_all().map_err(|_| "更新包保存失败")?;
    drop(file);
    Ok(downloaded)
}

async fn transfer(
    app: &tauri::AppHandle,
    manager: &UpdateManager,
    candidate: &Candidate,
) -> Result<(), String> {
    let mut candidate = candidate.clone();
    let downloaded = match download_file(app, manager, &candidate).await {
        Ok(bytes) => bytes,
        Err(TransferError::Network(error))
            if manager.snapshot().source == SourcePreference::Auto =>
        {
            let fallback = candidate
                .from_source(candidate.source.other())
                .map_err(|_| format!("{error}；备用源尚未提供此版本，请稍后重试"))?;
            manager.change(app, |inner| {
                inner.status.active_source = Some(fallback.source);
                inner.status.downloaded_bytes = 0;
                inner.status.message = format!(
                    "{}下载失败，正在改用{}",
                    candidate.source.label(),
                    fallback.source.label()
                );
                inner.candidate = Some(fallback.clone());
            });
            candidate = fallback;
            download_file(app, manager, &candidate)
                .await
                .map_err(|error| match error {
                    TransferError::Network(message) | TransferError::Validation(message) => message,
                })?
        }
        Err(TransferError::Network(message) | TransferError::Validation(message)) => {
            return Err(message);
        }
    };
    let handle = app.clone();
    let path = manager.cache.join("download.part");
    tauri::async_runtime::spawn_blocking(move || verify_package(&handle, &candidate, &path))
        .await
        .map_err(|e| e.to_string())??;
    if manager.package().exists() {
        fs::remove_file(manager.package()).map_err(|_| "旧更新缓存正在使用")?;
    }
    fs::rename(manager.cache.join("download.part"), manager.package())
        .map_err(|_| "无法保存已验证更新包")?;
    manager.change(app, |inner| inner.status.downloaded_bytes = downloaded);
    Ok(())
}

#[tauri::command]
pub async fn app_update_download(app: tauri::AppHandle) -> Result<UpdateStatus, String> {
    let manager = app.state::<UpdateManager>();
    let _operation = manager
        .operation
        .try_lock()
        .map_err(|_| "更新操作正在进行，请稍候")?;
    if manager.snapshot().state == "installing" {
        return Err("安装期间不能下载更新".into());
    }
    let candidate = manager.candidate()?;
    let cancellation = CancellationToken::new();
    manager.change(&app, |inner| {
        inner.cancellation = Some(cancellation.clone());
        inner.status.state = "downloading".into();
        inner.status.message.clear();
        inner.status.downloaded_bytes = 0;
    });
    let result = tokio::select! {
        biased;
        _ = cancellation.cancelled() => Err("已取消下载".to_owned()),
        result = transfer(&app, &manager, &candidate) => result,
    };
    manager.inner.lock().unwrap().cancellation = None;
    match result {
        Ok(()) => Ok(manager.phase(&app, "ready", "更新包已验证，可安装")),
        Err(error) => {
            let _ = fs::remove_file(manager.cache.join("download.part"));
            manager.phase(
                &app,
                if cancellation.is_cancelled() {
                    "available"
                } else {
                    "failed"
                },
                &error,
            );
            if cancellation.is_cancelled() {
                Ok(manager.snapshot())
            } else {
                Err(error)
            }
        }
    }
}

#[tauri::command]
pub fn app_update_cancel(manager: tauri::State<'_, UpdateManager>) -> UpdateStatus {
    if let Some(cancellation) = &manager.inner.lock().unwrap().cancellation {
        cancellation.cancel();
    }
    manager.snapshot()
}

#[tauri::command]
pub async fn app_update_install(app: tauri::AppHandle) -> Result<UpdateStatus, String> {
    let manager = app.state::<UpdateManager>();
    let _operation = manager
        .operation
        .try_lock()
        .map_err(|_| "更新操作正在进行，请稍候")?;
    if manager.snapshot().state != "ready" {
        return Err("请先下载并验证更新包".into());
    }
    let candidate = manager.candidate()?;
    let path = manager.package();
    let handle = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        verify_package(&handle, &candidate, &path)?;
        let native = handle.state::<NativeAppState>();
        let storage = native.service.wizard().ok_or("项目存储不可用")?.storage();
        storage
            .prepare_application_update()
            .map_err(|e| e.to_string())?;
        native
            .listening
            .command(renovel_listening::ListeningCommand::Pause)?;
        handle
            .state::<UpdateManager>()
            .phase(&handle, "installing", "正在安装更新");
        #[cfg(windows)]
        {
            let bytes = fs::read(&path).map_err(|_| "更新包缓存不可读")?;
            windows_update(&handle, &candidate)?
                .install(bytes)
                .map_err(|e| format!("安装失败：{e}"))?;
        }
        #[cfg(target_os = "android")]
        renovel_mobile_bridge::host_install_update(
            &handle,
            &path.to_string_lossy(),
            &candidate.info.version,
            candidate.info.version_code.ok_or("缺少 Android 版本代码")?,
            &candidate.info.sha256,
        )?;
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?;
    if let Err(error) = result {
        manager.phase(&app, "ready", &error);
        return Err(error);
    }
    Ok(manager.snapshot())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corrupted_or_truncated_packages_are_rejected() {
        let bytes = b"accepted update";
        let raw = serde_json::json!({"version":"0.2.0","appId":"com.while4234.renovel","versionCode":2000,
            "url":"https://github.com/while4234/renovel-releases/releases/download/v0.2.0/app.apk",
            "size":bytes.len(),"sha256":format!("{:x}",Sha256::digest(bytes))});
        let candidate = manifest::parse(raw, "android-aarch64", "0.1.0", Source::Github)
            .unwrap()
            .unwrap();
        assert!(verify_hash(bytes, &candidate).is_ok());
        assert!(verify_hash(b"tampered update", &candidate).is_err());
        assert!(verify_hash(&bytes[..4], &candidate).is_err());
    }
}
