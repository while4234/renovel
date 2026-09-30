use std::{net::SocketAddr, sync::Arc};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
};
use renovel_domain::EntityId;
use renovel_storage::Storage;
use renovel_text::{DEFAULT_MAX_INPUT_BYTES, EncodingKind};
use runtime_contracts::{HealthResponse, RuntimePort, RuntimeResponse};
use runtime_core::{
    InputFilePort, InputFileRequest, InputOrigin, OwnedBytesInputFilePort, RuntimeService,
};
use serde::Deserialize;
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub struct AppState {
    service: Arc<RuntimeService>,
}

impl AppState {
    pub fn new(service: RuntimeService) -> Self {
        Self {
            service: Arc::new(service),
        }
    }
}

pub fn router(service: RuntimeService) -> Router {
    let state = AppState::new(service);

    Router::new()
        .route("/api/health", get(health))
        .route("/api/runtime", get(runtime))
        .route("/api/sources/{source_id}/revisions", post(ingest_source))
        .layer(axum::extract::DefaultBodyLimit::max(
            DEFAULT_MAX_INPUT_BYTES,
        ))
        .with_state(state)
}

pub fn router_with_storage(service: RuntimeService, storage: Arc<Storage>) -> Router {
    router(RuntimeService::with_storage(service.host(), storage))
}

#[derive(Debug, Deserialize)]
struct SourceRevisionQuery {
    expected_revision: i64,
    encoding: Option<String>,
}

pub async fn serve(bind: SocketAddr, service: RuntimeService) -> Result<(), std::io::Error> {
    ensure_loopback(bind)?;
    let listener = tokio::net::TcpListener::bind(bind).await?;
    axum::serve(listener, router(service))
        .with_graceful_shutdown(shutdown_signal())
        .await
}

fn ensure_loopback(bind: SocketAddr) -> Result<(), std::io::Error> {
    if bind.ip().is_loopback() {
        return Ok(());
    }

    Err(std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        format!("web development server must bind to loopback; got {bind}"),
    ))
}

async fn health(State(state): State<AppState>) -> impl IntoResponse {
    Json::<HealthResponse>(state.service.health())
}

async fn runtime(State(state): State<AppState>) -> impl IntoResponse {
    Json::<RuntimeResponse>(state.service.runtime())
}

async fn ingest_source(
    State(state): State<AppState>,
    Path(source_id): Path<EntityId>,
    Query(query): Query<SourceRevisionQuery>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let Some(service) = state.service.source_ingestion() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(serde_json::json!({"error": "source ingestion storage is not configured"})),
        );
    };
    let display_name = headers
        .get("x-file-name")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("uploaded.txt")
        .to_owned();
    let input = match OwnedBytesInputFilePort.acquire(InputFileRequest {
        display_name,
        bytes: body.to_vec(),
        origin: InputOrigin::BrowserUpload,
    }) {
        Ok(input) => input,
        Err(error) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": error.to_string()})),
            );
        }
    };
    let encoding = match query.encoding {
        Some(value) => match EncodingKind::parse_label(&value) {
            Some(encoding) => Some(encoding),
            None => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({"error": "unsupported encoding selection"})),
                );
            }
        },
        None => None,
    };
    match service.ingest(
        source_id,
        query.expected_revision,
        input,
        encoding,
        &CancellationToken::new(),
    ) {
        Ok(result) => (StatusCode::CREATED, Json(serde_json::json!(result))),
        Err(error) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({"error": error.to_string()})),
        ),
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            eprintln!("failed to install Ctrl+C handler: {error}");
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                eprintln!("failed to install terminate handler: {error}");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::{
        body::{Body, to_bytes},
        http::{Request, StatusCode},
    };
    use renovel_storage::Storage;
    use runtime_contracts::HostKind;
    use runtime_core::RuntimeService;
    use tempfile::TempDir;
    use tower::util::ServiceExt;

    use super::*;

    #[tokio::test]
    async fn health_endpoint_uses_shared_runtime_service() {
        let response = router(RuntimeService::new(HostKind::Web))
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .body(Body::empty())
                    .expect("valid health request"),
            )
            .await
            .expect("health route responds");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("health body reads");
        let payload: serde_json::Value =
            serde_json::from_slice(&body).expect("health body is JSON");
        assert_eq!(payload["contractVersion"], "runtime.v1");
        assert_eq!(payload["host"], "web");
    }

    #[tokio::test]
    async fn runtime_endpoint_exposes_only_contract_capabilities() {
        let response = router(RuntimeService::new(HostKind::Web))
            .oneshot(
                Request::builder()
                    .uri("/api/runtime")
                    .body(Body::empty())
                    .expect("valid runtime request"),
            )
            .await
            .expect("runtime route responds");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("runtime body reads");
        let payload: serde_json::Value =
            serde_json::from_slice(&body).expect("runtime body is JSON");
        assert_eq!(payload["capabilities"][0], "runtime.health");
        assert!(payload.get("projects").is_none());
    }

    #[test]
    fn web_bind_must_be_loopback() {
        let non_loopback: SocketAddr = "0.0.0.0:4317".parse().expect("valid address");
        assert!(ensure_loopback(non_loopback).is_err());

        let loopback: SocketAddr = "127.0.0.1:4317".parse().expect("valid address");
        assert!(ensure_loopback(loopback).is_ok());
    }

    #[tokio::test]
    async fn source_upload_route_uses_shared_ingestion_service() {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let project = storage.create_project("book").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let response =
            router_with_storage(RuntimeService::new(HostKind::Web), Arc::clone(&storage))
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!(
                            "/api/sources/{}/revisions?expected_revision=0",
                            source.id
                        ))
                        .header("x-file-name", "book.txt")
                        .body(Body::from("  e\u{301}\r\n🙂  "))
                        .expect("upload request"),
                )
                .await
                .expect("upload route responds");
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("upload body reads");
        let payload: serde_json::Value = serde_json::from_slice(&body).expect("upload JSON");
        assert_eq!(payload["source_revision"]["revision"], 1);
        assert_eq!(
            storage
                .get_source(source.id)
                .expect("source")
                .current_revision,
            1
        );
        assert_eq!(
            storage
                .read_source_revision_text(source.id, 1)
                .expect("text"),
            "  e\u{301}\r\n🙂  "
        );
    }
}
