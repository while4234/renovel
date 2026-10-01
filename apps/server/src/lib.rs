use std::{convert::Infallible, net::SocketAddr, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response, Sse, sse::Event, sse::KeepAlive},
    routing::{get, post},
};
use renovel_domain::{EntityId, ProjectWizardDraft};
use renovel_storage::Storage;
use renovel_text::split::{DocumentNodeKind, SplitDocument, SplitOptions, SplitPreview};
use renovel_text::{DEFAULT_MAX_INPUT_BYTES, EncodingKind};
use runtime_contracts::{HealthResponse, RuntimePort, RuntimeResponse};
use runtime_core::PipelineRunRequest;
use runtime_core::{
    DestinationPolicy, InputFilePort, InputFileRequest, InputOrigin, OwnedBytesInputFilePort,
    RewritePlanRequest, RuntimeService, SceneReviewQuery, SceneReviewRequest, SummaryRunRequest,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::CancellationToken;

mod auth;
use auth::AuthError;
pub use auth::WebAuth;

#[derive(Clone)]
pub struct AppState {
    service: Arc<RuntimeService>,
    auth: WebAuth,
    destination_policy: DestinationPolicy,
}

impl AppState {
    pub fn new(service: RuntimeService) -> Self {
        Self {
            service: Arc::new(service),
            auth: WebAuth::in_memory("http://localhost:5173"),
            destination_policy: DestinationPolicy::new(std::iter::empty::<&str>(), false),
        }
    }

    fn with_auth(service: RuntimeService, auth: WebAuth) -> Self {
        Self {
            service: Arc::new(service),
            auth,
            destination_policy: configured_destination_policy(),
        }
    }
}

fn configured_destination_policy() -> DestinationPolicy {
    let host_value = std::env::var("RENOVEL_PROVIDER_HOSTS").unwrap_or_default();
    let hosts = host_value
        .split(',')
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .collect::<Vec<_>>();
    let allow_private = std::env::var("RENOVEL_ALLOW_PRIVATE_DESTINATIONS")
        .map(|value| value.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    DestinationPolicy::new(hosts, allow_private)
}

pub fn router(service: RuntimeService) -> Router {
    let state = AppState::new(service);

    base_router().with_state(state)
}

/// Build the production Web router.  The health endpoint and authentication
/// bootstrap/login routes remain public; all project, upload, download, and
/// event routes require a valid session and same-origin CSRF token.
pub fn secure_router(service: RuntimeService, auth: WebAuth) -> Router {
    let state = AppState::with_auth(service, auth);
    let middleware_state = state.clone();
    base_router()
        .layer(middleware::from_fn_with_state(
            middleware_state,
            security_middleware,
        ))
        .with_state(state)
}

fn base_router() -> Router<AppState> {
    Router::new()
        .route("/api/auth/status", get(auth_status))
        .route("/api/auth/initialize", post(auth_initialize))
        .route(
            "/api/auth/session",
            get(auth_session).post(auth_login).delete(auth_logout),
        )
        .route("/api/health", get(health))
        .route("/api/runtime", get(runtime))
        .route("/api/projects", get(list_projects))
        .route("/api/projects/{project_id}", get(get_project))
        .route(
            "/api/projects/{project_id}/settings",
            get(get_project_settings).put(save_project_settings),
        )
        .route(
            "/api/projects/{project_id}/settings/impact",
            post(preview_project_settings_impact),
        )
        .route(
            "/api/projects/{project_id}/settings/revisions",
            get(list_project_settings_revisions),
        )
        .route(
            "/api/projects/{project_id}/exports/preview",
            post(preview_export),
        )
        .route("/api/projects/{project_id}/exports", post(create_export))
        .route("/api/exports/{snapshot_id}", get(get_export_snapshot))
        .route(
            "/api/projects/{project_id}/settings/invalidations",
            get(list_project_setting_invalidations),
        )
        .route("/api/projects/{project_id}/runs", post(start_pipeline_run))
        .route(
            "/api/projects/{project_id}/workspace",
            get(project_workspace),
        )
        .route("/api/runs/{run_id}", get(get_pipeline_run))
        .route("/api/runs/{run_id}/stop", post(stop_pipeline_run))
        .route("/api/runs/{run_id}/cancel", post(cancel_pipeline_run))
        .route("/api/runs/{run_id}/continue", post(continue_pipeline_run))
        .route("/api/runs/{run_id}/mock-worker", post(run_mock_worker))
        .route("/api/runs/{run_id}/events", get(list_pipeline_events))
        .route(
            "/api/runs/{run_id}/events/stream",
            get(stream_pipeline_events),
        )
        .route("/api/runs/{run_id}/events/sse", get(stream_pipeline_events))
        .route(
            "/api/projects/{project_id}/summary-runs",
            get(list_summary_runs).post(start_summary_run),
        )
        .route("/api/summary-runs/{run_id}", get(get_summary_run))
        .route(
            "/api/summary-runs/{run_id}/process",
            post(process_summary_run),
        )
        .route("/api/summary-runs/{run_id}/stop", post(stop_summary_run))
        .route(
            "/api/summary-runs/{run_id}/continue",
            post(continue_summary_run),
        )
        .route(
            "/api/summary-runs/{run_id}/chapters",
            get(list_summary_chapters),
        )
        .route(
            "/api/summary-runs/{run_id}/scene-candidates",
            get(list_scene_candidates),
        )
        .route(
            "/api/summary-runs/{run_id}/approved-scenes",
            get(current_approved_scene_set).post(review_scenes),
        )
        .route(
            "/api/summary-runs/{run_id}/approved-scenes/history",
            get(approved_scene_set_history),
        )
        .route("/api/rewrite/plan", post(build_rewrite_plan))
        .route("/api/rewrite/publish", post(publish_rewrite))
        .route(
            "/api/rewrite/technical-retry",
            post(retry_rewrite_technical),
        )
        .route("/api/rewrite/quality-retry", post(retry_rewrite_quality))
        .route("/api/rewrite/regenerate", post(regenerate_rewrite))
        .route("/api/rewrite/plans/{plan_id}/cancel", post(cancel_rewrite))
        .route(
            "/api/summary-runs/{run_id}/chapters/{chapter_id}/regenerate",
            post(regenerate_summary_chapter),
        )
        .route(
            "/api/summary-chapters/{task_id}/history",
            get(summary_chapter_history),
        )
        .route(
            "/api/summary-chapters/{task_id}",
            get(current_summary_chapter),
        )
        .route("/api/models", get(list_models).post(create_model))
        .route("/api/templates", get(list_templates).post(create_template))
        .route(
            "/api/global-config",
            get(get_global_config).put(save_global_config),
        )
        .route(
            "/api/project-wizard/drafts/{draft_id}",
            get(get_draft).put(save_draft).delete(delete_draft),
        )
        .route(
            "/api/wizard/drafts/{draft_id}",
            get(get_draft).put(save_draft).delete(delete_draft),
        )
        .route(
            "/api/project-wizard/drafts/{draft_id}/source",
            post(upload_wizard_source),
        )
        .route(
            "/api/wizard/drafts/{draft_id}/source",
            post(upload_wizard_source),
        )
        .route("/api/project-wizard/validate", post(validate_wizard))
        .route("/api/project-wizard/create", post(create_wizard))
        .route("/api/wizard/validate", post(validate_wizard))
        .route("/api/wizard/create", post(create_wizard))
        .route("/api/sources/{source_id}/revisions", post(ingest_source))
        .route(
            "/api/exports/{snapshot_id}/files/{filename}",
            get(download_export_file),
        )
        .route(
            "/api/remote/validate-destination",
            post(validate_remote_destination),
        )
        .route(
            "/api/sources/{source_id}/split/preview",
            post(preview_split),
        )
        .route(
            "/api/sources/{source_id}/split/confirm",
            post(confirm_split),
        )
        .layer(axum::extract::DefaultBodyLimit::max(
            DEFAULT_MAX_INPUT_BYTES,
        ))
}

pub fn router_with_storage(service: RuntimeService, storage: Arc<Storage>) -> Router {
    router(RuntimeService::with_storage(service.host(), storage))
        .layer(middleware::from_fn(native_cors_middleware))
}

/// The desktop WebView serves the UI from a Tauri origin and talks to the
/// loopback API on an ephemeral port.  Keep this CORS allowance narrow to the
/// Tauri origins used by the supported desktop runtimes; the API still binds
/// to loopback and the regular web router keeps its exact-origin middleware.
async fn native_cors_middleware(request: Request, next: Next) -> Response {
    let origin = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .filter(|value| is_native_origin(value))
        .map(str::to_owned);
    if request.method() == Method::OPTIONS {
        let mut response = StatusCode::NO_CONTENT.into_response();
        if let Some(origin) = origin.as_deref() {
            add_native_cors_headers(&mut response, origin);
        }
        return response;
    }
    let mut response = next.run(request).await;
    if let Some(origin) = origin.as_deref() {
        add_native_cors_headers(&mut response, origin);
    }
    response
}

fn is_native_origin(origin: &str) -> bool {
    matches!(
        origin,
        "tauri://localhost" | "http://tauri.localhost" | "https://tauri.localhost"
    )
}

fn add_native_cors_headers(response: &mut Response, origin: &str) {
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(origin) {
        headers.insert("access-control-allow-origin", value);
    }
    headers.insert(
        "access-control-allow-credentials",
        HeaderValue::from_static("true"),
    );
    headers.insert(
        "access-control-allow-methods",
        HeaderValue::from_static("GET,POST,PUT,DELETE,OPTIONS"),
    );
    headers.insert(
        "access-control-allow-headers",
        HeaderValue::from_static("content-type,authorization,x-csrf-token"),
    );
    headers.insert("vary", HeaderValue::from_static("Origin"));
}

pub fn secure_router_with_storage(
    service: RuntimeService,
    storage: Arc<Storage>,
    auth: WebAuth,
) -> Router {
    secure_router(RuntimeService::with_storage(service.host(), storage), auth)
}

pub fn file_auth(
    path: impl Into<std::path::PathBuf>,
    allowed_origin: impl Into<String>,
    setup_token: Option<String>,
) -> Result<WebAuth, std::io::Error> {
    WebAuth::from_file(path, allowed_origin, setup_token)
}

#[derive(Debug, Deserialize)]
struct SourceRevisionQuery {
    expected_revision: i64,
    encoding: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SplitRevisionQuery {
    source_revision: i64,
}

#[derive(Debug, Deserialize)]
struct SplitConfirmation {
    options: SplitOptions,
    preview: SplitPreview,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelCreation {
    provider: String,
    model_id: String,
    display_name: String,
    #[serde(default = "default_model_config")]
    config_json: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PipelineWorkerRequest {
    #[serde(default = "default_worker_id")]
    worker_id: String,
}

fn default_worker_id() -> String {
    "http-worker".to_owned()
}

#[derive(Debug, Deserialize)]
struct PipelineEventQuery {
    #[serde(default)]
    after_seq: i64,
    #[serde(default = "default_event_limit")]
    limit: i64,
}

fn default_event_limit() -> i64 {
    200
}

fn default_model_config() -> String {
    "{}".to_owned()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthInitializeRequest {
    password: String,
    setup_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AuthLoginRequest {
    password: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteDestinationRequest {
    url: String,
    #[serde(default)]
    allowed_hosts: Vec<String>,
    #[serde(default)]
    allow_private: bool,
}

async fn auth_status(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let status = state.auth.status(&headers);
    (
        StatusCode::OK,
        Json(json!({
            "initialized": status.initialized,
            "authenticated": status.authenticated,
            "csrfToken": status.csrf_token,
            "allowedOrigin": state.auth.allowed_origin(),
        })),
    )
}

async fn auth_initialize(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<AuthInitializeRequest>,
) -> impl IntoResponse {
    match state.auth.initialize(
        &request.password,
        request.setup_token.as_deref().or_else(|| {
            headers
                .get("x-setup-token")
                .and_then(|value| value.to_str().ok())
        }),
    ) {
        Ok(()) => (StatusCode::CREATED, Json(json!({ "initialized": true }))),
        Err(error) => auth_error_response(error),
    }
}

async fn auth_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<AuthLoginRequest>,
) -> impl IntoResponse {
    match state.auth.login(&request.password) {
        Ok(session) => {
            let mut response = Json(json!({
                "authenticated": true,
                "csrfToken": session.csrf_token,
                "expiresAt": session.expires_at,
            }))
            .into_response();
            response.headers_mut().insert(
                header::SET_COOKIE,
                HeaderValue::from_str(&WebAuth::session_cookie(&session, secure_cookie(&headers)))
                    .expect("session cookie is a valid header"),
            );
            response
        }
        Err(error) => auth_error_response(error).into_response(),
    }
}

async fn auth_session(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let status = state.auth.status(&headers);
    if !status.authenticated {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "authenticated": false, "initialized": status.initialized })),
        );
    }
    (
        StatusCode::OK,
        Json(json!({
            "authenticated": true,
            "initialized": status.initialized,
            "csrfToken": status.csrf_token,
        })),
    )
}

async fn auth_logout(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    state.auth.logout(&headers);
    let mut response = Json(json!({ "authenticated": false })).into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&WebAuth::clear_cookie(secure_cookie(&headers)))
            .expect("clear cookie is valid"),
    );
    response
}

fn secure_cookie(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(',')
                .next()
                .is_some_and(|scheme| scheme.trim() == "https")
        })
}

