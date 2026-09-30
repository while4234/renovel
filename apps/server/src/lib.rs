use std::{net::SocketAddr, sync::Arc};

use axum::{Json, Router, extract::State, response::IntoResponse, routing::get};
use runtime_contracts::{HealthResponse, RuntimePort, RuntimeResponse};
use runtime_core::RuntimeService;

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
        .with_state(state)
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
    use axum::{
        body::{Body, to_bytes},
        http::{Request, StatusCode},
    };
    use runtime_contracts::HostKind;
    use runtime_core::RuntimeService;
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
}
