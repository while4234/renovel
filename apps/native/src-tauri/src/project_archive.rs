use renovel_domain::EntityId;
#[cfg(target_os = "android")]
use tauri::Manager;
use tauri::{State, Window};

use super::NativeAppState;

#[tauri::command]
pub(super) async fn native_save_project_archive(
    window: Window,
    state: State<'_, NativeAppState>,
    archive_id: EntityId,
    filename: String,
) -> Result<bool, String> {
    if !filename.starts_with("renovel-projects-")
        || !filename.ends_with(".zip")
        || filename.len() > 80
        || !filename
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-.".contains(&byte))
    {
        return Err("项目包文件名无效。".into());
    }
    let url = format!(
        "{}/api/project-archives/{archive_id}/download",
        state.api_base()
    );
    #[cfg(desktop)]
    return save_desktop(window, url, filename).await;
    #[cfg(target_os = "android")]
    {
        let app = window.app_handle().clone();
        tauri::async_runtime::spawn_blocking(move || {
            renovel_mobile_bridge::host_save_project_archive(&app, &url, &filename)
        })
        .await
        .map_err(|_| "无法启动安卓文件保存。".to_owned())?
    }
    #[cfg(target_os = "ios")]
    {
        let _ = (window, url);
        Err("本平台暂不支持保存项目包。".into())
    }
}

#[cfg(desktop)]
async fn save_desktop(window: Window, url: String, filename: String) -> Result<bool, String> {
    use std::path::Path;
    use tokio::io::AsyncWriteExt;

    let selection = super::choose_save_file(
        &window,
        Some("保存项目包".into()),
        None,
        Some(filename),
        Some(vec![super::SaveFileDialogFilter {
            name: Some("RENovel 项目包".into()),
            extensions: vec!["zip".into()],
        }]),
    )
    .await;
    let Some(selection) = selection else {
        return Ok(false);
    };
    let mut path = std::path::PathBuf::from(&selection.path);
    if !path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
    {
        path.as_mut_os_string().push(".zip");
        if path.exists() {
            return Err("该 ZIP 文件已存在，请选择其他文件名。".into());
        }
    }
    let path = path.as_path();
    let failure = |_| "保存项目包失败，请检查存储空间和所选位置。".to_owned();
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .read_timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|_| "无法连接本地项目包下载。".to_owned())?;
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|_| "无法连接本地项目包下载。".to_owned())?;
    if !response.status().is_success() {
        return Err("项目包链接已过期或无法读取，请重新导出。".into());
    }
    let mut remaining = response
        .content_length()
        .filter(|size| *size <= renovel_storage::MAX_PROJECT_ARCHIVE_BYTES)
        .ok_or_else(|| "项目包大小无效。".to_owned())?;
    let temporary = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))
        .map_err(failure)?;
    let mut destination = tokio::fs::File::from_std(temporary.reopen().map_err(failure)?);
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "项目包下载中断，请重试。".to_owned())?
    {
        remaining = remaining
            .checked_sub(chunk.len() as u64)
            .ok_or_else(|| "项目包大小校验失败。".to_owned())?;
        destination.write_all(&chunk).await.map_err(failure)?;
    }
    if remaining != 0 {
        return Err("项目包下载不完整，请重试。".into());
    }
    destination.flush().await.map_err(failure)?;
    destination.sync_all().await.map_err(failure)?;
    drop(destination);
    temporary
        .persist(path)
        .map_err(|error| failure(error.error))?;
    Ok(true)
}