fn auth_error_response(error: AuthError) -> (StatusCode, Json<serde_json::Value>) {
    let status = match error {
        AuthError::WeakPassword | AuthError::SetupTokenRequired => StatusCode::BAD_REQUEST,
        AuthError::AlreadyInitialized => StatusCode::CONFLICT,
        AuthError::NotInitialized | AuthError::InvalidCredentials => StatusCode::UNAUTHORIZED,
        AuthError::PasswordHash | AuthError::Persistence(_) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, Json(json!({ "error": error.to_string() })))
}

async fn security_middleware(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_owned();
    let origin = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let same_origin = origin
        .as_deref()
        .map(|value| value == state.auth.allowed_origin())
        .unwrap_or(true);
    if !same_origin {
        return security_error(StatusCode::FORBIDDEN, "cross-origin request rejected");
    }
    if request.method() == Method::OPTIONS {
        if same_origin {
            return cors_preflight(state.auth.allowed_origin());
        }
        return security_error(StatusCode::FORBIDDEN, "cross-origin request rejected");
    }
    let public = path == "/api/health"
        || path == "/api/auth/status"
        || path == "/api/auth/initialize"
        || path == "/api/auth/session" && matches!(*request.method(), Method::POST | Method::GET);
    if !public {
        if !state.auth.is_initialized() {
            return security_error(StatusCode::UNAUTHORIZED, "account initialization required");
        }
        let Some(session) = state.auth.session(request.headers()) else {
            return security_error(StatusCode::UNAUTHORIZED, "authenticated session required");
        };
        if !matches!(*request.method(), Method::GET | Method::HEAD)
            && !request
                .headers()
                .get("x-csrf-token")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value == session.csrf_token)
        {
            return security_error(StatusCode::FORBIDDEN, "csrf token is missing or invalid");
        }
    }
    let mut response = next.run(request).await;
    add_security_headers(
        &mut response,
        same_origin.then_some(state.auth.allowed_origin()),
    );
    response
}

fn add_security_headers(response: &mut Response, allowed_origin: Option<&str>) {
    let headers = response.headers_mut();
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
    headers.insert("referrer-policy", HeaderValue::from_static("same-origin"));
    headers.insert("vary", HeaderValue::from_static("Origin"));
    if let Some(origin) = allowed_origin.and_then(|value| HeaderValue::from_str(value).ok()) {
        headers.insert("access-control-allow-origin", origin);
        headers.insert(
            "access-control-allow-credentials",
            HeaderValue::from_static("true"),
        );
    }
}

fn cors_preflight(origin: &str) -> Response {
    let mut response = StatusCode::NO_CONTENT.into_response();
    add_security_headers(&mut response, Some(origin));
    let headers = response.headers_mut();
    headers.insert(
        "access-control-allow-methods",
        HeaderValue::from_static("GET,POST,PUT,DELETE,OPTIONS"),
    );
    headers.insert(
        "access-control-allow-headers",
        HeaderValue::from_static("content-type,authorization,x-csrf-token,x-setup-token"),
    );
    response
}

fn security_error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProjectPayload {
    project: renovel_domain::Project,
    snapshot: Option<renovel_domain::ProjectSnapshot>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GlobalConfigRequest {
    expected_revision: i64,
    provider_json: String,
    credential_refs_json: String,
}

pub async fn serve(bind: SocketAddr, service: RuntimeService) -> Result<(), std::io::Error> {
    ensure_loopback(bind)?;
    let listener = tokio::net::TcpListener::bind(bind).await?;
    axum::serve(listener, router(service))
        .with_graceful_shutdown(shutdown_signal())
        .await
}

pub async fn serve_secure(
    bind: SocketAddr,
    service: RuntimeService,
    auth: WebAuth,
) -> Result<(), std::io::Error> {
    if !bind.ip().is_loopback()
        && !std::env::var("RENOVEL_ALLOW_REMOTE_BIND")
            .map(|value| value.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!("remote bind requires RENOVEL_ALLOW_REMOTE_BIND=true; got {bind}"),
        ));
    }
    let listener = tokio::net::TcpListener::bind(bind).await?;
    axum::serve(listener, secure_router(service, auth))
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

async fn build_rewrite_plan(
    State(state): State<AppState>,
    Json(request): Json<RewritePlanRequest>,
) -> impl IntoResponse {
    let Some(planner) = state.service.rewrite_plan() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({ "error": "rewrite planning is not configured" })),
        );
    };
    match planner.plan(request) {
        Ok(plan) => (StatusCode::OK, Json(json!({ "plan": plan }))),
        Err(error) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": error.to_string() })),
        ),
    }
}

async fn publish_rewrite(
    State(state): State<AppState>,
    Json(request): Json<runtime_core::RewritePublicationRequest>,
) -> impl IntoResponse {
    let Some(rewrite) = state.service.rewrite() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({ "error": "rewrite publication is not configured" })),
        );
    };
    match rewrite.publish(request) {
        Ok(result) => (StatusCode::CREATED, Json(json!({ "result": result }))),
        Err(error) => {
            let status = match error {
                runtime_core::RewriteError::Cancelled
                | runtime_core::RewriteError::LateResponse
                | runtime_core::RewriteError::DuplicateResponse
                | runtime_core::RewriteError::DuplicatePublication(_) => StatusCode::CONFLICT,
                runtime_core::RewriteError::OperationLocked(_) => StatusCode::CONFLICT,
                runtime_core::RewriteError::Storage(_) => StatusCode::INTERNAL_SERVER_ERROR,
                _ => StatusCode::BAD_REQUEST,
            };
            (status, Json(json!({ "error": error.to_string() })))
        }
    }
}

async fn retry_rewrite_quality(
    State(state): State<AppState>,
    Json(request): Json<runtime_core::RewritePublicationRequest>,
) -> impl IntoResponse {
    let Some(rewrite) = state.service.rewrite() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({ "error": "rewrite publication is not configured" })),
        );
    };
    match rewrite.publish_quality_retry(request) {
        Ok(result) => (StatusCode::CREATED, Json(json!({ "result": result }))),
        Err(error) => {
            let status = match error {
                runtime_core::RewriteError::Cancelled
                | runtime_core::RewriteError::LateResponse
                | runtime_core::RewriteError::DuplicateResponse
                | runtime_core::RewriteError::DuplicatePublication(_)
                | runtime_core::RewriteError::QualityRepairLimit => StatusCode::CONFLICT,
                runtime_core::RewriteError::OperationLocked(_) => StatusCode::CONFLICT,
                runtime_core::RewriteError::Storage(_) => StatusCode::INTERNAL_SERVER_ERROR,
                _ => StatusCode::BAD_REQUEST,
            };
            (status, Json(json!({ "error": error.to_string() })))
        }
    }
}

