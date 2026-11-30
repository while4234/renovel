//! Authenticated upload and short-lived download transport, also used by the native loopback host.
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{body::Body, http::header, response::IntoResponse};
use renovel_storage::{MAX_PROJECT_ARCHIVE_BYTES, ProjectArchiveError, ProjectReaderProgress};
use tokio::{io::AsyncWriteExt, sync::Semaphore};
use tokio_stream::StreamExt;
use tokio_util::io::ReaderStream;

use super::{
    AppState, EntityId, HeaderMap, HeaderValue, Json, Path, Response, Router, State, StatusCode,
    Storage, get, json, post,
};

const DOWNLOAD_LIFETIME: Duration = Duration::from_secs(300);
const MAX_READY_DOWNLOADS: usize = 4;

pub(super) struct Archives {
    operation: Arc<Semaphore>,
    downloads: Mutex<HashMap<EntityId, Download>>,
}

struct Download {
    file: tempfile::NamedTempFile,
    filename: String,
    available_until: Instant,
    size: u64,
}

impl Default for Archives {
    fn default() -> Self {
        Self {
            operation: Arc::new(Semaphore::new(1)),
            downloads: Mutex::default(),
        }
    }
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/project-archives/export", post(export))
        .route("/api/project-archives/{id}/download", get(download))
        .route("/api/project-archives/import", post(import))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ExportRequest {
    project_ids: Vec<EntityId>,
    #[serde(default)]
    reader_progress: BTreeMap<EntityId, ProjectReaderProgress>,
}

fn problem(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

fn busy() -> Response {
    problem(StatusCode::CONFLICT, "已有项目包操作正在进行，请稍后再试。")
}

fn storage(state: &AppState) -> Result<Arc<Storage>, Response> {
    state
        .service
        .wizard()
        .map(|wizard| Arc::clone(wizard.storage()))
        .ok_or_else(|| problem(StatusCode::SERVICE_UNAVAILABLE, "项目存储尚未就绪。"))
}

fn archive_error(error: ProjectArchiveError) -> Response {
    use ProjectArchiveError::*;
    match error {
        TooLarge | ProjectMetadataTooLarge => {
            problem(StatusCode::PAYLOAD_TOO_LARGE, &error.to_string())
        }
        MissingProject(_) => problem(StatusCode::NOT_FOUND, &error.to_string()),
        Invalid(_) => problem(StatusCode::UNPROCESSABLE_ENTITY, &error.to_string()),
        Zip(_) | Json(_) | Storage(renovel_storage::StorageError::InvalidPipelineConfig(_)) => {
            problem(
                StatusCode::UNPROCESSABLE_ENTITY,
                "项目包格式不兼容、文件损坏或项目数据不完整。",
            )
        }
        _ => problem(
            StatusCode::INTERNAL_SERVER_ERROR,
            "项目包读写失败，请检查存储空间和文件访问权限。",
        ),
    }
}

async fn export(
    State(state): State<AppState>,
    Json(request): Json<ExportRequest>,
) -> Result<Response, Response> {
    let storage = storage(&state)?;
    let archives = state.project_archives;
    let permit = Arc::clone(&archives.operation)
        .try_acquire_owned()
        .map_err(|_| busy())?;
    let count = request.project_ids.len();
    let id = EntityId::new_v4();
    let filename = format!("renovel-projects-{count}-{}.zip", &id.to_string()[..8]);
    let (file, size) = tokio::task::spawn_blocking(move || -> Result<_, ProjectArchiveError> {
        let _permit = permit;
        let staged = storage.project_archive_file()?;
        let file = storage.write_project_archive(
            &request.project_ids,
            &request.reader_progress,
            staged.reopen()?,
        )?;
        Ok((staged, file.metadata()?.len()))
    })
    .await
    .map_err(|_| problem(StatusCode::INTERNAL_SERVER_ERROR, "生成项目包时出现错误。"))?
    .map_err(archive_error)?;
    {
        let mut downloads = archives.downloads.lock().map_err(|_| busy())?;
        if downloads.len() >= MAX_READY_DOWNLOADS
            && let Some(oldest) = downloads
                .iter()
                .min_by_key(|(_, item)| item.available_until)
                .map(|(&id, _)| id)
        {
            downloads.remove(&oldest);
        }
        downloads.insert(
            id,
            Download {
                file,
                size,
                filename: filename.clone(),
                available_until: Instant::now() + DOWNLOAD_LIFETIME,
            },
        );
    }
    let archives = Arc::downgrade(&archives);
    tokio::spawn(async move {
        tokio::time::sleep(DOWNLOAD_LIFETIME).await;
        if let Some(archives) = archives.upgrade()
            && let Ok(mut downloads) = archives.downloads.lock()
        {
            downloads.remove(&id);
        }
    });
    Ok((StatusCode::CREATED, [(header::CACHE_CONTROL, "no-store")], Json(json!({
        "id": id, "filename": filename, "downloadPath": format!("/api/project-archives/{id}/download"),
        "byteLength": size, "projectCount": count,
    }))).into_response())
}

async fn download(
    State(state): State<AppState>,
    Path(id): Path<EntityId>,
) -> Result<Response, Response> {
    let (file, filename, size) = {
        let downloads = state
            .project_archives
            .downloads
            .lock()
            .map_err(|_| busy())?;
        let download = downloads
            .get(&id)
            .filter(|item| item.available_until > Instant::now())
            .ok_or_else(|| problem(StatusCode::NOT_FOUND, "项目包下载已过期，请重新导出。"))?;
        let file = download
            .file
            .reopen()
            .map_err(|error| archive_error(error.into()))?;
        (file, download.filename.clone(), download.size)
    };
    let body = Body::from_stream(ReaderStream::new(tokio::fs::File::from_std(file)));
    let mut response = body.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(size));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        super::export_download_disposition(&filename, None),
    );
    Ok(response)
}

