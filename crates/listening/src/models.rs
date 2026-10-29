use crate::catalog::{catalog, model};
use runtime_contracts::listening::{TtsModelManifest, TtsModelStatus};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

type Result<T> = std::result::Result<T, String>;
fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    archive_sha256: String,
    files: BTreeMap<String, String>,
}

pub struct ModelStore {
    pub root: PathBuf,
    states: Mutex<BTreeMap<String, TtsModelStatus>>,
    busy: AtomicBool,
    cancel: AtomicBool,
    pub active: Mutex<String>,
    pub validating: AtomicBool,
}

impl ModelStore {
    pub fn new(root: PathBuf) -> Result<Arc<Self>> {
        fs::create_dir_all(&root).map_err(err)?;
        Ok(Arc::new(Self {
            root,
            states: Mutex::new(BTreeMap::new()),
            busy: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            active: Mutex::new(String::new()),
            validating: AtomicBool::new(false),
        }))
    }
    pub fn path(&self, id: &str) -> Result<PathBuf> {
        Ok(self.root.join(&model(id)?.id))
    }
    pub fn installed(&self, id: &str) -> bool {
        self.path(id)
            .is_ok_and(|p| p.join("installed.json").is_file())
    }
    pub fn statuses(&self) -> Vec<TtsModelStatus> {
        let states = self.states.lock().unwrap();
        catalog()
            .iter()
            .map(|manifest| {
                states
                    .get(&manifest.id)
                    .cloned()
                    .unwrap_or_else(|| TtsModelStatus {
                        manifest: manifest.clone(),
                        state: if self.installed(&manifest.id) {
                            "ready"
                        } else {
                            "absent"
                        }
                        .into(),
                        received_bytes: 0,
                        error: None,
                    })
            })
            .collect()
    }
    fn status(&self, manifest: &TtsModelManifest, state: &str, bytes: u64, error: Option<String>) {
        self.states.lock().unwrap().insert(
            manifest.id.clone(),
            TtsModelStatus {
                manifest: manifest.clone(),
                state: state.into(),
                received_bytes: bytes,
                error,
            },
        );
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }
    fn check_cancel(&self) -> Result<()> {
        if self.cancel.load(Ordering::Acquire) {
            Err("下载已取消，可重新开始以继续下载".into())
        } else {
            Ok(())
        }
    }
    pub fn download(self: &Arc<Self>, id: &str) -> Result<()> {
        let manifest = model(id)?;
        if self.installed(id) && self.verify(id).is_ok() {
            self.status(manifest, "ready", manifest.download_bytes, None);
            return Ok(());
        }
        if self.busy.swap(true, Ordering::AcqRel) {
            return Err("已有模型正在安装，请等待或取消当前下载".into());
        }
        self.cancel.store(false, Ordering::Release);
        self.status(manifest, "downloading", 0, None);
        let store = Arc::clone(self);
        std::thread::spawn(move || {
            let result = store.download_inner(manifest);
            if let Err(error) = result {
                store.status(manifest, "error", 0, Some(error));
            }
            store.busy.store(false, Ordering::Release);
        });
        Ok(())
    }
    fn download_inner(&self, manifest: &TtsModelManifest) -> Result<()> {
        let archive = self.root.join(format!("{}.part", manifest.id));
        let offset = fs::metadata(&archive).map(|m| m.len()).unwrap_or(0);
        let required = manifest.installed_bytes
            + manifest.download_bytes.saturating_sub(offset)
            + 32 * 1024 * 1024;
        if fs2::available_space(&self.root).map_err(err)? < required {
            return Err("可用空间不足，请清理空间后重试".into());
        }
        let client = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(1800))
            .build()
            .map_err(err)?;
        let mut request = client.get(&manifest.url);
        if offset > 0 {
            request = request.header(reqwest::header::RANGE, format!("bytes={offset}-"));
        }
        let mut response = request.send().map_err(err)?;
        let resume = response.status() == reqwest::StatusCode::PARTIAL_CONTENT
            && response
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.starts_with(&format!("bytes {offset}-")));
        if response.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE
            && offset == manifest.download_bytes
        {
            return self.install_archive(manifest, &archive);
        }
        response.error_for_status_ref().map_err(err)?;
        if response.status() == reqwest::StatusCode::PARTIAL_CONTENT && !resume {
            return Err("下载服务器返回了错误的续传范围".into());
        }
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .append(resume)
            .truncate(!resume)
            .open(&archive)
            .map_err(err)?;
        let mut received = if resume { offset } else { 0 };
        let mut buffer = [0u8; 128 * 1024];
        loop {
            self.check_cancel()?;
            let size = response.read(&mut buffer).map_err(err)?;
            if size == 0 {
                break;
            }
            received += size as u64;
            if received > manifest.download_bytes {
                return Err("模型下载大小与目录不一致".into());
            }
            file.write_all(&buffer[..size]).map_err(err)?;
            self.status(manifest, "downloading", received, None);
        }
        file.sync_all().map_err(err)?;
        drop(file);
        self.install_archive(manifest, &archive)
    }
    pub fn install_bundle(self: &Arc<Self>, bytes: &'static [u8]) {
        if bytes.is_empty() || self.busy.swap(true, Ordering::AcqRel) {
            return;
        }
        let store = Arc::clone(self);
        std::thread::spawn(move || {
            let manifest = model(crate::catalog::DEFAULT_MODEL).unwrap();
            if store.installed(&manifest.id) && store.verify(&manifest.id).is_ok() {
                store.busy.store(false, Ordering::Release);
                return;
            }
            let archive = store.root.join("bundled.part");
            let result = fs::write(&archive, bytes)
                .map_err(err)
                .and_then(|_| store.install_archive(manifest, &archive));
            if let Err(error) = result {
                store.status(manifest, "error", 0, Some(error));
            }
            store.busy.store(false, Ordering::Release);
        });
    }
    pub fn install_archive(&self, manifest: &TtsModelManifest, archive: &Path) -> Result<()> {
        self.status(manifest, "verifying", manifest.download_bytes, None);
        if fs::metadata(archive).map_err(err)?.len() != manifest.download_bytes
            || digest_file(archive)? != manifest.sha256
        {
            fs::remove_file(archive).map_err(err)?;
            return Err("模型校验失败，请重新下载".into());
        }
        self.check_cancel()?;
        let stage = self
            .root
            .join(format!("{}.staging-{}", manifest.id, uuid::Uuid::new_v4()));
        fs::create_dir(&stage).map_err(err)?;
        let result = self.extract_and_check(manifest, archive, &stage);
        match result {
            Ok(()) => {
                let destination = self.path(&manifest.id)?;
                if destination.exists() {
                    if self.verify(&manifest.id).is_ok() {
                        fs::remove_dir_all(&stage).map_err(err)?;
                    } else {
                        let backup =
                            self.root
                                .join(format!("{}.old-{}", manifest.id, uuid::Uuid::new_v4()));
                        fs::rename(&destination, &backup).map_err(err)?;
                        if let Err(error) = fs::rename(&stage, &destination) {
                            let _ = fs::rename(&backup, &destination);
                            let _ = fs::remove_dir_all(&stage);
                            return Err(err(error));
                        }
                        let _ = fs::remove_dir_all(backup);
                    }
                } else {
                    fs::rename(&stage, destination).map_err(err)?;
                }
                fs::remove_file(archive).map_err(err)?;
                self.status(manifest, "ready", manifest.download_bytes, None);
                Ok(())
            }
            Err(error) => {
                let _ = fs::remove_dir_all(&stage);
                Err(error)
            }
        }
    }
    fn extract_and_check(
        &self,
        manifest: &TtsModelManifest,
        archive: &Path,
        stage: &Path,
    ) -> Result<()> {
        self.status(manifest, "installing", manifest.download_bytes, None);
        let reader = bzip2::read::BzDecoder::new(File::open(archive).map_err(err)?);
        let mut tar = tar::Archive::new(reader);
        let mut files = BTreeMap::new();
        let mut extracted = 0u64;
        for entry in tar.entries().map_err(err)? {
            self.check_cancel()?;
            let mut entry = entry.map_err(err)?;
            let path = entry.path().map_err(err)?.into_owned();
            if path
                .components()
                .any(|p| !matches!(p, Component::Normal(_)))
            {
                return Err("模型包包含无效路径".into());
            }
            let relative = path
                .strip_prefix(&manifest.id)
                .map_err(|_| "模型包目录不匹配")?;
            let name = relative.to_string_lossy().replace('\\', "/");
            if !manifest.files.iter().any(|allowed| {
                name == *allowed || (allowed.ends_with('/') && name.starts_with(allowed))
            }) {
                continue;
            }
            if entry.header().entry_type().is_dir() {
                continue;
            }
            if !entry.header().entry_type().is_file() || files.contains_key(&name) {
                return Err("模型包包含链接或重复文件".into());
            }
            extracted = extracted.checked_add(entry.size()).ok_or("模型包过大")?;
            if extracted > manifest.installed_bytes {
                return Err("模型解压空间超过目录声明".into());
            }
            let output = stage.join(relative);
            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent).map_err(err)?;
            }
            let mut out = File::create(&output).map_err(err)?;
            std::io::copy(&mut entry, &mut out).map_err(err)?;
            out.sync_all().map_err(err)?;
            files.insert(name, digest_file(&output)?);
        }
        for required in manifest.files.iter().filter(|p| !p.ends_with('/')) {
            if !files.contains_key(required) {
                return Err(format!("模型包缺少 {required}"));
            }
        }
        // Yield the cached inference instance before testing another model.
        // The engine mutex still enforces one resident model across narration and validation.
        self.validating.store(true, Ordering::Release);
        let validation = crate::synthesis::validate_model(manifest, stage);
        self.validating.store(false, Ordering::Release);
        validation?;
        self.check_cancel()?;
        let receipt = Receipt {
            archive_sha256: manifest.sha256.clone(),
            files,
        };
        fs::write(
            stage.join("installed.json"),
            serde_json::to_vec(&receipt).map_err(err)?,
        )
        .map_err(err)
    }
    pub fn verify(&self, id: &str) -> Result<PathBuf> {
        let manifest = model(id)?;
        let path = self.path(id)?;
        let receipt: Receipt = serde_json::from_slice(
            &fs::read(path.join("installed.json")).map_err(|_| "请先下载或修复语音模型")?,
        )
        .map_err(err)?;
        if receipt.archive_sha256 != manifest.sha256
            || manifest
                .files
                .iter()
                .filter(|file| !file.ends_with('/'))
                .any(|file| !receipt.files.contains_key(file))
        {
            return Err("模型版本不匹配，请重新安装".into());
        }
        for (file, hash) in receipt.files {
            let relative = Path::new(&file);
            if relative
                .components()
                .any(|p| !matches!(p, Component::Normal(_)))
                || digest_file(&path.join(relative)).ok().as_ref() != Some(&hash)
            {
                return Err("模型文件损坏，请在音色与模型中选择检查并修复".into());
            }
        }
        Ok(path)
    }
    pub fn delete(&self, id: &str) -> Result<()> {
        if self.busy.load(Ordering::Acquire) {
            return Err("模型正在安装，请稍后操作".into());
        }
        if *self.active.lock().unwrap() == id {
            return Err("请先停止听书并切换到其他模型".into());
        }
        let path = self.path(id)?;
        if path.exists() {
            fs::remove_dir_all(path).map_err(err)?;
        }
        self.states.lock().unwrap().remove(id);
        Ok(())
    }
}

pub fn digest_file(path: &Path) -> Result<String> {
    let mut reader = File::open(path).map_err(err)?;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 128 * 1024];
    loop {
        let size = reader.read(&mut buffer).map_err(err)?;
        if size == 0 {
            break;
        }
        hash.update(&buffer[..size]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

#[cfg(test)]
mod tests;