async fn retry_rewrite_technical(
    State(state): State<AppState>,
    Json(request): Json<runtime_core::RewritePublicationRequest>,
) -> impl IntoResponse {
    let Some(rewrite) = state.service.rewrite() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({ "error": "rewrite publication is not configured" })),
        );
    };
    match rewrite.publish_technical_retry(request) {
        Ok(result) => (StatusCode::CREATED, Json(json!({ "result": result }))),
        Err(error) => {
            let status = match error {
                runtime_core::RewriteError::Cancelled
                | runtime_core::RewriteError::LateResponse
                | runtime_core::RewriteError::DuplicateResponse
                | runtime_core::RewriteError::DuplicatePublication(_) => StatusCode::CONFLICT,
                runtime_core::RewriteError::OperationLocked(_) => StatusCode::CONFLICT,
                runtime_core::RewriteError::Storage(_) => StatusCode::INTERNAL_SERVER_ERROR,
                _ => StatusCode::BAD_REQUEST,
            };
            (status, Json(json!({ "error": error.to_string() })))
        }
    }
}

async fn regenerate_rewrite(
    State(state): State<AppState>,
    Json(request): Json<runtime_core::RewritePublicationRequest>,
) -> impl IntoResponse {
    let Some(rewrite) = state.service.rewrite() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({ "error": "rewrite publication is not configured" })),
        );
    };
    match rewrite.publish_regeneration(request) {
        Ok(result) => (StatusCode::CREATED, Json(json!({ "result": result }))),
        Err(error) => {
            let status = match error {
                runtime_core::RewriteError::Cancelled
                | runtime_core::RewriteError::LateResponse
                | runtime_core::RewriteError::DuplicateResponse
                | runtime_core::RewriteError::DuplicatePublication(_) => StatusCode::CONFLICT,
                runtime_core::RewriteError::OperationLocked(_) => StatusCode::CONFLICT,
                runtime_core::RewriteError::Storage(_) => StatusCode::INTERNAL_SERVER_ERROR,
                _ => StatusCode::BAD_REQUEST,
            };
            (status, Json(json!({ "error": error.to_string() })))
        }
    }
}

async fn cancel_rewrite(
    State(state): State<AppState>,
    Path(plan_id): Path<String>,
) -> impl IntoResponse {
    let Some(rewrite) = state.service.rewrite() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({ "error": "rewrite publication is not configured" })),
        );
    };
    match rewrite.cancel_plan(&plan_id) {
        Ok(()) => (StatusCode::OK, Json(json!({ "cancelled": true }))),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": error.to_string() })),
        ),
    }
}

async fn list_projects(State(state): State<AppState>) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "project storage is not configured"})),
        );
    };
    match wizard.storage().list_projects() {
        Ok(projects) => (StatusCode::OK, Json(json!({"projects": projects}))),
        Err(error) => storage_error_response(error),
    }
}

async fn get_project(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "project storage is not configured"})),
        );
    };
    match wizard.storage().get_project(project_id) {
        Ok(project) => {
            let snapshot = wizard.storage().get_project_snapshot(project_id).ok();
            (
                StatusCode::OK,
                Json(json!(ProjectPayload { project, snapshot })),
            )
        }
        Err(error) => storage_error_response(error),
    }
}

async fn get_project_settings(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(settings) = state.service.settings() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "project settings are not configured"})),
        );
    };
    match settings.get(project_id) {
        Ok(value) => (StatusCode::OK, Json(json!({"settings": value}))),
        Err(error) => settings_error_response(error),
    }
}

async fn preview_export(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(mut request): Json<runtime_core::ExportRequest>,
) -> impl IntoResponse {
    let Some(export) = state.service.export() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "export storage is not configured"})),
        );
    };
    if request.project_id != project_id {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "export project does not match route"})),
        );
    }
    // A web server never writes to a server-side path on behalf of the
    // browser.  Directory selection belongs to the client File System Access
    // API; unsupported browsers receive a normal download instead.
    request.destination = runtime_core::ExportDestination::BrowserDownload;
    match export.preview(&request) {
        Ok(preview) => (StatusCode::OK, Json(json!({"preview": preview}))),
        Err(error) => export_error_response(error),
    }
}

async fn create_export(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(mut request): Json<runtime_core::ExportRequest>,
) -> impl IntoResponse {
    let Some(export) = state.service.export() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "export storage is not configured"})),
        );
    };
    if request.project_id != project_id {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "export project does not match route"})),
        );
    }
    request.destination = runtime_core::ExportDestination::BrowserDownload;
    match export.export(&request) {
        Ok(result) => (StatusCode::CREATED, Json(json!({"result": result}))),
        Err(error) => export_error_response(error),
    }
}

async fn get_export_snapshot(
    State(state): State<AppState>,
    Path(snapshot_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(export) = state.service.export() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "export storage is not configured"})),
        );
    };
    match export.get_snapshot(snapshot_id) {
        Ok(snapshot) => (StatusCode::OK, Json(json!({"snapshot": snapshot}))),
        Err(error) => export_error_response(error),
    }
}

async fn preview_project_settings_impact(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(payload): Json<runtime_core::ProjectSettingsPayload>,
) -> impl IntoResponse {
    let Some(settings) = state.service.settings() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "project settings are not configured"})),
        );
    };
    match settings.preview(project_id, &payload) {
        Ok(value) => (StatusCode::OK, Json(json!({"preview": value}))),
        Err(error) => settings_error_response(error),
    }
}

async fn save_project_settings(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(payload): Json<runtime_core::ProjectSettingsPayload>,
) -> impl IntoResponse {
    let Some(settings) = state.service.settings() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "project settings are not configured"})),
        );
    };
    match settings.save(project_id, &payload) {
        Ok(value) => (StatusCode::OK, Json(json!({"settings": value}))),
        Err(error) => settings_error_response(error),
    }
}

async fn list_project_settings_revisions(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(settings) = state.service.settings() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "project settings are not configured"})),
        );
    };
    match settings.revisions(project_id) {
        Ok(values) => (StatusCode::OK, Json(json!({"revisions": values}))),
        Err(error) => settings_error_response(error),
    }
}

async fn list_project_setting_invalidations(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(settings) = state.service.settings() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "project settings are not configured"})),
        );
    };
    match settings.invalidations(project_id) {
        Ok(values) => (StatusCode::OK, Json(json!({"invalidations": values}))),
        Err(error) => settings_error_response(error),
    }
}

async fn get_global_config(State(state): State<AppState>) -> impl IntoResponse {
    let Some(settings) = state.service.settings() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "global config is not configured"})),
        );
    };
    match settings.global() {
        Ok(value) => (StatusCode::OK, Json(json!({"config": value}))),
        Err(error) => settings_error_response(error),
    }
}

async fn save_global_config(
    State(state): State<AppState>,
    Json(payload): Json<GlobalConfigRequest>,
) -> impl IntoResponse {
    let Some(settings) = state.service.settings() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "global config is not configured"})),
        );
    };
    match settings.save_global(
        payload.expected_revision,
        &payload.provider_json,
        &payload.credential_refs_json,
    ) {
        Ok(value) => (StatusCode::OK, Json(json!({"config": value}))),
        Err(error) => settings_error_response(error),
    }
}

async fn start_pipeline_run(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(request): Json<PipelineRunRequest>,
) -> impl IntoResponse {
    let Some(pipeline) = state.service.pipeline() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "pipeline storage is not configured"})),
        );
    };
    match pipeline.start_mock_run_and_spawn_worker(project_id, request) {
        Ok(run) => (StatusCode::CREATED, Json(json!({"run": run}))),
        Err(error) => pipeline_error_response(error),
    }
}

async fn get_pipeline_run(
    State(state): State<AppState>,
    Path(run_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(pipeline) = state.service.pipeline() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "pipeline storage is not configured"})),
        );
    };
    match pipeline.storage().get_pipeline_run(run_id) {
        Ok(run) => (StatusCode::OK, Json(json!({"run": run}))),
        Err(error) => pipeline_error_response(error.into()),
    }
}

async fn stop_pipeline_run(
    State(state): State<AppState>,
    Path(run_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(pipeline) = state.service.pipeline() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "pipeline storage is not configured"})),
        );
    };
    match pipeline.stop(run_id) {
        Ok(run) => (StatusCode::OK, Json(json!({"run": run}))),
        Err(error) => pipeline_error_response(error),
    }
}

async fn cancel_pipeline_run(
    State(state): State<AppState>,
    Path(run_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(pipeline) = state.service.pipeline() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "pipeline storage is not configured"})),
        );
    };
    match pipeline.cancel(run_id) {
        Ok(run) => (StatusCode::OK, Json(json!({"run": run}))),
        Err(error) => pipeline_error_response(error),
    }
}

async fn continue_pipeline_run(
    State(state): State<AppState>,
    Path(run_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(pipeline) = state.service.pipeline() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "pipeline storage is not configured"})),
        );
    };
    match pipeline.continue_run(run_id) {
        Ok(run) => (StatusCode::OK, Json(json!({"run": run}))),
        Err(error) => pipeline_error_response(error),
    }
}