async fn import(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Response> {
    if !headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| matches!(value, "application/zip" | "application/octet-stream"))
    {
        return Err(problem(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "请选择 RENovel 导出的 ZIP 项目包。",
        ));
    }
    if headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .is_some_and(|length| length > MAX_PROJECT_ARCHIVE_BYTES)
    {
        return Err(archive_error(ProjectArchiveError::TooLarge));
    }
    let storage = storage(&state)?;
    let permit = Arc::clone(&state.project_archives.operation)
        .try_acquire_owned()
        .map_err(|_| busy())?;
    let staged = storage.project_archive_file().map_err(archive_error)?;
    let mut file = tokio::fs::File::from_std(
        staged
            .reopen()
            .map_err(|error| archive_error(error.into()))?,
    );
    let mut size = 0_u64;
    let mut data = body.into_data_stream();
    while let Some(bytes) = tokio::time::timeout(Duration::from_secs(60), data.next())
        .await
        .map_err(|_| {
            problem(
                StatusCode::REQUEST_TIMEOUT,
                "项目包上传超时，请重新选择文件。",
            )
        })?
    {
        let bytes = bytes.map_err(|_| problem(StatusCode::BAD_REQUEST, "项目包上传中断。"))?;
        size += bytes.len() as u64;
        if size > MAX_PROJECT_ARCHIVE_BYTES {
            return Err(archive_error(ProjectArchiveError::TooLarge));
        }
        file.write_all(&bytes)
            .await
            .map_err(|error| archive_error(error.into()))?;
    }
    file.flush()
        .await
        .map_err(|error| archive_error(error.into()))?;
    drop(file);
    let projects = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let file = staged.reopen()?;
        storage.import_project_archive(file)
    })
    .await
    .map_err(|_| problem(StatusCode::INTERNAL_SERVER_ERROR, "导入项目包时出现错误。"))?
    .map_err(archive_error)?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({ "projects": projects })),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::to_bytes, http::Request};
    use tower::ServiceExt;

    #[tokio::test]
    async fn web_archive_uses_session_and_csrf_and_downloads_an_importable_zip() {
        let directory = tempfile::tempdir().unwrap();
        let storage = Arc::new(Storage::open_in_memory(directory.path().join("blobs")).unwrap());
        let project = storage.create_project("工作台验收").unwrap();
        let auth = crate::WebAuth::in_memory("http://localhost:5173");
        auth.initialize("project archive test password", None)
            .unwrap();
        let session = auth.login("project archive test password").unwrap();
        let cookie = crate::WebAuth::session_cookie(&session, false);
        let cookie = cookie.split(';').next().unwrap();
        let app = crate::secure_router(
            crate::RuntimeService::with_storage(
                runtime_contracts::HostKind::Web,
                Arc::clone(&storage),
            ),
            auth,
        );
        let build = |method, path| Request::builder().method(method).uri(path);
        let payload = json!({"projectIds":[project.id]}).to_string();
        for (cookie, status) in [
            ("", StatusCode::UNAUTHORIZED),
            (cookie, StatusCode::FORBIDDEN),
        ] {
            let response = app
                .clone()
                .oneshot(
                    build("POST", "/api/project-archives/export")
                        .header(header::COOKIE, cookie)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(payload.clone()))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), status);
        }
        let receipt = app
            .clone()
            .oneshot(
                build("POST", "/api/project-archives/export")
                    .header(header::COOKIE, cookie)
                    .header("x-csrf-token", &session.csrf_token)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(payload))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(receipt.status(), StatusCode::CREATED);
        let receipt: serde_json::Value =
            serde_json::from_slice(&to_bytes(receipt.into_body(), 4096).await.unwrap()).unwrap();
        let path = receipt["downloadPath"].as_str().unwrap();
        let anonymous = app
            .clone()
            .oneshot(build("GET", path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
        let response = app
            .clone()
            .oneshot(
                build("GET", path)
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/zip");
        let archive = to_bytes(response.into_body(), 1_000_000).await.unwrap();
        assert_eq!(&archive[..4], b"PK\x03\x04");
        let blocked = app
            .clone()
            .oneshot(
                build("POST", "/api/project-archives/import")
                    .header(header::COOKIE, cookie)
                    .header(header::CONTENT_TYPE, "application/zip")
                    .body(Body::from(archive.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(blocked.status(), StatusCode::FORBIDDEN);
        let imported = app
            .oneshot(
                build("POST", "/api/project-archives/import")
                    .header(header::COOKIE, cookie)
                    .header("x-csrf-token", &session.csrf_token)
                    .header(header::CONTENT_TYPE, "application/zip")
                    .body(Body::from(archive))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(imported.status(), StatusCode::OK);
        let rows: serde_json::Value =
            serde_json::from_slice(&to_bytes(imported.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(rows["projects"][0]["name"], "工作台验收（导入）");
        assert_eq!(storage.list_projects().unwrap().len(), 2);
    }
}