async fn run_mock_worker(
    State(state): State<AppState>,
    Path(run_id): Path<EntityId>,
    Json(request): Json<PipelineWorkerRequest>,
) -> impl IntoResponse {
    let Some(pipeline) = state.service.pipeline() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "pipeline storage is not configured"})),
        );
    };
    match pipeline.run_mock_worker(run_id, &request.worker_id) {
        Ok(summary) => (StatusCode::OK, Json(json!({"summary": summary}))),
        Err(error) => pipeline_error_response(error),
    }
}

async fn list_pipeline_events(
    State(state): State<AppState>,
    Path(run_id): Path<EntityId>,
    Query(query): Query<PipelineEventQuery>,
) -> impl IntoResponse {
    let Some(pipeline) = state.service.pipeline() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "pipeline storage is not configured"})),
        );
    };
    match pipeline
        .storage()
        .list_pipeline_events(run_id, query.after_seq, query.limit)
    {
        Ok(events) => (StatusCode::OK, Json(json!({"events": events}))),
        Err(error) => pipeline_error_response(error.into()),
    }
}

async fn stream_pipeline_events(
    State(state): State<AppState>,
    Path(run_id): Path<EntityId>,
    Query(query): Query<PipelineEventQuery>,
) -> Response {
    let Some(pipeline) = state.service.pipeline() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "pipeline storage is not configured"})),
        )
            .into_response();
    };
    if let Err(error) = pipeline.storage().get_pipeline_run(run_id) {
        return pipeline_error_response(error.into()).into_response();
    }
    let storage = Arc::clone(pipeline.storage());
    let (sender, receiver) = tokio::sync::mpsc::channel(32);
    let mut sequence = query.after_seq.max(0);
    tokio::spawn(async move {
        for _ in 0..480 {
            let events = match storage.list_pipeline_events(run_id, sequence, query.limit) {
                Ok(events) => events,
                Err(_) => break,
            };
            for event in events {
                sequence = event.sequence;
                let payload = serde_json::from_str::<serde_json::Value>(&event.payload_json)
                    .unwrap_or_else(|_| json!({"raw": event.payload_json}));
                let data = json!({
                    "runId": event.run_id,
                    "sequence": event.sequence,
                    "eventType": event.event_type,
                    "payload": payload,
                    "createdAt": event.created_at,
                });
                if sender
                    .send(Ok::<Event, Infallible>(
                        Event::default()
                            .id(event.sequence.to_string())
                            .event(event.event_type)
                            .data(data.to_string()),
                    ))
                    .await
                    .is_err()
                {
                    return;
                }
            }
            let terminal = storage
                .get_pipeline_run(run_id)
                .map(|run| {
                    matches!(
                        run.status.as_str(),
                        "completed" | "completed_with_issues" | "cancelled"
                    )
                })
                .unwrap_or(true);
            if terminal {
                let _ = sender
                    .send(Ok(Event::default().event("close").data("{}")))
                    .await;
                return;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    });
    Sse::new(ReceiverStream::new(receiver))
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
        .into_response()
}

async fn download_export_file(
    State(state): State<AppState>,
    Path((snapshot_id, filename)): Path<(EntityId, String)>,
) -> Response {
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename == "."
        || filename == ".."
    {
        return security_error(StatusCode::BAD_REQUEST, "invalid export filename");
    }
    let Some(export) = state.service.export() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "export storage is not configured"})),
        )
            .into_response();
    };
    let snapshot = match export.get_snapshot(snapshot_id) {
        Ok(snapshot) => snapshot,
        Err(error) => return export_error_response(error).into_response(),
    };
    let extension = filename.rsplit_once('.').map(|(_, extension)| extension);
    let request = runtime_core::ExportRequest {
        project_id: snapshot.project_id,
        source_id: snapshot.source_id,
        source_revision: snapshot.source_revision,
        split_revision: snapshot.split_revision,
        mode: if snapshot.mode == "selected" {
            runtime_core::ExportMode::Selected
        } else {
            runtime_core::ExportMode::FullWithOriginalFallback
        },
        chapter_ids: snapshot.selected_chapter_ids.clone(),
        include_short_candidates: snapshot.include_short_candidates,
        merged_txt: extension == Some("txt"),
        chapters_zip: extension == Some("zip"),
        summary_markdown: extension == Some("md"),
        summary_json: extension == Some("json"),
        filename_stem: "renovel-export".to_owned(),
        destination: runtime_core::ExportDestination::BrowserDownload,
        conflict_policy: runtime_core::ExportConflictPolicy::Fail,
    };
    let result = match export.export_snapshot(snapshot_id, &request) {
        Ok(result) => result,
        Err(error) => return export_error_response(error).into_response(),
    };
    let Some(artifact) = result
        .artifacts
        .into_iter()
        .find(|artifact| artifact.filename == filename)
    else {
        return security_error(StatusCode::NOT_FOUND, "export file was not found");
    };
    let mut response = artifact.content.unwrap_or_default().into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!("attachment; filename=\"{}\"", filename))
            .expect("validated export filename is a valid header"),
    );
    response
}

async fn validate_remote_destination(
    State(state): State<AppState>,
    Json(request): Json<RemoteDestinationRequest>,
) -> Response {
    // The request's host list/private flag are intentionally ignored.  They
    // are configuration owned by the server administrator, never browser
    // input, so a normal page cannot widen the SSRF boundary.
    let _requested_configuration = (request.allowed_hosts, request.allow_private);
    match state.destination_policy.validate(&request.url).await {
        Ok(destination) => (
            StatusCode::OK,
            Json(json!({
                "url": destination.url.as_str(),
                "addresses": destination.addresses,
                "privateAllowed": state.destination_policy.allows_private(),
            })),
        )
            .into_response(),
        Err(error) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": error.to_string() })),
        )
            .into_response(),
    }
}

async fn start_summary_run(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(request): Json<SummaryRunRequest>,
) -> impl IntoResponse {
    let Some(summary) = state.service.summary() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "summary storage is not configured"})),
        );
    };
    match summary.start(project_id, request) {
        Ok(run) => (StatusCode::CREATED, Json(json!({"run": run}))),
        Err(error) => summary_error_response(error),
    }
}

async fn list_summary_runs(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(summary) = state.service.summary() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "summary storage is not configured"})),
        );
    };
    match summary.storage().list_summary_runs(project_id) {
        Ok(runs) => (StatusCode::OK, Json(json!({"runs": runs}))),
        Err(error) => summary_error_response(error.into()),
    }
}

async fn get_summary_run(
    State(state): State<AppState>,
    Path(run_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(summary) = state.service.summary() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "summary storage is not configured"})),
        );
    };
    match summary.check(run_id) {
        Ok(result) => (StatusCode::OK, Json(json!(result))),
        Err(error) => summary_error_response(error),
    }
}

async fn process_summary_run(
    State(state): State<AppState>,
    Path(run_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(summary) = state.service.summary() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "summary storage is not configured"})),
        );
    };
    match summary.run(run_id) {
        Ok(result) => (StatusCode::OK, Json(json!(result))),
        Err(error) => summary_error_response(error),
    }
}

async fn stop_summary_run(
    State(state): State<AppState>,
    Path(run_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(summary) = state.service.summary() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "summary storage is not configured"})),
        );
    };
    match summary.stop(run_id) {
        Ok(run) => (StatusCode::OK, Json(json!({"run": run}))),
        Err(error) => summary_error_response(error),
    }
}

async fn continue_summary_run(
    State(state): State<AppState>,
    Path(run_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(summary) = state.service.summary() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "summary storage is not configured"})),
        );
    };
    match summary.continue_run(run_id) {
        Ok(run) => (StatusCode::OK, Json(json!({"run": run}))),
        Err(error) => summary_error_response(error),
    }
}

async fn list_summary_chapters(
    State(state): State<AppState>,
    Path(run_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(summary) = state.service.summary() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "summary storage is not configured"})),
        );
    };
    match summary.storage().list_summary_chapters(run_id) {
        Ok(chapters) => (StatusCode::OK, Json(json!({"chapters": chapters}))),
        Err(error) => summary_error_response(error.into()),
    }
}

async fn list_scene_candidates(
    State(state): State<AppState>,
    Path(run_id): Path<EntityId>,
    Query(query): Query<SceneReviewQuery>,
) -> impl IntoResponse {
    let Some(review) = state.service.scene_review() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "scene review storage is not configured"})),
        );
    };
    match review.candidates(run_id, query) {
        Ok(candidates) => (StatusCode::OK, Json(json!({"candidates": candidates}))),
        Err(error) => scene_review_error_response(error),
    }
}

async fn review_scenes(
    State(state): State<AppState>,
    Path(run_id): Path<EntityId>,
    Json(request): Json<SceneReviewRequest>,
) -> impl IntoResponse {
    let Some(review) = state.service.scene_review() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "scene review storage is not configured"})),
        );
    };
    match review.review(run_id, request) {
        Ok(set) => (StatusCode::CREATED, Json(json!({"set": set}))),
        Err(error) => scene_review_error_response(error),
    }
}

async fn current_approved_scene_set(
    State(state): State<AppState>,
    Path(run_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(review) = state.service.scene_review() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "scene review storage is not configured"})),
        );
    };
    match review.current_set(run_id) {
        Ok(Some(set)) => (StatusCode::OK, Json(json!({"set": set}))),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "approved scene set not found"})),
        ),
        Err(error) => scene_review_error_response(error),
    }
}

async fn approved_scene_set_history(
    State(state): State<AppState>,
    Path(run_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(review) = state.service.scene_review() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "scene review storage is not configured"})),
        );
    };
    match review.history(run_id) {
        Ok(sets) => (StatusCode::OK, Json(json!({"sets": sets}))),
        Err(error) => scene_review_error_response(error),
    }
}

async fn regenerate_summary_chapter(
    State(state): State<AppState>,
    Path((run_id, chapter_id)): Path<(EntityId, String)>,
) -> impl IntoResponse {
    let Some(summary) = state.service.summary() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "summary storage is not configured"})),
        );
    };
    match summary.regenerate_chapter(run_id, &chapter_id) {
        Ok(chapter) => (StatusCode::OK, Json(json!({"chapter": chapter}))),
        Err(error) => summary_error_response(error),
    }
}

async fn summary_chapter_history(
    State(state): State<AppState>,
    Path(task_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(summary) = state.service.summary() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "summary storage is not configured"})),
        );
    };
    match summary.history(task_id) {
        Ok(revisions) => (StatusCode::OK, Json(json!({"revisions": revisions}))),
        Err(error) => summary_error_response(error),
    }
}

async fn current_summary_chapter(
    State(state): State<AppState>,
    Path(task_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(summary) = state.service.summary() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "summary storage is not configured"})),
        );
    };
    match summary.storage().current_summary_revision(task_id) {
        Ok(Some(revision)) => (StatusCode::OK, Json(json!({"revision": revision}))),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "summary revision not found"})),
        ),
        Err(error) => summary_error_response(error.into()),
    }
}

async fn project_workspace(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "project storage is not configured"})),
        );
    };
    let storage = wizard.storage();
    match storage.get_project(project_id) {
        Ok(project) => match storage.get_project_snapshot(project_id) {
            Ok(snapshot) => {
                let source = match storage.get_source(snapshot.source_id) {
                    Ok(source) => source,
                    Err(error) => return storage_error_response(error),
                };
                let source_revision = match storage
                    .get_source_revision(snapshot.source_id, snapshot.source_revision)
                {
                    Ok(revision) => revision,
                    Err(error) => return storage_error_response(error),
                };
                let split_revision =
                    match storage.get_split_revision(snapshot.source_id, snapshot.split_revision) {
                        Ok(revision) => revision,
                        Err(error) => return storage_error_response(error),
                    };
                let split_bytes = match storage
                    .read_split_revision(snapshot.source_id, snapshot.split_revision)
                {
                    Ok(bytes) => bytes,
                    Err(error) => return storage_error_response(error),
                };
                let split: SplitDocument = match serde_json::from_slice(&split_bytes) {
                    Ok(split) => split,
                    Err(error) => {
                        return (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(json!({"error": format!("split revision is invalid: {error}")})),
                        );
                    }
                };
                let summary_runs = storage.list_summary_runs(project_id).unwrap_or_default();
                let summary_run = summary_runs.last().cloned();
                let summary_chapters = summary_run
                    .as_ref()
                    .and_then(|run| storage.list_summary_chapters(run.id).ok())
                    .unwrap_or_default();
                let approved_scene_set = summary_run
                    .as_ref()
                    .and_then(|run| storage.current_approved_scene_set(run.id).ok().flatten());
                let chapters = split
                    .nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, node)| node.kind == DocumentNodeKind::Chapter)
                    .map(|(index, node)| {
                        let chapter_id = format!(
                            "chapter-{}",
                            node.chapter_index.unwrap_or(index)
                        );
                        let current = storage
                            .current_rewrite_revision(
                                snapshot.source_id,
                                snapshot.source_revision,
                                &chapter_id,
                            )
                            .ok()
                            .flatten();
                        let history = storage
                            .list_rewrite_revisions(
                                snapshot.source_id,
                                snapshot.source_revision,
                                &chapter_id,
                            )
                            .unwrap_or_default();
                        let revisions = history
                            .iter()
                            .map(|revision| {
                                json!({
                                    "id": revision.id,
                                    "sourceRevision": revision.source_revision,
                                    "splitRevision": revision.split_revision,
                                    "chapterId": revision.chapter_id,
                                    "sourceHash": revision.source_hash,
                                    "resultHash": revision.result_hash,
                                    "status": revision.status,
                                    "qualityStatus": revision.quality_status,
                                    "createdAt": revision.created_at,
                                    "text": storage.read_rewrite_revision_text(revision.id).unwrap_or_default(),
                                })
                            })
                            .collect::<Vec<_>>();
                        let current_json = current.as_ref().map(|revision| {
                            json!({
                                "id": revision.id,
                                "sourceRevision": revision.source_revision,
                                "splitRevision": revision.split_revision,
                                "chapterId": revision.chapter_id,
                                "sourceHash": revision.source_hash,
                                "resultHash": revision.result_hash,
                                "status": revision.status,
                                "qualityStatus": revision.quality_status,
                                "createdAt": revision.created_at,
                                "text": storage.read_rewrite_revision_text(revision.id).unwrap_or_default(),
                            })
                        });
                        json!({
                            "id": chapter_id,
                            "order": node.chapter_index.unwrap_or(index),
                            "title": node.title,
                            "kind": node.kind,
                            "text": node.text,
                            "byteStart": node.byte_start,
                            "byteEnd": node.byte_end,
                            "sourceHash": sha256_hex(node.text.as_bytes()),
                            "currentRewrite": current_json,
                            "rewriteHistory": revisions,
                            "summary": summary_chapters.iter().find(|chapter| chapter.chapter_id == format!("chapter-{}", node.chapter_index.unwrap_or(index))),
                        })
                    })
                    .collect::<Vec<_>>();
                (
                    StatusCode::OK,
                    Json(json!({
                        "project": project,
                        "snapshot": snapshot,
                        "source": {
                            "id": source.id,
                            "revision": source_revision.revision,
                            "hash": source_revision.working_blob_hash,
                            "byteLen": source_revision.working_byte_len,
                            "encoding": source_revision.encoding,
                        },
                        "split": {
                            "revision": split_revision.revision,
                            "inputHash": split_revision.input_hash,
                            "nodeCount": split_revision.node_count,
                            "chapterCount": split_revision.chapter_count,
                        },
                        "summaryRun": summary_run,
                        "summaryChapters": summary_chapters,
                        "approvedSceneSet": approved_scene_set,
                        "chapters": chapters,
                        "workspace": {"stage": "summary", "reopenable": true},
                    })),
                )
            }
            Err(error) => storage_error_response(error),
        },
        Err(error) => storage_error_response(error),
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

async fn list_models(State(state): State<AppState>) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "model storage is not configured"})),
        );
    };
    match wizard.storage().list_models() {
        Ok(models) => (StatusCode::OK, Json(json!({"models": models}))),
        Err(error) => storage_error_response(error),
    }
}

async fn create_model(
    State(state): State<AppState>,
    Json(input): Json<ModelCreation>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "model storage is not configured"})),
        );
    };
    if input.provider.trim().is_empty()
        || input.model_id.trim().is_empty()
        || input.display_name.trim().is_empty()
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "provider, modelId, and displayName are required"})),
        );
    }
    match wizard.storage().create_model(
        input.provider.trim(),
        input.model_id.trim(),
        input.display_name.trim(),
        &input.config_json,
    ) {
        Ok(model) => (StatusCode::CREATED, Json(json!({"model": model}))),
        Err(error) => storage_error_response(error),
    }
}

async fn list_templates(State(state): State<AppState>) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "template storage is not configured"})),
        );
    };
    match wizard.storage().list_templates(false) {
        Ok(templates) => (StatusCode::OK, Json(json!({"templates": templates}))),
        Err(error) => storage_error_response(error),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TemplateCreation {
    name: String,
    content: String,
}

async fn create_template(
    State(state): State<AppState>,
    Json(input): Json<TemplateCreation>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "template storage is not configured"})),
        );
    };
    if input.name.trim().is_empty() || input.content.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "name and content are required"})),
        );
    }
    match wizard.storage().create_template_with_revision(
        input.name.trim(),
        None,
        input.content.as_bytes(),
    ) {
        Ok((template, revision)) => (
            StatusCode::CREATED,
            Json(json!({"template": template, "revision": revision})),
        ),
        Err(error) => storage_error_response(error),
    }
}

async fn get_draft(
    State(state): State<AppState>,
    Path(draft_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "wizard storage is not configured"})),
        );
    };
    match wizard.get_draft(draft_id) {
        Ok(Some(draft)) => (StatusCode::OK, Json(json!({"draft": draft}))),
        Ok(None) => (
            StatusCode::OK,
            Json(json!({"draft": runtime_core::ProjectWizardService::default_draft(draft_id)})),
        ),
        Err(error) => wizard_error_response(error),
    }
}

async fn save_draft(
    State(state): State<AppState>,
    Path(draft_id): Path<EntityId>,
    Json(mut draft): Json<ProjectWizardDraft>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "wizard storage is not configured"})),
        );
    };
    draft.id = draft_id;
    match wizard.save_draft(draft) {
        Ok(saved) => (StatusCode::OK, Json(json!({"draft": saved}))),
        Err(error) => wizard_error_response(error),
    }
}

async fn delete_draft(
    State(state): State<AppState>,
    Path(draft_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "wizard storage is not configured"})),
        );
    };
    match wizard.delete_draft(draft_id) {
        Ok(()) => (StatusCode::NO_CONTENT, Json(json!({}))),
        Err(error) => wizard_error_response(error),
    }
}

async fn upload_wizard_source(
    State(state): State<AppState>,
    Path(draft_id): Path<EntityId>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "wizard storage is not configured"})),
        );
    };
    let Ok(source) = wizard.storage().ensure_wizard_source(draft_id) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"error": "draft source could not be prepared"})),
        );
    };
    let Some(ingestion) = state.service.source_ingestion() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "source ingestion is not configured"})),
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
                Json(json!({"error": error.to_string()})),
            );
        }
    };
    match ingestion.ingest(
        source.id,
        source.current_revision,
        input,
        None,
        &CancellationToken::new(),
    ) {
        Ok(result) => (StatusCode::CREATED, Json(json!(result))),
        Err(error) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"error": error.to_string()})),
        ),
    }
}

async fn validate_wizard(
    State(state): State<AppState>,
    Json(draft): Json<ProjectWizardDraft>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "wizard storage is not configured"})),
        );
    };
    match wizard.validate(&draft) {
        Ok(validation) => (StatusCode::OK, Json(json!(validation))),
        Err(error) => wizard_error_response(error),
    }
}

async fn create_wizard(
    State(state): State<AppState>,
    Json(draft): Json<ProjectWizardDraft>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "wizard storage is not configured"})),
        );
    };
    match wizard.create(&draft) {
        Ok(created) => (StatusCode::CREATED, Json(json!(created))),
        Err(error) => wizard_error_response(error),
    }
}

fn storage_error_response(
    error: renovel_storage::StorageError,
) -> (StatusCode, Json<serde_json::Value>) {
    let status = match error {
        renovel_storage::StorageError::NotFound { .. } => StatusCode::NOT_FOUND,
        renovel_storage::StorageError::CasConflict { .. } => StatusCode::CONFLICT,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    };
    (status, Json(json!({"error": error.to_string()})))
}

fn settings_error_response(
    error: runtime_core::SettingsError,
) -> (StatusCode, Json<serde_json::Value>) {
    let status = match &error {
        runtime_core::SettingsError::Storage(
            renovel_storage::StorageError::ProjectOperationLocked { .. }
            | renovel_storage::StorageError::ProjectRunLocked { .. }
            | renovel_storage::StorageError::GlobalConfigLocked { .. }
            | renovel_storage::StorageError::CasConflict { .. },
        ) => StatusCode::CONFLICT,
        runtime_core::SettingsError::Storage(renovel_storage::StorageError::NotFound {
            ..
        }) => StatusCode::NOT_FOUND,
        runtime_core::SettingsError::InvalidJson { .. }
        | runtime_core::SettingsError::RawCredential => StatusCode::BAD_REQUEST,
        runtime_core::SettingsError::Storage(_) => StatusCode::UNPROCESSABLE_ENTITY,
    };
    (status, Json(json!({"error": error.to_string()})))
}

fn export_error_response(
    error: runtime_core::ExportError,
) -> (StatusCode, Json<serde_json::Value>) {
    let status = match &error {
        runtime_core::ExportError::StaleSelection(_)
        | runtime_core::ExportError::NameCollision(_)
        | runtime_core::ExportError::DirectoryCancelled => StatusCode::CONFLICT,
        runtime_core::ExportError::UnsafeDestination(_)
        | runtime_core::ExportError::InvalidRequest(_)
        | runtime_core::ExportError::InvalidSplit(_) => StatusCode::BAD_REQUEST,
        runtime_core::ExportError::DestinationPermission(_)
        | runtime_core::ExportError::DiskFull(_)
        | runtime_core::ExportError::Write(_) => StatusCode::UNPROCESSABLE_ENTITY,
        runtime_core::ExportError::NoChapters => StatusCode::UNPROCESSABLE_ENTITY,
        runtime_core::ExportError::Serialization(_) => StatusCode::INTERNAL_SERVER_ERROR,
        runtime_core::ExportError::Storage(renovel_storage::StorageError::NotFound { .. }) => {
            StatusCode::NOT_FOUND
        }
        runtime_core::ExportError::Storage(renovel_storage::StorageError::CasConflict {
            ..
        }) => StatusCode::CONFLICT,
        runtime_core::ExportError::Storage(_) => StatusCode::UNPROCESSABLE_ENTITY,
    };
    (status, Json(json!({"error": error.to_string()})))
}

fn source_error_response(
    error: runtime_core::SourceIngestionError,
) -> (StatusCode, Json<serde_json::Value>) {
    let status = match &error {
        runtime_core::SourceIngestionError::Storage(
            renovel_storage::StorageError::ProjectRunLocked { .. }
            | renovel_storage::StorageError::ProjectOperationLocked { .. },
        ) => StatusCode::CONFLICT,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    };
    (status, Json(json!({"error": error.to_string()})))
}

fn split_error_response(
    error: runtime_core::SplitServiceError,
) -> (StatusCode, Json<serde_json::Value>) {
    let status = match &error {
        runtime_core::SplitServiceError::Storage(
            renovel_storage::StorageError::ProjectRunLocked { .. }
            | renovel_storage::StorageError::ProjectOperationLocked { .. },
        ) => StatusCode::CONFLICT,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    };
    (status, Json(json!({"error": error.to_string()})))
}

fn pipeline_error_response(
    error: runtime_core::PipelineError,
) -> (StatusCode, Json<serde_json::Value>) {
    let status = match &error {
        runtime_core::PipelineError::Storage(
            renovel_storage::StorageError::ProjectRunLocked { .. }
            | renovel_storage::StorageError::InvalidRunState { .. }
            | renovel_storage::StorageError::LeaseFenced
            | renovel_storage::StorageError::LeaseExpired,
        ) => StatusCode::CONFLICT,
        runtime_core::PipelineError::Storage(renovel_storage::StorageError::NotFound {
            ..
        }) => StatusCode::NOT_FOUND,
        runtime_core::PipelineError::InvalidTask(_)
        | runtime_core::PipelineError::InvalidPayload(_)
        | runtime_core::PipelineError::Storage(
            renovel_storage::StorageError::InvalidPipelineConfig(_),
        ) => StatusCode::BAD_REQUEST,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    };
    (status, Json(json!({"error": error.to_string()})))
}

fn summary_error_response(
    error: runtime_core::SummaryError,
) -> (StatusCode, Json<serde_json::Value>) {
    let status = match &error {
        runtime_core::SummaryError::Storage(renovel_storage::StorageError::NotFound { .. })
        | runtime_core::SummaryError::ChapterNotFound(_)
        | runtime_core::SummaryError::SourceChanged => StatusCode::NOT_FOUND,
        runtime_core::SummaryError::Stopped => StatusCode::CONFLICT,
        runtime_core::SummaryError::Storage(
            renovel_storage::StorageError::ProjectOperationLocked { .. }
            | renovel_storage::StorageError::ProjectRunLocked { .. },
        ) => StatusCode::CONFLICT,
        runtime_core::SummaryError::InvalidOptions(_)
        | runtime_core::SummaryError::NoChapters(_)
        | runtime_core::SummaryError::Output { .. } => StatusCode::BAD_REQUEST,
        runtime_core::SummaryError::Model(_) => StatusCode::UNPROCESSABLE_ENTITY,
        runtime_core::SummaryError::Storage(_) => StatusCode::UNPROCESSABLE_ENTITY,
    };
    (status, Json(json!({"error": error.to_string()})))
}

fn scene_review_error_response(
    error: runtime_core::SceneReviewError,
) -> (StatusCode, Json<serde_json::Value>) {
    let status = match &error {
        runtime_core::SceneReviewError::Storage(renovel_storage::StorageError::NotFound {
            ..
        })
        | runtime_core::SceneReviewError::CandidateNotFound(_)
        | runtime_core::SceneReviewError::SourceChanged => StatusCode::NOT_FOUND,
        runtime_core::SceneReviewError::ReviewRequired(_)
        | runtime_core::SceneReviewError::UnconfirmedScenes(_)
        | runtime_core::SceneReviewError::InvalidRange(_)
        | runtime_core::SceneReviewError::InvalidCategory(_)
        | runtime_core::SceneReviewError::InvalidDecision(_)
        | runtime_core::SceneReviewError::InvalidEvidence(_)
        | runtime_core::SceneReviewError::EmptySelection => StatusCode::BAD_REQUEST,
        runtime_core::SceneReviewError::Storage(
            renovel_storage::StorageError::ProjectOperationLocked { .. }
            | renovel_storage::StorageError::ProjectRunLocked { .. },
        ) => StatusCode::CONFLICT,
        runtime_core::SceneReviewError::Storage(_) => StatusCode::UNPROCESSABLE_ENTITY,
    };
    (status, Json(json!({"error": error.to_string()})))
}

fn wizard_error_response(
    error: runtime_core::ProjectWizardError,
) -> (StatusCode, Json<serde_json::Value>) {
    match error {
        runtime_core::ProjectWizardError::Storage(error) => storage_error_response(error),
        runtime_core::ProjectWizardError::Validation(message) => {
            (StatusCode::BAD_REQUEST, Json(json!({"error": message})))
        }
    }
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
        Err(error) => source_error_response(error),
    }
}

async fn preview_split(
    State(state): State<AppState>,
    Path(source_id): Path<EntityId>,
    Query(query): Query<SplitRevisionQuery>,
    Json(options): Json<SplitOptions>,
) -> impl IntoResponse {
    let Some(service) = state.service.splitter() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(serde_json::json!({"error": "split storage is not configured"})),
        );
    };
    let service = service.clone();
    let cancellation = CancellationToken::new();
    let result = tokio::task::spawn_blocking(move || {
        service.preview(source_id, query.source_revision, options, &cancellation)
    })
    .await;
    match result {
        Ok(Ok(preview)) => (StatusCode::OK, Json(serde_json::json!(preview))),
        Ok(Err(error)) => split_error_response(error),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error": format!("split worker failed: {error}")})),
        ),
    }
}

async fn confirm_split(
    State(state): State<AppState>,
    Path(source_id): Path<EntityId>,
    Query(query): Query<SplitRevisionQuery>,
    Json(request): Json<SplitConfirmation>,
) -> impl IntoResponse {
    let Some(service) = state.service.splitter() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(serde_json::json!({"error": "split storage is not configured"})),
        );
    };
    let service = service.clone();
    let cancellation = CancellationToken::new();
    let result = tokio::task::spawn_blocking(move || {
        service.save_confirmed(
            source_id,
            query.source_revision,
            &request.options,
            request.preview,
            &cancellation,
        )
    })
    .await;
    match result {
        Ok(Ok(saved)) => (StatusCode::CREATED, Json(serde_json::json!(saved))),
        Ok(Err(error)) => split_error_response(error),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error": format!("split worker failed: {error}")})),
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
    use renovel_domain::ProjectCreationRequest;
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

    #[tokio::test]
    async fn split_preview_and_confirm_routes_share_the_same_engine() {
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
        storage
            .append_source_revision(source.id, 0, b"Chapter 1\na\nChapter 2\nb", "UTF-8")
            .expect("source");
        let options = SplitOptions::default();
        let preview_response =
            router_with_storage(RuntimeService::new(HostKind::Web), Arc::clone(&storage))
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!(
                            "/api/sources/{}/split/preview?source_revision=1",
                            source.id
                        ))
                        .header("content-type", "application/json")
                        .body(Body::from(serde_json::to_vec(&options).expect("options")))
                        .expect("preview request"),
                )
                .await
                .expect("preview route responds");
        assert_eq!(preview_response.status(), StatusCode::OK);
        let preview_body = to_bytes(preview_response.into_body(), usize::MAX)
            .await
            .expect("preview body");
        let preview: SplitPreview = serde_json::from_slice(&preview_body).expect("preview JSON");
        assert_eq!(preview.chapter_count, 2);
        let confirmation = serde_json::json!({"options": options, "preview": preview});
        let saved_response =
            router_with_storage(RuntimeService::new(HostKind::Web), Arc::clone(&storage))
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!(
                            "/api/sources/{}/split/confirm?source_revision=1",
                            source.id
                        ))
                        .header("content-type", "application/json")
                        .body(Body::from(
                            serde_json::to_vec(&confirmation).expect("confirmation"),
                        ))
                        .expect("confirm request"),
                )
                .await
                .expect("confirm route responds");
        assert_eq!(saved_response.status(), StatusCode::CREATED);
        assert_eq!(
            storage
                .list_split_revisions(source.id)
                .expect("splits")
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn workspace_route_returns_source_bound_chapters_and_revision_metadata() {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let project = storage.create_project("workbench-source").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let source_revision = storage
            .append_source_revision(source.id, 0, b"Chapter 1\nold\nChapter 2\ntext", "UTF-8")
            .expect("source");
        let split = renovel_text::SplitDocument {
            input_hash: "workbench-input".to_owned(),
            input_byte_len: 28,
            options: SplitOptions::default(),
            preset: renovel_text::SplitPreset::English,
            preset_scores: Vec::new(),
            nodes: vec![
                renovel_text::DocumentNode {
                    kind: DocumentNodeKind::Chapter,
                    title: Some("Chapter 1".to_owned()),
                    text: "Chapter 1\nold\n".to_owned(),
                    byte_start: 0,
                    byte_end: 14,
                    volume_number: None,
                    chapter_number: Some(1),
                    volume_index: None,
                    chapter_index: Some(0),
                    rule: "test".to_owned(),
                    score: 100,
                },
                renovel_text::DocumentNode {
                    kind: DocumentNodeKind::Chapter,
                    title: Some("Chapter 2".to_owned()),
                    text: "Chapter 2\ntext".to_owned(),
                    byte_start: 14,
                    byte_end: 28,
                    volume_number: None,
                    chapter_number: Some(2),
                    volume_index: None,
                    chapter_index: Some(1),
                    rule: "test".to_owned(),
                    score: 100,
                },
            ],
            chapter_count: 2,
            volume_count: 0,
            warnings: Vec::new(),
            requires_confirmation: false,
        };
        let split_revision = storage
            .append_split_revision(
                source.id,
                source_revision.revision,
                &split.input_hash,
                "{}",
                &serde_json::to_vec(&split).expect("split json"),
                2,
                2,
            )
            .expect("split");
        let model = storage
            .create_model("mock", "workbench", "Workbench", "{}")
            .expect("model");
        let (template, template_revision) = storage
            .create_template_with_revision("Workbench", None, br#"{"prompt":"neutral"}"#)
            .expect("template");
        let snapshot = storage
            .create_project_snapshot(&ProjectCreationRequest {
                project_name: "workbench-project".to_owned(),
                source_id: source.id,
                source_revision: source_revision.revision,
                split_revision: split_revision.revision,
                model_id: model.id,
                template_id: template.id,
                template_revision: template_revision.revision,
                mode: "automatic".to_owned(),
                concurrency: 2,
                target_characters: 500,
                config_json: "{}".to_owned(),
                idempotency_key: "workbench-snapshot".to_owned(),
            })
            .expect("snapshot");
        let response = router_with_storage(RuntimeService::new(HostKind::Web), storage)
            .oneshot(
                Request::builder()
                    .uri(format!("/api/projects/{}/workspace", snapshot.project_id))
                    .body(Body::empty())
                    .expect("workspace request"),
            )
            .await
            .expect("workspace response");
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("workspace body");
        let payload: serde_json::Value = serde_json::from_slice(&body).expect("workspace json");
        assert_eq!(payload["snapshot"]["sourceRevision"], 1);
        assert_eq!(payload["split"]["chapterCount"], 2);
        assert_eq!(payload["chapters"].as_array().expect("chapters").len(), 2);
        assert_eq!(payload["chapters"][0]["id"], "chapter-0");
        assert_eq!(payload["chapters"][1]["id"], "chapter-1");
        assert_eq!(
            payload["chapters"][0]["currentRewrite"],
            serde_json::Value::Null
        );
    }

    #[tokio::test]
    async fn project_wizard_http_flow_is_recoverable_and_idempotent() {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let fixture_project = storage.create_project("fixture").expect("project");
        let source = storage.create_source(fixture_project.id).expect("source");
        storage
            .append_source_revision(source.id, 0, b"Chapter 1\ntext", "UTF-8")
            .expect("source");
        storage
            .append_split_revision(
                source.id,
                1,
                "fixture-split",
                "{}",
                br#"{"nodes":[]}"#,
                1,
                1,
            )
            .expect("split");
        let model = storage
            .create_model("mock", "writer", "Mock writer", "{}")
            .expect("model");
        let (template, template_revision) = storage
            .create_template_with_revision("Summary", None, br#"{"prompt":"neutral"}"#)
            .expect("template");
        let draft_id = uuid::Uuid::new_v4();
        let mut draft = runtime_core::ProjectWizardService::default_draft(draft_id);
        draft.project_name = "Wizard book".to_owned();
        draft.step = 6;
        draft.source_id = Some(source.id);
        draft.source_revision = Some(1);
        draft.split_revision = Some(1);
        draft.model_id = Some(model.id);
        draft.template_id = Some(template.id);
        draft.template_revision = Some(template_revision.revision);
        let app = router_with_storage(RuntimeService::new(HostKind::Web), Arc::clone(&storage));

        let saved = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/project-wizard/drafts/{draft_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&draft).expect("draft JSON")))
                    .expect("save request"),
            )
            .await
            .expect("save response");
        assert_eq!(saved.status(), StatusCode::OK);

        let created = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/project-wizard/create")
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&draft).expect("draft JSON")))
                    .expect("create request"),
            )
            .await
            .expect("create response");
        assert_eq!(created.status(), StatusCode::CREATED);
        let created_body = to_bytes(created.into_body(), usize::MAX)
            .await
            .expect("created body");
        let first: serde_json::Value = serde_json::from_slice(&created_body).expect("created JSON");

        let repeated = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/project-wizard/create")
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&draft).expect("draft JSON")))
                    .expect("repeat request"),
            )
            .await
            .expect("repeat response");
        assert_eq!(repeated.status(), StatusCode::CREATED);
        let repeated_body = to_bytes(repeated.into_body(), usize::MAX)
            .await
            .expect("repeat body");
        let second: serde_json::Value =
            serde_json::from_slice(&repeated_body).expect("repeat JSON");
        assert_eq!(first["snapshot"]["id"], second["snapshot"]["id"]);
        assert_eq!(storage.list_projects().expect("projects").len(), 2);
    }

    #[tokio::test]
    async fn pipeline_http_start_is_idempotent_and_stop_blocks_late_worker() {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let project = storage.create_project("pipeline").expect("project");
        let app = router_with_storage(RuntimeService::new(HostKind::Web), storage);
        let request = serde_json::json!({
            "snapshotJson": "{}",
            "idempotencyKey": "http-run",
            "tasks": [{"key": "one", "output": "ok"}]
        });
        let first = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/projects/{}/runs", project.id))
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&request).expect("request")))
                    .expect("start request"),
            )
            .await
            .expect("start response");
        assert_eq!(first.status(), StatusCode::CREATED);
        let first_body = to_bytes(first.into_body(), usize::MAX)
            .await
            .expect("first body");
        let first_json: serde_json::Value = serde_json::from_slice(&first_body).expect("json");
        let run_id = first_json["run"]["id"].as_str().expect("run id");
        let repeated = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/projects/{}/runs", project.id))
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&request).expect("request")))
                    .expect("repeat request"),
            )
            .await
            .expect("repeat response");
        assert_eq!(repeated.status(), StatusCode::CREATED);
        let repeated_body = to_bytes(repeated.into_body(), usize::MAX)
            .await
            .expect("repeat body");
        let repeated_json: serde_json::Value =
            serde_json::from_slice(&repeated_body).expect("repeat json");
        assert_eq!(repeated_json["run"]["id"], run_id);
        let worker = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/runs/{run_id}/mock-worker"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"workerId":"http-worker"}"#))
                    .expect("worker request"),
            )
            .await
            .expect("worker response");
        assert_eq!(worker.status(), StatusCode::OK);
        let events = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/runs/{run_id}/events?after_seq=0"))
                    .body(Body::empty())
                    .expect("events request"),
            )
            .await
            .expect("events response");
        assert_eq!(events.status(), StatusCode::OK);
        let body = to_bytes(events.into_body(), usize::MAX)
            .await
            .expect("events body");
        let value: serde_json::Value = serde_json::from_slice(&body).expect("events json");
        assert!(value["events"].as_array().expect("events").len() >= 3);
    }

    #[tokio::test]
    async fn parallel_http_starts_share_one_idempotent_run_and_lock_other_keys() {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let project = storage.create_project("parallel-http").expect("project");
        let app = router_with_storage(RuntimeService::new(HostKind::Web), Arc::clone(&storage));
        let same_request = serde_json::json!({
            "snapshotJson": "{}",
            "idempotencyKey": "parallel-run",
            "tasks": [{"key": "one", "output": "ok"}]
        });
        let make_request = |payload: serde_json::Value| {
            Request::builder()
                .method("POST")
                .uri(format!("/api/projects/{}/runs", project.id))
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&payload).expect("request")))
                .expect("parallel request")
        };
        let (left, right) = tokio::join!(
            app.clone().oneshot(make_request(same_request.clone())),
            app.clone().oneshot(make_request(same_request)),
        );
        let left = left.expect("left response");
        let right = right.expect("right response");
        assert_eq!(left.status(), StatusCode::CREATED);
        assert_eq!(right.status(), StatusCode::CREATED);
        let left_body = to_bytes(left.into_body(), usize::MAX)
            .await
            .expect("left body");
        let right_body = to_bytes(right.into_body(), usize::MAX)
            .await
            .expect("right body");
        let left_json: serde_json::Value = serde_json::from_slice(&left_body).expect("left json");
        let right_json: serde_json::Value =
            serde_json::from_slice(&right_body).expect("right json");
        assert_eq!(left_json["run"]["id"], right_json["run"]["id"]);

        let other = serde_json::json!({
            "snapshotJson": "{}",
            "idempotencyKey": "parallel-other",
            "tasks": [{"key": "two", "output": "ok"}]
        });
        let rejected = app
            .oneshot(make_request(other))
            .await
            .expect("locked response");
        assert_eq!(rejected.status(), StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn summary_http_flow_exposes_ordered_chapters_and_revision_history() {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let project = storage.create_project("summary-http").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let text = "Chapter 1\n林舟整理地图。\nChapter 2\n周宁等待雨停。";
        storage
            .append_source_revision(source.id, 0, text.as_bytes(), "UTF-8")
            .expect("source");
        let split = renovel_text::split::preview(text, &SplitOptions::default())
            .expect("preview")
            .confirm()
            .expect("confirm");
        storage
            .append_split_revision(
                source.id,
                1,
                "summary-http",
                "{}",
                &serde_json::to_vec(&split).expect("split JSON"),
                split.nodes.len() as i64,
                split.chapter_count as i64,
            )
            .expect("split");
        let app = router_with_storage(RuntimeService::new(HostKind::Web), Arc::clone(&storage));
        let request = serde_json::json!({
            "sourceId": source.id,
            "sourceRevision": 1,
            "splitRevision": 1,
            "snapshotJson": "{\"model\":\"mock\"}",
            "idempotencyKey": "summary-http-run",
            "options": {"maxChunkChars": 10000, "overlapChars": 10, "maxContextChars": 12000, "maxOutputChars": 10000}
        });
        let started = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/projects/{}/summary-runs", project.id))
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&request).expect("request")))
                    .expect("start request"),
            )
            .await
            .expect("start response");
        assert_eq!(started.status(), StatusCode::CREATED);
        let body = to_bytes(started.into_body(), usize::MAX)
            .await
            .expect("start body");
        let started_json: serde_json::Value = serde_json::from_slice(&body).expect("start JSON");
        let run_id = started_json["run"]["id"].as_str().expect("run id");
        let processed = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/summary-runs/{run_id}/process"))
                    .body(Body::empty())
                    .expect("process request"),
            )
            .await
            .expect("process response");
        assert_eq!(processed.status(), StatusCode::OK);
        let body = to_bytes(processed.into_body(), usize::MAX)
            .await
            .expect("process body");
        let result: serde_json::Value = serde_json::from_slice(&body).expect("process JSON");
        let chapters = result["chapters"].as_array().expect("chapters");
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0]["chapterId"], "chapter-0");
        assert_eq!(chapters[1]["chapterId"], "chapter-1");
        assert_eq!(result["run"]["status"], "completed");

        let task_id = chapters[0]["id"].as_str().expect("task id");
        let history = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/summary-chapters/{task_id}/history"))
                    .body(Body::empty())
                    .expect("history request"),
            )
            .await
            .expect("history response");
        assert_eq!(history.status(), StatusCode::OK);
        let body = to_bytes(history.into_body(), usize::MAX)
            .await
            .expect("history body");
        let history_json: serde_json::Value = serde_json::from_slice(&body).expect("history JSON");
        assert_eq!(
            history_json["revisions"]
                .as_array()
                .expect("revisions")
                .len(),
            1
        );

        let current = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/summary-chapters/{task_id}"))
                    .body(Body::empty())
                    .expect("current revision request"),
            )
            .await
            .expect("current revision response");
        assert_eq!(current.status(), StatusCode::OK);
        let body = to_bytes(current.into_body(), usize::MAX)
            .await
            .expect("current revision body");
        let current_json: serde_json::Value =
            serde_json::from_slice(&body).expect("current revision JSON");
        assert_eq!(current_json["revision"]["status"], "succeeded");
        assert!(current_json["revision"]["summaryJson"].is_string());
    }

    #[tokio::test]
    async fn project_settings_http_preview_lock_and_cas_are_enforced() {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let project = storage.create_project("settings-http").expect("project");
        let app = router_with_storage(RuntimeService::new(HostKind::Web), Arc::clone(&storage));
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/projects/{}/settings", project.id))
                    .body(Body::empty())
                    .expect("settings request"),
            )
            .await
            .expect("settings response");
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("settings body");
        let current: serde_json::Value = serde_json::from_slice(&body).expect("settings JSON");
        let settings = &current["settings"];
        let expected_revision = settings["revision"].as_i64().expect("revision");
        let payload = serde_json::json!({
            "expectedRevision": expected_revision,
            "baseJson": settings["baseJson"],
            "aiJson": settings["aiJson"],
            "strategyJson": "{\"targetCharacters\":9000}",
            "configJson": settings["configJson"]
        });
        let impact = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/projects/{}/settings/impact", project.id))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&payload).expect("impact JSON"),
                    ))
                    .expect("impact request"),
            )
            .await
            .expect("impact response");
        assert_eq!(impact.status(), StatusCode::OK);
        let impact_body = to_bytes(impact.into_body(), usize::MAX)
            .await
            .expect("impact body");
        let impact_json: serde_json::Value =
            serde_json::from_slice(&impact_body).expect("impact JSON");
        assert_eq!(impact_json["preview"]["impacts"][0]["kind"], "quality");

        let lock = storage
            .acquire_project_operation_lock(project.id, "rewrite", "quality repair", 2)
            .expect("lock");
        let blocked = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/projects/{}/settings", project.id))
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&payload).expect("save JSON")))
                    .expect("save request"),
            )
            .await
            .expect("blocked response");
        assert_eq!(blocked.status(), StatusCode::CONFLICT);
        let blocked_body = to_bytes(blocked.into_body(), usize::MAX)
            .await
            .expect("blocked body");
        let blocked_json: serde_json::Value =
            serde_json::from_slice(&blocked_body).expect("blocked JSON");
        assert!(
            blocked_json["error"]
                .as_str()
                .unwrap_or_default()
                .contains("quality repair")
        );
        storage
            .release_project_operation_lock(project.id, lock.lock_id)
            .expect("release");
        let saved = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/projects/{}/settings", project.id))
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&payload).expect("save JSON")))
                    .expect("save request"),
            )
            .await
            .expect("save response");
        assert_eq!(saved.status(), StatusCode::OK);
        let stale = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/projects/{}/settings", project.id))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&payload).expect("stale JSON"),
                    ))
                    .expect("stale request"),
            )
            .await
            .expect("stale response");
        assert_eq!(stale.status(), StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn secure_router_requires_session_csrf_and_same_origin() {
        let auth = file_auth(
            tempfile::tempdir()
                .expect("directory")
                .path()
                .join("auth.json"),
            "http://localhost:5173",
            None,
        )
        .expect("auth");
        let app = secure_router(RuntimeService::new(HostKind::Web), auth);

        let unauthorized = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/runtime")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

        for uri in [
            "/api/runs/00000000-0000-0000-0000-000000000000/events/stream",
            "/api/exports/00000000-0000-0000-0000-000000000000/files/export.txt",
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(uri)
                        .body(Body::empty())
                        .expect("protected request"),
                )
                .await
                .expect("protected response");
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
        }

        let cross_origin = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .header("origin", "https://attacker.example")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(cross_origin.status(), StatusCode::FORBIDDEN);

        let initialized = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/auth/initialize")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"password":"correct horse battery staple"}"#))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(initialized.status(), StatusCode::CREATED);

        let login = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/auth/session")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"password":"correct horse battery staple"}"#))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(login.status(), StatusCode::OK);
        let cookie = login
            .headers()
            .get("set-cookie")
            .expect("session cookie")
            .to_str()
            .expect("cookie header")
            .split(';')
            .next()
            .expect("cookie value")
            .to_owned();
        let login_body = to_bytes(login.into_body(), usize::MAX)
            .await
            .expect("login body");
        let csrf = serde_json::from_slice::<serde_json::Value>(&login_body)
            .expect("login JSON")["csrfToken"]
            .as_str()
            .expect("csrf token")
            .to_owned();

        let missing_csrf = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/models")
                    .header("cookie", &cookie)
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"provider":"mock","modelId":"m","displayName":"M"}"#,
                    ))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(missing_csrf.status(), StatusCode::FORBIDDEN);

        let authenticated = app
            .oneshot(
                Request::builder()
                    .uri("/api/runtime")
                    .header("cookie", cookie)
                    .header("origin", "http://localhost:5173")
                    .header("x-csrf-token", csrf)
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(authenticated.status(), StatusCode::OK);
    }
}
