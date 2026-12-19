use std::{
    collections::{HashMap, HashSet, hash_map::Entry},
    convert::Infallible,
    net::SocketAddr,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response, Sse, sse::Event, sse::KeepAlive},
    routing::{get, post},
};
use renovel_capabilities::{
    CapabilityRegistry, Dialect, ReasoningSelection, ResolvedCapability, stable_reasoning_options,
};
use renovel_domain::{EntityId, ProjectSnapshot, ProjectWizardDraft, RewriteChapter, RewritePlan};
use renovel_providers::{
    Message, MessageRole, PlatformSecretStore, PromptCacheCapability, PromptCacheLayout,
    PromptCacheRequest, Protocol, ProviderClient, ProviderConfig, ProviderError, ProviderRequest,
    ReasoningEffort, SecretStore, SecretValue,
};
use renovel_storage::{RewriteActivity, RewriteCheckpointUpsert, Storage};
use renovel_templates::{
    ConflictStrategy, TemplateDocument, TemplateError, TemplateFormat, TemplateManager,
    parse_template,
};
#[cfg(test)]
use renovel_text::split::DocumentNodeKind;
use renovel_text::split::{SplitOptions, SplitPreview};
use renovel_text::{DEFAULT_MAX_INPUT_BYTES, EncodingKind, split_text_balanced};
use runtime_contracts::{HealthResponse, RuntimePort, RuntimeResponse};
use runtime_core::PipelineRunRequest;
use runtime_core::{
    DestinationPolicy, DeterministicSummaryModel, InputFilePort, InputFileRequest, InputOrigin,
    OwnedBytesInputFilePort, QUALITY_METRIC_VERSION, QualityStatus, RewritePlanRequest,
    RuntimeService, SceneReviewQuery, SceneReviewRequest, SummaryError, SummaryModel,
    SummaryModelError, SummaryModelInput, SummaryModelOutput, SummaryProcessStage,
    SummaryRunRequest, SummaryTaskKind, count_graphemes_non_whitespace, evaluate_no_scene,
    evaluate_quality, parse_model_response,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::CancellationToken;

mod auth;
pub mod background_work;
mod config_bundle;
mod project_archives;
mod project_cleanup;
use background_work::{BackgroundWork, BackgroundWorkLease};
mod illustration_prompts;
#[cfg(test)]
mod illustration_tests;
mod illustrations;
mod split_transfer;
mod videos;
mod web_activity;
use auth::AuthError;
pub use auth::WebAuth;
mod sync;
pub use sync::sync_identity_reference;
use sync::{
    sync_cancel, sync_connect, sync_connection_requests, sync_decide_connection, sync_execute,
    sync_list_devices, sync_pair, sync_preview, sync_revoke, sync_start, sync_state, sync_stop,
    sync_transfer_cancel, sync_transfer_events, sync_transfer_state,
};

#[derive(Clone)]
pub struct AppState {
    service: Arc<RuntimeService>,
    auth: WebAuth,
    destination_policy: DestinationPolicy,
    secrets: Arc<PlatformSecretStore>,
    rewrite_requests: Arc<RewriteRequests>,
    illustration_requests: Arc<RewriteRequests>,
    video_requests: Arc<RewriteRequests>,
    project_cleanup_wake: Arc<tokio::sync::Notify>,
    project_archives: Arc<project_archives::Archives>,
    sync: Option<Arc<sync::SyncCoordinator>>,
    background_work: Arc<BackgroundWork>,
    web_activity: Option<Arc<web_activity::ActiveRequests>>,
    web_execution: Option<Arc<web_activity::ExecutionLeases>>,
}

/// Connect the stop route to the provider transport, including cancellation
/// arriving before generation starts. Cancelled entries live as long as the
/// application's publication fences; completed requests are removed.
#[derive(Default)]
struct RewriteRequests {
    tokens: Mutex<HashMap<String, CancellationToken>>,
    background_work: Arc<BackgroundWork>,
}

impl RewriteRequests {
    fn begin(self: &Arc<Self>, plan_id: &str) -> Result<RewriteRequestGuard, &'static str> {
        let mut tokens = self
            .tokens
            .lock()
            .map_err(|_| "rewrite request state unavailable")?;
        let token = match tokens.entry(plan_id.to_owned()) {
            Entry::Vacant(entry) => entry.insert(CancellationToken::new()).clone(),
            Entry::Occupied(entry) if entry.get().is_cancelled() => {
                return Err("rewrite cancelled");
            }
            Entry::Occupied(_) => return Err("rewrite generation already running"),
        };
        let activity = match self.background_work.begin() {
            Ok(activity) => activity,
            Err(_) => {
                tokens.remove(plan_id);
                return Err("无法启动后台创作保护，请返回应用后重试");
            }
        };
        Ok(RewriteRequestGuard {
            _activity: activity,
            requests: Arc::clone(self),
            plan_id: plan_id.to_owned(),
            token,
        })
    }

    fn cancel(&self, plan_id: &str) -> Result<(), &'static str> {
        self.tokens
            .lock()
            .map_err(|_| "rewrite request state unavailable")?
            .entry(plan_id.to_owned())
            .or_default()
            .cancel();
        Ok(())
    }
}

struct RewriteRequestGuard {
    _activity: BackgroundWorkLease,
    requests: Arc<RewriteRequests>,
    plan_id: String,
    token: CancellationToken,
}

impl Drop for RewriteRequestGuard {
    fn drop(&mut self) {
        if let Ok(mut tokens) = self.requests.tokens.lock() {
            if !self.token.is_cancelled() {
                tokens.remove(&self.plan_id);
            }
            self.token.cancel();
        }
    }
}

impl AppState {
    pub fn new(service: RuntimeService) -> Self {
        Self {
            service: Arc::new(service),
            auth: WebAuth::in_memory("http://localhost:5173"),
            destination_policy: DestinationPolicy::new(std::iter::empty::<&str>(), false),
            secrets: Arc::new(PlatformSecretStore::default()),
            rewrite_requests: Arc::new(RewriteRequests::default()),
            illustration_requests: Arc::new(RewriteRequests::default()),
            video_requests: Arc::new(RewriteRequests::default()),
            project_cleanup_wake: Arc::new(tokio::sync::Notify::new()),
            project_archives: Arc::default(),
            sync: None,
            background_work: Arc::new(BackgroundWork::default()),
            web_activity: None,
            web_execution: None,
        }
    }

    fn with_auth(service: RuntimeService, auth: WebAuth) -> Self {
        Self {
            service: Arc::new(service),
            auth,
            destination_policy: configured_destination_policy(),
            secrets: Arc::new(PlatformSecretStore::default()),
            rewrite_requests: Arc::new(RewriteRequests::default()),
            illustration_requests: Arc::new(RewriteRequests::default()),
            video_requests: Arc::new(RewriteRequests::default()),
            project_cleanup_wake: Arc::new(tokio::sync::Notify::new()),
            project_archives: Arc::default(),
            sync: None,
            background_work: Arc::new(BackgroundWork::default()),
            web_activity: Some(Arc::new(web_activity::ActiveRequests::default())),
            web_execution: Some(Arc::new(web_activity::ExecutionLeases::default())),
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
    secure_router_with_secrets(service, auth, Arc::new(PlatformSecretStore::default()))
}

pub fn secure_router_with_secrets(
    service: RuntimeService,
    auth: WebAuth,
    secrets: Arc<PlatformSecretStore>,
) -> Router {
    let mut state = AppState::with_auth(service, auth);
    state.secrets = secrets;
    videos::resume_after_startup(&state);
    project_cleanup::start(&state);
    let middleware_state = state.clone();
    base_router()
        .route(
            "/api/projects/{project_id}/activity",
            get(web_activity::get),
        )
        .route(
            "/api/projects/{project_id}/activity/retry",
            post(web_activity::retry),
        )
        .route(
            "/api/projects/{project_id}/activity/lease",
            post(web_activity::lease),
        )
        .layer(middleware::from_fn_with_state(
            middleware_state,
            security_middleware,
        ))
        .with_state(state)
}

fn base_router() -> Router<AppState> {
    Router::new()
        .route("/api/config-bundle/export", post(config_bundle::export))
        .merge(project_archives::routes())
        .merge(illustrations::routes())
        .merge(videos::routes())
        .route("/api/auth/status", get(auth_status))
        .route("/api/auth/initialize", post(auth_initialize))
        .route(
            "/api/auth/session",
            get(auth_session).post(auth_login).delete(auth_logout),
        )
        .route("/api/health", get(health))
        .route("/api/runtime", get(runtime))
        .route("/api/sync/state", get(sync_state))
        .route("/api/sync/devices", get(sync_list_devices))
        .route("/api/sync/discovery/start", post(sync_start))
        .route("/api/sync/discovery/stop", post(sync_stop))
        .route("/api/sync/cancel", post(sync_cancel))
        .route("/api/sync/pair", post(sync_pair))
        .route("/api/sync/connect", post(sync_connect))
        .route(
            "/api/sync/connection-requests",
            get(sync_connection_requests),
        )
        .route(
            "/api/sync/connection-requests/{request_id}/decision",
            post(sync_decide_connection),
        )
        .route("/api/sync/preview", post(sync_preview))
        .route("/api/sync/execute", post(sync_execute))
        .route(
            "/api/sync/transfers/{transfer_id}",
            get(sync_transfer_state),
        )
        .route(
            "/api/sync/transfers/{transfer_id}/events",
            get(sync_transfer_events),
        )
        .route(
            "/api/sync/transfers/{transfer_id}/cancel",
            post(sync_transfer_cancel),
        )
        .route(
            "/api/sync/devices/{device_id}",
            axum::routing::delete(sync_revoke),
        )
        .route("/api/projects", get(list_projects))
        .route("/api/projects/catalog", get(list_project_catalog))
        .route(
            "/api/projects/{project_id}",
            get(get_project).put(update_project).delete(delete_project),
        )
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
        .route(
            "/api/projects/{project_id}/exports/statistics",
            post(export_statistics),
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
        .route(
            "/api/projects/{project_id}/chapters/{chapter_id}/reader",
            get(read_chapter_reader),
        )
        .route(
            "/api/projects/{project_id}/workbench-checkpoint",
            get(get_workbench_checkpoint).put(save_workbench_checkpoint),
        )
        .route(
            "/api/projects/{project_id}/execution/recover",
            post(recover_project_execution),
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
        .route("/api/rewrite/allocate", post(allocate_rewrite))
        .route("/api/rewrite/generate", post(generate_rewrite))
        .route("/api/rewrite/publish", post(publish_rewrite))
        // Durable per-window rewrite checkpoints. The project-scoped alias
        // is used by the workbench; the shorter route keeps integrations
        // that already group rewrite operations under /api/rewrite working.
        .route(
            "/api/projects/{project_id}/rewrite-checkpoints",
            get(get_project_rewrite_checkpoints)
                .post(save_project_rewrite_checkpoint)
                .delete(delete_project_rewrite_checkpoints),
        )
        .route(
            "/api/rewrite/checkpoints",
            get(get_rewrite_checkpoints)
                .post(save_rewrite_checkpoint)
                .delete(delete_rewrite_checkpoints),
        )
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
        .route(
            "/api/models/{model_id}",
            get(get_model)
                .put(update_model)
                .patch(update_model)
                .delete(delete_model),
        )
        .route(
            "/api/models/{model_id}/default",
            post(set_default_model).put(set_default_model),
        )
        .route("/api/models/preview/test", post(preview_model_test))
        .route("/api/models/preview/info", post(preview_model_info))
        .route("/api/models/{model_id}/test", post(test_model_connection))
        .route("/api/models/{model_id}/info", get(model_info))
        .route("/api/templates", get(list_templates).post(create_template))
        .route(
            "/api/templates/{template_id}",
            get(get_template)
                .patch(update_template)
                .put(update_template)
                .delete(delete_template),
        )
        .route(
            "/api/templates/{template_id}/document",
            get(get_template_document).put(update_template_document),
        )
        .route("/api/templates/{template_id}/export", get(export_template))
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
        .route(
            "/api/project-wizard/created/{draft_id}",
            get(get_wizard_created),
        )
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
    router_with_storage_and_secrets(service, storage, Arc::new(PlatformSecretStore::default()))
}

/// Build the native-compatible router with an explicit process secret store.
/// Production hosts can replace the store with an adapter backed by their
/// OS keyring while tests keep a deterministic in-memory implementation.
pub fn router_with_storage_and_secrets(
    service: RuntimeService,
    storage: Arc<Storage>,
    secrets: Arc<PlatformSecretStore>,
) -> Router {
    router_with_background_work(
        service,
        storage,
        secrets,
        Arc::new(BackgroundWork::default()),
    )
}

pub fn router_with_background_work(
    service: RuntimeService,
    storage: Arc<Storage>,
    secrets: Arc<PlatformSecretStore>,
    background_work: Arc<BackgroundWork>,
) -> Router {
    let mut state = AppState::new(RuntimeService::with_storage(service.host(), storage));
    state.background_work = Arc::clone(&background_work);
    state.rewrite_requests = Arc::new(RewriteRequests {
        background_work: Arc::clone(&background_work),
        ..Default::default()
    });
    state.illustration_requests = Arc::new(RewriteRequests {
        background_work: Arc::clone(&background_work),
        ..Default::default()
    });
    state.video_requests = Arc::new(RewriteRequests {
        background_work,
        ..Default::default()
    });
    let sync = state
        .service
        .wizard()
        .and_then(|wizard| {
            sync::SyncCoordinator::with_secrets(
                Arc::clone(wizard.storage()),
                Arc::clone(&secrets),
                "RENovel".to_owned(),
            )
            .ok()
        })
        .map(Arc::new);
    if let (Some(coordinator), Ok(runtime)) = (sync.as_ref(), tokio::runtime::Handle::try_current())
    {
        let coordinator = Arc::clone(coordinator);
        runtime.spawn(async move {
            if let Err(error) = coordinator.start_trusted().await {
                eprintln!("sync listener startup failed: {error}");
            }
        });
    }
    state.secrets = secrets;
    state.sync = sync;
    videos::resume_after_startup(&state);
    project_cleanup::start(&state);
    base_router()
        .with_state(state)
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
        HeaderValue::from_static("GET,POST,PUT,PATCH,DELETE,OPTIONS"),
    );
    headers.insert(
        "access-control-allow-headers",
        HeaderValue::from_static(
            "content-type,authorization,x-csrf-token,x-file-name,x-file-name-encoding,range,if-range",
        ),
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
    #[serde(default)]
    compact: bool,
}

#[derive(Debug, Deserialize, Default)]
struct CompactSourceQuery {
    #[serde(default)]
    compact: bool,
}

#[derive(Debug, Deserialize, Default)]
struct ExecutionRecoveryQuery {
    #[serde(default)]
    force: bool,
    #[serde(default, rename = "resetRetries")]
    reset_retries: bool,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct WorkspaceQuery {
    /// Return chapter metadata and stage read models without source text or
    /// rewrite history.  Progress polling uses this form so large books do
    /// not repeatedly transfer their entire source document.
    #[serde(default)]
    summary_only: bool,
    /// Return only terminal stage metadata and payload-availability flags.
    /// This is used by high-frequency execution polling; chapter list/detail
    /// reads keep the decoded summary payload available for scene review.
    #[serde(default)]
    progress_only: bool,
    /// Return the project index read model without chapter bodies or history.
    #[serde(default)]
    view: Option<String>,
    /// Restrict the read model to one chapter.  Chapter refreshes triggered by
    /// the legacy progress panel use this form after each terminal task event.
    chapter_id: Option<String>,
    /// Return only one page of chapter index metadata.  Omitting both values
    /// preserves the legacy full-list workspace response.
    #[serde(default)]
    page: Option<usize>,
    #[serde(default)]
    page_size: Option<usize>,
    /// Optional stage-aware filtering for paged chapter navigation.  The
    /// legacy bridge sends these values so the server can count and slice the
    /// filtered set without transferring every chapter to the WebView.
    #[serde(default)]
    stage: Option<u8>,
    #[serde(default)]
    mode: Option<String>,
}

const WORKSPACE_PAGE_SIZE_DEFAULT: usize = 10;
const WORKSPACE_PAGE_SIZE_MAX: usize = 100;

fn normalize_workspace_page_size(value: Option<usize>) -> usize {
    value
        .unwrap_or(WORKSPACE_PAGE_SIZE_DEFAULT)
        .clamp(1, WORKSPACE_PAGE_SIZE_MAX)
}

fn summary_status_is_complete(status: &str) -> bool {
    matches!(
        status.to_ascii_lowercase().as_str(),
        "completed" | "succeeded"
    )
}

fn rewrite_status_is_complete(status: &str) -> bool {
    matches!(
        status.to_ascii_lowercase().as_str(),
        "completed" | "succeeded" | "passed" | "current"
    )
}

fn rewrite_checkpoint_is_failure(status: &str) -> bool {
    matches!(
        status.to_ascii_lowercase().as_str(),
        "failed"
            | "error"
            | "refused"
            | "truncated"
            | "empty"
            | "json_error"
            | "schema_error"
            | "context_budget_exceeded"
            | "provider_error"
            | "timeout"
            | "cancelled"
            | "stale"
    )
}

fn rewrite_checkpoint_is_success(status: &str) -> bool {
    matches!(
        status.to_ascii_lowercase().as_str(),
        "succeeded" | "completed" | "published" | "valid" | "reused"
    )
}

/// Compact, source-safe rewrite checkpoint statistics for the chapter index.
/// Replacement text and provider inputs stay in the dedicated checkpoint
/// endpoint; the index only needs enough durable state to render pagination,
/// failures, and the retry affordance after a cold restart.
fn rewrite_activity_summary(rows: &[&RewriteActivity]) -> serde_json::Value {
    let allocation = rows.iter().find(|row| row.kind == "allocation");
    let scene_rows = rows
        .iter()
        .filter(|row| row.kind == "scene")
        .collect::<Vec<_>>();
    let succeeded = scene_rows
        .iter()
        .filter(|row| rewrite_checkpoint_is_success(&row.status))
        .count();
    let failed = rows
        .iter()
        .filter(|row| rewrite_checkpoint_is_failure(&row.status))
        .count();
    let running = rows
        .iter()
        .filter(|row| {
            matches!(
                row.status.to_ascii_lowercase().as_str(),
                "running" | "processing"
            )
        })
        .count();
    let total = allocation
        .map(|row| row.window_ids.len())
        .unwrap_or_default()
        .max(scene_rows.len())
        .max(succeeded + failed + running);
    let pending = total.saturating_sub(succeeded + failed + running);
    let message = rows
        .iter()
        .find(|row| rewrite_checkpoint_is_failure(&row.status))
        .and_then(|row| row.error.as_ref())
        .and_then(|error| error.get("message"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    json!({
        "total": total,
        "succeeded": succeeded,
        "failed": failed,
        "running": running,
        "pending": pending,
        "message": message,
    })
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ReaderQuery {
    #[serde(default)]
    include_original: bool,
}

#[derive(Debug, Deserialize)]
struct SplitConfirmation {
    options: SplitOptions,
    preview: SplitPreview,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelCreation {
    provider: String,
    model_id: String,
    display_name: String,
    #[serde(default)]
    config_json: Option<String>,
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default, alias = "key")]
    api_key: Option<String>,
    #[serde(default)]
    protocol: Option<Protocol>,
    #[serde(default)]
    completion_route: Option<String>,
    #[serde(default)]
    models_route: Option<String>,
    #[serde(default)]
    allow_insecure_http: Option<bool>,
    #[serde(default)]
    timeout_seconds: Option<u64>,
    #[serde(default, alias = "reasoningEffort", alias = "reasoning_effort")]
    reasoning: Option<ReasoningSelection>,
    #[serde(default)]
    credential_ref: Option<String>,
    #[serde(default)]
    expected_revision: Option<i64>,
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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectNameUpdateRequest {
    name: String,
    expected_revision: i64,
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
        HeaderValue::from_static("GET,POST,PUT,PATCH,DELETE,OPTIONS"),
    );
    headers.insert(
        "access-control-allow-headers",
        HeaderValue::from_static(
            "content-type,authorization,x-csrf-token,x-setup-token,x-file-name,x-file-name-encoding",
        ),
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
    serve_secure_with_secrets(
        bind,
        service,
        auth,
        Arc::new(PlatformSecretStore::default()),
    )
    .await
}

pub async fn serve_secure_with_secrets(
    bind: SocketAddr,
    service: RuntimeService,
    auth: WebAuth,
    secrets: Arc<PlatformSecretStore>,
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
    axum::serve(listener, secure_router_with_secrets(service, auth, secrets))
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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RewriteGenerationRequest {
    project_id: EntityId,
    source_id: EntityId,
    source_revision: i64,
    split_revision: i64,
    plan: RewritePlan,
    chapters: Vec<RewriteGenerationChapter>,
}

/// A model-produced planning result is deliberately separate from the source
/// bound rewrite plan.  The model may suggest grouping and budgets, but it
/// never owns coordinates, source text, or window identity.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RewriteAllocationRequest {
    project_id: EntityId,
    source_id: EntityId,
    source_revision: i64,
    split_revision: i64,
    plan: RewritePlan,
    chapters: Vec<RewriteGenerationChapter>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RewriteAllocationBudget {
    window_id: String,
    target_delta: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RewriteAllocationGroup {
    window_ids: Vec<String>,
    budgets: Vec<RewriteAllocationBudget>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RewriteAllocationModelResponse {
    groups: Vec<RewriteAllocationGroup>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RewriteAllocationResponse {
    groups: Vec<RewriteAllocationGroup>,
    plan: RewritePlan,
    budget: Option<renovel_domain::RewriteBudgetSnapshot>,
}

/// Generation carries the immutable chapter contract plus the read-only
/// summary/identification context that the model needs to understand how the
/// individual windows fit into the chapter.  The planner and publisher keep
/// using `RewriteChapter`; these fields are prompt context only and are never
/// trusted for coordinates or publication.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RewriteGenerationChapter {
    #[serde(flatten)]
    chapter: RewriteChapter,
    #[serde(default)]
    title: String,
    #[serde(default)]
    summary: serde_json::Value,
    #[serde(default)]
    rewrite_reason: serde_json::Value,
}

/// Keep provider-facing rewrite requests comfortably below the default model
/// context budget.  The immutable planner and publisher still receive the
/// complete chapter; only the read-only prompt context is divided into parts.
const REWRITE_PART_MAX_CHARS: usize = 6_000;

#[derive(Debug, Clone)]
struct RewriteModelPart {
    plan: RewritePlan,
    chapters: Vec<RewriteGenerationChapter>,
}

/// Partition rewrite prompt context with the same natural-boundary splitter
/// used by summary/scene identification. Window coordinates remain global
/// byte ranges, so publication continues to validate against the immutable
/// full chapter text.
fn rewrite_model_parts(
    plan: &RewritePlan,
    chapters: &[RewriteGenerationChapter],
) -> Result<Vec<RewriteModelPart>, String> {
    let mut result = Vec::new();
    for chapter in chapters {
        let windows = plan
            .windows
            .iter()
            .filter(|window| window.chapter_id == chapter.chapter.chapter_id)
            .cloned()
            .collect::<Vec<_>>();
        if windows.is_empty() {
            continue;
        }
        let text_parts = split_text_balanced(&chapter.chapter.text, REWRITE_PART_MAX_CHARS);
        let part_count = text_parts.len();
        for (part_index, text_part) in text_parts.iter().copied().enumerate() {
            let part_windows = windows
                .iter()
                .filter(|window| {
                    window.start_byte >= text_part.start_byte
                        && window.start_byte < text_part.end_byte
                })
                .cloned()
                .collect::<Vec<_>>();
            if part_windows.is_empty() {
                continue;
            }
            let target_delta = part_windows
                .iter()
                .map(|window| window.target_delta)
                .sum::<usize>();
            let mut part_plan = plan.clone();
            part_plan.plan_id = format!("{}:part:{}", plan.plan_id, result.len() + 1);
            part_plan.target_delta = target_delta;
            part_plan.total_target_delta = target_delta;
            part_plan.windows = part_windows;

            let mut part_chapter = chapter.clone();
            let base_title = if part_chapter.title.trim().is_empty() {
                part_chapter.chapter.chapter_id.clone()
            } else {
                part_chapter.title.trim().to_owned()
            };
            if part_count > 1 {
                part_chapter.title =
                    format!("{base_title}（第{}部分/{}）", part_index + 1, part_count);
            }
            part_chapter.chapter.text = text_part.text(&chapter.chapter.text).to_owned();
            result.push(RewriteModelPart {
                plan: part_plan,
                chapters: vec![part_chapter],
            });
        }
    }
    if result.is_empty() && !plan.windows.is_empty() {
        return Err("rewrite windows do not belong to any chapter part".to_owned());
    }
    Ok(result)
}

/// This is the generic execution contract that the original FleshOut rewrite
/// pipeline added outside the editable template.  Keep it adult-neutral: the
/// project template remains the only source of style/content-specific rules.
/// The output section is adapted to RENovel's source-bound replacements
/// contract instead of importing FleshOut's anchor/expanded response shape.
const FLESHOUT_REWRITE_CORE: &str = r#"你是一名专业的小说定点扩写编辑。
你的核心任务是在保持章节整体结构和非目标内容不变的前提下，对原文被识别为关键扩写点的简略描写进行深度细节填充。

## 核心操作准则
1. 精准锚定：根据改写类别，在每个已批准窗口中锁定最需要发挥的简略描写片段，不得扩出窗口。
2. 定点扩充：针对锁定片段进行充分扩写，遵循通用要求和类别特定要求。
3. 非目标冻结：除已批准窗口外，原文其他部分必须逐字保留，严禁润色或重塑。
4. 无缝缝合：扩写内容必须与窗口前后文自然衔接，保持原有叙事视角和事实。

## 输出要求
只输出一个 JSON 对象，不要 Markdown 或前言：
{"replacements":[{"windowId":"窗口 ID","replacement":"完整替换文本"}]}
每个 windowId 必须来自已批准窗口且只出现一次；replacement 必须是该窗口的完整替换内容，窗口外正文由程序逐字保留。"#;

/// Some imported FleshOut templates still contain the old `anchor/expanded`
/// response contract.  reNovel publishes source-bound `replacements[]`
/// patches instead, so put a short application-owned override after all
/// editable template/category guidance.  This resolves only the transport
/// shape and source-freeze contract; style and content rules stay in the
/// editable template/category prompts.
const RENOVEL_REWRITE_OUTPUT_OVERRIDE: &str = r#"【reNovel 输出协议覆盖】
本次调用只接受并只返回 {"replacements":[{"windowId":"窗口 ID","replacement":"完整替换文本"}]}；模板中旧应用的 anchor/expanded 示例不适用于本次请求，不得返回 anchor/expanded，也不得增加其他字段。窗口外原文继续逐字冻结。"#;

/// This protocol is intentionally short and adult-neutral.  It is injected by
/// the application only for multi-window chapters; editable templates remain
/// the source of style and content rules.
const REWRITE_ALLOCATION_CORE: &str = r#"本次只做章节字数分配，不写正文。根据章节总结、识别依据和场景内容，为每个已批准窗口分配新增字数。所有窗口初始预算之和必须等于本章计划总数，预算为非负整数。不要自行应用每场景上下限，程序会在分配完成后统一调整。只可将属于同一连续事件且重叠或相接的窗口分组；分组不合并窗口预算，每个 windowId 恰好出现一次。"#;

const RENOVEL_ALLOCATION_OUTPUT_OVERRIDE: &str = r#"【reNovel 字数分配协议】
返回 groups/windowIds/budgets；targetDelta 是模型为该窗口分配的初始新增字数，允许为零，所有窗口的总和必须等于本章计划总数。不得改变窗口身份、坐标或原文。"#;

/// Plan multi-window chapters with one short provider call.  The response is
/// validated against the immutable deterministic plan before the UI can use
/// any grouping or budget.  Single-window chapters can skip this route.
async fn allocate_rewrite(
    State(state): State<AppState>,
    Json(request): Json<RewriteAllocationRequest>,
) -> Response {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "rewrite storage is not configured"})),
        )
            .into_response();
    };
    let storage = wizard.storage();
    let snapshot = if let Some(settings) = state.service.settings() {
        match settings.execution_snapshot(request.project_id) {
            Ok(snapshot) => snapshot,
            Err(error) => return settings_error_response(error).into_response(),
        }
    } else {
        match storage.get_project_snapshot(request.project_id) {
            Ok(snapshot) => snapshot,
            Err(error) => return storage_error_response(error).into_response(),
        }
    };
    if snapshot.source_id != request.source_id
        || snapshot.source_revision != request.source_revision
        || snapshot.split_revision != request.split_revision
        || request.plan.source_revision != request.source_revision
        || request.plan.split_revision != request.split_revision
    {
        return (
            StatusCode::CONFLICT,
            Json(json!({"error": "rewrite request does not match the project snapshot"})),
        )
            .into_response();
    }
    let allocation_mode = match runtime_core::rewrite_allocation_mode(&snapshot.config_json) {
        Ok(mode) => mode,
        Err(error) => {
            return (StatusCode::BAD_REQUEST, Json(json!({"error": error}))).into_response();
        }
    };
    if request.plan.windows.len() <= 1
        || allocation_mode == renovel_domain::RewriteAllocationMode::Proportional
    {
        let source = if request.plan.windows.len() <= 1 {
            "single_scene"
        } else {
            "proportional"
        };
        let groups = if allocation_mode == renovel_domain::RewriteAllocationMode::Proportional {
            let allocations = match runtime_core::proportional_rewrite_allocations(&request.plan) {
                Ok(allocations) => allocations,
                Err(error) => {
                    return (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        Json(json!({"error": error})),
                    )
                        .into_response();
                }
            };
            request
                .plan
                .windows
                .iter()
                .map(|window| RewriteAllocationGroup {
                    window_ids: vec![window.window_id.clone()],
                    budgets: vec![RewriteAllocationBudget {
                        window_id: window.window_id.clone(),
                        target_delta: allocations[&window.window_id],
                    }],
                })
                .collect()
        } else {
            default_rewrite_allocation(&request.plan)
        };
        return finalized_allocation_response(
            &request.plan,
            groups,
            &snapshot,
            source,
            allocation_mode,
        );
    }
    // Scene grouping/budget allocation belongs to the summary model role;
    // only the subsequent replacement call uses the rewrite role.
    let summary_model_id = snapshot_role_model_id(&snapshot, "summary");
    let summary_model_config = snapshot_role_model_config(&snapshot, "summary");
    let summary_config_for_provider = summary_model_config.as_deref().or_else(|| {
        (!snapshot_role_is_explicit(&snapshot, "summary")).then_some(&snapshot.model_config_json)
    });
    let record = match storage.get_model_record(summary_model_id) {
        Ok(record) => record,
        Err(error) => return storage_error_response(error).into_response(),
    };
    let client = match provider_client_for_record_with_config(
        &record,
        &state.secrets,
        summary_config_for_provider,
    ) {
        Ok(client) => Arc::new(client),
        Err(error) => return provider_error_response(error).into_response(),
    };
    let snapshot_value = match serde_json::to_value(&snapshot) {
        Ok(value) => value,
        Err(error) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": format!("snapshot serialization failed: {error}")})),
            )
                .into_response();
        }
    };
    let template = match load_snapshot_template_for_role(storage, &snapshot_value, "summary") {
        Ok(template) => template,
        Err(error) => {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"error": error})),
            )
                .into_response();
        }
    };
    // A newly-created snapshot normally carries the immutable role config.
    // If an older/manual snapshot has only an explicit summary model ID, use
    // that catalog record's config instead of accidentally borrowing the
    // rewrite role's endpoint and model name.
    let model_config_json =
        summary_config_for_provider.unwrap_or(record.model.config_json.as_str());
    let model_config =
        serde_json::from_str::<serde_json::Value>(model_config_json).unwrap_or_else(|_| json!({}));
    let protocol = client.config().protocol;
    let configured_max_tokens = model_config
        .get("maxTokens")
        .or_else(|| model_config.get("max_tokens"))
        .and_then(serde_json::Value::as_u64)
        .map(|value| value.clamp(1, 128_000) as u32)
        .unwrap_or(12_000);
    let model_name = frozen_model_name_from_config(model_config_json)
        .unwrap_or_else(|| record.model.model_id.clone());
    let configured_temperature = configured_temperature_for_model(
        model_config_json,
        &record.model.provider,
        &model_name,
        protocol,
    );
    // Allocation owns the whole chapter budget, even when generation later
    // partitions its context. Never allocate the same chapter in separate calls.
    let parts = vec![RewriteModelPart {
        plan: request.plan.clone(),
        chapters: request.chapters.clone(),
    }];
    let allocation_plan_id = format!("{}:allocation", request.plan.plan_id);
    let generation = match state.rewrite_requests.begin(&allocation_plan_id) {
        Ok(generation) => generation,
        Err(error) => return (StatusCode::CONFLICT, Json(json!({"error": error}))).into_response(),
    };
    let _web_activity = state
        .web_activity
        .as_ref()
        .map(|activity| activity.begin(request.project_id, &request.plan, "allocation"));
    let mut groups = Vec::new();
    let mut allocation_source = "model";
    for part in parts {
        let system_prompt = append_system_prompt_after(
            rewrite_allocation_system_prompt_for_layout(
                &template,
                &part.plan,
                client.config().prompt_cache_layout,
            ),
            &template.system_prompt_after,
        );
        let prompt = rewrite_allocation_prompt_for_layout(
            &part.plan,
            &part.chapters,
            client.config().prompt_cache_layout,
        );
        let template_hash = prompt_template_hash(
            &template,
            PromptCacheRole::RewriteAllocation,
            client.config().prompt_cache_layout,
        );
        let provider_request = ProviderRequest {
            model: model_name.clone(),
            system: Some(system_prompt),
            messages: vec![Message {
                role: MessageRole::User,
                content: prompt,
            }],
            max_tokens: Some(configured_max_tokens),
            temperature: (protocol != Protocol::OpenAiResponses)
                .then_some(configured_temperature)
                .flatten(),
            reasoning_effort: reasoning_effort_from_config(model_config_json),
            response_format: None,
            prompt_cache: prompt_cache_request(
                &client,
                request.project_id,
                &model_name,
                PromptCacheRole::RewriteAllocation,
                &template_hash,
                None,
            ),
        };
        let response = match client.complete(provider_request, &generation.token).await {
            Ok(response) => response,
            Err(error) => return provider_error_response(error).into_response(),
        };
        let part_groups =
            match parse_rewrite_allocation_response(&response.text).and_then(|response| {
                normalize_rewrite_allocation(&part.plan, &part.chapters, &response)
            }) {
                Ok(groups) => groups,
                Err(_) => {
                    allocation_source = "deterministic_fallback";
                    match normalize_rewrite_allocation(
                        &part.plan,
                        &part.chapters,
                        &RewriteAllocationModelResponse {
                            groups: default_rewrite_allocation(&part.plan),
                        },
                    ) {
                        Ok(groups) => groups,
                        Err(error) => {
                            return (StatusCode::BAD_REQUEST, Json(json!({"error": error})))
                                .into_response();
                        }
                    }
                }
            };
        groups.extend(part_groups);
    }
    finalized_allocation_response(
        &request.plan,
        groups,
        &snapshot,
        allocation_source,
        allocation_mode,
    )
}

fn finalized_allocation_response(
    plan: &RewritePlan,
    mut groups: Vec<RewriteAllocationGroup>,
    snapshot: &ProjectSnapshot,
    source: &str,
    allocation_mode: renovel_domain::RewriteAllocationMode,
) -> Response {
    let minimum = match runtime_core::min_scene_expansion_characters(&snapshot.config_json) {
        Ok(value) => value,
        Err(error) => {
            return (StatusCode::BAD_REQUEST, Json(json!({"error": error}))).into_response();
        }
    };
    let maximum = match runtime_core::max_scene_expansion_characters(&snapshot.config_json) {
        Ok(value) => value,
        Err(error) => {
            return (StatusCode::BAD_REQUEST, Json(json!({"error": error}))).into_response();
        }
    };
    let model_config = snapshot_role_model_config(snapshot, "rewrite")
        .unwrap_or_else(|| snapshot.model_config_json.clone());
    let model_config: serde_json::Value =
        serde_json::from_str(&model_config).unwrap_or_else(|_| json!({}));
    let max_output = model_config
        .get("maxTokens")
        .or_else(|| model_config.get("max_tokens"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(12000) as usize;
    let allocations = groups
        .iter()
        .flat_map(|group| group.budgets.iter())
        .map(|budget| (budget.window_id.clone(), budget.target_delta))
        .collect();
    let finalized = match runtime_core::finalize_rewrite_budget_with_mode(
        plan,
        &allocations,
        minimum,
        maximum,
        source,
        allocation_mode,
        max_output,
    ) {
        Ok(plan) => plan,
        Err(error) => {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"error": error})),
            )
                .into_response();
        }
    };
    let targets = finalized
        .windows
        .iter()
        .map(|window| (window.window_id.as_str(), window.target_delta))
        .collect::<HashMap<_, _>>();
    for group in &mut groups {
        for budget in &mut group.budgets {
            budget.target_delta = targets[budget.window_id.as_str()];
        }
    }
    (
        StatusCode::OK,
        Json(RewriteAllocationResponse {
            groups,
            budget: finalized.budget.clone(),
            plan: finalized,
        }),
    )
        .into_response()
}

/// Generate strict replacement text for a source-bound plan with the model
/// frozen in the project snapshot.  Coordinates remain owned by the plan and
/// are never accepted from the provider response.
async fn generate_rewrite(
    State(state): State<AppState>,
    Json(request): Json<RewriteGenerationRequest>,
) -> Response {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "rewrite storage is not configured"})),
        )
            .into_response();
    };
    let storage = wizard.storage();
    let snapshot = if let Some(settings) = state.service.settings() {
        match settings.execution_snapshot(request.project_id) {
            Ok(snapshot) => snapshot,
            Err(error) => return settings_error_response(error).into_response(),
        }
    } else {
        match storage.get_project_snapshot(request.project_id) {
            Ok(snapshot) => snapshot,
            Err(error) => return storage_error_response(error).into_response(),
        }
    };
    if snapshot.source_id != request.source_id
        || snapshot.source_revision != request.source_revision
        || snapshot.split_revision != request.split_revision
        || request.plan.source_revision != request.source_revision
        || request.plan.split_revision != request.split_revision
    {
        return (
            StatusCode::CONFLICT,
            Json(json!({"error": "rewrite request does not match the project snapshot"})),
        )
            .into_response();
    }
    let rewrite_model_id = snapshot_role_model_id(&snapshot, "rewrite");
    let rewrite_model_config = snapshot_role_model_config(&snapshot, "rewrite");
    let record = match storage.get_model_record(rewrite_model_id) {
        Ok(record) => record,
        Err(error) => return storage_error_response(error).into_response(),
    };
    let rewrite_config_for_provider = rewrite_model_config.as_deref().or_else(|| {
        (!snapshot_role_is_explicit(&snapshot, "rewrite")).then_some(&snapshot.model_config_json)
    });
    let client = match provider_client_for_record_with_config(
        &record,
        &state.secrets,
        rewrite_config_for_provider,
    ) {
        Ok(client) => Arc::new(client),
        Err(error) => return provider_error_response(error).into_response(),
    };
    let snapshot_value = match serde_json::to_value(&snapshot) {
        Ok(value) => value,
        Err(error) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": format!("snapshot serialization failed: {error}")})),
            )
                .into_response();
        }
    };
    let template = match load_snapshot_template_for_role(storage, &snapshot_value, "rewrite") {
        Ok(template) => template,
        Err(error) => {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"error": error})),
            )
                .into_response();
        }
    };
    let model_config_json =
        rewrite_config_for_provider.unwrap_or(record.model.config_json.as_str());
    let model_config =
        serde_json::from_str::<serde_json::Value>(model_config_json).unwrap_or_else(|_| json!({}));
    let protocol = client.config().protocol;
    let configured_max_tokens = model_config
        .get("maxTokens")
        .or_else(|| model_config.get("max_tokens"))
        .and_then(serde_json::Value::as_u64)
        .map(|value| value.clamp(1, 128_000) as u32)
        .unwrap_or(12_000);
    let model_name = frozen_model_name_from_config(model_config_json)
        .unwrap_or_else(|| record.model.model_id.clone());
    let configured_temperature = configured_temperature_for_model(
        model_config_json,
        &record.model.provider,
        &model_name,
        protocol,
    );
    let parts = match rewrite_model_parts(&request.plan, &request.chapters) {
        Ok(parts) => parts,
        Err(error) => {
            return (StatusCode::BAD_REQUEST, Json(json!({"error": error}))).into_response();
        }
    };
    let generation = match state.rewrite_requests.begin(&request.plan.plan_id) {
        Ok(generation) => generation,
        Err(error) => return (StatusCode::CONFLICT, Json(json!({"error": error}))).into_response(),
    };
    let _web_activity = state
        .web_activity
        .as_ref()
        .map(|activity| activity.begin(request.project_id, &request.plan, "scene"));
    // Never join a provider thread from an async HTTP handler. Parallel
    // chapters must leave runtime threads available for progress and stop.
    let mut replacements = Vec::new();
    for part in parts {
        if part.plan.total_target_delta > configured_max_tokens as usize {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"error": "场景最终新增目标超过当前模型输出容量"})),
            )
                .into_response();
        }
        let system_prompt = append_system_prompt_after(
            rewrite_system_prompt_for_layout(
                &template,
                &part.plan,
                client.config().prompt_cache_layout,
            ),
            &template.system_prompt_after,
        );
        let prompt = rewrite_prompt_for_layout(
            &part.plan,
            &part.chapters,
            client.config().prompt_cache_layout,
        );
        let template_hash = prompt_template_hash(
            &template,
            PromptCacheRole::RewriteScene,
            client.config().prompt_cache_layout,
        );
        let provider_request = ProviderRequest {
            model: model_name.clone(),
            system: Some(system_prompt),
            messages: vec![Message {
                role: MessageRole::User,
                content: prompt,
            }],
            max_tokens: Some(configured_max_tokens),
            // The original RENovel call preserved the configured temperature
            // on chat-completions requests.  AI2API's Responses gateway
            // rejects an explicit temperature for reasoning models, so only
            // send it on the compatible wire protocols.
            temperature: (protocol != Protocol::OpenAiResponses)
                .then_some(configured_temperature)
                .flatten(),
            reasoning_effort: reasoning_effort_from_config(model_config_json),
            response_format: None,
            prompt_cache: prompt_cache_request(
                &client,
                request.project_id,
                &model_name,
                PromptCacheRole::RewriteScene,
                &template_hash,
                None,
            ),
        };
        let parsed = {
            let mut last_error = None;
            let mut parsed = None;
            for attempt in 0..=1 {
                let response = match client
                    .complete(provider_request.clone(), &generation.token)
                    .await
                {
                    Ok(response) => response,
                    Err(error) => return provider_error_response(error).into_response(),
                };
                match parse_model_response(&response.text) {
                    Ok(value) => {
                        parsed = Some(value);
                        break;
                    }
                    Err(error @ runtime_core::RewriteError::InvalidResponse(_)) if attempt == 0 => {
                        last_error = Some(error);
                        tokio::select! {
                            _ = generation.token.cancelled() => {
                                return provider_error_response(ProviderError::Cancelled).into_response();
                            }
                            _ = tokio::time::sleep(Duration::from_millis(500)) => {}
                        }
                    }
                    Err(error) => {
                        last_error = Some(error);
                        break;
                    }
                }
            }
            match parsed {
                Some(value) => value,
                None => {
                    let error = last_error.expect("rewrite response parse error");
                    return (
                        StatusCode::BAD_GATEWAY,
                        Json(json!({"error": format!("provider rewrite response was invalid: {error}"), "kind": "format_error"})),
                    )
                        .into_response();
                }
            }
        };
        replacements.extend(parsed.replacements);
    }
    (StatusCode::OK, Json(json!({"replacements": replacements}))).into_response()
}

fn default_rewrite_allocation(plan: &RewritePlan) -> Vec<RewriteAllocationGroup> {
    plan.windows
        .iter()
        .map(|window| RewriteAllocationGroup {
            window_ids: vec![window.window_id.clone()],
            budgets: vec![RewriteAllocationBudget {
                window_id: window.window_id.clone(),
                target_delta: window.target_delta,
            }],
        })
        .collect()
}

fn rewrite_category_prompt_sections(template: &TemplateDocument) -> Vec<String> {
    let mut category_ids = if template.identification.categories.is_empty() {
        template
            .rewriting
            .category_prompts
            .keys()
            .cloned()
            .collect::<Vec<_>>()
    } else {
        template
            .identification
            .categories
            .iter()
            .filter(|category| category.enabled)
            .map(|category| category.id.clone())
            .collect::<Vec<_>>()
    };
    category_ids.sort();
    category_ids.dedup();
    category_ids
        .into_iter()
        .filter_map(|category_id| {
            template
                .rewriting
                .category_prompts
                .get(&category_id)
                .filter(|prompt| !prompt.trim().is_empty())
                .map(|prompt| format!("## 场景分类规则：{category_id}\n{}", prompt.trim()))
        })
        .collect()
}

fn rewrite_allocation_system_prompt(template: &TemplateDocument, plan: &RewritePlan) -> String {
    let mut sections = Vec::new();
    if !template.system_prompt.trim().is_empty() {
        sections.push(template.system_prompt.trim().to_owned());
    }
    sections.push(format!("## 内置场景规划协议\n{REWRITE_ALLOCATION_CORE}"));
    if !template.rewriting.common_prompt.trim().is_empty() {
        sections.push(format!(
            "## 通用改写规则（项目模板）\n{}",
            template.rewriting.common_prompt.trim()
        ));
    }
    let mut category_ids = plan
        .windows
        .iter()
        .flat_map(|window| window.category_ids.iter().cloned())
        .collect::<Vec<_>>();
    category_ids.sort();
    category_ids.dedup();
    for category_id in category_ids {
        if let Some(prompt) = template.rewriting.category_prompts.get(&category_id)
            && !prompt.trim().is_empty()
        {
            sections.push(format!("## 场景分类规则：{category_id}\n{}", prompt.trim()));
        }
    }
    sections.push(RENOVEL_ALLOCATION_OUTPUT_OVERRIDE.to_owned());
    sections.join("\n\n")
}

fn rewrite_allocation_system_prompt_stable(
    template: &TemplateDocument,
    _plan: &RewritePlan,
) -> String {
    let mut sections = Vec::new();
    if !template.system_prompt.trim().is_empty() {
        sections.push(template.system_prompt.trim().to_owned());
    }
    sections.push(format!("## 内置场景规划协议\n{REWRITE_ALLOCATION_CORE}"));
    if !template.rewriting.common_prompt.trim().is_empty() {
        sections.push(format!(
            "## 通用改写规则（项目模板）\n{}",
            template.rewriting.common_prompt.trim()
        ));
    }
    sections.extend(rewrite_category_prompt_sections(template));
    sections.push(RENOVEL_ALLOCATION_OUTPUT_OVERRIDE.to_owned());
    sections.join("\n\n")
}

fn rewrite_allocation_system_prompt_for_layout(
    template: &TemplateDocument,
    plan: &RewritePlan,
    layout: PromptCacheLayout,
) -> String {
    match layout {
        PromptCacheLayout::Legacy => rewrite_allocation_system_prompt(template, plan),
        PromptCacheLayout::StableSystemV2 => {
            rewrite_allocation_system_prompt_stable(template, plan)
        }
    }
}

fn append_system_prompt_after(context: String, system_prompt_after: &str) -> String {
    let system_prompt_after = system_prompt_after.trim();
    if system_prompt_after.is_empty() {
        return context;
    }
    if context.trim().is_empty() {
        return system_prompt_after.to_owned();
    }
    format!("{context}\n\n{system_prompt_after}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PromptCacheRole {
    Summary,
    Identification,
    RewriteAllocation,
    RewriteScene,
    Illustration,
    CharacterMerge,
}

impl PromptCacheRole {
    fn as_str(self) -> &'static str {
        match self {
            Self::Summary => "summary",
            Self::Identification => "identification",
            Self::RewriteAllocation => "rewrite_allocation",
            Self::RewriteScene => "rewrite_scene",
            Self::Illustration => "illustration",
            Self::CharacterMerge => "character_merge",
        }
    }
}

fn prompt_cache_layout_label(layout: PromptCacheLayout) -> &'static str {
    match layout {
        PromptCacheLayout::Legacy => "legacy",
        PromptCacheLayout::StableSystemV2 => "stable_system_v2",
    }
}

fn prompt_cache_layout_version(role: PromptCacheRole, layout: PromptCacheLayout) -> &'static str {
    match layout {
        PromptCacheLayout::Legacy => "legacy",
        PromptCacheLayout::StableSystemV2 => match role {
            PromptCacheRole::Summary => "summary-v2",
            PromptCacheRole::Identification => "identification-v2",
            PromptCacheRole::RewriteAllocation => "rewrite-allocation-v2",
            PromptCacheRole::RewriteScene => "rewrite-scene-v2",
            PromptCacheRole::Illustration => "illustration-v2",
            PromptCacheRole::CharacterMerge => "character-merge-v1",
        },
    }
}

fn prompt_cache_sha256_hex(value: impl AsRef<[u8]>) -> String {
    Sha256::digest(value.as_ref())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn prompt_template_hash(
    template: &TemplateDocument,
    role: PromptCacheRole,
    layout: PromptCacheLayout,
) -> String {
    let canonical = json!({
        "schema": "renovel-template-hash-v1",
        "role": role.as_str(),
        "layout": prompt_cache_layout_label(layout),
        "template": template,
    });
    prompt_cache_sha256_hex(
        serde_json::to_vec(&canonical).expect("template identity is serializable"),
    )
}

fn prompt_cache_request(
    client: &ProviderClient<PlatformSecretStore>,
    project_id: EntityId,
    model: &str,
    role: PromptCacheRole,
    template_hash: &str,
    variant_hash: Option<&str>,
) -> Option<PromptCacheRequest> {
    let config = client.config();
    if matches!(
        config.prompt_cache_capability,
        PromptCacheCapability::Disabled
    ) || matches!(
        config.protocol,
        Protocol::AnthropicMessages | Protocol::OpenAiImages | Protocol::LinSeekQueue
    ) || matches!(
        config.prompt_cache_capability,
        PromptCacheCapability::OpenAiNative
    ) && config.protocol != Protocol::OpenAiResponses
    {
        return None;
    }
    let provider_scope = format!(
        "{}|{}|{}|{}|{}|{}",
        config.id,
        config.revision,
        config.base_url.trim_end_matches('/'),
        config.completion_route.as_deref().unwrap_or_default(),
        config.credential_ref,
        config.prompt_cache_scope_id.as_deref().unwrap_or_default(),
    );
    let provider_scope_hash = prompt_cache_sha256_hex(provider_scope);
    let project_scope_hash = prompt_cache_sha256_hex(project_id.to_string());
    let layout_version = prompt_cache_layout_version(role, config.prompt_cache_layout);
    let canonical = json!({
        "namespace": "renovel",
        "schema": "prompt-cache-v2",
        "project_scope_hash": project_scope_hash,
        "provider_scope_hash": provider_scope_hash,
        "model": model,
        "protocol": config.protocol,
        "capability": config.prompt_cache_capability,
        "role": role.as_str(),
        "template_hash": template_hash,
        "layout_version": layout_version,
        "variant_hash": variant_hash.unwrap_or_default(),
    });
    let key = format!(
        "renovel-pc-v2-{}",
        prompt_cache_sha256_hex(
            serde_json::to_vec(&canonical).expect("cache identity is serializable")
        )
    );
    let mut request = PromptCacheRequest::new(key);
    request.role = Some(role.as_str().to_owned());
    request.layout_version = Some(layout_version.to_owned());
    Some(request)
}

fn rewrite_allocation_prompt(plan: &RewritePlan, chapters: &[RewriteGenerationChapter]) -> String {
    rewrite_allocation_prompt_for_layout(plan, chapters, PromptCacheLayout::Legacy)
}

fn rewrite_allocation_prompt_for_layout(
    plan: &RewritePlan,
    chapters: &[RewriteGenerationChapter],
    layout: PromptCacheLayout,
) -> String {
    let stable_layout = layout == PromptCacheLayout::StableSystemV2;
    let chapter_context = chapters
        .iter()
        .map(|chapter| {
            let title = if chapter.title.trim().is_empty() {
                chapter.chapter.chapter_id.as_str()
            } else {
                chapter.title.trim()
            };
            let summary = if chapter.summary.is_null() {
                "（无章节总结）".to_owned()
            } else {
                serde_json::to_string_pretty(&chapter.summary)
                    .unwrap_or_else(|_| chapter.summary.to_string())
            };
            let reasons = if chapter.rewrite_reason.is_null() {
                "（无场景识别结果）".to_owned()
            } else {
                serde_json::to_string_pretty(&chapter.rewrite_reason)
                    .unwrap_or_else(|_| chapter.rewrite_reason.to_string())
            };
            format!(
                "章节标题：{title}\n章节总结（只读）：\n{summary}\n场景识别结果（只读）：\n{reasons}"
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n=== CHAPTER CONTEXT ===\n\n");
    let windows = plan
        .windows
        .iter()
        .map(|window| {
            let categories = if stable_layout {
                "（规则见 system，按本窗口列出的场景分类 ID 应用）".to_owned()
            } else {
                window
                    .category_rules
                    .iter()
                    .filter(|rule| rule.enabled)
                    .map(|rule| format!("{}: {}", rule.name, rule.rule))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            format!(
                "窗口 ID：{}\n字节范围：{}-{}\n原文窗口：\n{}\n前文上下文：\n{}\n后文上下文：\n{}\n场景分类：{}\n场景规则：\n{}",
                window.window_id,
                window.start_byte,
                window.end_byte,
                window.original_text,
                window.preceding_context,
                window.following_context,
                window.category_ids.join(", "),
                categories,
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n--- WINDOW ---\n\n");
    format!(
        "这是一次只做规划的章节调用，不要写改写正文。\n\n本章计划新增字数总预算：{}\n\n## 章节上下文\n{}\n\n## 已批准窗口\n{}\n\n## 输出协议\n只输出合法 JSON，不要 Markdown 或解释：{{\"groups\":[{{\"windowIds\":[\"窗口 ID\"],\"budgets\":[{{\"windowId\":\"窗口 ID\",\"targetDelta\":整数}}]}}]}}。所有窗口 ID 必须恰好出现一次；每个 budgets 必须覆盖所属 group 的全部窗口；所有 targetDelta 必须为非负整数且总和必须等于本章计划总数；不要自行应用场景上下限。",
        plan.total_target_delta, chapter_context, windows,
    )
}

fn parse_rewrite_allocation_response(
    response: &str,
) -> Result<RewriteAllocationModelResponse, String> {
    if response.len() > 1_000_000 {
        return Err("allocation response is too large".to_owned());
    }
    let trimmed = response.trim();
    if let Ok(value) = serde_json::from_str::<RewriteAllocationModelResponse>(trimmed) {
        return Ok(value);
    }
    let bytes = trimmed.as_bytes();
    for start in 0..bytes.len() {
        if bytes[start] != b'{' {
            continue;
        }
        let mut depth = 0usize;
        let mut in_string = false;
        let mut escaped = false;
        for end in start..bytes.len() {
            let byte = bytes[end];
            if in_string {
                if escaped {
                    escaped = false;
                } else if byte == b'\\' {
                    escaped = true;
                } else if byte == b'"' {
                    in_string = false;
                }
                continue;
            }
            match byte {
                b'"' => in_string = true,
                b'{' => depth += 1,
                b'}' => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                    if depth == 0 {
                        if let Ok(value) = serde_json::from_slice::<RewriteAllocationModelResponse>(
                            &bytes[start..=end],
                        ) {
                            return Ok(value);
                        }
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    Err("response is not a valid allocation JSON object".to_owned())
}

fn normalize_rewrite_allocation(
    plan: &RewritePlan,
    chapters: &[RewriteGenerationChapter],
    response: &RewriteAllocationModelResponse,
) -> Result<Vec<RewriteAllocationGroup>, String> {
    if response.groups.is_empty() {
        return Err("groups is empty".to_owned());
    }
    let known = plan
        .windows
        .iter()
        .map(|window| (window.window_id.as_str(), window))
        .collect::<HashMap<_, _>>();
    let chapter_ids = chapters
        .iter()
        .map(|chapter| chapter.chapter.chapter_id.as_str())
        .collect::<HashSet<_>>();
    let mut seen_windows = HashSet::new();
    let mut normalized_groups = Vec::with_capacity(response.groups.len());
    for group in &response.groups {
        if group.window_ids.is_empty() || group.budgets.len() != group.window_ids.len() {
            return Err("each group must contain matching windowIds and budgets".to_owned());
        }
        let mut group_ids = HashSet::new();
        for window_id in &group.window_ids {
            let window = known
                .get(window_id.as_str())
                .ok_or_else(|| format!("unknown windowId {window_id}"))?;
            if !group_ids.insert(window_id.as_str()) || !seen_windows.insert(window_id.as_str()) {
                return Err(format!("duplicate windowId {window_id}"));
            }
            if !chapter_ids.contains(window.chapter_id.as_str()) {
                return Err(format!("window {window_id} has no chapter context"));
            }
        }
        let mut budget_ids = HashSet::new();
        for budget in &group.budgets {
            if !group_ids.contains(budget.window_id.as_str())
                || !budget_ids.insert(budget.window_id.as_str())
            {
                return Err(format!(
                    "budget does not match group window {0}",
                    budget.window_id
                ));
            }
        }
        if budget_ids.len() != group_ids.len() {
            return Err("group budgets do not cover every window".to_owned());
        }
        if group.window_ids.len() > 1 {
            let mut ranges = group
                .window_ids
                .iter()
                .map(|id| {
                    let window = known[id.as_str()];
                    (
                        window.chapter_id.as_str(),
                        window.start_byte,
                        window.end_byte,
                    )
                })
                .collect::<Vec<_>>();
            ranges.sort_by_key(|(_, start, _)| *start);
            for pair in ranges.windows(2) {
                let (left_chapter, _, left_end) = pair[0];
                let (right_chapter, right_start, _) = pair[1];
                if left_chapter != right_chapter || right_start > left_end {
                    return Err(
                        "only overlapping or directly adjacent windows may be grouped".to_owned(),
                    );
                }
            }
        }
        normalized_groups.push(RewriteAllocationGroup {
            window_ids: group.window_ids.clone(),
            budgets: group.budgets.clone(),
        });
    }
    if seen_windows.len() != known.len() {
        return Err("allocation must cover every planned window exactly once".to_owned());
    }
    let allocated_total = response
        .groups
        .iter()
        .flat_map(|group| &group.budgets)
        .try_fold(0usize, |sum, budget| sum.checked_add(budget.target_delta))
        .ok_or_else(|| "allocation total overflow".to_owned())?;
    if allocated_total != plan.target_delta {
        return Err(format!(
            "allocated total {allocated_total} does not match chapter target {}",
            plan.target_delta
        ));
    }
    Ok(normalized_groups)
}

#[cfg(test)]
fn normalize_or_default_rewrite_allocation(
    plan: &RewritePlan,
    chapters: &[RewriteGenerationChapter],
    response_text: &str,
) -> Result<Vec<RewriteAllocationGroup>, String> {
    let fallback = normalize_rewrite_allocation(
        plan,
        chapters,
        &RewriteAllocationModelResponse {
            groups: default_rewrite_allocation(plan),
        },
    )?;
    Ok(parse_rewrite_allocation_response(response_text)
        .and_then(|response| normalize_rewrite_allocation(plan, chapters, &response))
        .unwrap_or(fallback))
}

fn rewrite_prompt(plan: &RewritePlan, chapters: &[RewriteGenerationChapter]) -> String {
    rewrite_prompt_for_layout(plan, chapters, PromptCacheLayout::Legacy)
}

fn rewrite_prompt_for_layout(
    plan: &RewritePlan,
    chapters: &[RewriteGenerationChapter],
    layout: PromptCacheLayout,
) -> String {
    let stable_layout = layout == PromptCacheLayout::StableSystemV2;
    let target_delta = plan.total_target_delta.max(plan.target_delta);
    let chapter_context = chapters
        .iter()
        .map(|chapter| {
            let title = if chapter.title.trim().is_empty() {
                chapter.chapter.chapter_id.as_str()
            } else {
                chapter.title.trim()
            };
            let summary = if chapter.summary.is_null() {
                "（无章节总结）".to_owned()
            } else {
                serde_json::to_string_pretty(&chapter.summary)
                    .unwrap_or_else(|_| chapter.summary.to_string())
            };
            format!(
                "章节标题：{title}\n章节总结（只读）：\n{summary}\n章节完整原文（只读全局上下文，窗口外必须原样保留）：\n{}",
                chapter.chapter.text
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n=== CHAPTER CONTEXT ===\n\n");
    let windows = plan
        .windows
        .iter()
        .map(|window| {
            let categories = if stable_layout {
                "（规则见 system，按本窗口列出的场景分类 ID 应用）".to_owned()
            } else {
                window
                    .category_rules
                    .iter()
                    .filter(|rule| rule.enabled)
                    .map(|rule| format!("{}: {}", rule.name, rule.rule))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            let fixed_facts = window
                .fixed_facts
                .iter()
                .map(|(key, value)| format!("{key}: {value}"))
                .collect::<Vec<_>>()
                .join("\n");
            let approved_evidence = if window.approved_evidence.trim().is_empty() {
                "（无已审核场景证据）"
            } else {
                window.approved_evidence.trim()
            };
            format!(
                "窗口 ID：{}\n本窗口建议净增字符：{}\n场景分类 ID（对应系统规则）：{}\n场景规则：{}\n已批准场景证据（只读，供模型判断本窗口；不是模板规则）：\n{}\n前文上下文（只用于保持连贯，不要改写）：\n{}\n后文上下文（只用于保持连贯，不要改写）：\n{}\n固定事实：\n{}\n原文窗口（只改写这一段，窗口外正文由程序逐字保留）：\n{}",
                window.window_id,
                window.target_delta,
                window.category_ids.join(", "),
                categories,
                approved_evidence,
                window.preceding_context,
                window.following_context,
                fixed_facts,
                window.original_text
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n--- WINDOW ---\n\n");
    format!(
        "这是一次定点扩写调用，只处理下面列出的已批准窗口，不要整体重写章节；本次请求中的每个窗口都必须返回一个 replacement，最终由程序按窗口合并。请按照系统中的项目模板规则和通用定点扩写协议完成小说改写。\n\n## 字数要求\n所有列出 replacement 合并并替换回本章原文后，本章相对原文的净增字符必须至少达到 {target_delta} 个；当本次只列出一个窗口时，该目标就是这个窗口本次调用的最低净增目标。请在不删减窗口事实的前提下，围绕列出的窗口充分扩写，确保达到目标。\n\n## 输出协议\n只输出合法 JSON，格式必须是 {{\"replacements\":[{{\"windowId\":\"窗口 ID\",\"replacement\":\"完整替换文本\"}}]}}，不得输出 Markdown、解释、坐标或其它字段。每个列出的窗口都必须返回且只能返回一个非空 replacement。replacement 是该窗口的完整替换正文；窗口外正文由程序逐字保留。保留事实、人物、叙事顺序和场景边界。\n\n## 章节级只读上下文\n{chapter_context}\n\n## 待改写场景窗口\n{windows}",
        target_delta = target_delta,
        chapter_context = chapter_context,
        windows = windows,
    )
}

/// Keep the project template's system instructions at the highest-priority
/// model channel, then add the original pipeline's generic execution contract
/// before the selected common/category rewrite guidance.  The user message
/// carries only chapter data, scene windows, and the output contract.
fn rewrite_system_prompt(template: &TemplateDocument, plan: &RewritePlan) -> String {
    let mut sections = Vec::new();
    if !template.system_prompt.trim().is_empty() {
        sections.push(template.system_prompt.trim().to_owned());
    }
    if !template.rewriting.common_prompt.trim().is_empty() {
        sections.push(format!(
            "## 通用改写规则（项目模板）\n{}",
            template.rewriting.common_prompt.trim()
        ));
    }
    sections.push(format!("## 通用定点扩写执行协议\n{FLESHOUT_REWRITE_CORE}"));
    let mut category_ids = plan
        .windows
        .iter()
        .flat_map(|window| window.category_ids.iter().cloned())
        .collect::<Vec<_>>();
    category_ids.sort();
    category_ids.dedup();
    for category_id in category_ids {
        if let Some(prompt) = template.rewriting.category_prompts.get(&category_id)
            && !prompt.trim().is_empty()
        {
            sections.push(format!("## 场景分类规则：{category_id}\n{}", prompt.trim()));
        }
    }
    sections.push(RENOVEL_REWRITE_OUTPUT_OVERRIDE.to_owned());
    sections.join("\n\n")
}

fn rewrite_system_prompt_stable(template: &TemplateDocument, _plan: &RewritePlan) -> String {
    let mut sections = Vec::new();
    if !template.system_prompt.trim().is_empty() {
        sections.push(template.system_prompt.trim().to_owned());
    }
    if !template.rewriting.common_prompt.trim().is_empty() {
        sections.push(format!(
            "## 通用改写规则（项目模板）\n{}",
            template.rewriting.common_prompt.trim()
        ));
    }
    sections.push(format!("## 通用定点扩写执行协议\n{FLESHOUT_REWRITE_CORE}"));
    sections.extend(rewrite_category_prompt_sections(template));
    sections.push(RENOVEL_REWRITE_OUTPUT_OVERRIDE.to_owned());
    sections.join("\n\n")
}

fn rewrite_system_prompt_for_layout(
    template: &TemplateDocument,
    plan: &RewritePlan,
    layout: PromptCacheLayout,
) -> String {
    match layout {
        PromptCacheLayout::Legacy => rewrite_system_prompt(template, plan),
        PromptCacheLayout::StableSystemV2 => rewrite_system_prompt_stable(template, plan),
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
        Ok(()) => match state.rewrite_requests.cancel(&plan_id) {
            Ok(()) => (StatusCode::OK, Json(json!({ "cancelled": true }))),
            Err(error) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": error })),
            ),
        },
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

/// Compact project read model used by the legacy iframe workbench.  This is
/// deliberately separate from the compatibility `/api/projects` endpoint so
/// older clients can keep their existing payload while new clients avoid the
/// per-project workspace/settings fan-out.
async fn list_project_catalog(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "project storage is not configured"})),
        )
            .into_response();
    };
    let storage = Arc::clone(wizard.storage());
    let result = tokio::task::spawn_blocking(move || storage.list_project_catalog()).await;
    match result {
        Ok(Ok(records)) => {
            let illustrations =
                runtime_core::IllustrationService::new(Arc::clone(wizard.storage()));
            let projects = records
                .into_iter()
                .map(|record| {
                    // A Web retry is owned by the browser execution lease and
                    // may not change the summary run row. Include that live
                    // process state in the catalog so another page cannot
                    // show the same project as pending while it is running.
                    let web_activity_running = state
                        .web_activity
                        .as_ref()
                        .is_some_and(|activity| !activity.tasks(record.project.id).is_empty());
                    let web_lease_running = state
                        .web_execution
                        .as_ref()
                        .is_some_and(|leases| leases.is_active(record.project.id));
                    let running = record.has_running_task || web_activity_running || web_lease_running;
                    let current_stage = if web_activity_running || web_lease_running {
                        4
                    } else {
                        record.checkpoint_stage.unwrap_or(if record.latest_process_stage.as_deref() == Some("identification") { 3 } else { 2 })
                    };
                    json!({
                        "id": record.project.id,
                        "cover": illustrations.get_cover(record.project.id).ok().flatten(),
                        "thumbnailCrop": illustrations.get_cover_crop(record.project.id).ok(),
                        "name": record.project.name,
                        "createdAt": record.project.created_at,
                        "updatedAt": record.project.updated_at,
                        "revision": record.project.revision,
                        "chapterCount": record.chapter_count,
                        "rewrittenChapterCount": record.rewritten_chapter_count,
                        "summaryCompletedCount": record.summary_completed_count,
                        "identificationCompletedCount": record.identification_completed_count,
                        "runStatus": if running { Some("running") } else { record.latest_run_status.as_deref() },
                        "processStage": record.latest_process_stage,
                        "hasRunningTask": running,
                        "currentStage": current_stage,
                        "processingMode": record.processing_mode,
                        "concurrency": record.concurrency,
                        "targetCharacters": record.target_characters,
                        "autoRetryCount": record.auto_retry_count,
                    })
                })
                .collect::<Vec<_>>();
            conditional_json(json!({"projects": projects}), &headers)
        }
        Ok(Err(error)) => storage_error_response(error).into_response(),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": format!("catalog worker failed: {error}")})),
        )
            .into_response(),
    }
}

fn conditional_json(payload: serde_json::Value, headers: &HeaderMap) -> Response {
    let bytes = serde_json::to_vec(&payload).expect("JSON value serialization");
    let etag = format!("\"{}\"", sha256_hex(&bytes));
    let matched = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(',')
                .any(|tag| tag.trim().trim_start_matches("W/") == etag || tag.trim() == "*")
        });
    let mut response = if matched {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        ([(header::CONTENT_TYPE, "application/json")], bytes).into_response()
    };
    response.headers_mut().insert(
        header::ETAG,
        HeaderValue::from_str(&etag).expect("hash ETag"),
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-cache"),
    );
    response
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
            let snapshot = state
                .service
                .settings()
                .and_then(|settings| settings.execution_snapshot(project_id).ok())
                .or_else(|| wizard.storage().get_project_snapshot(project_id).ok());
            (
                StatusCode::OK,
                Json(json!(ProjectPayload { project, snapshot })),
            )
        }
        Err(error) => storage_error_response(error),
    }
}

async fn update_project(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(request): Json<ProjectNameUpdateRequest>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "project storage is not configured"})),
        );
    };
    let name = request.name.trim();
    if name.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "project name is required"})),
        );
    }
    if name.chars().count() > 120 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "project name must be at most 120 characters"})),
        );
    }
    match wizard
        .storage()
        .update_project_name(project_id, request.expected_revision, name)
    {
        Ok(project) => (StatusCode::OK, Json(json!({"project": project}))),
        Err(error) => storage_error_response(error),
    }
}

async fn delete_project(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "project storage is not configured"})),
        )
            .into_response();
    };
    let storage = Arc::clone(wizard.storage());
    match tokio::task::spawn_blocking(move || storage.delete_project(project_id)).await {
        Ok(Ok(())) => {
            state.project_cleanup_wake.notify_one();
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(Err(error)) => storage_error_response(error).into_response(),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": format!("项目删除任务中断：{error}")})),
        )
            .into_response(),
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

async fn export_statistics(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(request): Json<runtime_core::ExportRequest>,
) -> impl IntoResponse {
    if request.project_id != project_id {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "export project does not match route"})),
        );
    }
    // Parsing/counting a large book must not block unrelated reader requests.
    match tokio::task::spawn_blocking(move || {
        state
            .service
            .export()
            .map(|export| export.overview(&request))
    })
    .await
    {
        Ok(Some(Ok(statistics))) => (StatusCode::OK, Json(json!({"statistics": statistics}))),
        Ok(Some(Err(error))) => export_error_response(error),
        Ok(None) => (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "export storage is not configured"})),
        ),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": format!("export statistics worker failed: {error}")})),
        ),
    }
}

async fn create_export(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Query(query): Query<CompactSourceQuery>,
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
        Ok(result) if query.compact => {
            // Download binary files separately; JSON byte arrays and the frozen
            // novel snapshot used to multiply every export's network payload.
            let artifacts: Vec<_> = result.artifacts.iter().map(|artifact| {
                let filename = match artifact.format.as_str() {
                    "merged_txt" => "renovel-export.txt",
                    "merged_epub" => "renovel-export.epub",
                    "chapters_zip" => "renovel-export-chapters.zip",
                    "summary_markdown" => "renovel-export-summary.md",
                    _ => "renovel-export-summary.json",
                };
                json!({"filename": artifact.filename, "format": artifact.format,
                    "byteLen": artifact.byte_len, "sha256": artifact.sha256,
                    "downloadPath": format!("/api/exports/{}/files/{filename}", result.snapshot.id)})
            }).collect();
            (
                StatusCode::CREATED,
                Json(json!({"result": {"artifacts": artifacts}})),
            )
        }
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
    if let Some(wizard) = state.service.wizard() {
        if let Err(message) =
            illustrations::validate_text_defaults(wizard.storage(), &payload.provider_json)
                .and_then(|()| videos::validate_defaults(wizard.storage(), &payload.provider_json))
        {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"error":message})),
            );
        }
    }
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

/// Fence durable execution state for an explicit workbench start.
///
/// Native startup recovery runs when the service is constructed, but a
/// legacy workbench can be restarted inside the same server process.  Keep
/// this project-scoped endpoint idempotent so every processing mode can clear
/// stale summary/rewrite markers before it resumes its durable checkpoints.
async fn recover_project_execution(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Query(query): Query<ExecutionRecoveryQuery>,
) -> impl IntoResponse {
    let Some(summary) = state.service.summary() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "summary storage is not configured"})),
        );
    };
    let recovered = if query.reset_retries {
        summary
            .storage()
            .restart_project_execution_state(project_id)
    } else {
        summary
            .storage()
            .recover_project_execution_state(project_id, query.force)
    };
    match recovered {
        Ok(recovered) => (StatusCode::OK, Json(json!({"recovered": recovered}))),
        Err(error) => storage_error_response(error),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkbenchCheckpointRequest {
    source_id: EntityId,
    source_revision: i64,
    split_revision: i64,
    stage: i64,
}

async fn get_workbench_checkpoint(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "project storage is not configured"})),
        );
    };
    match wizard.storage().workbench_checkpoint(project_id) {
        Ok(checkpoint) => (StatusCode::OK, Json(json!({"checkpoint": checkpoint}))),
        Err(error) => storage_error_response(error),
    }
}

async fn save_workbench_checkpoint(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(request): Json<WorkbenchCheckpointRequest>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "project storage is not configured"})),
        );
    };
    match wizard.storage().save_workbench_checkpoint(
        project_id,
        request.source_id,
        request.source_revision,
        request.split_revision,
        request.stage,
    ) {
        Ok(checkpoint) => (StatusCode::OK, Json(json!({"checkpoint": checkpoint}))),
        Err(error) => storage_error_response(error),
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RewriteCheckpointQuery {
    #[serde(default)]
    project_id: Option<EntityId>,
    source_id: EntityId,
    source_revision: i64,
    split_revision: i64,
    #[serde(default)]
    chapter_id: Option<String>,
    #[serde(default)]
    window_id: Option<String>,
    #[serde(default)]
    kind: Option<String>,
}

fn rewrite_checkpoint_scope_error(message: impl Into<String>) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error": message.into()})),
    )
        .into_response()
}

fn read_rewrite_checkpoints(
    state: &AppState,
    project_id: EntityId,
    query: RewriteCheckpointQuery,
) -> Response {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "project storage is not configured"})),
        )
            .into_response();
    };
    match wizard.storage().list_rewrite_checkpoints(
        project_id,
        query.source_id,
        query.source_revision,
        query.split_revision,
        query.chapter_id.as_deref(),
        query.window_id.as_deref(),
        query.kind.as_deref(),
    ) {
        Ok(checkpoints) => {
            (StatusCode::OK, Json(json!({"checkpoints": checkpoints}))).into_response()
        }
        Err(error) => storage_error_response(error).into_response(),
    }
}

async fn get_rewrite_checkpoints(
    State(state): State<AppState>,
    Query(query): Query<RewriteCheckpointQuery>,
) -> Response {
    let Some(project_id) = query.project_id else {
        return rewrite_checkpoint_scope_error("projectId is required");
    };
    read_rewrite_checkpoints(&state, project_id, query)
}

async fn get_project_rewrite_checkpoints(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Query(mut query): Query<RewriteCheckpointQuery>,
) -> Response {
    query.project_id = Some(project_id);
    read_rewrite_checkpoints(&state, project_id, query)
}

fn save_rewrite_checkpoint_inner(
    state: &AppState,
    project_id: EntityId,
    mut request: RewriteCheckpointUpsert,
) -> Response {
    if request.project_id != project_id {
        return rewrite_checkpoint_scope_error("projectId does not match the request path");
    }
    request.project_id = project_id;
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "project storage is not configured"})),
        )
            .into_response();
    };
    match wizard.storage().upsert_rewrite_checkpoint(&request) {
        Ok(checkpoint) => (StatusCode::OK, Json(json!({"checkpoint": checkpoint}))).into_response(),
        Err(error) => storage_error_response(error).into_response(),
    }
}

async fn save_rewrite_checkpoint(
    State(state): State<AppState>,
    Json(request): Json<RewriteCheckpointUpsert>,
) -> Response {
    save_rewrite_checkpoint_inner(&state, request.project_id, request)
}

async fn save_project_rewrite_checkpoint(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(request): Json<RewriteCheckpointUpsert>,
) -> Response {
    save_rewrite_checkpoint_inner(&state, project_id, request)
}

fn delete_rewrite_checkpoints_inner(
    state: &AppState,
    project_id: EntityId,
    query: RewriteCheckpointQuery,
) -> Response {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "project storage is not configured"})),
        )
            .into_response();
    };
    match wizard.storage().delete_rewrite_checkpoints(
        project_id,
        query.source_id,
        query.source_revision,
        query.split_revision,
        query.chapter_id.as_deref(),
        query.window_id.as_deref(),
        query.kind.as_deref(),
    ) {
        Ok(deleted) => (StatusCode::OK, Json(json!({"deleted": deleted}))).into_response(),
        Err(error) => storage_error_response(error).into_response(),
    }
}

async fn delete_rewrite_checkpoints(
    State(state): State<AppState>,
    Query(query): Query<RewriteCheckpointQuery>,
) -> Response {
    let Some(project_id) = query.project_id else {
        return rewrite_checkpoint_scope_error("projectId is required");
    };
    delete_rewrite_checkpoints_inner(&state, project_id, query)
}

async fn delete_project_rewrite_checkpoints(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Query(mut query): Query<RewriteCheckpointQuery>,
) -> Response {
    query.project_id = Some(project_id);
    delete_rewrite_checkpoints_inner(&state, project_id, query)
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

#[derive(Deserialize, Default)]
struct ExportDownloadQuery {
    filename: Option<String>,
}

fn export_download_disposition(filename: &str, requested_name: Option<&str>) -> HeaderValue {
    let fallback = format!("attachment; filename=\"{filename}\"");
    let Some(name) = requested_name else {
        return HeaderValue::from_str(&fallback).expect("validated export filename");
    };
    let extension = filename.rsplit('.').next().unwrap_or_default();
    let clean: String = name
        .chars()
        .filter(|character| !character.is_control() && !"/\\<>:\"|?*".contains(*character))
        .take(200)
        .collect();
    if !clean.ends_with(&format!(".{extension}")) {
        return HeaderValue::from_str(&fallback).expect("validated export filename");
    }
    let encoded: String = clean.bytes().map(|byte| format!("%{byte:02X}")).collect();
    HeaderValue::from_str(&format!("{fallback}; filename*=UTF-8''{encoded}"))
        .expect("percent-encoded download name is ASCII")
}

async fn download_export_file(
    State(state): State<AppState>,
    Path((snapshot_id, filename)): Path<(EntityId, String)>,
    Query(query): Query<ExportDownloadQuery>,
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
        merged_epub: extension == Some("epub"),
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
        export_download_disposition(&filename, query.filename.as_deref()),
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
        )
            .into_response();
    };
    let request = match bind_summary_request(&state, project_id, request) {
        Ok(request) => request,
        Err(error) => return settings_error_response(error).into_response(),
    };
    match summary.start(project_id, request) {
        Ok(run) => (StatusCode::CREATED, Json(json!({"run": run}))).into_response(),
        Err(error) => summary_error_response(error).into_response(),
    }
}

/// Replace the browser-provided creation snapshot with the current project
/// settings when a new summary run is created. Existing summary runs retain
/// their own serialized snapshot and therefore continue to use the model that
/// was active when they started.
fn bind_summary_request(
    state: &AppState,
    project_id: EntityId,
    mut request: SummaryRunRequest,
) -> Result<SummaryRunRequest, runtime_core::SettingsError> {
    let Some(settings) = state.service.settings() else {
        return Ok(request);
    };
    let snapshot = match settings.execution_snapshot(project_id) {
        Ok(snapshot) => snapshot,
        // Older/manual projects can own a source without an immutable wizard
        // snapshot. Preserve their caller-provided summary request instead of
        // turning a settings refresh into a 404; new wizard projects always
        // take the effective snapshot branch above.
        Err(runtime_core::SettingsError::Storage(renovel_storage::StorageError::NotFound {
            ..
        })) => return Ok(request),
        Err(error) => return Err(error),
    };
    request.source_id = snapshot.source_id;
    request.source_revision = snapshot.source_revision;
    request.split_revision = snapshot.split_revision;
    request.snapshot_json = serde_json::to_string(&snapshot).map_err(|error| {
        runtime_core::SettingsError::InvalidJson {
            group: "snapshot".to_owned(),
            message: error.to_string(),
        }
    })?;
    Ok(request)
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
        Ok(mut runs) => {
            // The workbench polls this collection endpoint while a summary
            // worker is running. Reconcile the latest read model here so a
            // batch whose last chapter settled between polls cannot leave
            // the client on a stale `running` status until it opens the
            // detail endpoint.
            if let Some(run) = runs.last()
                && matches!(run.status.as_str(), "running" | "stopping")
            {
                let _ = summary.storage().reconcile_summary_run(run.id);
                if let Ok(refreshed) = summary.storage().list_summary_runs(project_id) {
                    runs = refreshed;
                }
            }
            (StatusCode::OK, Json(json!({"runs": runs})))
        }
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
    body: Bytes,
) -> impl IntoResponse {
    let Some(summary) = state.service.summary() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "summary storage is not configured"})),
        );
    };
    let request = if body.is_empty() {
        SummaryProcessRequest::default()
    } else {
        match serde_json::from_slice::<SummaryProcessRequest>(&body) {
            Ok(request) => request,
            Err(_) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({"error": "summary process request is invalid JSON"})),
                );
            }
        }
    };
    // A user-triggered recovery after a provider/network failure must be able
    // to use the current project binding. The original run snapshot remains
    // the source/split/template boundary, while this explicit flag refreshes
    // only the provider/model credentials that may have changed or become
    // unreachable during the interrupted run.
    let service = if request.use_current_model {
        match summary_model_for_current_project(summary, &state, run_id) {
            Ok(Some(model)) => summary.using_model(model),
            Ok(None) => summary.using_model(Arc::new(DeterministicSummaryModel)),
            Err(error) => return summary_error_response(error),
        }
    } else {
        match summary_model_for_run(summary, &state.secrets, run_id) {
            Ok(Some(model)) => summary.using_model(model),
            Ok(None) => summary.using_model(Arc::new(DeterministicSummaryModel)),
            Err(error) => return summary_error_response(error),
        }
    };
    let activity = match state.background_work.begin() {
        Ok(activity) => activity,
        Err(error) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"error":error})),
            );
        }
    };
    let automatic_mode = state
        .service
        .settings()
        .and_then(|settings| {
            summary
                .storage()
                .get_summary_run(run_id)
                .ok()
                .and_then(|run| settings.get(run.project_id).ok())
        })
        .and_then(|settings| {
            serde_json::from_str::<serde_json::Value>(&settings.strategy_json).ok()
        })
        .and_then(|strategy| {
            strategy
                .get("processingMode")
                .or_else(|| strategy.get("processing_mode"))
                .and_then(serde_json::Value::as_str)
                .map(|mode| matches!(mode, "automatic" | "auto"))
        });
    let result = tokio::task::spawn_blocking(move || {
        let _activity = activity;
        service.run_stage_for_chapters_with_mode(
            run_id,
            request.stage,
            &request.chapter_ids,
            automatic_mode,
        )
    })
    .await;
    match result {
        Ok(Ok(value)) => (StatusCode::OK, Json(json!(value))),
        Ok(Err(error)) => summary_error_response(error),
        Err(error) => summary_error_response(SummaryError::Model(SummaryModelError::Transport(
            format!("summary worker failed: {error}"),
        ))),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SummaryProcessRequest {
    #[serde(default)]
    stage: SummaryProcessStage,
    #[serde(default, rename = "chapterIds")]
    chapter_ids: Vec<String>,
    #[serde(default, rename = "useCurrentModel")]
    use_current_model: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SummaryChapterRegenerateRequest {
    #[serde(default)]
    use_current_model: bool,
    #[serde(default)]
    identification_only: bool,
    #[serde(default)]
    stage: Option<SummaryProcessStage>,
}

fn summary_model_for_run(
    summary: &runtime_core::SummaryService,
    secrets: &Arc<PlatformSecretStore>,
    run_id: EntityId,
) -> Result<Option<Arc<dyn SummaryModel>>, SummaryError> {
    summary_model_for_run_with_provider_snapshot(summary, secrets, run_id, None)
}

/// Resolve a retry model from the current project settings without changing
/// the run's immutable input/template snapshot. This is intentionally used
/// only by the explicit `useCurrentModel` retry path.
fn summary_model_for_current_project(
    summary: &runtime_core::SummaryService,
    state: &AppState,
    run_id: EntityId,
) -> Result<Option<Arc<dyn SummaryModel>>, SummaryError> {
    let run = summary.storage().get_summary_run(run_id)?;
    let Some(settings) = state.service.settings() else {
        return summary_model_for_run(summary, &state.secrets, run_id);
    };
    let snapshot = settings
        .execution_snapshot(run.project_id)
        .map_err(|error| {
            SummaryError::Model(SummaryModelError::Transport(format!(
                "summary retry settings unavailable: {error}"
            )))
        })?;
    if snapshot.source_id != run.source_id
        || snapshot.source_revision != run.source_revision
        || snapshot.split_revision != run.split_revision
    {
        return Err(SummaryError::SourceChanged);
    }
    summary_model_for_run_with_provider_snapshot(summary, &state.secrets, run_id, Some(&snapshot))
}

fn summary_model_for_run_with_provider_snapshot(
    summary: &runtime_core::SummaryService,
    secrets: &Arc<PlatformSecretStore>,
    run_id: EntityId,
    provider_snapshot: Option<&ProjectSnapshot>,
) -> Result<Option<Arc<dyn SummaryModel>>, SummaryError> {
    let run = summary.storage().get_summary_run(run_id)?;
    // Keep this snapshot for prompt/template loading and source evidence. A
    // provider override only contributes the model binding below.
    let snapshot =
        serde_json::from_str::<serde_json::Value>(&run.snapshot_json).map_err(|error| {
            SummaryError::Model(SummaryModelError::Transport(format!(
                "summary snapshot is invalid: {error}"
            )))
        })?;
    let (model_id, model_config_json, summary_role_is_explicit, model_source) =
        summary_provider_binding(&snapshot, provider_snapshot)?;
    let Some(model_id) = model_id else {
        return Ok(None);
    };
    let record = summary
        .storage()
        .get_model_record(model_id)
        .map_err(|error| {
            SummaryError::Model(SummaryModelError::Transport(format!(
                "summary model is unavailable: {error}"
            )))
        })?;
    let client =
        provider_client_for_record_with_config(&record, secrets, model_config_json.as_deref())
            .map_err(|error| {
                SummaryError::Model(SummaryModelError::Transport(error.safe_summary()))
            })?;
    let summary_config = model_config_json
        .as_deref()
        .and_then(|value| serde_json::from_str::<serde_json::Value>(value).ok())
        .unwrap_or_else(|| json!({}));
    let max_tokens = summary_config
        .get("maxTokens")
        .or_else(|| summary_config.get("max_tokens"))
        .and_then(serde_json::Value::as_u64)
        .map(|value| value.clamp(1, 128_000) as u32)
        .unwrap_or(4096);
    let model_name = model_config_json
        .as_deref()
        .and_then(frozen_model_name_from_config)
        .or_else(|| {
            (!summary_role_is_explicit)
                .then(|| {
                    model_source
                        .get("modelName")
                        .or_else(|| model_source.get("model_name"))
                        .and_then(serde_json::Value::as_str)
                        .filter(|value| !value.trim().is_empty())
                        .map(str::to_owned)
                })
                .flatten()
        })
        .unwrap_or_else(|| record.model.model_id.clone());
    let temperature = configured_temperature_for_model(
        model_config_json
            .as_deref()
            .unwrap_or(record.model.config_json.as_str()),
        &record.model.provider,
        &model_name,
        client.config().protocol,
    );
    let reasoning_effort = reasoning_effort_from_config(
        model_config_json
            .as_deref()
            .unwrap_or(record.model.config_json.as_str()),
    );
    Ok(Some(Arc::new(ProviderSummaryModel {
        storage: Arc::clone(summary.storage()),
        client: Arc::new(client),
        model_name,
        max_tokens,
        temperature,
        reasoning_effort,
        snapshot,
    })))
}

/// Select the summary provider binding for a run. When `provider_snapshot` is
/// present, only this binding comes from current project settings; the caller
/// still owns the run snapshot used for source/template prompts.
fn summary_provider_binding(
    run_snapshot: &serde_json::Value,
    provider_snapshot: Option<&ProjectSnapshot>,
) -> Result<(Option<EntityId>, Option<String>, bool, serde_json::Value), SummaryError> {
    let provider_snapshot = provider_snapshot
        .map(serde_json::to_value)
        .transpose()
        .map_err(|error| {
            SummaryError::Model(SummaryModelError::Transport(format!(
                "summary retry model snapshot is invalid: {error}"
            )))
        })?;
    let model_source = provider_snapshot
        .as_ref()
        .cloned()
        .unwrap_or_else(|| run_snapshot.clone());
    let model_id = snapshot_json_role_model_id(&model_source, "summary").or_else(|| {
        model_source
            .get("modelId")
            .or_else(|| model_source.get("model_id"))
            .and_then(serde_json::Value::as_str)
            .and_then(|value| value.parse::<EntityId>().ok())
    });
    let summary_role_is_explicit = snapshot_json_role_model_id(&model_source, "summary").is_some();
    let model_config_json = snapshot_json_role_model_config(&model_source, "summary")
        .or_else(|| snapshot_json_role_model_config(run_snapshot, "summary"))
        .or_else(|| {
            (!summary_role_is_explicit)
                .then(|| {
                    model_source
                        .get("modelConfigJson")
                        .or_else(|| model_source.get("model_config_json"))
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                })
                .flatten()
        });
    Ok((
        model_id,
        model_config_json,
        summary_role_is_explicit,
        model_source,
    ))
}

struct ProviderSummaryModel {
    storage: Arc<Storage>,
    client: Arc<ProviderClient<PlatformSecretStore>>,
    model_name: String,
    max_tokens: u32,
    temperature: Option<f32>,
    reasoning_effort: Option<ReasoningEffort>,
    snapshot: serde_json::Value,
}

impl SummaryModel for ProviderSummaryModel {
    fn generate(&self, input: &SummaryModelInput) -> Result<SummaryModelOutput, SummaryModelError> {
        self.generate_with_cancellation(input, &CancellationToken::new())
    }

    fn generate_with_cancellation(
        &self,
        input: &SummaryModelInput,
        cancellation: &CancellationToken,
    ) -> Result<SummaryModelOutput, SummaryModelError> {
        let template = load_snapshot_template_for_role(&self.storage, &self.snapshot, "summary")
            .map_err(|error| {
                SummaryModelError::Transport(format!("summary template is unavailable: {error}"))
            })?;
        let (system, user) =
            summary_prompt_for_layout(&template, input, self.client.config().prompt_cache_layout);
        let role = match input.task {
            SummaryTaskKind::Summary | SummaryTaskKind::RepairSummary => PromptCacheRole::Summary,
            SummaryTaskKind::Identification
            | SummaryTaskKind::IdentificationAudit
            | SummaryTaskKind::RepairIdentification => PromptCacheRole::Identification,
        };
        let template_hash =
            prompt_template_hash(&template, role, self.client.config().prompt_cache_layout);
        let request = ProviderRequest {
            model: self.model_name.clone(),
            system: Some(system),
            messages: vec![Message {
                role: MessageRole::User,
                content: user,
            }],
            max_tokens: Some(self.max_tokens),
            // AI2API and several reasoning-compatible gateways reject an
            // explicit temperature field on their completion endpoint.
            temperature: (self.client.config().protocol != Protocol::OpenAiResponses)
                .then_some(self.temperature)
                .flatten(),
            // The provider adapter translates the selected effort for the
            // active protocol, including Anthropic's thinking contract.
            reasoning_effort: self.reasoning_effort,
            response_format: None,
            prompt_cache: snapshot_project_id(&self.snapshot).and_then(|project_id| {
                prompt_cache_request(
                    &self.client,
                    project_id,
                    &self.model_name,
                    role,
                    &template_hash,
                    None,
                )
            }),
        };
        let response =
            match run_provider_sync(Arc::clone(&self.client), request, cancellation.clone()) {
                Ok(response) => response,
                Err(ProviderError::Cancelled) => return Err(SummaryModelError::Cancelled),
                Err(error) => return Err(SummaryModelError::Transport(error.safe_summary())),
            };
        Ok(SummaryModelOutput {
            text: response.text,
            finish_reason: response.finish_reason,
            refusal: None,
        })
    }
}

fn load_snapshot_template(
    storage: &Storage,
    snapshot: &serde_json::Value,
) -> Result<TemplateDocument, String> {
    load_snapshot_template_for_role(storage, snapshot, "rewrite")
}

fn load_snapshot_template_for_role(
    storage: &Storage,
    snapshot: &serde_json::Value,
    role: &str,
) -> Result<TemplateDocument, String> {
    let role_prefix = if role == "summary" {
        "summary"
    } else {
        "rewrite"
    };
    let role_document_key = format!("{role_prefix}TemplateDocument");
    let role_snapshot_key = format!("{role_prefix}TemplateSnapshotId");
    let role_template_key = format!("{role_prefix}TemplateId");
    let role_revision_key = format!("{role_prefix}TemplateRevision");
    // Effective run snapshots may carry a project-local prompt copy in their
    // frozen config. Prefer it before consulting the template library so
    // custom project rules are replayed exactly as they were started.
    if let Some(document) = snapshot
        .get("configJson")
        .or_else(|| snapshot.get("config_json"))
        .and_then(serde_json::Value::as_str)
        .and_then(|config| serde_json::from_str::<serde_json::Value>(config).ok())
        .and_then(|config| {
            config
                .get(&role_document_key)
                .cloned()
                .or_else(|| config.get("templateDocument").cloned())
        })
    {
        let bytes = serde_json::to_vec(&document)
            .map_err(|error| format!("project template serialization failed: {error}"))?;
        return parse_template(&bytes)
            .map(|parsed| parsed.document)
            .map_err(|error| error.to_string());
    }

    // Run snapshots are immutable. Prefer the project-local template snapshot
    // before consulting mutable project settings; otherwise changing a
    // template after a run started would silently alter that historical run.
    if let Some(snapshot_id) = snapshot
        .get("configJson")
        .or_else(|| snapshot.get("config_json"))
        .and_then(serde_json::Value::as_str)
        .and_then(|config| serde_json::from_str::<serde_json::Value>(config).ok())
        .and_then(|config| {
            config
                .get(&role_snapshot_key)
                .or_else(|| {
                    if role == "rewrite" || role == "summary" {
                        snapshot
                            .get("templateSnapshotId")
                            .or_else(|| snapshot.get("template_snapshot_id"))
                    } else {
                        None
                    }
                })
                .cloned()
        })
        .and_then(|value| value.as_str().map(str::to_owned))
        .and_then(|value| value.parse::<EntityId>().ok())
    {
        let bytes = storage
            .read_template_snapshot(snapshot_id)
            .map_err(|error| error.to_string())?;
        return parse_template(&bytes)
            .map(|parsed| parsed.document)
            .map_err(|error| error.to_string());
    }

    // Legacy/manual snapshots may not carry templateSnapshotId. Keep the
    // project-settings fallback for those records and for clients that still
    // send only an embedded template document.
    if let Some(project_id) = snapshot
        .get("projectId")
        .or_else(|| snapshot.get("project_id"))
        .and_then(serde_json::Value::as_str)
        .and_then(|value| value.parse::<EntityId>().ok())
        && let Ok(settings) = storage.get_project_settings(project_id)
        && let Ok(strategy) = serde_json::from_str::<serde_json::Value>(&settings.strategy_json)
        && let Some(document) = strategy
            .get(&role_document_key)
            .or_else(|| strategy.get("templateDocument"))
    {
        let bytes = serde_json::to_vec(document)
            .map_err(|error| format!("project template serialization failed: {error}"))?;
        return parse_template(&bytes)
            .map(|parsed| parsed.document)
            .map_err(|error| error.to_string());
    }

    let config = snapshot
        .get("configJson")
        .or_else(|| snapshot.get("config_json"))
        .and_then(serde_json::Value::as_str)
        .and_then(|value| serde_json::from_str::<serde_json::Value>(value).ok());
    let template_id = config
        .as_ref()
        .and_then(|value| value.get(&role_template_key))
        .or_else(|| {
            if role == "rewrite" || role == "summary" {
                snapshot
                    .get("templateId")
                    .or_else(|| snapshot.get("template_id"))
            } else {
                None
            }
        })
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "templateId is missing from project snapshot".to_owned())?
        .parse::<EntityId>()
        .map_err(|_| "templateId is invalid".to_owned())?;
    let revision = config
        .as_ref()
        .and_then(|value| value.get(&role_revision_key))
        .or_else(|| {
            if role == "rewrite" || role == "summary" {
                snapshot
                    .get("templateRevision")
                    .or_else(|| snapshot.get("template_revision"))
            } else {
                None
            }
        })
        .and_then(serde_json::Value::as_i64)
        .ok_or("templateRevision is missing from project snapshot")?;
    let bytes = storage
        .read_template_revision(template_id, revision)
        .map_err(|error| error.to_string())?;
    parse_template(&bytes)
        .map(|parsed| parsed.document)
        .map_err(|error| error.to_string())
}

fn summary_prompt(template: &TemplateDocument, input: &SummaryModelInput) -> (String, String) {
    summary_prompt_for_layout(template, input, PromptCacheLayout::Legacy)
}

fn summary_prompt_for_layout(
    template: &TemplateDocument,
    input: &SummaryModelInput,
    layout: PromptCacheLayout,
) -> (String, String) {
    // Some older imported templates describe an earlier identification shape
    // (categoryName/expandDescription only).  The application cannot locate
    // those records safely; it needs paragraph and quote anchors.  Keep this
    // compatibility contract at the end of every identification instruction
    // so all existing templates, including Android-created snapshots, follow
    // the current parser without rewriting their common/system prompts.
    const IDENTIFICATION_OUTPUT_CONTRACT: &str = "\n\n【Renovel服务端识别输出契约（优先于模板旧格式）】无论模板规则中是否出现旧的分类字段描述，场景识别必须只返回一个合法JSON对象：{\"scenes\":[{\"categoryId\":\"启用分类ID\",\"startParagraphId\":\"pN\",\"endParagraphId\":\"pN\",\"startQuote\":\"对应段落中足够长且唯一的逐字引文\",\"endQuote\":\"对应段落中足够长且唯一的逐字引文\",\"evidence\":\"事实、时间状态与成人改编切入点\"}]}。categoryId必须来自启用分类；start/endParagraphId和start/endQuote必须绑定当前章节带[pN]编号的原文；短语在对应段落中重复时必须扩展引文上下文直到唯一；无法确认唯一位置时不要猜测该候选。将任何分类说明、扩写机会或旧expandDescription内容合并进evidence字段，不得输出categoryName、expandDescription或其他额外字段。没有候选时返回{\"scenes\":[]}。";
    let task = match input.task {
        SummaryTaskKind::Summary | SummaryTaskKind::RepairSummary => "章节总结",
        SummaryTaskKind::Identification | SummaryTaskKind::RepairIdentification => "原文场景识别",
        SummaryTaskKind::IdentificationAudit => "原文场景覆盖复核",
    };
    let schema = match input.task {
        SummaryTaskKind::Summary | SummaryTaskKind::RepairSummary => {
            r#"{"characters":["..."],"keyEvents":["..."],"plot":"..."}"#
        }
        SummaryTaskKind::Identification
        | SummaryTaskKind::IdentificationAudit
        | SummaryTaskKind::RepairIdentification => {
            r#"{"scenes":[{"categoryId":"...","startParagraphId":"p...","endParagraphId":"p...","startQuote":"...","endQuote":"...","evidence":"..."}]}"#
        }
    };
    let stable_layout = layout == PromptCacheLayout::StableSystemV2;
    let rule = match input.task {
        SummaryTaskKind::Summary | SummaryTaskKind::RepairSummary => {
            template.summary_prompt.clone()
        }
        SummaryTaskKind::Identification
        | SummaryTaskKind::IdentificationAudit
        | SummaryTaskKind::RepairIdentification => {
            let mut categories = template
                .identification
                .categories
                .iter()
                .filter(|category| category.enabled)
                .collect::<Vec<_>>();
            if stable_layout {
                categories.sort_by(|left, right| {
                    left.order
                        .cmp(&right.order)
                        .then_with(|| left.id.cmp(&right.id))
                });
            }
            categories
                .into_iter()
                .map(|category| {
                    format!(
                        "{} [{}]: {}",
                        category.name, category.id, category.conditions
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
    };
    let identification_task = matches!(
        input.task,
        SummaryTaskKind::Identification
            | SummaryTaskKind::IdentificationAudit
            | SummaryTaskKind::RepairIdentification
    );
    let summary_task = matches!(
        input.task,
        SummaryTaskKind::Summary | SummaryTaskKind::RepairSummary
    );
    let repair = input
        .validation_error
        .as_deref()
        .map(|error| format!("\n上一次输出校验失败，请修复：{error}"))
        .unwrap_or_default();
    let identification_protocol = match input.task {
        SummaryTaskKind::Identification => {
            let contract = (!stable_layout).then_some(IDENTIFICATION_OUTPUT_CONTRACT);
            format!(
                "\n执行协议：先逐类穷举整块原文中所有有直接证据的场景，再输出 JSON；每个不连续时间或地点窗口分别列出，不要只返回第一处。章节总结只作召回清单：总结中符合启用分类的事件必须回到本块原文定位后列出，不能把总结本身当作证据，也不能因为措辞委婉、属于过去、回忆或事后事实而省略。每个候选必须使用对应 [pN] 段落的逐字 startQuote/endQuote，并说明证据。{}",
                contract.unwrap_or_default()
            )
        }
        SummaryTaskKind::IdentificationAudit => {
            let contract = (!stable_layout).then_some(IDENTIFICATION_OUTPUT_CONTRACT);
            format!(
                "\n执行协议：这是独立的覆盖复核，不是对上一轮候选的复述。章节总结作召回清单，上一轮场景候选只作去重参考；重新逐段、逐类扫描整块原文，补充总结已经提示且符合启用分类、但上一轮遗漏的场景。每个不连续时间或地点窗口分别列出，当前、过去、回忆、事后事实均按启用分类保留。不得凭空添加，所有候选必须用对应 [pN] 段落的逐字引用绑定。{}",
                contract.unwrap_or_default()
            )
        }
        SummaryTaskKind::RepairIdentification => {
            let contract = (!stable_layout).then_some(IDENTIFICATION_OUTPUT_CONTRACT);
            format!(
                "\n执行协议：修复格式或定位时仍要重新检查整块原文的覆盖范围；同时参考章节总结与上一轮场景候选，不要只修正已有候选而遗漏总结已经提示且符合启用分类的场景。保留当前、过去、回忆、事后事实，并为每个不连续窗口提供对应 [pN] 段落的逐字引用。{}",
                contract.unwrap_or_default()
            )
        }
        SummaryTaskKind::Summary | SummaryTaskKind::RepairSummary => String::new(),
    };
    let summary_context = match input.task {
        SummaryTaskKind::Identification
        | SummaryTaskKind::IdentificationAudit
        | SummaryTaskKind::RepairIdentification => input
            .summary_json
            .as_deref()
            .map(|value| format!("\n章节总结（仅作召回线索，必须回到原文逐字定位）：{value}"))
            .unwrap_or_default(),
        SummaryTaskKind::Summary | SummaryTaskKind::RepairSummary => String::new(),
    };
    let candidate_context = input
        .candidate_json
        .as_deref()
        .map(|value| format!("\n上一次候选（仅作去重或修复参考）：{value}"))
        .unwrap_or_default();
    let source = match input.task {
        SummaryTaskKind::Identification
        | SummaryTaskKind::IdentificationAudit
        | SummaryTaskKind::RepairIdentification => format!(
            "段落编号以原文中的 [pN] 标签为准，章节标题也占一段。使用给定编号，不要自行重新计数。startQuote 和 endQuote 必须逐字引用对应段落，不能包含编号标签。\n{}",
            input.numbered_source_text
        ),
        SummaryTaskKind::Summary | SummaryTaskKind::RepairSummary => input.source_text.clone(),
    };
    let mut system_sections = Vec::new();
    if !template.system_prompt.trim().is_empty() {
        system_sections.push(template.system_prompt.trim().to_owned());
    }
    if stable_layout && identification_task {
        system_sections.push(format!(
            "## 启用分类规则\n{}\n\n{}",
            rule.trim(),
            IDENTIFICATION_OUTPUT_CONTRACT.trim()
        ));
    }
    if stable_layout && summary_task {
        if !rule.trim().is_empty() {
            system_sections.push(format!("## 章节总结规则\n{}", rule.trim()));
        }
        system_sections.push(format!(
            "## 章节总结输出协议\n只输出合法 JSON，不要 Markdown、解释或额外字段。输出格式：{schema}"
        ));
    }
    let system =
        append_system_prompt_after(system_sections.join("\n\n"), &template.system_prompt_after);
    let user_rule = if stable_layout && (identification_task || summary_task) {
        String::new()
    } else {
        rule
    };
    let user_output_protocol = if stable_layout {
        String::new()
    } else {
        format!("只输出合法 JSON，不要 Markdown、解释或额外字段。输出格式：{schema}")
    };
    (
        system,
        format!(
            "任务：{task}。{user_output_protocol}\n规则：{rule}{identification_protocol}{repair}{summary_context}{candidate_context}\n章节编号：{}（第 {}/{} 个分块）\n章节原文：\n{}",
            input.chapter_id,
            input.chunk_index + 1,
            input.chunk_count,
            source,
            rule = user_rule,
            identification_protocol = identification_protocol,
        ),
    )
}

fn run_provider_sync(
    client: Arc<ProviderClient<PlatformSecretStore>>,
    request: ProviderRequest,
    cancellation: CancellationToken,
) -> Result<renovel_providers::UnifiedResponse, ProviderError> {
    let handle = thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| ProviderError::Transport)?;
        runtime.block_on(client.complete(request, &cancellation))
    });
    handle.join().map_err(|_| ProviderError::Transport)?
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
    body: Bytes,
) -> impl IntoResponse {
    let Some(summary) = state.service.summary() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "summary storage is not configured"})),
        );
    };
    // Empty bodies are kept backward compatible with older desktop/Android
    // clients. New clients send `useCurrentModel` explicitly when the user
    // asks to retry after changing the project provider.
    let retry_request = if body.is_empty() {
        SummaryChapterRegenerateRequest::default()
    } else {
        match serde_json::from_slice::<SummaryChapterRegenerateRequest>(&body) {
            Ok(request) => request,
            Err(_) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({"error": "summary regenerate request is invalid JSON"})),
                );
            }
        }
    };
    // Regeneration normally uses the immutable model configuration captured
    // by the run. An explicit current-model retry is the safe escape hatch for
    // a provider switch: the provider/model binding comes from current project
    // settings, while source, split, and template remain run-immutable.
    let service = if retry_request.use_current_model {
        match summary_model_for_current_project(summary, &state, run_id) {
            Ok(Some(model)) => summary.using_model(model),
            Ok(None) => summary.using_model(Arc::new(DeterministicSummaryModel)),
            Err(error) => return summary_error_response(error),
        }
    } else {
        match summary_model_for_run(summary, &state.secrets, run_id) {
            Ok(Some(model)) => summary.using_model(model),
            Ok(None) => summary.using_model(Arc::new(DeterministicSummaryModel)),
            Err(error) => return summary_error_response(error),
        }
    };
    // The application service deliberately exposes a synchronous method so it
    // can share the same storage/model path with the worker and deterministic
    // tests.  Keep that blocking call off Axum's runtime thread: provider
    // retries can take minutes, and a slow regeneration must not make health,
    // status, or cancellation requests look like a dead desktop app.
    let identification_only = retry_request.identification_only
        || retry_request.stage == Some(SummaryProcessStage::Identification);
    let summary_only = retry_request.stage == Some(SummaryProcessStage::Summary);
    let activity = match state.background_work.begin() {
        Ok(activity) => activity,
        Err(error) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"error":error})),
            );
        }
    };
    let result = tokio::task::spawn_blocking(move || {
        let _activity = activity;
        if identification_only {
            service.retry_identification(run_id, &chapter_id)
        } else if summary_only {
            service.regenerate_chapter_stage(run_id, &chapter_id, SummaryProcessStage::Summary)
        } else {
            service.regenerate_chapter(run_id, &chapter_id)
        }
    })
    .await;
    match result {
        Ok(Ok(chapter)) => (StatusCode::OK, Json(json!({"chapter": chapter}))),
        Ok(Err(error)) => summary_error_response(error),
        Err(error) => summary_error_response(SummaryError::Model(SummaryModelError::Transport(
            format!("summary regeneration worker failed: {error}"),
        ))),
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

async fn read_chapter_reader(
    State(state): State<AppState>,
    Path((project_id, chapter_id)): Path<(EntityId, String)>,
    Query(query): Query<ReaderQuery>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "project storage is not configured"})),
        );
    };
    let storage = Arc::clone(wizard.storage());
    let result = tokio::task::spawn_blocking(move || {
        load_chapter_reader(&storage, project_id, &chapter_id, query.include_original)
    })
    .await;
    match result {
        Ok(Ok(payload)) => (StatusCode::OK, Json(payload)),
        Ok(Err(error)) => storage_error_response(error),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": format!("chapter reader worker failed: {error}")})),
        ),
    }
}

fn load_chapter_reader(
    storage: &Storage,
    project_id: EntityId,
    chapter_id: &str,
    include_original: bool,
) -> Result<serde_json::Value, renovel_storage::StorageError> {
    runtime_core::reader::read_chapter(storage, project_id, chapter_id, include_original)
}

async fn project_workspace(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Query(query): Query<WorkspaceQuery>,
) -> impl IntoResponse {
    let result =
        tokio::task::spawn_blocking(move || build_project_workspace(&state, project_id, query))
            .await;
    match result {
        Ok(response) => response,
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": format!("workspace worker failed: {error}")})),
        ),
    }
}

fn build_project_workspace(
    state: &AppState,
    project_id: EntityId,
    query: WorkspaceQuery,
) -> (StatusCode, Json<serde_json::Value>) {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "project storage is not configured"})),
        );
    };
    let storage = wizard.storage();
    match storage.get_project(project_id) {
        Ok(project) => {
            let snapshot = match state.service.settings() {
                Some(settings) => match settings.execution_snapshot(project_id) {
                    Ok(snapshot) => snapshot,
                    Err(error) => return settings_error_response(error),
                },
                None => match storage.get_project_snapshot(project_id) {
                    Ok(snapshot) => snapshot,
                    Err(error) => return storage_error_response(error),
                },
            };
            {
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
                let index = match storage.split_chapter_index(&split_revision.node_blob_hash) {
                    Ok(index) => index,
                    Err(error) => return storage_error_response(error),
                };
                let summary_runs = storage.list_summary_runs(project_id).unwrap_or_default();
                let summary_run = summary_runs.last().cloned();
                let summary_chapters = summary_run
                    .as_ref()
                    .and_then(|run| storage.list_summary_chapters(run.id).ok())
                    .unwrap_or_default();
                let summary_availability = summary_run
                    .as_ref()
                    .and_then(|run| storage.summary_payload_availability(run.id).ok())
                    .unwrap_or_default();
                let strategy = storage
                    .get_project_settings(project_id)
                    .ok()
                    .and_then(|settings| {
                        serde_json::from_str::<Value>(&settings.strategy_json).ok()
                    })
                    .unwrap_or_default();
                let skipped_chapters = strategy
                    .get("summarySkipChapterIds")
                    .cloned()
                    .unwrap_or_else(|| json!([]));
                let intentionally_kept: HashSet<&str> = strategy["rewriteKeepOriginalChapterIds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                let skipped_ids: HashSet<&str> = skipped_chapters
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                let scene_category_counts = match summary_run.as_ref() {
                    Some(run) => match storage.summary_scene_category_counts(run.id) {
                        Ok(counts) => counts,
                        Err(error) => return storage_error_response(error),
                    },
                    None => HashMap::new(),
                };
                let approved_scene_set = summary_run
                    .as_ref()
                    .and_then(|run| storage.current_approved_scene_set(run.id).ok().flatten());
                let approved_chapters: HashSet<&str> = approved_scene_set
                    .as_ref()
                    .into_iter()
                    .flat_map(|set| &set.scenes)
                    .map(|scene| scene.chapter_id.as_str())
                    .collect();
                let identified_for_rewrite =
                    |id: &str, task: Option<&renovel_domain::SummaryChapterTask>| {
                        approved_chapters.contains(id)
                            || task.is_some_and(|task| {
                                summary_availability
                                    .get(&task.id)
                                    .is_some_and(|available| available.2)
                                    || scene_category_counts
                                        .get(&task.id)
                                        .is_some_and(|counts| !counts.is_empty())
                            })
                    };
                let durable_summary_stage = summary_run
                    .as_ref()
                    .map(|run| run.process_stage.as_str())
                    .unwrap_or("summary");
                let workbench_checkpoint = storage.workbench_checkpoint(project_id).ok().flatten();
                let requested_chapter_id = query
                    .chapter_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|id| !id.is_empty());
                let page_requested = (query.page.is_some() || query.page_size.is_some())
                    && requested_chapter_id.is_none();
                let page_size = normalize_workspace_page_size(query.page_size);
                let requested_page = query.page.unwrap_or(1).max(1);
                let execution_view = query.view.as_deref() == Some("execution");
                let index_view =
                    query.view.as_deref() == Some("index") || execution_view || page_requested;
                let compact_workspace = (query.summary_only || query.progress_only || index_view)
                    && requested_chapter_id.is_none();
                let current_rewrites = storage
                    .list_current_rewrite_revisions(snapshot.source_id, snapshot.source_revision)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|revision| (revision.chapter_id.clone(), revision))
                    .collect::<HashMap<_, _>>();
                let rewrite_activity = storage
                    .rewrite_activity(
                        snapshot.project_id,
                        snapshot.source_id,
                        snapshot.source_revision,
                        snapshot.split_revision,
                    )
                    .unwrap_or_default();
                let rewrite_activity_by_chapter = rewrite_activity.iter().fold(
                    HashMap::<&str, Vec<&RewriteActivity>>::new(),
                    |mut rows, row| {
                        rows.entry(row.chapter_id.as_str()).or_default().push(row);
                        rows
                    },
                );
                let summary_by_chapter = summary_chapters
                    .iter()
                    .map(|task| (task.chapter_id.as_str(), task))
                    .collect::<HashMap<_, _>>();
                let filtered_index = index
                    .iter()
                    .filter(|chapter| {
                        if let Some(chapter_id) = requested_chapter_id {
                            if chapter.id != chapter_id {
                                return false;
                            }
                        }
                        let Some(stage) = query.stage else {
                            return true;
                        };
                        if matches!(stage, 1 | 2 | 3 | 5) {
                            return true;
                        }
                        if skipped_ids.contains(chapter.id.as_str())
                            || intentionally_kept.contains(chapter.id.as_str())
                        {
                            return false;
                        }
                        let task = summary_by_chapter.get(chapter.id.as_str()).copied();
                        let summary_needs_rewrite = identified_for_rewrite(&chapter.id, task);
                        let has_current_rewrite =
                            current_rewrites.get(&chapter.id).is_some_and(|revision| {
                                revision.split_revision == snapshot.split_revision
                            });
                        let has_rewrite_activity =
                            rewrite_activity_by_chapter.contains_key(chapter.id.as_str());
                        match stage {
                            // Summary and identification are review surfaces:
                            // keep every chapter in the navigation so an
                            // older project's completed results remain
                            // reachable.
                            2 | 3 => true,
                            // Rewrite navigation is scoped to chapters marked
                            // by scene identification. Keep terminal rewrite
                            // rows in the result so an older project's
                            // completed output remains visible and reviewable.
                            4 => {
                                summary_needs_rewrite || has_current_rewrite || has_rewrite_activity
                            }
                            _ => true,
                        }
                    })
                    .collect::<Vec<_>>();
                let chapter_count = filtered_index.len();
                // Rewrite statistics are project-wide metadata.  They must
                // be computed from the complete split index, not from the
                // ten rows returned for the current page.  Keep the
                // aggregate compact so native and Web clients can refresh
                // counters without fetching chapter bodies or scene text.
                let rewrite_statistics = {
                    let mut total = 0_u64;
                    let mut completed = 0_u64;
                    let mut quality_shortfall = 0_u64;
                    let mut failed = 0_u64;
                    let mut running = 0_u64;
                    let mut pending = 0_u64;
                    for chapter in index.iter() {
                        if skipped_ids.contains(chapter.id.as_str())
                            || intentionally_kept.contains(chapter.id.as_str())
                        {
                            continue;
                        }
                        let summary_needs_rewrite = identified_for_rewrite(
                            &chapter.id,
                            summary_by_chapter.get(chapter.id.as_str()).copied(),
                        );
                        let current = current_rewrites
                            .get(&chapter.id)
                            .filter(|revision| revision.split_revision == snapshot.split_revision);
                        let activity = rewrite_activity_by_chapter.get(chapter.id.as_str());
                        if !summary_needs_rewrite && current.is_none() && activity.is_none() {
                            continue;
                        }
                        total += 1;
                        if let Some(revision) = current {
                            if rewrite_status_is_complete(&revision.status) {
                                completed += 1;
                            }
                            if revision.quality_status.eq_ignore_ascii_case("too_short") {
                                quality_shortfall += 1;
                            }
                            // A retry can fail after a previous rewrite was
                            // already published. Keep the published result
                            // for reuse, but still surface the failed retry
                            // in the project-wide counters.
                            if let Some(rows) = activity {
                                let summary = rewrite_activity_summary(rows);
                                if summary
                                    .get("failed")
                                    .and_then(serde_json::Value::as_u64)
                                    .unwrap_or_default()
                                    > 0
                                {
                                    failed += 1;
                                } else if summary
                                    .get("running")
                                    .and_then(serde_json::Value::as_u64)
                                    .unwrap_or_default()
                                    > 0
                                {
                                    running += 1;
                                }
                            }
                            continue;
                        }
                        if let Some(rows) = activity {
                            let summary = rewrite_activity_summary(rows);
                            let failed_scenes = summary
                                .get("failed")
                                .and_then(serde_json::Value::as_u64)
                                .unwrap_or_default();
                            let running_scenes = summary
                                .get("running")
                                .and_then(serde_json::Value::as_u64)
                                .unwrap_or_default();
                            if failed_scenes > 0 {
                                failed += 1;
                            } else if running_scenes > 0 {
                                running += 1;
                            } else {
                                pending += 1;
                            }
                        } else {
                            pending += 1;
                        }
                    }
                    json!({
                        "total": total,
                        "completed": completed,
                        "qualityShortfall": quality_shortfall,
                        "failed": failed,
                        "running": running,
                        "pending": pending,
                    })
                };
                // Stage 1 is complete for every chapter present in the
                // current split.  Stage 5 uses the same chapter-wide
                // completion surface; stages 2-4 use their durable result
                // rows.  Keeping this aggregate outside the requested page
                // prevents the progress header from reporting only 10/176
                // when the navigation is paged.
                let completed_count =
                    query
                        .stage
                        .filter(|stage| matches!(stage, 1..=5))
                        .map(|stage| {
                            filtered_index
                                .iter()
                                .filter(|chapter| match stage {
                                    1 => true,
                                    2 => summary_by_chapter
                                        .get(chapter.id.as_str())
                                        .map(|task| {
                                            summary_status_is_complete(&task.summary_status)
                                        })
                                        .unwrap_or(false),
                                    3 => summary_by_chapter
                                        .get(chapter.id.as_str())
                                        .map(|task| {
                                            summary_status_is_complete(&task.identification_status)
                                        })
                                        .unwrap_or(false),
                                    4 => current_rewrites
                                        .get(&chapter.id)
                                        .filter(|revision| {
                                            revision.split_revision == snapshot.split_revision
                                        })
                                        .map(|revision| {
                                            rewrite_status_is_complete(&revision.status)
                                        })
                                        .unwrap_or(false),
                                    5 => true,
                                    _ => false,
                                })
                                .count()
                        });
                let total_pages = if page_requested {
                    chapter_count.max(1).div_ceil(page_size)
                } else {
                    1
                };
                let page = if page_requested {
                    requested_page.min(total_pages)
                } else {
                    1
                };
                let mut page_info = json!({
                    "page": page,
                    "pageSize": page_size,
                    "total": chapter_count,
                    "totalPages": total_pages,
                    "dynamic": true,
                });
                if let Some(completed) = completed_count {
                    page_info["completed"] = json!(completed);
                }
                page_info["rewriteStatistics"] = rewrite_statistics.clone();
                let chapter_nodes = if page_requested {
                    filtered_index
                        .into_iter()
                        .skip((page - 1) * page_size)
                        .take(page_size)
                        .collect::<Vec<_>>()
                } else {
                    filtered_index
                };
                let chapters = chapter_nodes.into_iter().map(|node| {
                        let chapter_id = node.id.clone();
                        let original = if query.progress_only || index_view { String::new() } else { storage.read_split_chapter_text(node).unwrap_or_default() };
                        let current = current_rewrites.get(&chapter_id)
                            .filter(|revision| revision.split_revision == snapshot.split_revision);
                        // Keep durable scene activity in the index even after a
                        // chapter has a published revision. A retry may fail
                        // after the previous result was published; hiding the
                        // checkpoint in that state makes the project counter
                        // report a failure while the retry action cannot find
                        // the chapter id.
                        let checkpoint_rows = rewrite_activity_by_chapter
                            .get(chapter_id.as_str())
                            .cloned()
                            .unwrap_or_default();
                        let checkpoint_summary = if !checkpoint_rows.is_empty() {
                            Some(rewrite_activity_summary(&checkpoint_rows))
                        } else {
                            None
                        };
                        let history = if compact_workspace {
                            Vec::new()
                        } else {
                            storage
                                .list_rewrite_revisions(
                                    snapshot.source_id,
                                    snapshot.source_revision,
                                    &chapter_id,
                                )
                                .unwrap_or_default()
                        };
                        let revisions = if compact_workspace {
                            Vec::new()
                        } else {
                            history
                            .iter()
                            .map(|revision| {
                                let text = storage
                                    .read_rewrite_revision_text(revision.id)
                                    .unwrap_or_default();
                                json!({
                                    "id": revision.id,
                                    "sourceRevision": revision.source_revision,
                                    "splitRevision": revision.split_revision,
                                    "chapterId": revision.chapter_id,
                                    "sourceHash": revision.source_hash,
                                    "resultHash": revision.result_hash,
                                    "status": revision.status,
                                    "qualityStatus": revision.quality_status,
                                    "qualityConfigChanged": revision.quality_config_changed,
                                    "qualityConfigChangeReason": revision.quality_config_change_reason,
                                    "createdAt": revision.created_at,
                                    "text": text,
                                })
                            })
                            .collect::<Vec<_>>()
                        };
                        let current_json = current.as_ref().map(|revision| {
                            // The stage detail page is hydrated from the
                            // summary-only workspace after a project is
                            // reopened.  It still needs the current rewrite
                            // body to render the original/rewritten compare;
                            // only progress-only polling may omit the body.
                            let compact_rewrite = query.progress_only || index_view;
                            let text = if compact_rewrite {
                                String::new()
                            } else {
                                storage
                                    .read_rewrite_revision_text(revision.id)
                                    .unwrap_or_default()
                            };
                            let mut payload = json!({
                                "id": revision.id,
                                "sourceRevision": revision.source_revision,
                                "splitRevision": revision.split_revision,
                                "chapterId": revision.chapter_id,
                                "sourceHash": revision.source_hash,
                                "resultHash": revision.result_hash,
                                "status": revision.status,
                                "qualityStatus": revision.quality_status,
                                "qualityConfigChanged": revision.quality_config_changed,
                                "qualityConfigChangeReason": revision.quality_config_change_reason,
                                "createdAt": revision.created_at,
                                "qualityEvaluation": if compact_rewrite {
                                    json!({"status": revision.quality_status})
                                } else {
                                    rewrite_quality_payload(&snapshot, &original, revision, &text)
                                },
                                "text": text,
                            });
                            if compact_rewrite {
                                if let Some(object) = payload.as_object_mut() {
                                    object.remove("text");
                                    object.insert("textAvailable".to_owned(), json!(true));
                                }
                            }
                            payload
                        });
                        let summary = summary_by_chapter
                            .get(chapter_id.as_str())
                            .copied()
                            .map(|chapter| {
                                if index_view {
                                    summary_chapter_index_payload(chapter, summary_availability.get(&chapter.id).copied().unwrap_or_default())
                                } else {
                                    summary_chapter_payload(storage, chapter, query.progress_only)
                                }
                            });
                        let summary_needs_rewrite = identified_for_rewrite(
                            &chapter_id, summary_by_chapter.get(chapter_id.as_str()).copied())
                            || summary.as_ref().and_then(|value| value.get("needsRewrite"))
                                .and_then(Value::as_bool).unwrap_or(false);
                        let quality_shortfall = current
                            .is_some_and(|revision| revision.quality_status.eq_ignore_ascii_case("too_short"));
                        let checkpoint_needs_rewrite = checkpoint_summary
                            .as_ref()
                            .and_then(|value| value.get("failed"))
                            .and_then(serde_json::Value::as_u64)
                            .is_some_and(|failed| failed > 0);
                        let kept_original = intentionally_kept.contains(chapter_id.as_str());
                        let needs_rewrite = if kept_original || skipped_ids.contains(chapter_id.as_str()) {
                            json!(false)
                        } else if summary.is_some() || summary_needs_rewrite
                            || quality_shortfall
                            || checkpoint_summary.is_some()
                        {
                            json!(summary_needs_rewrite || quality_shortfall || checkpoint_needs_rewrite)
                        } else {
                            serde_json::Value::Null
                        };
                        let checkpoint_failure = checkpoint_summary.as_ref().and_then(|value| {
                            let failed = value.get("failed").and_then(serde_json::Value::as_u64).unwrap_or_default();
                            (failed > 0).then(|| value.clone())
                        });
                        let summary_revision = summary.as_ref().and_then(|value| {
                            value
                                .get("summaryRevision")
                                .cloned()
                                .filter(|revision| !revision.is_null())
                        });
                        let identification_json = summary
                            .as_ref()
                            .and_then(|value| value.get("identificationJson"))
                            .cloned()
                            .unwrap_or(serde_json::Value::Null);
                        json!({
                            "id": chapter_id,
                            "order": node.order,
                            "title": node.title,
                            "kind": "chapter",
                            "text": if compact_workspace {
                                "".to_owned()
                            } else {
                                original.clone()
                            },
                            "wordCount": node.word_count,
                            "byteStart": node.byte_start,
                            "byteEnd": node.byte_end,
                            "sourceHash": node.source_hash,
                            "rewriteTextAvailable": current.is_some(),
                            "needsRewrite": needs_rewrite,
                            "rewriteKeptOriginal": kept_original,
                            "currentRewrite": current_json,
                            "rewriteScenes": checkpoint_summary,
                            "rewriteFailure": checkpoint_failure,
                            "rewriteHistory": revisions,
                            "summary": summary,
                            // The workbench consumes this alias as
                            // the scene/marker input for stage 3.
                            "rewriteReason": identification_json,
                            "sceneCategoryCounts": summary_by_chapter.get(chapter_id.as_str())
                                .and_then(|task| scene_category_counts.get(&task.id)).cloned().unwrap_or_default(),
                            "summaryRevision": summary_revision,
                        })
                    })
                    .collect::<Vec<_>>();
                (
                    StatusCode::OK,
                    Json(json!({
                        "project": project,
                        "snapshot": if index_view && !execution_view {
                            index_snapshot(&snapshot)
                        } else if query.progress_only {
                            let mut compact_snapshot =
                                serde_json::to_value(&snapshot).unwrap_or_else(|_| json!({}));
                            if let Some(object) = compact_snapshot.as_object_mut() {
                                object.remove("configJson");
                                object.remove("modelConfigJson");
                            }
                            compact_snapshot
                        } else {
                            serde_json::to_value(&snapshot).unwrap_or_else(|_| json!({}))
                        },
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
                        "rewriteStatistics": rewrite_statistics,
                        "summaryRun": if query.progress_only || index_view {
                            summary_run.as_ref().map(|run| {
                                let mut value = serde_json::to_value(run).unwrap_or_else(|_| json!({}));
                                if let Some(object) = value.as_object_mut() {
                                    object.remove("snapshotJson");
                                }
                                value
                            })
                        } else {
                            summary_run
                                .as_ref()
                                .map(|run| serde_json::to_value(run).unwrap_or_else(|_| json!({})))
                        },
                        "summaryChapters": if query.progress_only || index_view {
                            serde_json::Value::Array(Vec::new())
                        } else {
                            serde_json::to_value(summary_chapters).unwrap_or_else(|_| json!([]))
                        },
                        "approvedSceneSet": if query.progress_only || index_view {
                            serde_json::Value::Null
                        } else {
                            serde_json::to_value(approved_scene_set).unwrap_or(serde_json::Value::Null)
                        },
                        "summarySkipChapterIds": skipped_chapters,
                        "workbenchCheckpoint": workbench_checkpoint,
                        "chapters": chapters,
                        "pageInfo": if page_requested {
                            page_info
                        } else {
                            serde_json::Value::Null
                        },
                        "workspace": {"stage": durable_summary_stage, "reopenable": true},
                    })),
                )
            }
        }
        Err(error) => storage_error_response(error),
    }
}

fn index_snapshot(snapshot: &ProjectSnapshot) -> serde_json::Value {
    let mut value = serde_json::to_value(snapshot).unwrap_or_else(|_| json!({}));
    if let Some(object) = value.as_object_mut() {
        object.remove("modelConfigJson");
        let mut config: serde_json::Value =
            serde_json::from_str(&snapshot.config_json).unwrap_or_else(|_| json!({}));
        if let Some(config) = config.as_object_mut() {
            for key in [
                "templateDocument",
                "summaryTemplateDocument",
                "rewriteTemplateDocument",
                "modelConfigJson",
                "summaryModelConfigJson",
                "rewriteModelConfigJson",
            ] {
                config.remove(key);
            }
        }
        object.insert("configJson".to_owned(), json!(config.to_string()));
    }
    value
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

/// Project the persisted rewrite candidate through the same quality metric
/// used by the application service.  The workbench can therefore render its
/// list badge, right-hand counters, and retry decision from one read-model
/// payload instead of mixing UTF-16 lengths with the Rust result.
fn rewrite_quality_payload(
    snapshot: &ProjectSnapshot,
    original: &str,
    revision: &renovel_domain::RewriteRevision,
    text: &str,
) -> serde_json::Value {
    let budget = revision
        .budget_snapshot_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<renovel_domain::RewriteBudgetSnapshot>(json).ok());
    let target_delta = budget
        .as_ref()
        .map(|budget| budget.effective_target_delta)
        .unwrap_or_else(|| usize::try_from(snapshot.target_characters).unwrap_or_default());
    let persisted_status = revision.quality_status.trim();
    let measured = if matches!(
        QualityStatus::parse(persisted_status),
        Some(QualityStatus::NoSceneSkipped)
    ) {
        Some(evaluate_no_scene(original))
    } else if (budget.is_some() && target_delta > 0)
        || target_delta >= runtime_core::MIN_TARGET_DELTA
    {
        evaluate_quality(original, text, target_delta).ok()
    } else {
        None
    };
    let original_count = measured
        .as_ref()
        .map(|value| value.original_count)
        .unwrap_or_else(|| count_graphemes_non_whitespace(original));
    let result_count = measured
        .as_ref()
        .map(|value| value.result_count)
        .unwrap_or_else(|| count_graphemes_non_whitespace(text));
    let actual_delta = measured
        .as_ref()
        .map(|value| value.actual_delta)
        .unwrap_or(result_count as i64 - original_count as i64);
    let measured_status = measured
        .as_ref()
        .map(|value| value.status.as_str())
        .unwrap_or("unchecked");
    let status = if persisted_status.is_empty() {
        measured_status
    } else {
        persisted_status
    };
    json!({
        "metricVersion": measured
            .as_ref()
            .map(|value| value.metric_version.as_str())
            .unwrap_or(QUALITY_METRIC_VERSION),
        "originalCount": original_count,
        "resultCount": result_count,
        "actualDelta": actual_delta,
        "targetDelta": measured
            .as_ref()
            .map(|value| value.target_delta)
            .unwrap_or(target_delta),
        "lowerBound": measured
            .as_ref()
            .map(|value| value.lower_bound)
            .unwrap_or(target_delta),
        "upperBound": measured
            .as_ref()
            .map(|value| value.upper_bound)
            .unwrap_or(target_delta),
        "status": status,
        "measuredStatus": measured_status,
        "budget": budget,
        "configChanged": revision.quality_config_changed,
        "configChangeReason": revision.quality_config_change_reason,
        "exportAllowed": measured
            .as_ref()
            .map(|value| value.export_allowed)
            .unwrap_or(false),
    })
}

/// Return the task metadata together with the active revision payload.
///
/// The summary run endpoints intentionally expose tasks and revisions as
/// separate resources.  The workbench endpoint is the recovery/read model,
/// though, so each chapter needs the revision JSON in the same object as its
/// task status.  Keeping this projection at the HTTP boundary preserves the
/// append-only storage model while allowing clients to reopen a completed
/// project without issuing one request per chapter.
fn summary_chapter_payload(
    storage: &Storage,
    task: &renovel_domain::SummaryChapterTask,
    compact: bool,
) -> serde_json::Value {
    if compact {
        // Progress polling only needs the durable task state and whether a
        // revision payload exists.  Do not serialize task hashes/timestamps
        // or the potentially large summary/scene JSON on every poll.
        let revision = storage.current_summary_revision(task.id).ok().flatten();
        return json!({
            "id": task.id,
            "runId": task.run_id,
            "chapterId": task.chapter_id,
            "chapterOrder": task.chapter_order,
            "summaryStatus": task.summary_status,
            "identificationStatus": task.identification_status,
            "status": task.status,
            "errorKind": task.error_kind,
            "errorMessage": task.error_message,
            "revision": task.revision,
            "summaryPayloadAvailable": revision
                .as_ref()
                .is_some_and(|value| value.summary_json.is_some()),
            "identificationPayloadAvailable": revision
                .as_ref()
                .is_some_and(|value| value.identification_json.is_some()),
            "summaryRevisionId": revision.as_ref().map(|value| value.id),
        });
    }

    let mut payload = serde_json::to_value(task).unwrap_or_else(|_| json!({}));
    let Some(object) = payload.as_object_mut() else {
        return payload;
    };

    // Keep the task-level statuses available even when the client only reads
    // the nested summary object.  These aliases are harmless for newer
    // clients and are required by the standalone workbench.
    object.insert("summaryStatus".to_owned(), json!(task.summary_status));
    object.insert(
        "identificationStatus".to_owned(),
        json!(task.identification_status),
    );

    let Some(revision) = storage.current_summary_revision(task.id).ok().flatten() else {
        object.insert("summaryJson".to_owned(), serde_json::Value::Null);
        object.insert("identificationJson".to_owned(), serde_json::Value::Null);
        object.insert("summaryPayloadAvailable".to_owned(), json!(false));
        object.insert("identificationPayloadAvailable".to_owned(), json!(false));
        return payload;
    };

    // These values are persisted as JSON text because revisions are append
    // only blobs.  The workspace read model is consumed by the recovered
    // RENovel UI, which needs to address `plot`, `characters`, `keyEvents`
    // and `scenes` directly.  Decode valid JSON at this boundary while
    // retaining the original text in explicit `*Text` fields for clients
    // that need the exact revision payload.
    let summary_json = revision.summary_json.as_deref().map(parse_json_value);
    let identification_json = revision
        .identification_json
        .as_deref()
        .map(parse_json_value);
    object.insert(
        "summaryJson".to_owned(),
        summary_json.clone().unwrap_or(serde_json::Value::Null),
    );
    object.insert(
        "identificationJson".to_owned(),
        identification_json
            .clone()
            .unwrap_or(serde_json::Value::Null),
    );
    object.insert("summaryJsonText".to_owned(), json!(revision.summary_json));
    object.insert(
        "identificationJsonText".to_owned(),
        json!(revision.identification_json),
    );
    object.insert("summaryRevision".to_owned(), json!(revision));
    payload
}

/// Metadata-only summary projection used by `workspace?view=index`.  It
/// intentionally does not resolve the current summary revision or deserialize
/// its potentially large summary/identification JSON.
fn summary_chapter_index_payload(
    task: &renovel_domain::SummaryChapterTask,
    availability: (bool, bool, bool),
) -> serde_json::Value {
    json!({
        "id": task.id,
        "runId": task.run_id,
        "chapterId": task.chapter_id,
        "chapterOrder": task.chapter_order,
        "sourceHash": task.source_hash,
        "summaryStatus": task.summary_status,
        "identificationStatus": task.identification_status,
        "status": task.status,
        "revision": task.revision,
        "updatedAt": task.updated_at,
        "summaryRevision": task.current_revision_id,
        "textAvailable": task.current_revision_id.is_some(),
        "summaryPayloadAvailable": availability.0,
        "identificationPayloadAvailable": availability.1,
        "needsRewrite": availability.2,
    })
}

fn parse_json_value(text: &str) -> serde_json::Value {
    serde_json::from_str(text).unwrap_or_else(|_| serde_json::Value::String(text.to_owned()))
}

async fn list_models(State(state): State<AppState>) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "model storage is not configured"})),
        );
    };
    match wizard.storage().list_model_records() {
        Ok(records) => {
            let models = records.iter().map(model_dto).collect::<Vec<_>>();
            (StatusCode::OK, Json(json!({"models": models})))
        }
        Err(error) => storage_error_response(error),
    }
}

async fn get_model(
    State(state): State<AppState>,
    Path(model_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "model storage is not configured"})),
        );
    };
    match wizard.storage().get_model_record(model_id) {
        Ok(record) => (StatusCode::OK, Json(json!({"model": model_dto(&record)}))),
        Err(error) => storage_error_response(error),
    }
}

async fn create_model(State(state): State<AppState>, Json(input): Json<ModelCreation>) -> Response {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "model storage is not configured"})),
        )
            .into_response();
    };
    create_or_update_model(&state, wizard.storage(), None, input, None).await
}

async fn update_model(
    State(state): State<AppState>,
    Path(model_id): Path<EntityId>,
    Query(query): Query<ModelRevisionQuery>,
    Json(input): Json<ModelCreation>,
) -> Response {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "model storage is not configured"})),
        )
            .into_response();
    };
    let expected_revision = input.expected_revision.or(query.expected_revision);
    create_or_update_model(
        &state,
        wizard.storage(),
        Some(model_id),
        input,
        expected_revision,
    )
    .await
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ModelRevisionQuery {
    expected_revision: Option<i64>,
}

async fn delete_model(
    State(state): State<AppState>,
    Path(model_id): Path<EntityId>,
    Query(query): Query<ModelRevisionQuery>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "model storage is not configured"})),
        )
            .into_response();
    };
    let Some(expected_revision) = query.expected_revision else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "expectedRevision is required"})),
        )
            .into_response();
    };
    let record = match wizard.storage().get_model_record(model_id) {
        Ok(record) => record,
        Err(error) => return storage_error_response(error).into_response(),
    };
    match wizard.storage().delete_model(model_id, expected_revision) {
        Ok(()) => {
            if let Some(reference) = record.credential_ref.as_deref() {
                let _ = state.secrets.delete(reference).await;
            }
            StatusCode::NO_CONTENT.into_response()
        }
        Err(error) => storage_error_response(error).into_response(),
    }
}

async fn set_default_model(
    State(state): State<AppState>,
    Path(model_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "model storage is not configured"})),
        );
    };
    match wizard.storage().get_model_record(model_id) {
        Ok(record) if illustrations::is_image_model(&record) || videos::is_video_model(&record) => {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"error":"图片或视频模型不能设为总结或改写默认模型"})),
            );
        }
        Err(error) => return storage_error_response(error),
        _ => {}
    }
    match wizard.storage().set_default_model(model_id) {
        Ok(record) => (StatusCode::OK, Json(json!({"model": model_dto(&record)}))),
        Err(error) => storage_error_response(error),
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ModelTestRequest {
    #[serde(default, alias = "key")]
    api_key: Option<String>,
    #[serde(default)]
    mode: Option<String>,
    /// Optional explicit reasoning depth for a real completion probe.  This
    /// is intentionally independent from the catalog capability resolver so
    /// a provider can be tested before we decide whether to expose a control
    /// for it.
    #[serde(default, alias = "reasoningEffort", alias = "reasoning_effort")]
    reasoning: Option<ReasoningSelection>,
}

async fn model_info(
    State(state): State<AppState>,
    Path(model_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "model storage is not configured"})),
        );
    };
    let record = match wizard.storage().get_model_record(model_id) {
        Ok(record) => record,
        Err(error) => return storage_error_response(error),
    };
    if videos::is_video_model(&record) {
        return (
            StatusCode::OK,
            Json(json!({"models":[{"id":"minimax-h3"}],"model":model_dto(&record)})),
        );
    }
    let client = match provider_client_for_record(&record, &state.secrets) {
        Ok(client) => client,
        Err(error) => return provider_error_response(error),
    };
    match client.list_models().await {
        Ok(models) => (
            StatusCode::OK,
            Json(
                json!({"models": if illustrations::is_image_model(&record) { renovel_providers::filter_image_models(models) } else { models }, "model": model_dto(&record)}),
            ),
        ),
        Err(error) => provider_error_response(error),
    }
}

async fn test_model_connection(
    State(state): State<AppState>,
    Path(model_id): Path<EntityId>,
    Json(request): Json<ModelTestRequest>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "model storage is not configured"})),
        );
    };
    let record = match wizard.storage().get_model_record(model_id) {
        Ok(record) => record,
        Err(error) => return storage_error_response(error),
    };
    let requested_mode = request.mode.as_deref().unwrap_or("models");
    let vision = requested_mode.eq_ignore_ascii_case("vision");
    if vision && (illustrations::is_image_model(&record) || videos::is_video_model(&record)) {
        return (
            StatusCode::OK,
            Json(
                json!({"ok":false,"kind":"wrong_model_type","message":"识图测试需要能接收图片并返回文本的模型"}),
            ),
        );
    }
    if let Some(api_key) = request.api_key.as_deref() {
        if api_key.trim().is_empty() {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "apiKey cannot be empty"})),
            );
        }
        let Some(reference) = record.credential_ref.as_deref() else {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"error": "model credential reference is not configured"})),
            );
        };
        if let Err(error) = state
            .secrets
            .put(reference, SecretValue::new(api_key.to_owned()))
            .await
        {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"error": safe_secret_store_error(error)})),
            );
        }
    }
    if videos::is_video_model(&record) {
        if request
            .mode
            .as_deref()
            .is_some_and(|mode| mode.eq_ignore_ascii_case("hydrate"))
        {
            return (
                StatusCode::OK,
                Json(
                    json!({"ok":true,"kind":"ok","message":"credential loaded","model":model_dto(&record)}),
                ),
            );
        }
        return videos::probe_model(&state, record.credential_ref.as_deref(), request.api_key)
            .await;
    }
    let client = match provider_client_for_record(&record, &state.secrets) {
        Ok(client) => client,
        Err(error) => return provider_test_response(error),
    };
    let requested_reasoning = request.reasoning.and_then(reasoning_effort_from_selection);
    if vision {
        return match videos::probe_image_input(&client, &record.model.model_id).await {
            Ok(true) => (
                StatusCode::OK,
                Json(json!({"ok":true,"kind":"ok","message":"识图通过，模型正确读取了测试图片"})),
            ),
            Ok(false) => (
                StatusCode::OK,
                Json(
                    json!({"ok":false,"kind":"image_not_verified","message":"模型未正确读取测试图片。请检查该服务是否转发图片输入。"}),
                ),
            ),
            Err(
                error @ ProviderError::Server {
                    status: 400 | 415 | 422,
                },
            ) => (
                StatusCode::OK,
                Json(
                    json!({"ok":false,"kind":"image_request_rejected","message":format!("当前接口拒绝了图片请求（{}）",error.safe_summary())}),
                ),
            ),
            Err(error) => provider_test_response(error),
        };
    }
    if requested_mode.eq_ignore_ascii_case("hydrate") {
        return (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "kind": "ok",
                "message": "credential loaded",
                "model": model_dto(&record),
            })),
        );
    }
    if client.config().protocol == Protocol::OpenAiImages {
        return match image_connection_probe(&client, &record.model.model_id).await {
            Ok(models) => (
                StatusCode::OK,
                Json(
                    json!({"ok":true,"kind":"ok","message":"连接通过；尚未进行实际生图","generationTested":false,"models":models,"model":model_dto(&record)}),
                ),
            ),
            Err(error) => image_test_response(error),
        };
    }
    let result = if requested_mode.eq_ignore_ascii_case("completion") {
        probe_completion(&client, &record.model.model_id, requested_reasoning).await
    } else {
        match client.list_models().await {
            Ok(models) if models.is_empty() => {
                probe_completion(&client, &record.model.model_id, requested_reasoning).await
            }
            Ok(models) if !models.iter().any(|model| model.id == record.model.model_id) => {
                Err(ProviderError::ModelNotFound)
            }
            Ok(models) => {
                return (
                    StatusCode::OK,
                    Json(json!({
                        "ok": true,
                        "kind": "ok",
                        "message": "provider connection succeeded",
                        "models": models,
                        "model": model_dto(&record),
                    })),
                );
            }
            Err(ProviderError::ModelNotFound | ProviderError::Decode) => {
                probe_completion(&client, &record.model.model_id, requested_reasoning).await
            }
            Err(error) => Err(error),
        }
    };
    match result {
        Ok(_) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "kind": "ok",
                "message": "provider connection succeeded",
                "model": model_dto(&record),
            })),
        ),
        Err(error) => provider_test_response(error),
    }
}

struct PreviewModelConnection {
    client: ProviderClient<PlatformSecretStore>,
    model_id: String,
    temporary_credential_ref: Option<String>,
    secrets: Arc<PlatformSecretStore>,
}

impl PreviewModelConnection {
    async fn cleanup(self) {
        if let Some(reference) = self.temporary_credential_ref {
            let _ = self.secrets.delete(&reference).await;
        }
    }
}

async fn preview_model_info(
    State(state): State<AppState>,
    Json(input): Json<ModelCreation>,
) -> Response {
    if input.provider == renovel_providers::linseek_video::PROVIDER {
        return Json(json!({"models":[{"id":"minimax-h3"}]})).into_response();
    }
    let preview = match preview_model_connection(&state, input).await {
        Ok(preview) => preview,
        Err(response) => return response,
    };
    let is_image = preview.client.config().protocol == Protocol::OpenAiImages;
    let result = preview.client.list_models().await.map(|models| {
        if is_image {
            renovel_providers::filter_image_models(models)
        } else {
            models
        }
    });
    preview.cleanup().await;
    match result {
        Ok(models) => (StatusCode::OK, Json(json!({"models": models}))).into_response(),
        Err(error) => provider_error_response(error).into_response(),
    }
}

async fn preview_model_test(
    State(state): State<AppState>,
    Json(input): Json<ModelCreation>,
) -> Response {
    if input.provider == renovel_providers::linseek_video::PROVIDER {
        let prepared = match prepare_model_config(&input, None) {
            Ok(prepared) => prepared,
            Err(message) => return model_input_error(message),
        };
        return videos::probe_model(&state, prepared.credential_ref.as_deref(), prepared.api_key)
            .await
            .into_response();
    }
    let preview = match preview_model_connection(&state, input).await {
        Ok(preview) => preview,
        Err(response) => return response,
    };
    let is_image = preview.client.config().protocol == Protocol::OpenAiImages;
    if is_image {
        let result = image_connection_probe(&preview.client, &preview.model_id).await;
        preview.cleanup().await;
        return match result {
            Ok(_) => (StatusCode::OK, Json(json!({"ok":true,"kind":"ok","message":"连接通过；尚未进行实际生图","generationTested":false}))).into_response(),
            Err(error) => image_test_response(error).into_response(),
        };
    }
    let result = probe_completion(&preview.client, &preview.model_id, None).await;
    preview.cleanup().await;
    match result {
        Ok(()) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "kind": "ok",
                "message": if is_image { "连接通过；尚未进行实际生图" } else { "provider connection succeeded" },
                "generationTested": false,
            })),
        )
            .into_response(),
        Err(error) => provider_test_response(error).into_response(),
    }
}

#[allow(clippy::result_large_err)]
async fn preview_model_connection(
    state: &AppState,
    input: ModelCreation,
) -> Result<PreviewModelConnection, Response> {
    let mut input = input;
    let model_id = input.model_id.trim().to_owned();
    if model_id.is_empty() {
        return Err(model_input_error("modelId cannot be empty".to_owned()));
    }
    input.model_id = model_id.clone();
    if input.api_key.as_deref().is_some_and(is_masked_api_key) {
        input.api_key = None;
    }
    let prepared = prepare_model_config(&input, None).map_err(model_input_error)?;
    let api_key = prepared.api_key.filter(|value| !is_masked_api_key(value));
    let (credential_ref, temporary_credential_ref) = if let Some(api_key) = api_key {
        if api_key.trim().is_empty() {
            return Err(model_input_error("apiKey cannot be empty".to_owned()));
        }
        let reference = format!("preview/{}", uuid::Uuid::new_v4());
        state
            .secrets
            .put(&reference, SecretValue::new(api_key))
            .await
            .map_err(|_| provider_error_response(ProviderError::SecretStore).into_response())?;
        (reference.clone(), Some(reference))
    } else if let Some(reference) = prepared.credential_ref {
        if let Err(error) = validate_credential_ref(&reference) {
            return Err(model_input_error(error.to_owned()));
        }
        let secret = state
            .secrets
            .get(&reference)
            .await
            .map_err(|_| provider_error_response(ProviderError::SecretStore).into_response())?;
        if secret.is_none() {
            return Err(provider_error_response(ProviderError::MissingCredential).into_response());
        }
        (reference, None)
    } else {
        return Err(provider_error_response(ProviderError::MissingCredential).into_response());
    };
    let mut config = serde_json::from_str::<serde_json::Value>(&prepared.config_json)
        .map_err(|error| model_input_error(format!("model config JSON is invalid: {error}")))?;
    config
        .as_object_mut()
        .expect("prepared model config is an object")
        .insert(
            "credentialRef".to_owned(),
            serde_json::Value::String(credential_ref.clone()),
        );
    let record = renovel_storage::ModelRecord {
        model: renovel_domain::Model {
            id: uuid::Uuid::new_v4(),
            provider: input.provider,
            model_id,
            display_name: if input.display_name.trim().is_empty() {
                "模型预览".to_owned()
            } else {
                input.display_name
            },
            config_json: serde_json::to_string(&config).map_err(|error| {
                model_input_error(format!("model config JSON cannot be serialized: {error}"))
            })?,
            revision: 1,
        },
        credential_ref: Some(credential_ref),
        is_default: false,
        config_hash: String::new(),
    };
    let client = match provider_client_for_record(&record, &state.secrets) {
        Ok(client) => client,
        Err(error) => {
            if let Some(reference) = temporary_credential_ref.as_deref() {
                let _ = state.secrets.delete(reference).await;
            }
            return Err(provider_error_response(error).into_response());
        }
    };
    Ok(PreviewModelConnection {
        client,
        model_id: record.model.model_id,
        temporary_credential_ref,
        secrets: Arc::clone(&state.secrets),
    })
}

fn is_masked_api_key(value: &str) -> bool {
    let value = value.trim();
    !value.is_empty()
        && value
            .chars()
            .all(|character| character == '•' || character == '*')
}

async fn create_or_update_model(
    state: &AppState,
    storage: &Storage,
    model_id: Option<EntityId>,
    input: ModelCreation,
    expected_revision: Option<i64>,
) -> Response {
    let existing = match model_id {
        Some(id) => match storage.get_model_record(id) {
            Ok(record) => Some(record),
            Err(error) => return storage_error_response(error).into_response(),
        },
        None => None,
    };
    if model_id.is_some() && expected_revision.is_none() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "expectedRevision is required for model updates"})),
        )
            .into_response();
    }
    if let Err(error) = storage.check_model_name_available(&input.display_name, model_id) {
        return storage_error_response(error).into_response();
    }
    let prepared = match prepare_model_config(&input, existing.as_ref()) {
        Ok(prepared) => prepared,
        Err(error) => return model_input_error(error),
    };
    if let Some(record) = existing.as_ref() {
        let next: serde_json::Value =
            serde_json::from_str(&prepared.config_json).unwrap_or_default();
        let next_is_image = input.provider == "custom_image"
            || next["protocol"] == "openai_images"
            || next["modelKind"] == "image";
        if illustrations::is_image_model(record) != next_is_image
            || videos::is_video_model(record)
                != (input.provider == renovel_providers::linseek_video::PROVIDER)
        {
            return (
                StatusCode::CONFLICT,
                Json(json!({"error":"模型类别无法转换，请接入独立模型以保留现有绑定"})),
            )
                .into_response();
        }
    }
    let credential_ref = prepared
        .credential_ref
        .or_else(|| {
            existing
                .as_ref()
                .and_then(|record| record.credential_ref.clone())
        })
        .or_else(|| {
            prepared
                .api_key
                .as_ref()
                .map(|_| format!("model/{}", uuid::Uuid::new_v4()))
        });
    if let Some(reference) = credential_ref.as_deref()
        && let Err(error) = validate_credential_ref(reference)
    {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": error}))).into_response();
    }

    let secret_replacement = prepared.api_key.clone();
    if let Some(value) = secret_replacement.as_deref() {
        if value.trim().is_empty() {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "apiKey cannot be empty"})),
            )
                .into_response();
        }
        if let Err(error) = state
            .secrets
            .put(
                credential_ref.as_deref().unwrap_or_default(),
                SecretValue::new(value.to_owned()),
            )
            .await
        {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"error": safe_secret_store_error(error)})),
            )
                .into_response();
        }
    }

    let saved = match model_id {
        None => storage.create_model_with_connection(
            &input.provider,
            &input.model_id,
            &input.display_name,
            &prepared.config_json,
            credential_ref.as_deref(),
        ),
        Some(id) => storage.update_model_with_connection(
            id,
            expected_revision.expect("checked above"),
            &input.provider,
            &input.model_id,
            &input.display_name,
            &prepared.config_json,
            credential_ref.as_deref(),
        ),
    };
    match saved {
        Ok(record) => {
            if let Some(old_reference) = existing
                .as_ref()
                .and_then(|record| record.credential_ref.as_deref())
                .filter(|old| Some(*old) != credential_ref.as_deref())
            {
                let _ = state.secrets.delete(old_reference).await;
            }
            let status = if model_id.is_some() {
                StatusCode::OK
            } else {
                StatusCode::CREATED
            };
            (status, Json(json!({"model": model_dto(&record)}))).into_response()
        }
        Err(error) => {
            if model_id.is_none()
                && let Some(reference) = credential_ref.as_deref()
            {
                let _ = state.secrets.delete(reference).await;
            }
            storage_error_response(error).into_response()
        }
    }
}

struct PreparedModelConfig {
    config_json: String,
    api_key: Option<String>,
    credential_ref: Option<String>,
}

fn capability_dialect(protocol: Protocol) -> Dialect {
    match protocol {
        Protocol::OpenAiImages | Protocol::LinSeekQueue => Dialect::OpenAiChatCompletions,
        Protocol::OpenAiChatCompletions => Dialect::OpenAiChatCompletions,
        Protocol::OpenAiResponses => Dialect::OpenAiResponses,
        Protocol::AnthropicMessages => Dialect::AnthropicMessages,
    }
}

fn capability_provider_scope(provider: &str) -> Option<String> {
    let normalized = provider
        .trim()
        .to_ascii_lowercase()
        .replace(['_', ' '], "-");
    (!normalized.is_empty()).then_some(normalized)
}

fn resolve_model_capability(
    provider: &str,
    model_id: &str,
    protocol: Protocol,
) -> ResolvedCapability {
    CapabilityRegistry::bundled().resolve(
        capability_provider_scope(provider).as_deref(),
        model_id,
        Some(capability_dialect(protocol)),
    )
}

fn parse_reasoning_selection(value: &str) -> Option<ReasoningSelection> {
    match value.trim().to_ascii_lowercase().as_str() {
        "default" | "auto" | "automatic" | "provider_default" => Some(ReasoningSelection::Default),
        "none" | "off" | "disabled" => Some(ReasoningSelection::None),
        "minimal" | "minimum" => Some(ReasoningSelection::Minimal),
        "low" => Some(ReasoningSelection::Low),
        "medium" | "balanced" => Some(ReasoningSelection::Medium),
        "high" => Some(ReasoningSelection::High),
        "xhigh" | "extra_high" | "extra-high" => Some(ReasoningSelection::Xhigh),
        "max" | "maximum" => Some(ReasoningSelection::Max),
        "ultra" | "ultrahigh" | "ultra_high" | "ultra-high" => Some(ReasoningSelection::Ultra),
        _ => None,
    }
}

fn configured_reasoning_value(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<Option<ReasoningSelection>, String> {
    for key in [
        "reasoning",
        "reasoningEffort",
        "reasoning_effort",
        "thinkingLevel",
        "thinking_level",
    ] {
        let Some(value) = object.get(key) else {
            continue;
        };
        let raw = value
            .as_str()
            .ok_or_else(|| format!("{key} must be a string"))?;
        let selection = parse_reasoning_selection(raw)
            .ok_or_else(|| format!("unsupported reasoning selection: {raw}"))?;
        return Ok(Some(selection));
    }
    Ok(None)
}

fn reasoning_effort_from_config(config_json: &str) -> Option<ReasoningEffort> {
    let config = serde_json::from_str::<serde_json::Value>(config_json).ok()?;
    let object = config.as_object()?;
    configured_reasoning_value(object)
        .ok()
        .flatten()
        .and_then(reasoning_effort_from_selection)
}

fn reasoning_effort_from_selection(selection: ReasoningSelection) -> Option<ReasoningEffort> {
    match selection {
        ReasoningSelection::Default => None,
        ReasoningSelection::None => Some(ReasoningEffort::None),
        ReasoningSelection::Minimal => Some(ReasoningEffort::Minimal),
        ReasoningSelection::Low => Some(ReasoningEffort::Low),
        ReasoningSelection::Medium => Some(ReasoningEffort::Medium),
        ReasoningSelection::High => Some(ReasoningEffort::High),
        ReasoningSelection::Xhigh => Some(ReasoningEffort::Xhigh),
        ReasoningSelection::Max => Some(ReasoningEffort::Max),
        ReasoningSelection::Ultra => Some(ReasoningEffort::Ultra),
    }
}

fn configured_temperature_for_model(
    config_json: &str,
    provider: &str,
    model_id: &str,
    protocol: Protocol,
) -> Option<f32> {
    let config = serde_json::from_str::<serde_json::Value>(config_json).ok()?;
    let value = config
        .get("temperature")
        .and_then(serde_json::Value::as_f64)
        .filter(|value| (0.0..=2.0).contains(value))
        .map(|value| value as f32);
    let selection = config
        .as_object()
        .and_then(|object| configured_reasoning_value(object).ok().flatten())
        .unwrap_or(ReasoningSelection::Default);
    let capability = resolve_model_capability(provider, model_id, protocol);
    if capability.profile().temperature_incompatible_with_reasoning
        && !selection.is_default()
        && !selection.is_none()
    {
        None
    } else {
        value
    }
}

fn model_capability_dto(
    provider: &str,
    model_id: &str,
    protocol: Protocol,
    config: &serde_json::Value,
) -> serde_json::Value {
    if protocol == Protocol::OpenAiImages {
        return json!({
            "modelKind": "image", "reasoningSupported": false,
            "reasoningOptions": ["default"], "reasoning": "default",
            "defaultReasoning": "default", "thinkingMode": "locked_default",
            "image": renovel_providers::image_capability_for_config(model_id, config).ok(),
        });
    }
    let registry = CapabilityRegistry::bundled();
    let resolved = registry.resolve(
        capability_provider_scope(provider).as_deref(),
        model_id,
        Some(capability_dialect(protocol)),
    );
    let profile = resolved.profile();
    let options = stable_reasoning_options(profile);
    let mut reasoning_options = vec![ReasoningSelection::Default];
    reasoning_options.extend(options.iter().copied());
    reasoning_options.dedup();
    let reasoning =
        configured_reasoning_value(config.as_object().unwrap_or(&serde_json::Map::new()))
            .ok()
            .flatten()
            .unwrap_or(ReasoningSelection::Default);
    json!({
        "profileId": profile.profile_id,
        "displayName": profile.display_name,
        "verified": resolved.is_verified_profile(),
        "evidence": profile.evidence,
        "thinkingMode": profile.thinking_mode,
        "reasoningSupported": !options.is_empty(),
        "reasoningOptions": reasoning_options,
        "defaultReasoning": profile.default_reasoning,
        "reasoning": reasoning,
        "registryVersion": registry.version(),
        "registryRevision": registry.revision(),
    })
}

fn prepare_model_config(
    input: &ModelCreation,
    existing: Option<&renovel_storage::ModelRecord>,
) -> Result<PreparedModelConfig, String> {
    let raw = input
        .config_json
        .as_deref()
        .or_else(|| existing.map(|record| record.model.config_json.as_str()))
        .unwrap_or("{}");
    let mut value = serde_json::from_str::<serde_json::Value>(raw)
        .map_err(|error| format!("model config JSON is invalid: {error}"))?;
    if !value.is_object() {
        return Err("model config must be a JSON object".to_owned());
    }
    let mut extracted_key = None;
    remove_secret_fields(&mut value, &mut extracted_key);
    let api_key = input.api_key.clone().or(extracted_key);
    if input.provider == renovel_providers::linseek_video::PROVIDER {
        let base = input
            .base_url
            .as_deref()
            .or_else(|| value["baseUrl"].as_str())
            .unwrap_or(renovel_providers::linseek_video::BASE_URL)
            .trim()
            .trim_end_matches('/');
        if input.model_id != renovel_providers::linseek_video::MODEL
            || !matches!(
                base,
                "https://www.linseekai.com/v1" | "https://linseekai.com/v1"
            )
            || input
                .protocol
                .is_some_and(|protocol| protocol != Protocol::LinSeekQueue)
        {
            return Err("LinSeek 视频需要官方 HTTPS API 和 minimax-h3 模型".into());
        }
        return Ok(PreparedModelConfig {
            config_json: json!({"modelKind":"video","protocol":Protocol::LinSeekQueue,
                "baseUrl":renovel_providers::linseek_video::BASE_URL})
            .to_string(),
            api_key,
            credential_ref: input.credential_ref.clone(),
        });
    }
    let object = value
        .as_object_mut()
        .expect("model config object checked above");
    if let Some(base_url) = input
        .base_url
        .clone()
        .or_else(|| json_string(object, &["baseUrl", "base_url"]))
        .filter(|value| !value.trim().is_empty())
    {
        object.insert("baseUrl".to_owned(), serde_json::Value::String(base_url));
    }
    let protocol = input
        .protocol
        .or_else(|| json_protocol(object, "protocol"))
        .unwrap_or_else(|| protocol_for_model(&input.provider, &input.model_id));
    if protocol == Protocol::LinSeekQueue {
        return Err("请选择 LinSeek 视频供应商".into());
    }
    object.insert(
        "protocol".to_owned(),
        serde_json::to_value(protocol).map_err(|error| error.to_string())?,
    );
    let is_image = protocol == Protocol::OpenAiImages;
    object.insert(
        "modelKind".to_owned(),
        json!(if is_image { "image" } else { "text" }),
    );
    if is_image {
        for key in [
            "temperature",
            "maxTokens",
            "max_tokens",
            "reasoning",
            "reasoningEffort",
            "reasoning_effort",
            "thinkingLevel",
            "thinking_level",
            "retryDelaySeconds",
            "retry_delay_seconds",
            "retryDelay",
        ] {
            object.remove(key);
        }
    }
    let configured_reasoning = configured_reasoning_value(object)?;
    let reasoning = if is_image {
        None
    } else {
        input.reasoning.or(configured_reasoning)
    };
    let resolved_capability = resolve_model_capability(&input.provider, &input.model_id, protocol);
    if let Some(selection) = reasoning.filter(|selection| !selection.is_default()) {
        if !resolved_capability
            .profile()
            .reasoning_options
            .contains(&selection)
        {
            return Err(format!(
                "model {} does not support reasoning selection {}",
                input.model_id,
                serde_json::to_string(&selection).unwrap_or_else(|_| "unknown".to_owned())
            ));
        }
    }
    for key in [
        "reasoningEffort",
        "reasoning_effort",
        "thinkingLevel",
        "thinking_level",
    ] {
        object.remove(key);
    }
    match reasoning {
        Some(ReasoningSelection::Default) | None => {
            object.remove("reasoning");
        }
        Some(selection) => {
            object.insert(
                "reasoning".to_owned(),
                serde_json::to_value(selection).map_err(|error| error.to_string())?,
            );
        }
    }
    if let Some(temperature) = object.get("temperature") {
        let upper_bound = if protocol == Protocol::AnthropicMessages {
            1.0
        } else {
            2.0
        };
        if !temperature
            .as_f64()
            .is_some_and(|value| (0.0..=upper_bound).contains(&value))
        {
            return Err(format!("temperature must be between 0 and {upper_bound}"));
        }
    }
    let timeout_seconds = input
        .timeout_seconds
        .or_else(|| json_u64(object, &["timeoutSeconds", "timeout_seconds"]))
        .unwrap_or(300)
        .max(1);
    object.insert(
        "timeoutSeconds".to_owned(),
        serde_json::Value::from(timeout_seconds),
    );
    // Retry spacing belongs to the saved model connection, so two models
    // backed by the same provider can use different backoff policies. Keep a
    // small non-negative default for legacy records that predate this field.
    let retry_delay_seconds = json_u64(
        object,
        &["retryDelaySeconds", "retry_delay_seconds", "retryDelay"],
    )
    .unwrap_or(5)
    .min(3_600);
    object.insert(
        "retryDelaySeconds".to_owned(),
        serde_json::Value::from(retry_delay_seconds),
    );
    if is_image {
        object.remove("retryDelaySeconds");
    }
    let inferred_loopback_http = object
        .get("baseUrl")
        .or_else(|| object.get("base_url"))
        .and_then(serde_json::Value::as_str)
        .is_some_and(is_loopback_http_url);
    let allow_insecure_http = input
        .allow_insecure_http
        .or_else(|| json_bool(object, &["allowInsecureHttp", "allow_insecure_http"]))
        .unwrap_or(inferred_loopback_http);
    object.insert(
        "allowInsecureHttp".to_owned(),
        serde_json::Value::Bool(allow_insecure_http),
    );
    for (input_value, key, aliases) in [
        (
            input.completion_route.clone(),
            "completionRoute",
            ["completionRoute", "completion_route"],
        ),
        (
            input.models_route.clone(),
            "modelsRoute",
            ["modelsRoute", "models_route"],
        ),
    ] {
        if let Some(route) = input_value.or_else(|| json_string(object, &aliases)) {
            object.insert(key.to_owned(), serde_json::Value::String(route));
        }
    }
    let credential_ref = input.credential_ref.clone().or_else(|| {
        object
            .get("credentialRef")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    });
    if let Some(reference) = credential_ref.as_deref() {
        object.insert(
            "credentialRef".to_owned(),
            serde_json::Value::String(reference.to_owned()),
        );
    }
    if is_image
        && renovel_providers::image_capability(&input.model_id, value.get("imageCapability"))
            .is_some()
    {
        renovel_providers::image_capability_for_config(&input.model_id, &value)
            .map_err(|error| error.to_string())?;
    }
    let config_json = serde_json::to_string(&value)
        .map_err(|error| format!("model config JSON cannot be serialized: {error}"))?;
    Ok(PreparedModelConfig {
        config_json,
        api_key,
        credential_ref,
    })
}

fn json_string(
    object: &serde_json::Map<String, serde_json::Value>,
    keys: &[&str],
) -> Option<String> {
    keys.iter()
        .find_map(|key| object.get(*key).and_then(serde_json::Value::as_str))
        .map(str::to_owned)
}

fn json_u64(object: &serde_json::Map<String, serde_json::Value>, keys: &[&str]) -> Option<u64> {
    keys.iter()
        .find_map(|key| object.get(*key).and_then(serde_json::Value::as_u64))
}

fn json_bool(object: &serde_json::Map<String, serde_json::Value>, keys: &[&str]) -> Option<bool> {
    keys.iter()
        .find_map(|key| object.get(*key).and_then(serde_json::Value::as_bool))
}

fn json_protocol(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Option<Protocol> {
    object
        .get(key)
        .and_then(|value| serde_json::from_value(value.clone()).ok())
}

fn is_loopback_http_url(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or_default();
    let host = authority
        .rsplit_once(':')
        .map(|(host, _)| host)
        .unwrap_or(authority)
        .trim_matches(['[', ']']);
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

fn protocol_for_provider(provider: &str) -> Protocol {
    match provider.trim().to_ascii_lowercase().as_str() {
        "custom_image" | "openai_images" | "openai-images" => Protocol::OpenAiImages,
        renovel_providers::linseek_video::PROVIDER => Protocol::LinSeekQueue,
        "openai-responses" | "openai_responses" | "responses" => Protocol::OpenAiResponses,
        "anthropic" | "anthropic-messages" | "anthropic_messages" => Protocol::AnthropicMessages,
        _ => Protocol::OpenAiChatCompletions,
    }
}

fn protocol_for_model(provider: &str, model_id: &str) -> Protocol {
    // Model identifiers are not wire-protocol declarations.  AI2API exposes
    // the same Codex model through its OpenAI-compatible chat route, which is
    // also the route used by the legacy RENovel project.  Respect an
    // explicit `protocol` in the model snapshot; only infer from the provider
    // when the user did not choose one.
    let _ = model_id;
    protocol_for_provider(provider)
}

fn remove_secret_fields(value: &mut serde_json::Value, extracted: &mut Option<String>) {
    match value {
        serde_json::Value::Object(object) => {
            let keys = object.keys().cloned().collect::<Vec<_>>();
            for key in keys {
                let lower = key.to_ascii_lowercase();
                let secret_key = lower.contains("apikey")
                    || lower.contains("api_key")
                    || lower == "key"
                    || lower == "token"
                    || lower.contains("access_token")
                    || lower.contains("authorization")
                    || lower.contains("secret")
                    || lower.contains("password");
                if secret_key {
                    if extracted.is_none() {
                        *extracted = object
                            .get(&key)
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned);
                    }
                    object.remove(&key);
                } else if let Some(child) = object.get_mut(&key) {
                    remove_secret_fields(child, extracted);
                }
            }
        }
        serde_json::Value::Array(values) => {
            for value in values {
                remove_secret_fields(value, extracted);
            }
        }
        _ => {}
    }
}

fn model_dto(record: &renovel_storage::ModelRecord) -> serde_json::Value {
    let config = serde_json::from_str::<serde_json::Value>(&record.model.config_json)
        .unwrap_or_else(|_| json!({}));
    let base_url = config
        .get("baseUrl")
        .and_then(serde_json::Value::as_str)
        .or_else(|| config.get("base_url").and_then(serde_json::Value::as_str));
    let protocol = config
        .get("protocol")
        .cloned()
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_else(|| protocol_for_model(&record.model.provider, &record.model.model_id));
    let protocol =
        serde_json::to_value(protocol).unwrap_or_else(|_| json!("openai_chat_completions"));
    let protocol_value = serde_json::from_value::<Protocol>(protocol.clone())
        .unwrap_or_else(|_| protocol_for_model(&record.model.provider, &record.model.model_id));
    let capability = model_capability_dto(
        &record.model.provider,
        &record.model.model_id,
        protocol_value,
        &config,
    );
    let image_capability = if protocol_value == Protocol::OpenAiImages {
        renovel_providers::image_capability_for_config(&record.model.model_id, &config).ok()
    } else {
        None
    };
    let reasoning = capability
        .get("reasoning")
        .cloned()
        .unwrap_or_else(|| json!("default"));
    json!({
        "id": record.model.id,
        "provider": record.model.provider,
        "modelId": record.model.model_id,
        "displayName": record.model.display_name,
        "baseUrl": base_url,
        "protocol": protocol,
        "modelKind": match protocol_value { Protocol::OpenAiImages => "image", Protocol::LinSeekQueue => "video", _ => "text" },
        "generationModelId": image_capability.as_ref().and_then(|capability|capability.generation_model_id.clone()),
        "editModelId": image_capability.as_ref().and_then(|capability|capability.edit_model_id.clone()),
        "editModelFollowsGeneration": config.get("editModelFollowsGeneration").and_then(serde_json::Value::as_bool),
        "imageCapability": image_capability,
        "temperature": config.get("temperature"),
        "maxTokens": config.get("maxTokens").or_else(|| config.get("max_tokens")),
        "timeoutSeconds": config.get("timeoutSeconds").or_else(|| config.get("timeout_seconds")).and_then(serde_json::Value::as_u64).unwrap_or(300),
        "retryDelaySeconds": config.get("retryDelaySeconds").or_else(|| config.get("retry_delay_seconds")).or_else(|| config.get("retryDelay")).and_then(serde_json::Value::as_u64).unwrap_or(5).min(3_600),
        "allowInsecureHttp": config.get("allowInsecureHttp").or_else(|| config.get("allow_insecure_http")).and_then(serde_json::Value::as_bool).unwrap_or(false),
        "completionRoute": config.get("completionRoute").or_else(|| config.get("completion_route")),
        "modelsRoute": config.get("modelsRoute").or_else(|| config.get("models_route")),
        "reasoning": reasoning,
        "reasoningSupported": capability.get("reasoningSupported"),
        "reasoningOptions": capability.get("reasoningOptions"),
        "defaultReasoning": capability.get("defaultReasoning"),
        "capability": capability,
        "credentialRefMasked": record.credential_ref.as_ref().map(|_| "••••••••"),
        "apiKeyMasked": record.credential_ref.as_ref().map(|_| "••••••••"),
        // This is an opaque lookup handle, never the credential value.  The
        // native shell uses it to synchronize its OS keyring entry.
        "credentialRef": record.credential_ref.as_deref(),
        "isDefault": record.is_default,
        "revision": record.model.revision,
        "configHash": record.config_hash,
    })
}

fn is_ai2api_cache_target(provider: &str, display_name: &str, base_url: &str) -> bool {
    let identity = format!("{provider} {display_name} {base_url}").to_ascii_lowercase();
    identity.contains("ai2api")
        || identity.contains("reprise-gorgeous-undocked.ngrok-free.dev")
        || identity.contains("stroller-robust-video.ngrok-free.dev")
}

fn internal_prompt_cache_settings(
    provider: &str,
    display_name: &str,
    base_url: &str,
    model_id: &str,
    _protocol: Protocol,
    configured_capability: PromptCacheCapability,
    configured_layout: PromptCacheLayout,
    configured_scope: Option<String>,
) -> (PromptCacheCapability, PromptCacheLayout, Option<String>) {
    if !is_ai2api_cache_target(provider, display_name, base_url) {
        return (configured_capability, configured_layout, configured_scope);
    }

    // The private AI2API deployment is the only gateway that receives the
    // internal cache identity.  Grok uses its conversation adapter; the
    // remaining text models use the Codex-compatible identity path.  Keep
    // this policy server-side so every desktop, Android and Web client gets
    // the same behavior without exposing provider cache controls.
    let model_lower = model_id.to_ascii_lowercase();
    let capability = if model_lower.contains("grok") {
        PromptCacheCapability::Ai2ApiGrokCli
    } else {
        PromptCacheCapability::Ai2ApiCodex
    };
    // The provider UUID, revision and credential reference already isolate
    // accounts.  This opaque namespace keeps legacy user-entered scope IDs
    // from changing the internal default and is never sent to the gateway.
    (
        capability,
        PromptCacheLayout::StableSystemV2,
        Some("renovel-ai2api-default-v1".to_owned()),
    )
}

fn provider_client_for_record(
    record: &renovel_storage::ModelRecord,
    secrets: &Arc<PlatformSecretStore>,
) -> Result<ProviderClient<PlatformSecretStore>, ProviderError> {
    provider_client_for_record_with_config(record, secrets, None)
}

fn frozen_model_name_from_config(config_json: &str) -> Option<String> {
    let config = serde_json::from_str::<serde_json::Value>(config_json).ok()?;
    config
        .get("modelName")
        .or_else(|| config.get("model_name"))
        .or_else(|| config.get("modelId"))
        .or_else(|| config.get("model_id"))
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
}

/// Resolve a role-specific model from the immutable project config. Older
/// snapshots only have `model_id`/`model_config_json`; those remain the
/// rewrite (and summary) fallback so existing projects keep working.
fn snapshot_role_model_id(snapshot: &ProjectSnapshot, role: &str) -> EntityId {
    let (key, legacy_key) = if role == "summary" {
        ("summaryModelId", "summary_model_id")
    } else {
        ("rewriteModelId", "rewrite_model_id")
    };
    serde_json::from_str::<serde_json::Value>(&snapshot.config_json)
        .ok()
        .and_then(|value| {
            value
                .get(key)
                .or_else(|| value.get(legacy_key))
                .and_then(serde_json::Value::as_str)
                .and_then(|value| value.parse::<EntityId>().ok())
        })
        .unwrap_or(snapshot.model_id)
}

fn snapshot_role_is_explicit(snapshot: &ProjectSnapshot, role: &str) -> bool {
    let (key, legacy_key) = if role == "summary" {
        ("summaryModelId", "summary_model_id")
    } else {
        ("rewriteModelId", "rewrite_model_id")
    };
    serde_json::from_str::<serde_json::Value>(&snapshot.config_json)
        .ok()
        .and_then(|value| {
            value
                .get(key)
                .or_else(|| value.get(legacy_key))
                .and_then(serde_json::Value::as_str)
                .map(|value| !value.trim().is_empty())
        })
        .unwrap_or(false)
}

fn snapshot_role_model_config(snapshot: &ProjectSnapshot, role: &str) -> Option<String> {
    let (key, legacy_key) = if role == "summary" {
        ("summaryModelConfig", "summary_model_config")
    } else {
        ("rewriteModelConfig", "rewrite_model_config")
    };
    let value = serde_json::from_str::<serde_json::Value>(&snapshot.config_json)
        .ok()
        .and_then(|value| value.get(key).or_else(|| value.get(legacy_key)).cloned());
    value
        .filter(|value| value.is_object())
        .and_then(|value| serde_json::to_string(&value).ok())
        .or_else(|| (role != "summary").then(|| snapshot.model_config_json.clone()))
}

fn snapshot_json_role_model_id(snapshot: &serde_json::Value, role: &str) -> Option<EntityId> {
    let (key, legacy_key) = if role == "summary" {
        ("summaryModelId", "summary_model_id")
    } else {
        ("rewriteModelId", "rewrite_model_id")
    };
    let config = snapshot
        .get("configJson")
        .or_else(|| snapshot.get("config_json"))
        .and_then(serde_json::Value::as_str)
        .and_then(|value| serde_json::from_str::<serde_json::Value>(value).ok())?;
    config
        .get(key)
        .or_else(|| config.get(legacy_key))
        .and_then(serde_json::Value::as_str)
        .and_then(|value| value.parse::<EntityId>().ok())
}

fn snapshot_project_id(snapshot: &serde_json::Value) -> Option<EntityId> {
    snapshot
        .get("projectId")
        .or_else(|| snapshot.get("project_id"))
        .and_then(serde_json::Value::as_str)
        .and_then(|value| value.parse::<EntityId>().ok())
}

fn snapshot_json_role_model_config(snapshot: &serde_json::Value, role: &str) -> Option<String> {
    let (key, legacy_key) = if role == "summary" {
        ("summaryModelConfig", "summary_model_config")
    } else {
        ("rewriteModelConfig", "rewrite_model_config")
    };
    let config = snapshot
        .get("configJson")
        .or_else(|| snapshot.get("config_json"))
        .and_then(serde_json::Value::as_str)
        .and_then(|value| serde_json::from_str::<serde_json::Value>(value).ok())?;
    config
        .get(key)
        .or_else(|| config.get(legacy_key))
        .filter(|value| value.is_object())
        .and_then(|value| serde_json::to_string(value).ok())
}

fn provider_client_for_record_with_config(
    record: &renovel_storage::ModelRecord,
    secrets: &Arc<PlatformSecretStore>,
    config_json_override: Option<&str>,
) -> Result<ProviderClient<PlatformSecretStore>, ProviderError> {
    if videos::is_video_model(record) {
        return Err(ProviderError::InvalidRequest(
            "视频模型只能用于场景视频".into(),
        ));
    }
    let config_json = config_json_override.unwrap_or(record.model.config_json.as_str());
    let config = serde_json::from_str::<serde_json::Value>(config_json)
        .map_err(|_| ProviderError::Decode)?;
    let base_url = config
        .get("baseUrl")
        .or_else(|| config.get("base_url"))
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| ProviderError::InvalidUrl("model base URL is not configured".to_owned()))?;
    let protocol = config
        .get("protocol")
        .cloned()
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_else(|| protocol_for_model(&record.model.provider, &record.model.model_id));
    let credential_ref = config
        .get("credentialRef")
        .or_else(|| config.get("credential_ref"))
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| record.credential_ref.clone())
        .ok_or(ProviderError::MissingCredential)?;
    let configured_prompt_cache_capability = config
        .get("promptCacheCapability")
        .or_else(|| config.get("prompt_cache_capability"))
        .cloned()
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default();
    let configured_prompt_cache_layout = config
        .get("promptCacheLayout")
        .or_else(|| config.get("prompt_cache_layout"))
        .cloned()
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default();
    let configured_prompt_cache_scope = config
        .get("promptCacheScopeId")
        .or_else(|| config.get("prompt_cache_scope_id"))
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned);
    let (prompt_cache_capability, prompt_cache_layout, prompt_cache_scope_id) =
        internal_prompt_cache_settings(
            &record.model.provider,
            &record.model.display_name,
            base_url,
            &record.model.model_id,
            protocol,
            configured_prompt_cache_capability,
            configured_prompt_cache_layout,
            configured_prompt_cache_scope,
        );
    let provider = ProviderConfig {
        id: record.model.id,
        display_name: record.model.display_name.clone(),
        protocol,
        base_url: base_url.to_owned(),
        credential_ref,
        completion_route: config
            .get("completionRoute")
            .or_else(|| config.get("completion_route"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        models_route: config
            .get("modelsRoute")
            .or_else(|| config.get("models_route"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        allow_insecure_http: config
            .get("allowInsecureHttp")
            .or_else(|| config.get("allow_insecure_http"))
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        timeout_seconds: config
            .get("timeoutSeconds")
            .or_else(|| config.get("timeout_seconds"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(300)
            .max(1),
        prompt_cache_capability,
        prompt_cache_layout,
        prompt_cache_scope_id,
        revision: record.model.revision,
    };
    ProviderClient::new(provider, Arc::clone(secrets))
}

async fn image_connection_probe(
    client: &ProviderClient<PlatformSecretStore>,
    model_id: &str,
) -> Result<Vec<renovel_providers::ModelInfo>, renovel_providers::ImageError> {
    client
        .image_client()?
        .probe_connection(model_id, &CancellationToken::new())
        .await
}

fn image_test_response(
    error: renovel_providers::ImageError,
) -> (StatusCode, Json<serde_json::Value>) {
    let mut detail = error.detail();
    detail.generation_state = "not_started".into();
    detail.client_stage = "connection_test".into();
    let kind = if detail.code == "model_not_found" {
        "model_not_found"
    } else {
        &detail.category
    };
    (
        StatusCode::OK,
        Json(
            json!({"ok":false,"kind":kind,"message":detail.summary,"errorDetail":detail,"generationTested":false}),
        ),
    )
}

async fn probe_completion(
    client: &ProviderClient<PlatformSecretStore>,
    model_id: &str,
    requested_reasoning: Option<ReasoningEffort>,
) -> Result<(), ProviderError> {
    client
        .complete(
            ProviderRequest {
                model: model_id.to_owned(),
                system: None,
                messages: vec![Message {
                    role: MessageRole::User,
                    content: "ping".to_owned(),
                }],
                // A one-token probe is rejected by AI2API's Codex gateway;
                // use the same response budget as real completion requests.
                max_tokens: Some(4096),
                // AI2API rejects an explicit temperature for reasoning models.
                temperature: None,
                reasoning_effort: requested_reasoning.or_else(|| {
                    (client.config().protocol == Protocol::OpenAiResponses)
                        .then_some(ReasoningEffort::High)
                }),
                response_format: None,
                prompt_cache: None,
            },
            &CancellationToken::new(),
        )
        .await
        .map(|_| ())
}

fn provider_error_kind(error: &ProviderError) -> &'static str {
    match error {
        ProviderError::Unauthorized
        | ProviderError::Forbidden
        | ProviderError::MissingCredential => "authentication",
        ProviderError::ModelNotFound => "model_not_found",
        ProviderError::Timeout => "timeout",
        ProviderError::Decode
        | ProviderError::EmptyResponse { .. }
        | ProviderError::IncompleteResponse { .. }
        | ProviderError::PaginationLoop
        | ProviderError::PaginationIncomplete => "format_error",
        ProviderError::Refused => "refused",
        ProviderError::InvalidUrl(_) | ProviderError::InvalidRequest(_) => "format_error",
        ProviderError::Transport | ProviderError::TransportDetail { .. } => "connection",
        ProviderError::SecretStore | ProviderError::Cancelled => "provider_error",
        ProviderError::RateLimited { .. } | ProviderError::Server { .. } => "provider_error",
    }
}

fn provider_http_status(error: &ProviderError) -> StatusCode {
    match error {
        ProviderError::InvalidRequest(_) | ProviderError::InvalidUrl(_) => StatusCode::BAD_REQUEST,
        ProviderError::MissingCredential
        | ProviderError::Unauthorized
        | ProviderError::Forbidden => StatusCode::UNAUTHORIZED,
        ProviderError::ModelNotFound => StatusCode::NOT_FOUND,
        ProviderError::Timeout => StatusCode::GATEWAY_TIMEOUT,
        ProviderError::Transport | ProviderError::TransportDetail { .. } => StatusCode::BAD_GATEWAY,
        ProviderError::Decode
        | ProviderError::EmptyResponse { .. }
        | ProviderError::IncompleteResponse { .. }
        | ProviderError::PaginationLoop
        | ProviderError::PaginationIncomplete => StatusCode::BAD_GATEWAY,
        ProviderError::Refused => StatusCode::UNPROCESSABLE_ENTITY,
        ProviderError::RateLimited { .. } => StatusCode::TOO_MANY_REQUESTS,
        ProviderError::Server { .. } | ProviderError::SecretStore | ProviderError::Cancelled => {
            StatusCode::BAD_GATEWAY
        }
    }
}

fn provider_error_response(error: ProviderError) -> (StatusCode, Json<serde_json::Value>) {
    (
        provider_http_status(&error),
        Json(json!({
            "error": error.safe_summary(),
            "kind": provider_error_kind(&error),
        })),
    )
}

fn provider_test_response(error: ProviderError) -> (StatusCode, Json<serde_json::Value>) {
    (
        StatusCode::OK,
        Json(json!({
            "ok": false,
            "kind": provider_error_kind(&error),
            "message": error.safe_summary(),
        })),
    )
}

fn model_input_error(message: String) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error": message, "kind": "format_error"})),
    )
        .into_response()
}

fn validate_credential_ref(reference: &str) -> Result<(), &'static str> {
    if reference.trim().is_empty()
        || reference.len() > 256
        || reference.chars().any(char::is_whitespace)
    {
        return Err("credentialRef must be a non-empty opaque identifier");
    }
    Ok(())
}

fn safe_secret_store_error(error: renovel_providers::SecretStoreError) -> &'static str {
    match error {
        renovel_providers::SecretStoreError::InvalidReference => "credential reference is invalid",
        renovel_providers::SecretStoreError::Unavailable => "credential store unavailable",
    }
}

async fn list_templates(State(state): State<AppState>) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "template storage is not configured"})),
        );
    };
    let templates = match wizard.storage().list_templates(false) {
        Ok(templates) => templates,
        Err(error) => return storage_error_response(error),
    };
    let manager = TemplateManager::new(wizard.storage());
    let mut payload = Vec::with_capacity(templates.len());
    for template in templates {
        match template_metadata(&manager, wizard.storage(), &template) {
            Ok(metadata) => payload.push(metadata),
            // A broken revision must not hide the rest of the template
            // catalog. Keep the row visible so the client can report the
            // missing document and the user can repair or remove it.
            Err(_) => payload.push(unavailable_template_metadata(&template)),
        }
    }
    (StatusCode::OK, Json(json!({"templates": payload})))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TemplateCreation {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    document: Option<TemplateDocument>,
    #[serde(default)]
    conflict_strategy: Option<String>,
    #[serde(default)]
    expected_revision: Option<i64>,
}

async fn create_template(
    State(state): State<AppState>,
    Json(input): Json<TemplateCreation>,
) -> Response {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "template storage is not configured"})),
        )
            .into_response();
    };
    let parsed = if let Some(document) = input.document {
        renovel_templates::ParsedTemplate {
            risk_flags: Vec::new(),
            isolated_preview: false,
            source_format: renovel_templates::TemplateFormat::V2,
            document,
        }
    } else {
        let Some(content) = input
            .content
            .as_deref()
            .filter(|content| !content.trim().is_empty())
        else {
            return template_input_error("template content is required");
        };
        match parse_template(content.as_bytes()) {
            Ok(parsed) => parsed,
            Err(error) => return template_error_response(error).into_response(),
        }
    };
    let requested_name = input
        .name
        .as_deref()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(parsed.document.name.as_str())
        .trim()
        .to_owned();
    if requested_name.is_empty() {
        return template_input_error("template name is required");
    }
    let strategy = match parse_conflict_strategy(input.conflict_strategy.as_deref()) {
        Ok(strategy) => strategy,
        Err(message) => return template_input_error(message),
    };
    let import_bytes = if requested_name != parsed.document.name {
        let mut document = parsed.document.clone();
        document.name = requested_name;
        match renovel_templates::export_v2(&document) {
            Ok(export) => export.bytes,
            Err(error) => return template_error_response(error).into_response(),
        }
    } else {
        match renovel_templates::export_v2(&parsed.document) {
            Ok(export) => export.bytes,
            Err(error) => return template_error_response(error).into_response(),
        }
    };
    let result = match TemplateManager::new(wizard.storage()).import(&import_bytes, strategy) {
        Ok(result) => result,
        Err(error) => return template_error_response(error).into_response(),
    };
    let Some(template_id) = result.template_id else {
        return template_input_error("template import did not produce a template");
    };
    let template = match wizard.storage().get_template(template_id) {
        Ok(template) => template,
        Err(error) => return storage_error_response(error).into_response(),
    };
    // V1 documents identify the name inside the portable document.  A caller
    // supplied display name is metadata only; never rewrite the parsed prompt
    // document just to satisfy a UI label.
    let manager = TemplateManager::new(wizard.storage());
    let metadata = match template_metadata(&manager, wizard.storage(), &template) {
        Ok(metadata) => metadata,
        Err(error) => return template_error_response(error).into_response(),
    };
    let status = match result.status {
        renovel_templates::ImportStatus::Created | renovel_templates::ImportStatus::Renamed => {
            StatusCode::CREATED
        }
        renovel_templates::ImportStatus::Overwritten | renovel_templates::ImportStatus::Skipped => {
            StatusCode::OK
        }
    };
    (
        status,
        Json(json!({"template": metadata, "status": import_status_name(result.status)})),
    )
        .into_response()
}

async fn get_template(
    State(state): State<AppState>,
    Path(template_id): Path<EntityId>,
) -> Response {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "template storage is not configured"})),
        )
            .into_response();
    };
    let template = match wizard.storage().get_template(template_id) {
        Ok(template) => template,
        Err(error) => return storage_error_response(error).into_response(),
    };
    match template_metadata(
        &TemplateManager::new(wizard.storage()),
        wizard.storage(),
        &template,
    ) {
        Ok(metadata) => (StatusCode::OK, Json(json!({"template": metadata}))).into_response(),
        Err(error) => template_error_response(error).into_response(),
    }
}

/// Return the structured prompt document for the dedicated editor.  The
/// catalog endpoint above remains metadata-only; callers must opt into this
/// route when they intentionally open a template for editing.
async fn get_template_document(
    State(state): State<AppState>,
    Path(template_id): Path<EntityId>,
) -> Response {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "template storage is not configured"})),
        )
            .into_response();
    };
    match TemplateManager::new(wizard.storage()).get(template_id) {
        Ok(document) => (StatusCode::OK, Json(json!({"document": document}))).into_response(),
        Err(error) => template_error_response(error).into_response(),
    }
}

async fn update_template_document(
    State(state): State<AppState>,
    Path(template_id): Path<EntityId>,
    Query(query): Query<TemplateRevisionQuery>,
    Json(input): Json<TemplateCreation>,
) -> Response {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "template storage is not configured"})),
        )
            .into_response();
    };
    let template = match wizard.storage().get_template(template_id) {
        Ok(template) => template,
        Err(error) => return storage_error_response(error).into_response(),
    };
    let expected_revision = input
        .expected_revision
        .or(query.expected_revision)
        .unwrap_or(template.current_revision);
    let mut document = if let Some(document) = input.document {
        document
    } else if let Some(content) = input
        .content
        .as_deref()
        .filter(|content| !content.trim().is_empty())
    {
        match parse_template(content.as_bytes()) {
            Ok(parsed) => parsed.document,
            Err(error) => return template_error_response(error).into_response(),
        }
    } else {
        return template_input_error("document or content is required");
    };
    if let Some(name) = input.name.as_deref().filter(|name| !name.trim().is_empty()) {
        document.name = name.trim().to_owned();
    }
    let manager = TemplateManager::new(wizard.storage());
    let revision = match manager.update(template_id, expected_revision, document) {
        Ok(revision) => revision,
        Err(error) => return template_error_response(error).into_response(),
    };
    let updated = match wizard.storage().get_template(template_id) {
        Ok(template) => template,
        Err(error) => return storage_error_response(error).into_response(),
    };
    let metadata = match template_metadata(&manager, wizard.storage(), &updated) {
        Ok(metadata) => metadata,
        Err(error) => return template_error_response(error).into_response(),
    };
    let document = match manager.get(template_id) {
        Ok(document) => document,
        Err(error) => return template_error_response(error).into_response(),
    };
    (
        StatusCode::OK,
        Json(json!({"template": metadata, "document": document, "revision": revision})),
    )
        .into_response()
}

async fn update_template(
    State(state): State<AppState>,
    Path(template_id): Path<EntityId>,
    Query(query): Query<TemplateRevisionQuery>,
    Json(input): Json<TemplateCreation>,
) -> Response {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "template storage is not configured"})),
        )
            .into_response();
    };
    let template = match wizard.storage().get_template(template_id) {
        Ok(template) => template,
        Err(error) => return storage_error_response(error).into_response(),
    };
    let expected_revision = input.expected_revision.or(query.expected_revision);
    let expected_revision = expected_revision.unwrap_or(template.current_revision);
    let manager = TemplateManager::new(wizard.storage());
    let revision_result = if let Some(content) = input
        .content
        .as_deref()
        .filter(|content| !content.trim().is_empty())
    {
        let mut document = match parse_template(content.as_bytes()) {
            Ok(parsed) => parsed.document,
            Err(error) => return template_error_response(error).into_response(),
        };
        if let Some(name) = input.name.as_deref().filter(|name| !name.trim().is_empty()) {
            document.name = name.trim().to_owned();
        }
        manager.update(template_id, expected_revision, document)
    } else if let Some(name) = input.name.as_deref().filter(|name| !name.trim().is_empty()) {
        let mut document = match manager.get(template_id) {
            Ok(document) => document,
            Err(error) => return template_error_response(error).into_response(),
        };
        document.name = name.trim().to_owned();
        manager.update(template_id, expected_revision, document)
    } else {
        return template_input_error("template name or content is required");
    };
    let revision = match revision_result {
        Ok(revision) => revision,
        Err(error) => return template_error_response(error).into_response(),
    };
    let updated = match wizard.storage().get_template(template_id) {
        Ok(template) => template,
        Err(error) => return storage_error_response(error).into_response(),
    };
    match template_metadata(&manager, wizard.storage(), &updated) {
        Ok(metadata) => (
            StatusCode::OK,
            Json(json!({"template": metadata, "revision": revision})),
        )
            .into_response(),
        Err(error) => template_error_response(error).into_response(),
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct TemplateRevisionQuery {
    expected_revision: Option<i64>,
}

async fn delete_template(
    State(state): State<AppState>,
    Path(template_id): Path<EntityId>,
    Query(query): Query<TemplateRevisionQuery>,
) -> Response {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "template storage is not configured"})),
        )
            .into_response();
    };
    let expected_revision = match query.expected_revision {
        Some(value) => value,
        None => return template_input_error("expectedRevision is required"),
    };
    match TemplateManager::new(wizard.storage()).soft_delete(template_id, expected_revision) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => template_error_response(error).into_response(),
    }
}

#[derive(Debug, Deserialize, Default)]
struct TemplateExportQuery {
    format: Option<String>,
}

async fn export_template(
    State(state): State<AppState>,
    Path(template_id): Path<EntityId>,
    Query(query): Query<TemplateExportQuery>,
) -> Response {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "template storage is not configured"})),
        )
            .into_response();
    };
    let format = match query
        .format
        .as_deref()
        .unwrap_or("v2")
        .to_ascii_lowercase()
        .as_str()
    {
        "v1" => TemplateFormat::V1,
        "v2" => TemplateFormat::V2,
        _ => return template_input_error("format must be v1 or v2"),
    };
    match TemplateManager::new(wizard.storage()).export(template_id, format) {
        Ok(export) => {
            let mut response = Response::new(export.bytes.into());
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json; charset=utf-8"),
            );
            response
        }
        Err(error) => template_error_response(error).into_response(),
    }
}

fn template_metadata(
    manager: &TemplateManager<'_>,
    storage: &Storage,
    template: &renovel_domain::Template,
) -> Result<serde_json::Value, TemplateError> {
    let document = manager.get(template.id)?;
    let external_id = storage.template_external_id(template.id)?;
    let metadata = document
        .extensions
        .get("metadata")
        .and_then(serde_json::Value::as_object);
    let version = document
        .extensions
        .get("version")
        .and_then(serde_json::Value::as_str)
        .or_else(|| {
            metadata
                .and_then(|value| value.get("version"))
                .and_then(serde_json::Value::as_str)
        });
    let summary = document
        .extensions
        .get("description")
        .or_else(|| document.extensions.get("summary"))
        .or_else(|| metadata.and_then(|value| value.get("description")))
        .or_else(|| metadata.and_then(|value| value.get("summary")))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let field_status = [
        ("systemPrompt", !document.system_prompt.trim().is_empty()),
        (
            "systemPromptAfter",
            !document.system_prompt_after.trim().is_empty(),
        ),
        ("summaryPrompt", !document.summary_prompt.trim().is_empty()),
        ("identification.categories", !document.identification.categories.is_empty()),
        ("rewriting.commonPrompt", !document.rewriting.common_prompt.trim().is_empty()),
        ("rewriting.categoryPrompts", !document.rewriting.category_prompts.is_empty()),
    ]
    .into_iter()
    .map(|(name, present)| json!({"name": name, "status": if present { "present" } else { "missing" }}))
    .collect::<Vec<_>>();
    Ok(json!({
        "id": template.id,
        "name": template.name,
        "currentRevision": template.current_revision,
        "documentAvailable": true,
        "version": version,
        "summary": summary,
        "externalId": external_id,
        "schemaVersion": document.schema_version,
        "categoryCount": document.identification.categories.len(),
        "fieldStatus": field_status,
    }))
}

fn unavailable_template_metadata(template: &renovel_domain::Template) -> serde_json::Value {
    json!({
        "id": template.id,
        "name": template.name,
        "currentRevision": template.current_revision,
        "documentAvailable": false,
        "version": null,
        "summary": null,
        "externalId": null,
        "schemaVersion": null,
        "categoryCount": null,
        "fieldStatus": [],
    })
}

fn parse_conflict_strategy(value: Option<&str>) -> Result<ConflictStrategy, &'static str> {
    match value.unwrap_or("rename").to_ascii_lowercase().as_str() {
        "skip" => Ok(ConflictStrategy::Skip),
        "overwrite" => Ok(ConflictStrategy::Overwrite),
        "rename" => Ok(ConflictStrategy::Rename),
        _ => Err("conflictStrategy must be skip, overwrite, or rename"),
    }
}

fn import_status_name(status: renovel_templates::ImportStatus) -> &'static str {
    match status {
        renovel_templates::ImportStatus::Created => "created",
        renovel_templates::ImportStatus::Overwritten => "overwritten",
        renovel_templates::ImportStatus::Renamed => "renamed",
        renovel_templates::ImportStatus::Skipped => "skipped",
    }
}

fn template_input_error(message: &'static str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({"error": message}))).into_response()
}

fn template_error_response(error: TemplateError) -> (StatusCode, Json<serde_json::Value>) {
    let status = match &error {
        TemplateError::NotFound(_) => StatusCode::NOT_FOUND,
        TemplateError::Storage(storage_error) => storage_error_status(storage_error),
        TemplateError::InputTooLarge
        | TemplateError::InvalidUtf8
        | TemplateError::InvalidJson(_)
        | TemplateError::TooDeep
        | TemplateError::ForbiddenKey(_)
        | TemplateError::TextTooLarge { .. }
        | TemplateError::MissingField(_)
        | TemplateError::InvalidDocument(_)
        | TemplateError::InvalidNestedJson { .. }
        | TemplateError::Serialize(_) => StatusCode::UNPROCESSABLE_ENTITY,
    };
    (status, Json(json!({"error": error.to_string()})))
}

fn storage_error_status(error: &renovel_storage::StorageError) -> StatusCode {
    match error {
        renovel_storage::StorageError::InvalidPipelineConfig(message)
            if message.starts_with("ILLUSTRATION_PROJECT_BUSY:")
                || message.starts_with("VIDEO_PROJECT_BUSY:")
                || message.starts_with("ILLUSTRATION_ASSET_IN_USE:") =>
        {
            StatusCode::CONFLICT
        }
        renovel_storage::StorageError::NotFound { .. } => StatusCode::NOT_FOUND,
        renovel_storage::StorageError::CasConflict { .. }
        | renovel_storage::StorageError::ModelNameConflict(_) => StatusCode::CONFLICT,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    }
}

fn decode_uploaded_file_name(headers: &HeaderMap) -> String {
    let raw = headers
        .get("x-file-name")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("uploaded.txt");
    let encoded = headers
        .get("x-file-name-encoding")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.eq_ignore_ascii_case("percent-utf8"))
        .unwrap_or(false);
    if !encoded {
        return raw.to_owned();
    }
    let source = raw.as_bytes();
    let mut decoded = Vec::with_capacity(source.len());
    let mut index = 0;
    while index < source.len() {
        if source[index] == b'%' && index + 2 < source.len() {
            let high = source[index + 1] as char;
            let low = source[index + 2] as char;
            if let (Some(high), Some(low)) = (high.to_digit(16), low.to_digit(16)) {
                decoded.push((high * 16 + low) as u8);
                index += 3;
                continue;
            }
            return raw.to_owned();
        }
        decoded.push(source[index]);
        index += 1;
    }
    String::from_utf8(decoded).unwrap_or_else(|_| raw.to_owned())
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
    Query(query): Query<CompactSourceQuery>,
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
    let display_name = decode_uploaded_file_name(&headers);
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
        Ok(mut result) => {
            if query.compact {
                result.decode.working_text.clear();
            }
            (StatusCode::CREATED, Json(json!(result)))
        }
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WizardCreatePayload {
    #[serde(flatten)]
    draft: ProjectWizardDraft,
    #[serde(default)]
    options: runtime_core::ProjectWizardOptions,
}

async fn create_wizard(
    State(state): State<AppState>,
    Json(payload): Json<WizardCreatePayload>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard().cloned() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "wizard storage is not configured"})),
        );
    };
    match tokio::task::spawn_blocking(move || {
        wizard.create_with_options(&payload.draft, payload.options)
    })
    .await
    {
        Ok(Ok(created)) => (StatusCode::CREATED, Json(json!(created))),
        Ok(Err(error)) => wizard_error_response(error),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": format!("项目创建任务中断：{error}")})),
        ),
    }
}

async fn get_wizard_created(
    State(state): State<AppState>,
    Path(draft_id): Path<EntityId>,
) -> impl IntoResponse {
    let Some(wizard) = state.service.wizard() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "wizard storage is not configured"})),
        );
    };
    match wizard.find_created(&format!("renovel-{draft_id}")) {
        Ok(Some(created)) => (StatusCode::OK, Json(json!(created))),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "尚未查到已创建的项目"})),
        ),
        Err(error) => wizard_error_response(error),
    }
}

fn storage_error_response(
    error: renovel_storage::StorageError,
) -> (StatusCode, Json<serde_json::Value>) {
    let status = storage_error_status(&error);
    let message = match &error {
        renovel_storage::StorageError::InvalidPipelineConfig(message)
            if message.starts_with("ILLUSTRATION_PROJECT_BUSY:") =>
        {
            "该项目仍有图片或提示词任务未结束，请等待完成或取消任务；结果未知的图片任务需先核查并放弃追踪，再删除项目。".to_owned()
        }
        _ => error.to_string(),
    };
    (status, Json(json!({"error": message})))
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
        | runtime_core::SummaryError::IdentificationPrerequisite(_)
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
    let display_name = decode_uploaded_file_name(&headers);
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
        Ok(Ok(preview)) => (
            StatusCode::OK,
            Json(split_transfer::preview_json(preview, query.compact)),
        ),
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
    let storage = state
        .service
        .wizard()
        .map(|wizard| Arc::clone(wizard.storage()));
    let cancellation = CancellationToken::new();
    let result = tokio::task::spawn_blocking(move || {
        let preview = if query.compact {
            split_transfer::hydrate_preview(
                request.preview,
                storage
                    .as_deref()
                    .ok_or(runtime_core::SplitServiceError::PreviewStale)?,
                source_id,
                query.source_revision,
            )?
        } else {
            request.preview
        };
        service.save_confirmed(
            source_id,
            query.source_revision,
            &request.options,
            preview,
            &cancellation,
        )
    })
    .await;
    match result {
        Ok(Ok(saved)) => (
            StatusCode::CREATED,
            Json(if query.compact {
                json!({"split_revision": saved.split_revision})
            } else {
                json!(saved)
            }),
        ),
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
    use renovel_domain::{PatchSet, ProjectCreationRequest, RewriteWindow};
    use renovel_storage::Storage;
    use renovel_templates::Rewriting;
    use runtime_contracts::HostKind;
    use runtime_core::RuntimeService;
    use tempfile::TempDir;
    use tower::util::ServiceExt;

    use super::*;

    #[test]
    fn export_download_names_preserve_native_headers_and_support_unicode_browser_saves() {
        let native = "attachment; filename=\"renovel-export.txt\"";
        assert_eq!(
            export_download_disposition("renovel-export.txt", None),
            native
        );
        assert_eq!(
            export_download_disposition("renovel-export.txt", Some("书.txt")),
            "attachment; filename=\"renovel-export.txt\"; filename*=UTF-8''%E4%B9%A6%2E%74%78%74"
        );
        assert_eq!(
            export_download_disposition("renovel-export.txt", Some("书.html")),
            native
        );
        let sanitized = export_download_disposition("renovel-export.txt", Some("书/\\\r\n.txt"));
        assert_eq!(
            sanitized,
            export_download_disposition("renovel-export.txt", Some("书.txt"))
        );
    }

    #[test]
    fn summary_process_request_accepts_explicit_current_model_recovery() {
        let request = serde_json::from_str::<SummaryProcessRequest>(
            r#"{"stage":"identification","chapterIds":["chapter-1"],"useCurrentModel":true}"#,
        )
        .expect("current-model recovery request");
        assert_eq!(request.stage, SummaryProcessStage::Identification);
        assert_eq!(request.chapter_ids, vec!["chapter-1"]);
        assert!(request.use_current_model);
    }

    #[tokio::test]
    async fn summary_provider_recovers_after_timeout_with_the_same_client() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let calls = Arc::new(AtomicUsize::new(0));
        let route_calls = Arc::clone(&calls);
        let provider = Router::new().route(
            "/v1/chat/completions",
            post(move || {
                let calls = Arc::clone(&route_calls);
                async move {
                    if calls.fetch_add(1, Ordering::SeqCst) == 1 {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                    Json(json!({"choices":[{"message":{"content":"recovered"}}]}))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("provider listener");
        let address = listener.local_addr().expect("provider address");
        let provider_task = tokio::spawn(async move { axum::serve(listener, provider).await });
        let secrets = Arc::new(PlatformSecretStore::default());
        secrets
            .put("provider/recovery-test", SecretValue::new("not-real"))
            .await
            .expect("test secret");
        let client = Arc::new(
            ProviderClient::new(
                ProviderConfig {
                    id: EntityId::new_v4(),
                    display_name: "recovery test".to_owned(),
                    protocol: Protocol::OpenAiChatCompletions,
                    base_url: format!("http://{address}"),
                    credential_ref: "provider/recovery-test".to_owned(),
                    completion_route: None,
                    models_route: None,
                    allow_insecure_http: true,
                    timeout_seconds: 1,
                    prompt_cache_capability: PromptCacheCapability::Disabled,
                    prompt_cache_layout: PromptCacheLayout::Legacy,
                    prompt_cache_scope_id: None,
                    revision: 1,
                },
                secrets,
            )
            .expect("provider client"),
        );
        let worker = tokio::task::spawn_blocking(move || {
            let request = ProviderRequest {
                model: "neutral".to_owned(),
                system: None,
                messages: vec![Message {
                    role: MessageRole::User,
                    content: "neutral".to_owned(),
                }],
                max_tokens: None,
                temperature: None,
                reasoning_effort: None,
                response_format: None,
                prompt_cache: None,
            };
            assert_eq!(
                run_provider_sync(
                    Arc::clone(&client),
                    request.clone(),
                    CancellationToken::new()
                )
                .expect("initial chapter request")
                .text,
                "recovered"
            );
            assert_eq!(
                run_provider_sync(
                    Arc::clone(&client),
                    request.clone(),
                    CancellationToken::new()
                )
                .expect("transient timeout is retried by the provider client")
                .text,
                "recovered"
            );
            for _ in 0..3 {
                let response = run_provider_sync(
                    Arc::clone(&client),
                    request.clone(),
                    CancellationToken::new(),
                )
                .expect("a new chapter must reach the provider after a timeout");
                assert_eq!(response.text, "recovered");
            }
        });
        let result = worker.await;
        provider_task.abort();
        result.expect("provider recovery worker");
        assert_eq!(calls.load(Ordering::SeqCst), 6);
    }

    #[test]
    fn percent_utf8_upload_file_names_are_decoded_before_ingestion() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-file-name",
            HeaderValue::from_static("%E8%AF%A1%E6%A1%88%E7%BB%84_001.txt"),
        );
        headers.insert(
            "x-file-name-encoding",
            HeaderValue::from_static("percent-utf8"),
        );
        assert_eq!(decode_uploaded_file_name(&headers), "诡案组_001.txt");
    }

    fn prompt_test_template() -> TemplateDocument {
        TemplateDocument {
            schema_version: 2,
            id: "prompt-test".to_owned(),
            name: "Prompt test".to_owned(),
            revision: 1,
            system_prompt: "SYSTEM".to_owned(),
            system_prompt_after: "AFTER".to_owned(),
            summary_prompt: String::new(),
            identification: Default::default(),
            rewriting: Rewriting {
                common_prompt: "COMMON".to_owned(),
                category_prompts: [
                    ("cat_a".to_owned(), "CATEGORY A".to_owned()),
                    ("cat_z".to_owned(), "CATEGORY Z".to_owned()),
                    ("unused".to_owned(), "UNUSED".to_owned()),
                ]
                .into_iter()
                .collect(),
                extensions: Default::default(),
            },
            extensions: Default::default(),
        }
    }

    fn prompt_test_plan(category_ids: &[&str]) -> RewritePlan {
        let windows = category_ids
            .iter()
            .enumerate()
            .map(|(index, category_id)| RewriteWindow {
                window_id: format!("window-{index}"),
                chapter_id: "chapter-4".to_owned(),
                start_byte: 0,
                end_byte: 6,
                category_ids: vec![(*category_id).to_owned()],
                category_rules: Vec::new(),
                original_text: "原文窗口".to_owned(),
                preceding_context: "前文".to_owned(),
                following_context: "后文".to_owned(),
                approved_evidence: "已审核证据".to_owned(),
                fixed_facts: Default::default(),
                target_delta: 10,
                weight: 1,
                estimated_input_tokens: 10,
                required_output_tokens: 20,
                expected_original_hash: "window-hash".to_owned(),
                input_hash: "input-hash".to_owned(),
            })
            .collect();
        RewritePlan {
            budget: None,
            plan_id: "prompt-plan".to_owned(),
            source_revision: 1,
            split_revision: 1,
            source_hash: "source-hash".to_owned(),
            target_delta: 10,
            total_target_delta: 10,
            input_hash: "plan-input-hash".to_owned(),
            skipped: false,
            skip_reason: None,
            fixed_facts: Default::default(),
            windows,
        }
    }

    #[test]
    fn identification_prompt_keeps_summary_and_previous_candidates_distinct() {
        let template = prompt_test_template();
        let input = SummaryModelInput {
            task: SummaryTaskKind::IdentificationAudit,
            chapter_id: "chapter-1".to_owned(),
            chunk_index: 0,
            chunk_count: 1,
            source_hash: "source-hash".to_owned(),
            source_text: "原文".to_owned(),
            numbered_source_text: "[p1] 原文".to_owned(),
            summary_json: Some(r#"{"plot":"SUMMARY-HINT"}"#.to_owned()),
            candidate_json: Some(r#"{"scenes":[{"evidence":"PREVIOUS-SCENE"}]}"#.to_owned()),
            validation_error: None,
            snapshot_json: "{}".to_owned(),
        };

        let (_system, user) = summary_prompt(&template, &input);

        assert!(user.contains("章节总结（仅作召回线索，必须回到原文逐字定位）"));
        assert!(user.contains("SUMMARY-HINT"));
        assert!(user.contains("上一次候选（仅作去重或修复参考）"));
        assert!(user.contains("PREVIOUS-SCENE"));
        assert!(user.contains("总结已经提示且符合启用分类"));
        assert!(user.contains("[p1] 原文"));
    }

    #[test]
    fn identification_prompt_overrides_legacy_template_output_shape() {
        let mut template = prompt_test_template();
        template
            .identification
            .categories
            .push(renovel_templates::Category {
                id: "cat_legacy".to_owned(),
                name: "旧分类".to_owned(),
                conditions: "只输出categoryId、categoryName、expandDescription三个字段".to_owned(),
                enabled: true,
                order: 0,
                extensions: Default::default(),
            });
        let input = SummaryModelInput {
            task: SummaryTaskKind::Identification,
            chapter_id: "chapter-legacy".to_owned(),
            chunk_index: 0,
            chunk_count: 1,
            source_hash: "source-hash".to_owned(),
            source_text: "原文".to_owned(),
            numbered_source_text: "[p1] 原文".to_owned(),
            summary_json: None,
            candidate_json: None,
            validation_error: None,
            snapshot_json: "{}".to_owned(),
        };

        let (_system, user) = summary_prompt(&template, &input);
        let contract = user
            .rfind("【Renovel服务端识别输出契约（优先于模板旧格式）】")
            .expect("compatibility contract");
        assert!(user[contract..].contains("\"scenes\""));
        assert!(user[contract..].contains("startParagraphId"));
        assert!(user[contract..].contains("startQuote"));
        assert!(user[contract..].contains("足够长且唯一"));
        assert!(user[contract..].contains("不得输出categoryName、expandDescription"));
    }

    #[test]
    fn rewrite_system_prompt_uses_fleshout_order_and_only_generic_core() {
        let template = prompt_test_template();
        let plan = prompt_test_plan(&["cat_z", "cat_a", "cat_z"]);
        let system = rewrite_system_prompt(&template, &plan);

        let system_position = system.find("SYSTEM").expect("system prompt");
        let common_position = system.find("COMMON").expect("common prompt");
        let core_position = system
            .find("## 通用定点扩写执行协议")
            .expect("generic execution section");
        let category_a_position = system.find("CATEGORY A").expect("category A");
        let category_z_position = system.find("CATEGORY Z").expect("category Z");

        assert!(system_position < common_position);
        assert!(common_position < core_position);
        assert!(core_position < category_a_position);
        assert!(category_a_position < category_z_position);
        assert!(!system.contains("UNUSED"));
        assert_eq!(system.matches("CATEGORY Z").count(), 1);
        assert!(system.contains("windowId"));
        assert!(system.contains("replacement"));
        let override_position = system
            .find("【reNovel 输出协议覆盖】")
            .expect("reNovel output override");
        assert!(category_z_position < override_position);
        assert_eq!(system.matches("【reNovel 输出协议覆盖】").count(), 1);
        assert!(system.contains("不得返回 anchor/expanded"));
        assert!(!RENOVEL_REWRITE_OUTPUT_OVERRIDE.contains("成人"));
        assert!(!RENOVEL_REWRITE_OUTPUT_OVERRIDE.contains("色情"));
        assert!(!RENOVEL_REWRITE_OUTPUT_OVERRIDE.contains("露骨"));
        for marker in ["成人", "色情", "露骨", "乳房", "阴道", "explicit"] {
            assert!(
                !FLESHOUT_REWRITE_CORE.contains(marker),
                "generic core must not add adult-specific rule: {marker}"
            );
        }
    }

    #[test]
    fn rewrite_system_prompt_keeps_core_when_template_sections_are_empty() {
        let mut template = prompt_test_template();
        template.system_prompt.clear();
        template.rewriting.common_prompt.clear();
        template.rewriting.category_prompts.clear();

        let system = rewrite_system_prompt(&template, &prompt_test_plan(&[]));

        assert!(system.starts_with("## 通用定点扩写执行协议"));
        assert!(system.contains("窗口外正文由程序逐字保留"));
        assert!(system.ends_with(RENOVEL_REWRITE_OUTPUT_OVERRIDE));
    }

    #[test]
    fn stable_rewrite_layout_uses_the_same_sorted_category_table_for_every_window() {
        let template = prompt_test_template();
        let first = rewrite_system_prompt_for_layout(
            &template,
            &prompt_test_plan(&["cat_z"]),
            PromptCacheLayout::StableSystemV2,
        );
        let second = rewrite_system_prompt_for_layout(
            &template,
            &prompt_test_plan(&["cat_a"]),
            PromptCacheLayout::StableSystemV2,
        );
        assert_eq!(first, second);
        assert!(first.find("CATEGORY A").unwrap() < first.find("CATEGORY Z").unwrap());
        assert!(first.find("CATEGORY Z").unwrap() < first.find("UNUSED").unwrap());
        assert_eq!(first.matches("CATEGORY Z").count(), 1);
    }

    #[test]
    fn prompt_tail_is_appended_to_system_after_base_prompt() {
        let template = prompt_test_template();
        let input = SummaryModelInput {
            task: SummaryTaskKind::Summary,
            chapter_id: "chapter-tail".to_owned(),
            chunk_index: 0,
            chunk_count: 1,
            source_hash: "source-hash".to_owned(),
            source_text: "章节正文".to_owned(),
            numbered_source_text: String::new(),
            summary_json: None,
            candidate_json: None,
            validation_error: None,
            snapshot_json: "{}".to_owned(),
        };

        let (system, user) = summary_prompt(&template, &input);
        assert!(system.starts_with("SYSTEM"));
        assert!(system.ends_with("AFTER"));
        assert!(user.contains("章节正文"));
        assert!(!user.contains("AFTER"));
    }

    #[test]
    fn stable_identification_layout_moves_rules_and_contract_to_system() {
        let mut template = prompt_test_template();
        template
            .identification
            .categories
            .push(renovel_templates::Category {
                id: "cat_b".to_owned(),
                name: "B".to_owned(),
                conditions: "B conditions".to_owned(),
                enabled: true,
                order: 2,
                extensions: Default::default(),
            });
        template
            .identification
            .categories
            .push(renovel_templates::Category {
                id: "cat_a".to_owned(),
                name: "A".to_owned(),
                conditions: "A conditions".to_owned(),
                enabled: true,
                order: 1,
                extensions: Default::default(),
            });
        let input = SummaryModelInput {
            task: SummaryTaskKind::Identification,
            chapter_id: "chapter-stable".to_owned(),
            chunk_index: 0,
            chunk_count: 1,
            source_hash: "source-hash".to_owned(),
            source_text: "原文".to_owned(),
            numbered_source_text: "[p1] 原文".to_owned(),
            summary_json: None,
            candidate_json: None,
            validation_error: None,
            snapshot_json: "{}".to_owned(),
        };
        let (system, user) =
            summary_prompt_for_layout(&template, &input, PromptCacheLayout::StableSystemV2);
        assert!(system.find("A conditions").unwrap() < system.find("B conditions").unwrap());
        assert!(system.contains("Renovel服务端识别输出契约"));
        assert!(!user.contains("A conditions"));
        assert!(!user.contains("Renovel服务端识别输出契约"));
        assert!(user.contains("[p1] 原文"));
    }

    #[test]
    fn stable_summary_layout_keeps_rules_and_output_contract_in_system() {
        let mut template = prompt_test_template();
        template.summary_prompt = "SUMMARY RULE".to_owned();
        let input = SummaryModelInput {
            task: SummaryTaskKind::Summary,
            chapter_id: "chapter-stable".to_owned(),
            chunk_index: 0,
            chunk_count: 1,
            source_hash: "source-hash".to_owned(),
            source_text: "原文".to_owned(),
            numbered_source_text: String::new(),
            summary_json: None,
            candidate_json: None,
            validation_error: None,
            snapshot_json: "{}".to_owned(),
        };
        let (system, user) =
            summary_prompt_for_layout(&template, &input, PromptCacheLayout::StableSystemV2);
        assert!(system.contains("SUMMARY RULE"));
        assert!(system.contains("\"characters\""));
        assert!(!user.contains("SUMMARY RULE"));
        assert!(!user.contains("输出格式：{\"characters\""));
        assert!(user.contains("章节原文："));
    }

    #[test]
    fn prompt_cache_identity_ignores_request_content_but_changes_with_scope_and_layout() {
        let client = ProviderClient::new(
            ProviderConfig {
                id: uuid::Uuid::new_v4(),
                display_name: "AI2API Codex".to_owned(),
                protocol: Protocol::OpenAiResponses,
                base_url: "https://ai2api.example.test/v1/".to_owned(),
                credential_ref: "credential-ref".to_owned(),
                completion_route: Some("responses".to_owned()),
                models_route: None,
                allow_insecure_http: false,
                timeout_seconds: 30,
                prompt_cache_capability: PromptCacheCapability::Ai2ApiCodex,
                prompt_cache_layout: PromptCacheLayout::StableSystemV2,
                prompt_cache_scope_id: Some("codex-pool-a".to_owned()),
                revision: 7,
            },
            Arc::new(PlatformSecretStore::default()),
        )
        .expect("valid provider config");
        let project_id = uuid::Uuid::new_v4();
        let first = prompt_cache_request(
            &client,
            project_id,
            "gpt-5.6-sol",
            PromptCacheRole::Summary,
            "template-hash",
            None,
        )
        .expect("enabled cache identity");
        let same = prompt_cache_request(
            &client,
            project_id,
            "gpt-5.6-sol",
            PromptCacheRole::Summary,
            "template-hash",
            None,
        )
        .expect("stable retry identity");
        assert_eq!(first.prompt_cache_key, same.prompt_cache_key);

        let variant = prompt_cache_request(
            &client,
            project_id,
            "gpt-5.6-sol",
            PromptCacheRole::Summary,
            "template-hash",
            Some("dynamic-variant"),
        )
        .expect("variant identity");
        assert_ne!(first.prompt_cache_key, variant.prompt_cache_key);

        let mut changed = client.config().clone();
        changed.prompt_cache_scope_id = Some("codex-pool-b".to_owned());
        let changed_client = ProviderClient::new(changed, Arc::new(PlatformSecretStore::default()))
            .expect("changed provider config");
        let changed_scope = prompt_cache_request(
            &changed_client,
            project_id,
            "gpt-5.6-sol",
            PromptCacheRole::Summary,
            "template-hash",
            None,
        )
        .expect("changed scope identity");
        assert_ne!(first.prompt_cache_key, changed_scope.prompt_cache_key);

        let grok = ProviderClient::new(
            ProviderConfig {
                prompt_cache_capability: PromptCacheCapability::Ai2ApiGrokCli,
                ..client.config().clone()
            },
            Arc::new(PlatformSecretStore::default()),
        )
        .expect("grok provider config");
        let changed_capability = prompt_cache_request(
            &grok,
            project_id,
            "gpt-5.6-sol",
            PromptCacheRole::Summary,
            "template-hash",
            None,
        )
        .expect("changed capability identity");
        assert_ne!(first.prompt_cache_key, changed_capability.prompt_cache_key);

        let disabled = ProviderClient::new(
            ProviderConfig {
                prompt_cache_capability: PromptCacheCapability::Disabled,
                ..client.config().clone()
            },
            Arc::new(PlatformSecretStore::default()),
        )
        .expect("disabled provider config");
        assert!(
            prompt_cache_request(
                &disabled,
                project_id,
                "gpt-5.6-sol",
                PromptCacheRole::Summary,
                "template-hash",
                None,
            )
            .is_none()
        );
    }

    #[test]
    fn private_ai2api_prompt_cache_policy_is_internal_and_model_aware() {
        let (codex, layout, scope) = internal_prompt_cache_settings(
            "custom",
            "AI2API",
            "http://127.0.0.1:8787/v1",
            "gpt-5.6-sol",
            Protocol::OpenAiResponses,
            PromptCacheCapability::Disabled,
            PromptCacheLayout::Legacy,
            Some("user-entered-scope".to_owned()),
        );
        assert_eq!(codex, PromptCacheCapability::Ai2ApiCodex);
        assert_eq!(layout, PromptCacheLayout::StableSystemV2);
        assert_eq!(scope.as_deref(), Some("renovel-ai2api-default-v1"));

        let (grok, _, _) = internal_prompt_cache_settings(
            "custom",
            "我的中转",
            "https://reprise-gorgeous-undocked.ngrok-free.dev/v1",
            "grok-4.6",
            Protocol::OpenAiChatCompletions,
            PromptCacheCapability::Disabled,
            PromptCacheLayout::Legacy,
            None,
        );
        assert_eq!(grok, PromptCacheCapability::Ai2ApiGrokCli);

        let (other, other_layout, other_scope) = internal_prompt_cache_settings(
            "custom",
            "普通兼容网关",
            "https://example.test/v1",
            "gpt-4o-mini",
            Protocol::OpenAiChatCompletions,
            PromptCacheCapability::Disabled,
            PromptCacheLayout::Legacy,
            None,
        );
        assert_eq!(other, PromptCacheCapability::Disabled);
        assert_eq!(other_layout, PromptCacheLayout::Legacy);
        assert_eq!(other_scope, None);
    }

    #[test]
    fn allocation_prompt_is_short_ordered_and_adult_neutral() {
        let template = prompt_test_template();
        let mut plan = prompt_test_plan(&["cat_z", "cat_a"]);
        plan.total_target_delta = 20;
        plan.target_delta = 20;
        for (index, window) in plan.windows.iter_mut().enumerate() {
            window.target_delta = 10;
            window.start_byte = index * 6;
            window.end_byte = index * 6 + 6;
        }
        let system = rewrite_allocation_system_prompt(&template, &plan);
        assert!(system.find("SYSTEM").unwrap() < system.find("## 内置场景规划协议").unwrap());
        assert!(system.find("## 内置场景规划协议").unwrap() < system.find("COMMON").unwrap());
        assert!(system.find("COMMON").unwrap() < system.find("CATEGORY A").unwrap());
        assert!(!REWRITE_ALLOCATION_CORE.contains("成人"));
        assert!(!REWRITE_ALLOCATION_CORE.contains("色情"));
        let prompt = rewrite_allocation_prompt(
            &plan,
            &[RewriteGenerationChapter {
                chapter: RewriteChapter {
                    chapter_id: "chapter-4".to_owned(),
                    text: "完整章节".to_owned(),
                    protected_ranges: Vec::new(),
                    preceding_context: String::new(),
                    following_context: String::new(),
                },
                title: "第四章".to_owned(),
                summary: json!({"plot": "只读"}),
                rewrite_reason: json!({"scenes": []}),
            }],
        );
        assert!(prompt.contains("window-0"));
        assert!(prompt.contains("window-1"));
        assert!(prompt.contains("targetDelta"));
        assert!(system.contains("为每个已批准窗口分配新增字数"));
        assert!(system.contains("不要自行应用每场景上下限"));

        let stable_prompt = rewrite_allocation_prompt_for_layout(
            &plan,
            &[RewriteGenerationChapter {
                chapter: RewriteChapter {
                    chapter_id: "chapter-4".to_owned(),
                    text: "完整章节".to_owned(),
                    protected_ranges: Vec::new(),
                    preceding_context: String::new(),
                    following_context: String::new(),
                },
                title: "第四章".to_owned(),
                summary: json!({"plot": "只读"}),
                rewrite_reason: json!({"scenes": []}),
            }],
            PromptCacheLayout::StableSystemV2,
        );
        assert!(stable_prompt.contains("场景分类 ID"));
        assert!(stable_prompt.contains("规则见 system"));
    }

    #[test]
    fn allocation_validation_accepts_adjacent_groups_and_rejects_gaps() {
        let mut plan = prompt_test_plan(&["cat_a", "cat_z"]);
        plan.total_target_delta = 20;
        plan.target_delta = 20;
        for (index, window) in plan.windows.iter_mut().enumerate() {
            window.target_delta = 10;
            window.start_byte = index * 6;
            window.end_byte = index * 6 + 6;
        }
        let chapters = vec![RewriteGenerationChapter {
            chapter: RewriteChapter {
                chapter_id: "chapter-4".to_owned(),
                text: "完整章节".to_owned(),
                protected_ranges: Vec::new(),
                preceding_context: String::new(),
                following_context: String::new(),
            },
            title: "第四章".to_owned(),
            summary: serde_json::Value::Null,
            rewrite_reason: serde_json::Value::Null,
        }];
        let adjacent = RewriteAllocationModelResponse {
            groups: vec![RewriteAllocationGroup {
                window_ids: vec!["window-0".to_owned(), "window-1".to_owned()],
                budgets: vec![
                    RewriteAllocationBudget {
                        window_id: "window-0".to_owned(),
                        target_delta: 12,
                    },
                    RewriteAllocationBudget {
                        window_id: "window-1".to_owned(),
                        target_delta: 8,
                    },
                ],
            }],
        };
        let normalized =
            normalize_rewrite_allocation(&plan, &chapters, &adjacent).expect("adjacent allocation");
        assert_eq!(normalized[0].budgets[0].target_delta, 12);
        assert_eq!(normalized[0].budgets[1].target_delta, 8);
        plan.windows[1].start_byte = 8;
        let gap = normalize_rewrite_allocation(&plan, &chapters, &adjacent);
        assert!(gap.is_err());
    }

    #[test]
    fn invalid_allocation_response_falls_back_to_source_bound_singletons() {
        let mut plan = prompt_test_plan(&["cat_a", "cat_z"]);
        plan.total_target_delta = 20;
        plan.target_delta = 20;
        for (index, window) in plan.windows.iter_mut().enumerate() {
            window.target_delta = 10;
            window.start_byte = index * 6;
            window.end_byte = index * 6 + 6;
        }
        let chapters = vec![RewriteGenerationChapter {
            chapter: RewriteChapter {
                chapter_id: "chapter-4".to_owned(),
                text: "完整章节".to_owned(),
                protected_ranges: Vec::new(),
                preceding_context: String::new(),
                following_context: String::new(),
            },
            title: "第四章".to_owned(),
            summary: serde_json::Value::Null,
            rewrite_reason: serde_json::Value::Null,
        }];
        let incomplete = r#"{"groups":[{"windowIds":["window-0"],"budgets":[{"windowId":"window-0","targetDelta":20}]}]}"#;

        let groups = normalize_or_default_rewrite_allocation(&plan, &chapters, incomplete)
            .expect("source-bound fallback allocation");

        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].window_ids, vec!["window-0"]);
        assert_eq!(groups[1].window_ids, vec!["window-1"]);
        assert_eq!(groups[0].budgets[0].target_delta, 10);
        assert_eq!(groups[1].budgets[0].target_delta, 10);
    }

    #[test]
    fn rewrite_context_uses_only_approved_target_evidence_even_for_long_parts() {
        let mut plan = prompt_test_plan(&["cat_a"]);
        let source = format!("原文窗口{}只读背景C", "甲。".repeat(8000));
        plan.windows[0].category_ids.push("cat_z".to_owned());
        plan.windows[0].approved_evidence = "A_APPROVED; B_APPROVED".to_owned();
        let chapter = RewriteGenerationChapter {
            chapter: RewriteChapter {
                chapter_id: "chapter-4".to_owned(),
                text: source,
                protected_ranges: Vec::new(),
                preceding_context: String::new(),
                following_context: String::new(),
            },
            title: "第四章".to_owned(),
            summary: json!({"plot":"背景事实C"}),
            rewrite_reason: json!({"scenes":[{"evidence":"C_IDENTIFICATION_ONLY"}]}),
        };
        for evidence in ["A_APPROVED; B_APPROVED", ""] {
            plan.windows[0].approved_evidence = evidence.to_owned();
            for part in rewrite_model_parts(&plan, std::slice::from_ref(&chapter)).unwrap() {
                let prompt = rewrite_prompt(&part.plan, &part.chapters);
                assert!(prompt.contains("背景事实C"));
                assert!(!prompt.contains("C_IDENTIFICATION_ONLY"));
                assert!(!prompt.contains("场景识别结果（只读）"));
                assert!(prompt.contains(if evidence.is_empty() {
                    "（无已审核场景证据）"
                } else {
                    evidence
                }));
                let system = rewrite_system_prompt(&prompt_test_template(), &part.plan);
                assert!(system.contains("CATEGORY A"));
                assert!(system.contains("CATEGORY Z"));
                assert!(!system.contains("UNUSED"));
            }
        }
    }

    #[test]
    fn rewrite_prompt_keeps_window_contract_and_chapter_context() {
        let plan = prompt_test_plan(&["cat_a"]);
        let chapter = RewriteGenerationChapter {
            chapter: RewriteChapter {
                chapter_id: "chapter-4".to_owned(),
                text: "章节完整原文\n原文窗口\n章节结尾".to_owned(),
                protected_ranges: Vec::new(),
                preceding_context: String::new(),
                following_context: String::new(),
            },
            title: "第四章".to_owned(),
            summary: json!({"summary": "只读总结"}),
            rewrite_reason: json!({"categoryId": "cat_a"}),
        };

        let prompt = rewrite_prompt(&plan, &[chapter]);

        assert!(prompt.contains("定点扩写调用"));
        assert!(prompt.contains("本次请求中的每个窗口都必须返回一个 replacement"));
        assert!(!prompt.contains("调用方可以按窗口分别发起请求"));
        assert!(prompt.contains("replacements"));
        assert!(prompt.contains("窗口外正文由程序逐字保留"));
        assert!(prompt.contains("章节完整原文"));
        assert!(prompt.contains("原文窗口"));
        assert!(prompt.contains("已批准场景证据（只读，供模型判断本窗口；不是模板规则）"));
        assert!(prompt.contains("已审核证据"));
        assert!(prompt.contains("window-0"));
        assert!(prompt.contains("10"));
    }

    #[test]
    fn rewrite_model_parts_split_large_chapters_without_losing_window_ids() {
        let source = "甲。".repeat(8_000);
        let text_parts = split_text_balanced(&source, REWRITE_PART_MAX_CHARS);
        assert!(text_parts.len() >= 2);
        let mut plan = prompt_test_plan(&["cat_a", "cat_a", "cat_a"]);
        for (index, window) in plan.windows.iter_mut().enumerate() {
            let part = text_parts[index.min(text_parts.len() - 1)];
            window.start_byte = part.start_byte;
            window.end_byte = part.start_byte + "甲。".len();
            window.original_text = "甲。".to_owned();
        }
        plan.total_target_delta = plan.windows.iter().map(|window| window.target_delta).sum();
        plan.target_delta = plan.total_target_delta;
        let chapter = RewriteGenerationChapter {
            chapter: RewriteChapter {
                chapter_id: "chapter-4".to_owned(),
                text: source.clone(),
                protected_ranges: Vec::new(),
                preceding_context: String::new(),
                following_context: String::new(),
            },
            title: "第四章".to_owned(),
            summary: serde_json::Value::Null,
            rewrite_reason: serde_json::Value::Null,
        };

        let parts = rewrite_model_parts(&plan, &[chapter]).expect("rewrite parts");
        let returned_ids = parts
            .iter()
            .flat_map(|part| {
                part.plan
                    .windows
                    .iter()
                    .map(|window| window.window_id.clone())
            })
            .collect::<HashSet<_>>();
        assert_eq!(returned_ids.len(), plan.windows.len());
        assert!(parts.iter().all(|part| {
            part.chapters[0].chapter.text.chars().count() <= REWRITE_PART_MAX_CHARS
        }));
        assert!(
            parts
                .iter()
                .any(|part| part.chapters[0].title.contains("第1部分"))
        );
    }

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

    #[test]
    fn workspace_quality_projection_uses_net_grapheme_delta_boundaries() {
        let project_id = uuid::Uuid::new_v4();
        let source_id = uuid::Uuid::new_v4();
        let snapshot = ProjectSnapshot {
            id: uuid::Uuid::new_v4(),
            project_id,
            source_id,
            source_revision: 1,
            split_revision: 1,
            model_id: uuid::Uuid::new_v4(),
            model_revision: 1,
            model_config_json: "{}".to_owned(),
            template_id: uuid::Uuid::new_v4(),
            template_revision: 1,
            template_snapshot_id: uuid::Uuid::new_v4(),
            mode: "automatic".to_owned(),
            concurrency: 1,
            target_characters: 1000,
            config_json: "{}".to_owned(),
            idempotency_key: "quality-projection".to_owned(),
            created_at: 0,
        };
        let revision = renovel_domain::RewriteRevision {
            id: uuid::Uuid::new_v4(),
            project_id,
            source_id,
            source_revision: 1,
            split_revision: 1,
            chapter_id: "chapter-0".to_owned(),
            source_hash: "source".to_owned(),
            plan_id: "plan".to_owned(),
            input_hash: "input".to_owned(),
            publication_key: "publication".to_owned(),
            patch_set_json: "{}".to_owned(),
            result_blob_hash: "result".to_owned(),
            result_hash: "result".to_owned(),
            status: "current".to_owned(),
            quality_status: "passed".to_owned(),
            budget_snapshot_json: None,
            quality_config_changed: true,
            quality_config_change_reason: Some("rewrite model changed".to_owned()),
            created_at: 0,
        };
        let original = format!("{}\r\n", "原".repeat(1200));
        let candidate = format!("{}{}", original, "增".repeat(1000));
        let payload = rewrite_quality_payload(&snapshot, &original, &revision, &candidate);
        assert_eq!(payload["metricVersion"], QUALITY_METRIC_VERSION);
        assert_eq!(payload["originalCount"], 1200);
        assert_eq!(payload["resultCount"], 2200);
        assert_eq!(payload["actualDelta"], 1000);
        assert_eq!(payload["targetDelta"], 1000);
        assert_eq!(payload["status"], "passed");
        assert_eq!(payload["measuredStatus"], "passed");
        assert_eq!(payload["configChanged"], true);
        assert_eq!(payload["configChangeReason"], "rewrite model changed");
        let mut budget_revision = revision.clone();
        budget_revision.budget_snapshot_json = Some(
            serde_json::to_string(&renovel_domain::RewriteBudgetSnapshot {
                version: 1,
                requested_target_delta: 1000,
                min_scene_expansion_characters: 150,
                max_scene_expansion_characters: 0,
                allocation_mode: renovel_domain::RewriteAllocationMode::Model,
                effective_target_delta: 1500,
                source: "model".to_owned(),
                windows: vec![],
            })
            .unwrap(),
        );
        let mut changed_snapshot = snapshot.clone();
        changed_snapshot.target_characters = 9000;
        let reopened = rewrite_quality_payload(
            &changed_snapshot,
            &original,
            &budget_revision,
            &format!("{}{}", original, "增".repeat(1400)),
        );
        assert_eq!(reopened["targetDelta"], 1500);
        assert_eq!(reopened["lowerBound"], 1050);
        assert_eq!(reopened["measuredStatus"], "passed");
        let short = rewrite_quality_payload(
            &changed_snapshot,
            &original,
            &budget_revision,
            &format!("{}{}", original, "增".repeat(1000)),
        );
        assert_eq!(short["measuredStatus"], "too_short");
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

    #[test]
    fn model_reasoning_uses_saved_depth_and_avoids_deepseek_sampling_conflicts() {
        let config = serde_json::json!({
            "temperature": 0.7,
            "reasoning": "high"
        })
        .to_string();
        assert_eq!(
            reasoning_effort_from_config(&config),
            Some(ReasoningEffort::High)
        );
        assert_eq!(
            configured_temperature_for_model(
                &config,
                "deepseek",
                "deepseek-v4",
                Protocol::OpenAiChatCompletions,
            ),
            None
        );
        assert_eq!(
            configured_temperature_for_model(
                &config,
                "ai2api",
                "gpt-5.4",
                Protocol::OpenAiChatCompletions,
            ),
            Some(0.7)
        );

        let mimo_config = serde_json::json!({
            "temperature": 0.7,
            "reasoning": "minimal"
        })
        .to_string();
        assert_eq!(
            reasoning_effort_from_config(&mimo_config),
            Some(ReasoningEffort::Minimal)
        );
        assert_eq!(
            configured_temperature_for_model(
                &mimo_config,
                "custom",
                "proxy/mimo-v2,6-fast",
                Protocol::OpenAiResponses,
            ),
            None
        );
    }

    #[test]
    fn current_model_retry_replaces_only_provider_binding() {
        let run_model = uuid::Uuid::new_v4();
        let current_model = uuid::Uuid::new_v4();
        let run_snapshot = serde_json::json!({
            "modelId": run_model,
            "templateId": "run-template",
            "configJson": serde_json::json!({
                "summaryModelId": run_model,
                "summaryModelConfig": {
                    "baseUrl": "https://old.example/v1",
                    "modelId": "old-model"
                }
            }).to_string()
        });
        let current_snapshot = renovel_domain::ProjectSnapshot {
            id: uuid::Uuid::new_v4(),
            project_id: uuid::Uuid::new_v4(),
            source_id: uuid::Uuid::new_v4(),
            source_revision: 1,
            split_revision: 1,
            model_id: current_model,
            model_revision: 2,
            model_config_json: serde_json::json!({
                "baseUrl": "http://127.0.0.1:8787/v1",
                "modelId": "ai2api-model"
            })
            .to_string(),
            template_id: uuid::Uuid::new_v4(),
            template_revision: 4,
            template_snapshot_id: uuid::Uuid::new_v4(),
            mode: "automatic".to_owned(),
            concurrency: 1,
            target_characters: 1000,
            config_json: serde_json::json!({
                "summaryModelId": current_model,
                "summaryModelConfig": {
                    "baseUrl": "http://127.0.0.1:8787/v1",
                    "modelId": "ai2api-model"
                }
            })
            .to_string(),
            idempotency_key: "current-model-retry".to_owned(),
            created_at: 1,
        };
        let (selected_id, selected_config, explicit, _) =
            summary_provider_binding(&run_snapshot, Some(&current_snapshot))
                .expect("provider binding");
        assert_eq!(selected_id, Some(current_model));
        assert!(explicit);
        let selected_config = selected_config.expect("current config");
        assert!(selected_config.contains("127.0.0.1:8787"));
        assert!(!selected_config.contains("old.example"));
        assert_eq!(run_snapshot["templateId"], "run-template");
    }

    #[test]
    fn snapshot_template_prefers_immutable_project_snapshot() {
        let directory = TempDir::new().expect("directory");
        let storage = Storage::open(
            directory.path().join("renovel.db"),
            directory.path().join("blobs"),
        )
        .expect("storage");
        let source = storage
            .ensure_wizard_source(uuid::Uuid::new_v4())
            .expect("source");
        let source_revision = storage
            .append_source_revision(source.id, 0, b"Chapter 1\ntext", "UTF-8")
            .expect("source revision");
        let split_revision = storage
            .append_split_revision(
                source.id,
                source_revision.revision,
                "local-prompt-split",
                "{}",
                br#"{"nodes":[{"kind":"chapter","title":"Chapter 1","text":"Chapter 1\ntext","byte_start":0,"byte_end":14,"chapter_number":1,"chapter_index":0,"rule":"test","score":100}]}"#,
                1,
                1,
            )
            .expect("split revision");
        let model = storage
            .create_model("mock", "local-prompts", "Local prompts", "{}")
            .expect("model");
        let global_document = serde_json::json!({
            "schemaVersion": 2,
            "id": "global-template",
            "name": "Global template",
            "revision": 1,
            "systemPrompt": "global system",
            "summaryPrompt": "global summary",
            "identification": {"categories": []},
            "rewriting": {"commonPrompt": "global rewrite", "categoryPrompts": {}}
        });
        let (template, revision) = storage
            .create_template_with_revision(
                "Global template",
                None,
                &serde_json::to_vec(&global_document).expect("global document"),
            )
            .expect("template");
        let snapshot = storage
            .create_project_snapshot(&ProjectCreationRequest {
                project_name: "local prompts".to_owned(),
                source_id: source.id,
                source_revision: source_revision.revision,
                split_revision: split_revision.revision,
                model_id: model.id,
                template_id: template.id,
                template_revision: revision.revision,
                mode: "automatic".to_owned(),
                concurrency: 1,
                target_characters: 500,
                config_json: "{}".to_owned(),
                idempotency_key: "local-prompt-snapshot".to_owned(),
            })
            .expect("snapshot");
        let settings = storage
            .get_or_create_project_settings(snapshot.project_id)
            .expect("settings");
        let local_document = serde_json::json!({
            "schemaVersion": 2,
            "id": "project-copy",
            "name": "Project copy",
            "revision": 1,
            "systemPrompt": "project system",
            "summaryPrompt": "project summary",
            "identification": {"categories": []},
            "rewriting": {"commonPrompt": "project rewrite", "categoryPrompts": {}}
        });
        let strategy_json = serde_json::json!({"templateDocument": local_document}).to_string();
        storage
            .save_project_settings(
                snapshot.project_id,
                settings.revision,
                &settings.base_json,
                &settings.ai_json,
                &strategy_json,
                &settings.config_json,
                &[],
            )
            .expect("local settings");
        let loaded = load_snapshot_template(
            &storage,
            &serde_json::to_value(&snapshot).expect("snapshot JSON"),
        )
        .expect("immutable template");
        assert_eq!(loaded.name, "Global template");
        assert_eq!(loaded.system_prompt, "global system");
        assert_eq!(loaded.rewriting.common_prompt, "global rewrite");
    }

    #[test]
    fn snapshot_template_roles_load_distinct_project_documents() {
        let directory = TempDir::new().expect("directory");
        let storage = Storage::open(
            directory.path().join("renovel.db"),
            directory.path().join("blobs"),
        )
        .expect("storage");
        let summary_document = serde_json::json!({
            "schemaVersion": 2,
            "id": "summary-role",
            "name": "Summary role",
            "revision": 1,
            "systemPrompt": "summary system",
            "summaryPrompt": "summary prompt",
            "identification": {"categories": []},
            "rewriting": {"commonPrompt": "summary rules", "categoryPrompts": {}}
        });
        let rewrite_document = serde_json::json!({
            "schemaVersion": 2,
            "id": "rewrite-role",
            "name": "Rewrite role",
            "revision": 1,
            "systemPrompt": "rewrite system",
            "summaryPrompt": "rewrite summary fallback",
            "identification": {"categories": []},
            "rewriting": {"commonPrompt": "rewrite rules", "categoryPrompts": {}}
        });
        let snapshot = serde_json::json!({
            "templateId": uuid::Uuid::new_v4(),
            "templateRevision": 1,
            "configJson": serde_json::json!({
                "summaryTemplateDocument": summary_document,
                "rewriteTemplateDocument": rewrite_document,
            }).to_string(),
        });
        let summary = load_snapshot_template_for_role(&storage, &snapshot, "summary")
            .expect("summary role template");
        let rewrite = load_snapshot_template_for_role(&storage, &snapshot, "rewrite")
            .expect("rewrite role template");
        assert_eq!(summary.name, "Summary role");
        assert_eq!(summary.summary_prompt, "summary prompt");
        assert_eq!(rewrite.name, "Rewrite role");
        assert_eq!(rewrite.rewriting.common_prompt, "rewrite rules");
    }

    #[tokio::test]
    async fn template_api_returns_metadata_without_prompt_contents() {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let app = router_with_storage(RuntimeService::new(HostKind::Web), Arc::clone(&storage));
        let document = serde_json::json!({
            "schemaVersion": 2,
            "id": "template-test-id",
            "name": "Template test",
            "revision": 1,
            "systemPrompt": "private system text",
            "summaryPrompt": "",
            "identification": {"categories": []},
            "rewriting": {"commonPrompt": "private rewrite text", "categoryPrompts": {}}
        });
        let created = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/templates")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&serde_json::json!({
                            "name": "Template test",
                            "content": serde_json::to_string(&document).expect("document"),
                            "conflictStrategy": "rename"
                        }))
                        .expect("request"),
                    ))
                    .expect("create request"),
            )
            .await
            .expect("create response");
        assert_eq!(created.status(), StatusCode::CREATED);
        let created_json: serde_json::Value = serde_json::from_slice(
            &to_bytes(created.into_body(), usize::MAX)
                .await
                .expect("created body"),
        )
        .expect("created json");
        let template_id = created_json["template"]["id"]
            .as_str()
            .expect("template id")
            .to_owned();
        assert!(created_json.get("systemPrompt").is_none());
        assert!(!created_json.to_string().contains("private system text"));
        assert!(!created_json.to_string().contains("private rewrite text"));

        let document_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/templates/{template_id}/document"))
                    .body(Body::empty())
                    .expect("document request"),
            )
            .await
            .expect("document response");
        assert_eq!(document_response.status(), StatusCode::OK);
        let document_json: serde_json::Value = serde_json::from_slice(
            &to_bytes(document_response.into_body(), usize::MAX)
                .await
                .expect("document body"),
        )
        .expect("document JSON");
        assert_eq!(
            document_json["document"]["systemPrompt"],
            "private system text"
        );
        assert_eq!(
            document_json["document"]["rewriting"]["commonPrompt"],
            "private rewrite text"
        );

        let mut edited_document = document.clone();
        edited_document["systemPrompt"] =
            serde_json::Value::String("edited system text".to_owned());
        let updated = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/templates/{template_id}/document"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&serde_json::json!({
                            "expectedRevision": 1,
                            "document": edited_document
                        }))
                        .expect("update request"),
                    ))
                    .expect("update document request"),
            )
            .await
            .expect("update document response");
        assert_eq!(updated.status(), StatusCode::OK);
        let updated_json: serde_json::Value = serde_json::from_slice(
            &to_bytes(updated.into_body(), usize::MAX)
                .await
                .expect("updated body"),
        )
        .expect("updated JSON");
        assert_eq!(updated_json["revision"], 2);
        assert_eq!(
            updated_json["document"]["systemPrompt"],
            "edited system text"
        );

        let exported = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/templates/{template_id}/export"))
                    .body(Body::empty())
                    .expect("export request"),
            )
            .await
            .expect("export response");
        assert_eq!(exported.status(), StatusCode::OK);
        let export_bytes = to_bytes(exported.into_body(), usize::MAX)
            .await
            .expect("export body");
        let export_json: serde_json::Value =
            serde_json::from_slice(&export_bytes).expect("export json");
        assert_eq!(export_json["schemaVersion"], 2);

        let deleted = app
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/templates/{template_id}?expectedRevision=2"))
                    .body(Body::empty())
                    .expect("delete request"),
            )
            .await
            .expect("delete response");
        assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn template_catalog_survives_a_missing_document_blob() {
        let directory = TempDir::new().expect("directory");
        let blob_root = directory.path().join("blobs");
        let storage = Arc::new(
            Storage::open(directory.path().join("renovel.db"), &blob_root).expect("storage"),
        );
        let document = |name: &str| {
            serde_json::json!({
                "schemaVersion": 2,
                "id": name,
                "name": name,
                "revision": 1,
                "systemPrompt": "private prompt",
                "summaryPrompt": "",
                "identification": {"categories": []},
                "rewriting": {"commonPrompt": "", "categoryPrompts": {}}
            })
        };
        let (healthy, _) = storage
            .create_template_with_revision(
                "Healthy",
                None,
                &serde_json::to_vec(&document("Healthy")).expect("document"),
            )
            .expect("healthy template");
        let (broken, revision) = storage
            .create_template_with_revision(
                "Broken",
                None,
                &serde_json::to_vec(&document("Broken")).expect("document"),
            )
            .expect("broken template");
        std::fs::remove_file(blob_root.join(revision.blob_hash)).expect("remove test blob");
        let app = router_with_storage(RuntimeService::new(HostKind::Web), storage);
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/templates")
                    .body(Body::empty())
                    .expect("catalog request"),
            )
            .await
            .expect("catalog response");
        assert_eq!(response.status(), StatusCode::OK);
        let payload: serde_json::Value = serde_json::from_slice(
            &to_bytes(response.into_body(), usize::MAX)
                .await
                .expect("body"),
        )
        .expect("catalog JSON");
        let rows = payload["templates"].as_array().expect("catalog rows");
        assert_eq!(rows.len(), 2);
        let healthy_row = rows
            .iter()
            .find(|row| row["id"] == healthy.id.to_string())
            .expect("healthy row");
        let broken_row = rows
            .iter()
            .find(|row| row["id"] == broken.id.to_string())
            .expect("broken row");
        assert_eq!(healthy_row["documentAvailable"], true);
        assert_eq!(broken_row["documentAvailable"], false);
        assert_eq!(broken_row["name"], "Broken");
        assert_eq!(broken_row["currentRevision"], 1);
        assert!(!payload.to_string().contains("private prompt"));

        let unreadable = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/templates/{}/document", broken.id))
                    .body(Body::empty())
                    .expect("document request"),
            )
            .await
            .expect("document response");
        assert!(!unreadable.status().is_success());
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
        // Use a wizard-owned source so the snapshot promotion moves its
        // project ownership to the project queried by the workspace route.
        let draft_id = uuid::Uuid::new_v4();
        let source = storage
            .ensure_wizard_source(draft_id)
            .expect("wizard source");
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
        // An untouched novel is exportable on every host. Metadata responses
        // stay small and the file endpoint returns the exact original bytes.
        let app = router_with_storage(RuntimeService::new(HostKind::Web), storage.clone());
        for format in ["txt", "epub"] {
            let request = json!({"projectId": snapshot.project_id, "sourceId": source.id,
                "sourceRevision": source_revision.revision, "splitRevision": split_revision.revision,
                "mergedTxt": format == "txt", "mergedEpub": format == "epub",
                "filenameStem": "原文测试"});
            for route in ["statistics", "?compact=true"] {
                let path = if route.starts_with('?') {
                    format!("/api/projects/{}/exports{route}", snapshot.project_id)
                } else {
                    format!("/api/projects/{}/exports/{route}", snapshot.project_id)
                };
                let response = app
                    .clone()
                    .oneshot(
                        Request::builder()
                            .uri(path)
                            .method("POST")
                            .header("content-type", "application/json")
                            .body(Body::from(request.to_string()))
                            .unwrap(),
                    )
                    .await
                    .unwrap();
                assert!(response.status().is_success());
                let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
                assert!(bytes.len() < 1024);
                let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                if route == "statistics" {
                    assert_eq!(value["statistics"]["total"], 2);
                    assert_eq!(value["statistics"]["rewritten"], 0);
                    assert_eq!(value["statistics"]["original"], 2);
                    assert_eq!(
                        value["statistics"]["originalCount"],
                        value["statistics"]["outputCount"]
                    );
                    assert!(value["statistics"]["outputCount"].as_u64().unwrap() > 0);
                } else {
                    let artifact = &value["result"]["artifacts"][0];
                    let response = app
                        .clone()
                        .oneshot(
                            Request::builder()
                                .uri(artifact["downloadPath"].as_str().unwrap())
                                .body(Body::empty())
                                .unwrap(),
                        )
                        .await
                        .unwrap();
                    assert_eq!(response.status(), StatusCode::OK);
                    let downloaded = to_bytes(response.into_body(), usize::MAX).await.unwrap();
                    assert_eq!(
                        downloaded.len() as u64,
                        artifact["byteLen"].as_u64().unwrap()
                    );
                    assert_eq!(
                        sha256_hex(&downloaded),
                        artifact["sha256"].as_str().unwrap()
                    );
                    if format == "txt" {
                        assert_eq!(&downloaded[..], b"Chapter 1\nold\nChapter 2\ntext");
                    } else {
                        assert!(downloaded.starts_with(b"PK"));
                    }
                }
            }
        }
        let summary_run = storage
            .start_summary_run(
                snapshot.project_id,
                source.id,
                source_revision.revision,
                split_revision.revision,
                &source_revision.working_blob_hash,
                "workspace-summary-snapshot",
                "{}",
                "workspace-summary-run",
                &[
                    renovel_storage::SummaryChapterSpec {
                        chapter_id: "chapter-0".to_owned(),
                        chapter_order: 0,
                        source_hash: sha256_hex(b"Chapter 1\nold\n"),
                    },
                    renovel_storage::SummaryChapterSpec {
                        chapter_id: "chapter-1".to_owned(),
                        chapter_order: 1,
                        source_hash: sha256_hex(b"Chapter 2\ntext"),
                    },
                ],
            )
            .expect("summary run");
        let summary_tasks = storage
            .list_summary_chapters(summary_run.id)
            .expect("summary tasks");
        storage
            .append_summary_revision(
                summary_tasks[0].id,
                "succeeded",
                "succeeded",
                "succeeded",
                Some(
                    r#"{"plot":"A verified plot","characters":["林舟"],"keyEvents":["发现地图"]}"#,
                ),
                Some(r#"{"scenes":[]}"#),
                None,
                None,
                true,
            )
            .expect("summary revision");
        storage
            .reconcile_summary_run(summary_run.id)
            .expect("summary run status");
        let rewritten_text = "Chapter 1\nrewritten\n";
        let rewritten_source_hash = source_revision.working_blob_hash.clone();
        let rewritten_patch_set = PatchSet {
            budget: None,
            plan_id: "workspace-rewrite-plan".to_owned(),
            chapter_id: "chapter-0".to_owned(),
            source_hash: rewritten_source_hash.clone(),
            original_hash: rewritten_source_hash.clone(),
            result_hash: sha256_hex(rewritten_text.as_bytes()),
            quality_status: "too_short".to_owned(),
            patches: Vec::new(),
        };
        storage
            .append_rewrite_revision(
                snapshot.project_id,
                source.id,
                source_revision.revision,
                split_revision.revision,
                "chapter-0",
                &rewritten_source_hash,
                "workspace-rewrite-plan",
                "workspace-rewrite-input",
                "workspace-rewrite-publication",
                &rewritten_patch_set,
                rewritten_text,
                "too_short",
            )
            .expect("rewrite revision");
        let response = router_with_storage(RuntimeService::new(HostKind::Web), storage.clone())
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
            payload["chapters"][0]["currentRewrite"]["text"],
            rewritten_text
        );
        assert_eq!(
            payload["chapters"][0]["summary"]["summaryStatus"],
            "succeeded"
        );
        assert_eq!(
            payload["chapters"][0]["summary"]["summaryJson"],
            serde_json::json!({
                "plot": "A verified plot",
                "characters": ["林舟"],
                "keyEvents": ["发现地图"]
            })
        );
        assert_eq!(
            payload["chapters"][0]["summary"]["identificationJson"],
            serde_json::json!({"scenes": []})
        );
        assert_eq!(
            payload["chapters"][0]["summary"]["summaryJsonText"],
            r#"{"plot":"A verified plot","characters":["林舟"],"keyEvents":["发现地图"]}"#
        );
        assert_eq!(
            payload["chapters"][0]["summary"]["identificationJsonText"],
            r#"{"scenes":[]}"#
        );
        assert_eq!(
            payload["chapters"][0]["rewriteReason"],
            serde_json::json!({"scenes": []})
        );
        assert_eq!(payload["rewriteStatistics"]["total"], 1);
        assert_eq!(payload["rewriteStatistics"]["completed"], 1);
        assert_eq!(payload["rewriteStatistics"]["qualityShortfall"], 1);
        assert_eq!(payload["rewriteStatistics"]["failed"], 0);

        let compact_response =
            router_with_storage(RuntimeService::new(HostKind::Web), storage.clone())
                .oneshot(
                    Request::builder()
                        .uri(format!(
                            "/api/projects/{}/workspace?summaryOnly=true",
                            snapshot.project_id
                        ))
                        .body(Body::empty())
                        .expect("compact workspace request"),
                )
                .await
                .expect("compact workspace response");
        assert_eq!(compact_response.status(), StatusCode::OK);
        let compact_body = to_bytes(compact_response.into_body(), usize::MAX)
            .await
            .expect("compact workspace body");
        let compact_payload: serde_json::Value =
            serde_json::from_slice(&compact_body).expect("compact workspace json");
        assert_eq!(
            compact_payload["chapters"]
                .as_array()
                .expect("chapters")
                .len(),
            2
        );
        assert_eq!(compact_payload["chapters"][0]["text"], "");
        assert_eq!(
            compact_payload["chapters"][0]["currentRewrite"]["text"],
            rewritten_text
        );
        assert_eq!(
            compact_payload["chapters"][0]["currentRewrite"].get("textAvailable"),
            None
        );
        assert_eq!(
            compact_payload["chapters"][0]["wordCount"],
            count_graphemes_non_whitespace("Chapter 1\nold\n")
        );
        assert_eq!(
            compact_payload["chapters"][0]["rewriteHistory"],
            serde_json::json!([])
        );

        let progress_response =
            router_with_storage(RuntimeService::new(HostKind::Web), storage.clone())
                .oneshot(
                    Request::builder()
                        .uri(format!(
                            "/api/projects/{}/workspace?progressOnly=true",
                            snapshot.project_id
                        ))
                        .body(Body::empty())
                        .expect("progress workspace request"),
                )
                .await
                .expect("progress workspace response");
        assert_eq!(progress_response.status(), StatusCode::OK);
        let progress_body = to_bytes(progress_response.into_body(), usize::MAX)
            .await
            .expect("progress workspace body");
        let progress_payload: serde_json::Value =
            serde_json::from_slice(&progress_body).expect("progress workspace json");
        assert_eq!(
            progress_payload["chapters"][0]["summary"]["summaryJson"],
            serde_json::Value::Null
        );
        assert_eq!(
            progress_payload["chapters"][0]["summary"]["summaryPayloadAvailable"],
            serde_json::json!(true)
        );
        assert_eq!(
            progress_payload["chapters"][0]["summary"]["identificationPayloadAvailable"],
            serde_json::json!(true)
        );
        assert_eq!(
            progress_payload["chapters"][0]["currentRewrite"].get("text"),
            None
        );
        assert_eq!(
            progress_payload["chapters"][0]["currentRewrite"]["textAvailable"],
            serde_json::json!(true)
        );

        let app = router_with_storage(RuntimeService::new(HostKind::Web), storage.clone());
        let catalog = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/projects/catalog")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(catalog.status(), StatusCode::OK);
        let etag = catalog.headers()[header::ETAG].clone();
        let catalog: serde_json::Value =
            serde_json::from_slice(&to_bytes(catalog.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(catalog["projects"].as_array().unwrap().len(), 1);
        assert_eq!(catalog["projects"][0]["chapterCount"], 2);
        assert_eq!(catalog["projects"][0]["rewrittenChapterCount"], 1);
        assert_eq!(catalog["projects"][0]["summaryCompletedCount"], 1);
        assert_eq!(catalog["projects"][0]["processingMode"], "automatic");
        assert_eq!(catalog["projects"][0]["concurrency"], 2);
        let unchanged = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/projects/catalog")
                    .header(header::IF_NONE_MATCH, etag)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unchanged.status(), StatusCode::NOT_MODIFIED);
        assert!(
            to_bytes(unchanged.into_body(), usize::MAX)
                .await
                .unwrap()
                .is_empty()
        );
        let index = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/projects/{}/workspace?view=index",
                        snapshot.project_id
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(index.status(), StatusCode::OK);
        let index: serde_json::Value =
            serde_json::from_slice(&to_bytes(index.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(index["chapters"][0]["text"], "");
        assert!(index["chapters"][0]["currentRewrite"].get("text").is_none());
        assert_eq!(
            index["chapters"][0]["currentRewrite"]["textAvailable"],
            true
        );
        assert!(index["chapters"][0]["summary"].get("summaryJson").is_none());
        assert_eq!(
            index["chapters"][0]["summary"]["summaryPayloadAvailable"],
            true
        );
        assert_eq!(index["chapters"][0]["rewriteHistory"], json!([]));
        assert!(index["snapshot"].get("modelConfigJson").is_none());

        // Web preparation retains execution bindings without any full-book
        // bodies. The ordinary native workspace contract above is unchanged.
        let execution = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/projects/{}/workspace?view=execution",
                        snapshot.project_id
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(execution.status(), StatusCode::OK);
        let execution: serde_json::Value =
            serde_json::from_slice(&to_bytes(execution.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(execution["chapters"][0]["text"], "");
        assert!(
            execution["chapters"][0]["currentRewrite"]
                .get("text")
                .is_none()
        );
        assert!(execution["snapshot"]["configJson"].is_string());

        let checkpoint: RewriteCheckpointUpsert = serde_json::from_value(json!({
            "projectId": snapshot.project_id, "sourceId": source.id, "sourceRevision": source_revision.revision,
            "splitRevision": split_revision.revision, "chapterId": "chapter-1", "windowId": "window-observer",
            "kind": "scene", "status": "failed", "retryCount": 4, "structuralFingerprint": "observer-test",
            "generationContext": {"privatePrompt": "must not be transferred"}, "error": {"message": "provider fixture failure"}
        })).unwrap();
        storage.upsert_rewrite_checkpoint(&checkpoint).unwrap();
        storage.upsert_rewrite_checkpoint(&RewriteCheckpointUpsert {
            window_id: "__allocation__".into(), kind: "allocation".into(), status: "succeeded".into(),
            allocation: Some(json!({"groups": [{"windowIds": ["window-observer", "window-ok", "window-wait"]}],
                "plan": {"originalText": "private original must not be transferred"}})),
            error: None, ..checkpoint.clone()
        }).unwrap();
        storage
            .upsert_rewrite_checkpoint(&RewriteCheckpointUpsert {
                window_id: "window-ok".into(),
                status: "succeeded".into(),
                replacement: Some("retained successful scene".into()),
                error: None,
                ..checkpoint.clone()
            })
            .unwrap();
        let observer_state =
            AppState::new(RuntimeService::with_storage(HostKind::Web, storage.clone()));
        let activity = web_activity::read(&observer_state, snapshot.project_id).unwrap();
        assert_eq!(activity["chapters"].as_array().unwrap().len(), 2);
        assert!(
            activity["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|task| task["chapterId"] == "chapter-1"
                    && task["message"] == "provider fixture failure")
        );
        assert!(!activity.to_string().contains("must not be transferred"));
        assert!(!activity.to_string().contains("Chapter 1\\nold"));
        assert!(
            !activity
                .to_string()
                .contains("private original must not be transferred")
        );
        assert!(!activity.to_string().contains("retained successful scene"));
        let scene = activity["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|task| task["windowId"] == "window-observer")
            .unwrap();
        assert_eq!(scene["sceneIndex"], 0);
        assert_eq!(scene["sceneCount"], 3);
        let progress = activity["chapters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|chapter| chapter["id"] == "chapter-1")
            .unwrap();
        assert_eq!(
            progress["rewriteScenes"],
            json!({"total":3,"succeeded":1,"failed":1,"running":0,"pending":1})
        );
        let rewrite_page = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/projects/{}/workspace?view=index&page=2&pageSize=1&stage=4",
                        snapshot.project_id
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rewrite_page.status(), StatusCode::OK);
        let rewrite_page: serde_json::Value = serde_json::from_slice(
            &to_bytes(rewrite_page.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(rewrite_page["chapters"].as_array().unwrap().len(), 1);
        assert_eq!(rewrite_page["chapters"][0]["id"], "chapter-1");
        assert_eq!(rewrite_page["chapters"][0]["needsRewrite"], true);
        assert_eq!(rewrite_page["chapters"][0]["rewriteFailure"]["failed"], 1);
        assert_eq!(
            rewrite_page["chapters"][0]["rewriteScenes"],
            json!({"total":3,"succeeded":1,"failed":1,"running":0,"pending":1,"message":"provider fixture failure"})
        );
        assert_eq!(rewrite_page["pageInfo"]["total"], 2);
        assert_eq!(rewrite_page["pageInfo"]["completed"], 1);
        assert_eq!(rewrite_page["pageInfo"]["rewriteStatistics"]["total"], 2);
        assert_eq!(
            rewrite_page["pageInfo"]["rewriteStatistics"]["completed"],
            1
        );
        assert_eq!(
            rewrite_page["pageInfo"]["rewriteStatistics"]["qualityShortfall"],
            1
        );
        assert_eq!(rewrite_page["pageInfo"]["rewriteStatistics"]["failed"], 1);
        assert!(
            storage
                .reset_failed_rewrite_activity(snapshot.project_id, Some(&["unselected".into()]))
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            storage
                .reset_failed_rewrite_activity(snapshot.project_id, Some(&["chapter-1".into()]))
                .unwrap(),
            vec!["chapter-1"]
        );
        let reset = storage
            .rewrite_activity(
                snapshot.project_id,
                source.id,
                source_revision.revision,
                split_revision.revision,
            )
            .unwrap();
        assert!(reset.iter().any(|row| row.window_id == "window-observer"
            && row.status == "pending"
            && row.error.is_none()
            && row.retry_count == 0));
        assert!(
            reset
                .iter()
                .any(|row| row.window_id == "window-ok" && row.status == "succeeded")
        );
        assert!(reset.iter().any(|row| row.kind == "allocation"
            && row.status == "succeeded"
            && row.window_ids.len() == 3));
        storage
            .upsert_rewrite_checkpoint(&RewriteCheckpointUpsert {
                status: "running".to_owned(),
                error: None,
                ..checkpoint
            })
            .unwrap();
        let activity = web_activity::read(&observer_state, snapshot.project_id).unwrap();
        assert!(
            !activity["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|task| task["stage"] == 4),
            "a stale running checkpoint is not a live provider request"
        );

        let paged = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/projects/{}/workspace?view=index&page=2&pageSize=1&stage=1",
                        snapshot.project_id
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(paged.status(), StatusCode::OK);
        let paged: serde_json::Value =
            serde_json::from_slice(&to_bytes(paged.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(paged["chapters"].as_array().unwrap().len(), 1);
        assert_eq!(paged["chapters"][0]["id"], "chapter-1");
        assert_eq!(paged["pageInfo"]["page"], 2);
        assert_eq!(paged["pageInfo"]["pageSize"], 1);
        assert_eq!(paged["pageInfo"]["total"], 2);
        assert_eq!(paged["pageInfo"]["completed"], 2);
        assert_eq!(paged["pageInfo"]["totalPages"], 2);
        assert_eq!(paged["pageInfo"]["dynamic"], true);
        assert_eq!(
            paged["pageInfo"]["completed"], 2,
            "split-stage progress must aggregate all pages"
        );
        for (task, scenes) in [
            (
                &summary_tasks[0],
                json!([{"source":{"categoryId":"dialogue"}}]),
            ),
            (
                &summary_tasks[1],
                json!([{"category_id":"dialogue"},{"categoryId":"action"}]),
            ),
        ] {
            storage
                .append_summary_revision(
                    task.id,
                    "succeeded",
                    "succeeded",
                    "succeeded",
                    Some("{}"),
                    Some(&json!({"scenes": scenes}).to_string()),
                    None,
                    None,
                    true,
                )
                .unwrap();
        }
        let counts = storage
            .summary_scene_category_counts(summary_run.id)
            .unwrap();
        assert_eq!(counts[&summary_tasks[0].id][0]["count"], 1);
        assert_eq!(counts[&summary_tasks[1].id].len(), 2);
        let counted = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/projects/{}/workspace?view=index",
                        snapshot.project_id
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let counted: serde_json::Value =
            serde_json::from_slice(&to_bytes(counted.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(
            counted["chapters"][0]["sceneCategoryCounts"][0]["categoryId"],
            "dialogue"
        );
        assert_eq!(
            counted["chapters"][1]["sceneCategoryCounts"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert!(
            counted["chapters"][1]["summary"]
                .get("identificationJson")
                .is_none()
        );
        storage
            .append_summary_revision(
                summary_tasks[0].id,
                "succeeded",
                "succeeded",
                "succeeded",
                Some("{}"),
                Some(r#"{"scenes":[]}"#),
                None,
                None,
                true,
            )
            .unwrap();
        let replaced = storage
            .summary_scene_category_counts(summary_run.id)
            .unwrap();
        assert!(
            !replaced.contains_key(&summary_tasks[0].id),
            "superseded scenes must not accumulate"
        );
        assert_eq!(replaced[&summary_tasks[1].id].len(), 2);
        for (chapter_id, query, expected, source_type) in [
            ("chapter-0", "", rewritten_text, "rewrite"),
            (
                "chapter-0",
                "?includeOriginal=true",
                rewritten_text,
                "rewrite",
            ),
            ("chapter-1", "", "Chapter 2\ntext", "original"),
        ] {
            let reader = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!(
                            "/api/projects/{}/chapters/{chapter_id}/reader{query}",
                            snapshot.project_id
                        ))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(reader.status(), StatusCode::OK);
            let reader: serde_json::Value =
                serde_json::from_slice(&to_bytes(reader.into_body(), usize::MAX).await.unwrap())
                    .unwrap();
            assert_eq!(reader["displayText"], expected);
            assert_eq!(reader["sourceType"], source_type);
            assert_eq!(
                reader["wordCount"],
                count_graphemes_non_whitespace(expected)
            );
            if query.is_empty() {
                assert!(reader["source"].is_null());
            } else {
                assert_eq!(reader["source"]["text"], "Chapter 1\nold\n");
            }
        }
        let missing = app
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/projects/{}/chapters/missing/reader",
                        snapshot.project_id
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);

        let chapter_response = router_with_storage(RuntimeService::new(HostKind::Web), storage)
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/projects/{}/workspace?chapterId=chapter-1",
                        snapshot.project_id
                    ))
                    .body(Body::empty())
                    .expect("chapter workspace request"),
            )
            .await
            .expect("chapter workspace response");
        assert_eq!(chapter_response.status(), StatusCode::OK);
        let chapter_body = to_bytes(chapter_response.into_body(), usize::MAX)
            .await
            .expect("chapter workspace body");
        let chapter_payload: serde_json::Value =
            serde_json::from_slice(&chapter_body).expect("chapter workspace json");
        assert_eq!(
            chapter_payload["chapters"]
                .as_array()
                .expect("chapters")
                .len(),
            1
        );
        assert_eq!(chapter_payload["chapters"][0]["id"], "chapter-1");
        assert_eq!(chapter_payload["chapters"][0]["text"], "Chapter 2\ntext");
    }

    #[tokio::test]
    async fn workspace_exposes_failed_retry_activity_after_current_rewrite() {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let draft_id = uuid::Uuid::new_v4();
        let source = storage
            .ensure_wizard_source(draft_id)
            .expect("wizard source");
        let source_text = b"Chapter 1\noriginal";
        let source_revision = storage
            .append_source_revision(source.id, 0, source_text, "UTF-8")
            .expect("source revision");
        let split = renovel_text::SplitDocument {
            input_hash: "current-retry-input".to_owned(),
            input_byte_len: source_text.len(),
            options: SplitOptions::default(),
            preset: renovel_text::SplitPreset::English,
            preset_scores: Vec::new(),
            nodes: vec![renovel_text::DocumentNode {
                kind: DocumentNodeKind::Chapter,
                title: Some("Chapter 1".to_owned()),
                text: String::from_utf8(source_text.to_vec()).expect("source text"),
                byte_start: 0,
                byte_end: source_text.len(),
                volume_number: None,
                chapter_number: Some(1),
                volume_index: None,
                chapter_index: Some(0),
                rule: "test".to_owned(),
                score: 100,
            }],
            chapter_count: 1,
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
                1,
                1,
            )
            .expect("split revision");
        let model = storage
            .create_model("mock", "writer", "Writer", "{}")
            .expect("model");
        let (template, template_revision) = storage
            .create_template_with_revision("Writer", None, br#"{"prompt":"neutral"}"#)
            .expect("template");
        let snapshot = storage
            .create_project_snapshot(&ProjectCreationRequest {
                project_name: "current retry repro".to_owned(),
                source_id: source.id,
                source_revision: source_revision.revision,
                split_revision: split_revision.revision,
                model_id: model.id,
                template_id: template.id,
                template_revision: template_revision.revision,
                mode: "automatic".to_owned(),
                concurrency: 1,
                target_characters: 1000,
                config_json: "{}".to_owned(),
                idempotency_key: "current-retry-repro".to_owned(),
            })
            .expect("snapshot");
        let original_hash = sha256_hex(source_text);
        let rewritten_text = "Chapter 1\nrewritten";
        let patch_set = PatchSet {
            budget: None,
            plan_id: "current-retry-plan".to_owned(),
            chapter_id: "chapter-0".to_owned(),
            source_hash: source_revision.working_blob_hash.clone(),
            original_hash,
            result_hash: sha256_hex(rewritten_text.as_bytes()),
            quality_status: "unchecked".to_owned(),
            patches: Vec::new(),
        };
        storage
            .append_rewrite_revision(
                snapshot.project_id,
                source.id,
                source_revision.revision,
                split_revision.revision,
                "chapter-0",
                &source_revision.working_blob_hash,
                "current-retry-plan",
                "current-retry-input",
                "current-retry-publication",
                &patch_set,
                rewritten_text,
                "unchecked",
            )
            .expect("current rewrite");
        storage
            .upsert_rewrite_checkpoint(&RewriteCheckpointUpsert {
                project_id: snapshot.project_id,
                source_id: source.id,
                source_revision: source_revision.revision,
                split_revision: split_revision.revision,
                chapter_id: "chapter-0".to_owned(),
                window_id: "window-current-failure".to_owned(),
                kind: "scene".to_owned(),
                status: "failed".to_owned(),
                retry_count: 2,
                structural_fingerprint: "current-retry-fingerprint".to_owned(),
                allocation: None,
                replacement: None,
                expected_original_hash: None,
                input_hash: None,
                response_hash: None,
                model_id: None,
                model_revision: None,
                template_id: None,
                template_revision: None,
                generation_context: json!({"test": "current rewrite failure"}),
                error: Some(json!({"message": "provider fixture failure"})),
            })
            .expect("failed checkpoint");

        let current_settings = storage
            .get_or_create_project_settings(snapshot.project_id)
            .expect("project settings");
        let mut strategy: serde_json::Value =
            serde_json::from_str(&current_settings.strategy_json).expect("strategy");
        strategy["processingMode"] = json!("semi_automatic");
        storage
            .save_project_settings(
                snapshot.project_id,
                current_settings.revision,
                &current_settings.base_json,
                &current_settings.ai_json,
                &strategy.to_string(),
                &current_settings.config_json,
                &[],
            )
            .expect("change project processing mode");
        let activity_state = AppState::new(RuntimeService::with_storage(
            HostKind::Web,
            Arc::clone(&storage),
        ));
        let activity =
            web_activity::read(&activity_state, snapshot.project_id).expect("current Web activity");
        assert_eq!(activity["processingMode"], "semi_automatic");

        let response = router_with_storage(RuntimeService::new(HostKind::Web), storage)
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/projects/{}/workspace?view=index&stage=4&page=1&pageSize=10",
                        snapshot.project_id
                    ))
                    .body(Body::empty())
                    .expect("workspace request"),
            )
            .await
            .expect("workspace response");
        assert_eq!(response.status(), StatusCode::OK);
        let payload: serde_json::Value = serde_json::from_slice(
            &to_bytes(response.into_body(), usize::MAX)
                .await
                .expect("workspace body"),
        )
        .expect("workspace JSON");
        assert_eq!(payload["pageInfo"]["rewriteStatistics"]["failed"], 1);
        assert_eq!(
            payload["chapters"][0]["currentRewrite"]["status"],
            "current"
        );
        assert_eq!(payload["chapters"][0]["rewriteScenes"]["failed"], 1);
        assert_eq!(
            payload["chapters"][0]["rewriteFailure"]["message"],
            "provider fixture failure"
        );
        assert_eq!(payload["chapters"][0]["needsRewrite"], true);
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
        draft.idempotency_key = format!("renovel-{draft_id}");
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

        let mut payload = json!(draft);
        payload["options"] = json!({
            "exportFormat": "epub",
            "summaryTemplateDocument": {"summaryPrompt": "created summary prompt"},
            "rewriteTemplateDocument": {"systemPrompt": "created rewrite prompt"}
        });
        let created = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/project-wizard/create")
                    .header("content-type", "application/json")
                    .body(Body::from(payload.to_string()))
                    .expect("create request"),
            )
            .await
            .expect("create response");
        assert_eq!(created.status(), StatusCode::CREATED);
        let created_body = to_bytes(created.into_body(), usize::MAX)
            .await
            .expect("created body");
        let first: serde_json::Value = serde_json::from_slice(&created_body).expect("created JSON");

        let recovered = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/project-wizard/created/{draft_id}"))
                    .body(Body::empty())
                    .expect("recovery request"),
            )
            .await
            .expect("recovery response");
        assert_eq!(recovered.status(), StatusCode::OK);
        let recovered_body = to_bytes(recovered.into_body(), usize::MAX)
            .await
            .expect("recovery body");
        assert_eq!(
            serde_json::from_slice::<Value>(&recovered_body).unwrap(),
            first
        );
        let project_id = first["project"]["id"].as_str().unwrap().parse().unwrap();
        let settings = storage.get_or_create_project_settings(project_id).unwrap();
        let strategy: Value = serde_json::from_str(&settings.strategy_json).unwrap();
        let config: Value = serde_json::from_str(&settings.config_json).unwrap();
        assert_eq!(config["exportFormat"], "epub");
        assert_eq!(
            strategy["summaryTemplateDocument"]["summaryPrompt"],
            "created summary prompt"
        );
        assert_eq!(
            strategy["templateDocument"]["systemPrompt"],
            "created rewrite prompt"
        );

        let repeated = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/project-wizard/create")
                    .header("content-type", "application/json")
                    .body(Body::from(payload.to_string()))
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
        // Keep the automatic worker in retry backoff until this test cancels
        // it. An immediate success can release the lock before the assertion.
        let same_request = serde_json::json!({
            "snapshotJson": "{}",
            "idempotencyKey": "parallel-run",
            "tasks": [{"key": "one", "output": "ok", "failAttempts": 1, "retryAfterSeconds": 3600}]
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
        let run_id: EntityId =
            serde_json::from_value(left_json["run"]["id"].clone()).expect("run id");
        assert_eq!(
            storage.get_pipeline_run(run_id).expect("active run").status,
            "running"
        );

        let other = serde_json::json!({
            "snapshotJson": "{}",
            "idempotencyKey": "parallel-other",
            "tasks": [{"key": "two", "output": "ok"}]
        });
        let rejected = app
            .clone()
            .oneshot(make_request(other))
            .await
            .expect("locked response");
        assert_eq!(rejected.status(), StatusCode::CONFLICT);
        let cancelled = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/runs/{run_id}/cancel"))
                    .body(Body::empty())
                    .expect("cancel request"),
            )
            .await
            .expect("cancel response");
        assert_eq!(cancelled.status(), StatusCode::OK);
        assert_eq!(
            storage
                .get_pipeline_run(run_id)
                .expect("cancelled run")
                .status,
            "cancelled"
        );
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
            2
        );
        let revisions = history_json["revisions"].as_array().expect("revisions");
        assert!(revisions.iter().any(|revision| {
            revision["summaryStatus"] == "succeeded"
                && revision["identificationStatus"] == "processing"
        }));
        assert!(
            revisions
                .iter()
                .any(|revision| revision["status"] == "succeeded")
        );

        let current = app
            .clone()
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

        let phased_request = serde_json::json!({
            "sourceId": source.id,
            "sourceRevision": 1,
            "splitRevision": 1,
            "snapshotJson": "{\"mode\":\"semi_automatic\"}",
            "idempotencyKey": "summary-http-phased-run",
            "options": {"maxChunkChars": 10000, "overlapChars": 10, "maxContextChars": 12000, "maxOutputChars": 10000}
        });
        let phased_started = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/projects/{}/summary-runs", project.id))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&phased_request).expect("phased request"),
                    ))
                    .expect("phased start request"),
            )
            .await
            .expect("phased start response");
        assert_eq!(phased_started.status(), StatusCode::CREATED);
        let body = to_bytes(phased_started.into_body(), usize::MAX)
            .await
            .expect("phased start body");
        let phased_json: serde_json::Value =
            serde_json::from_slice(&body).expect("phased start JSON");
        let phased_run_id = phased_json["run"]["id"].as_str().expect("phased run id");
        let summary_phase = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/summary-runs/{phased_run_id}/process"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"stage":"summary"}"#))
                    .expect("summary phase request"),
            )
            .await
            .expect("summary phase response");
        assert_eq!(summary_phase.status(), StatusCode::OK);
        let body = to_bytes(summary_phase.into_body(), usize::MAX)
            .await
            .expect("summary phase body");
        let summary_phase_json: serde_json::Value =
            serde_json::from_slice(&body).expect("summary phase JSON");
        assert!(
            summary_phase_json["chapters"]
                .as_array()
                .expect("summary chapters")
                .iter()
                .all(|chapter| {
                    chapter["summaryStatus"] == "succeeded"
                        && chapter["identificationStatus"] == "queued"
                })
        );
        let identification_phase = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/summary-runs/{phased_run_id}/process"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"stage":"identification"}"#))
                    .expect("identification phase request"),
            )
            .await
            .expect("identification phase response");
        assert_eq!(identification_phase.status(), StatusCode::OK);
        let body = to_bytes(identification_phase.into_body(), usize::MAX)
            .await
            .expect("identification phase body");
        let identification_phase_json: serde_json::Value =
            serde_json::from_slice(&body).expect("identification phase JSON");
        assert!(
            identification_phase_json["chapters"]
                .as_array()
                .expect("identification chapters")
                .iter()
                .all(|chapter| {
                    chapter["summaryStatus"] == "succeeded"
                        && chapter["identificationStatus"] == "succeeded"
                })
        );
    }

    #[tokio::test]
    async fn project_execution_recovery_route_clears_stale_operation_lock() {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let project = storage
            .create_project("execution-recovery-http")
            .expect("project");
        let app = router_with_storage(RuntimeService::new(HostKind::Web), Arc::clone(&storage));
        storage
            .acquire_project_operation_lock(
                project.id,
                "summary-chapter-regeneration",
                "single chapter regeneration is running: chapter-113",
                1,
            )
            .expect("stale lock");
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/projects/{}/execution/recover", project.id))
                    .body(Body::empty())
                    .expect("recovery request"),
            )
            .await
            .expect("recovery response");
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("recovery body");
        let payload: serde_json::Value = serde_json::from_slice(&body).expect("recovery JSON");
        assert_eq!(payload["recovered"], 1);
        assert!(
            storage
                .project_operation_lock(project.id)
                .expect("lock lookup")
                .is_none()
        );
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
    async fn project_name_update_persists_through_http_with_cas() {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let project = storage.create_project("旧项目名称").expect("project");
        let app = router_with_storage(RuntimeService::new(HostKind::Web), Arc::clone(&storage));
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/projects/{}", project.id))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&serde_json::json!({
                            "name": "新项目名称",
                            "expectedRevision": 1,
                        }))
                        .expect("rename JSON"),
                    ))
                    .expect("rename request"),
            )
            .await
            .expect("rename response");
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("rename body");
        let payload: serde_json::Value = serde_json::from_slice(&body).expect("rename payload");
        assert_eq!(payload["project"]["name"], "新项目名称");
        assert_eq!(payload["project"]["revision"], 2);
        assert_eq!(
            storage
                .get_project(project.id)
                .expect("stored project")
                .name,
            "新项目名称"
        );

        let stale = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/projects/{}", project.id))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&serde_json::json!({
                            "name": "再次修改",
                            "expectedRevision": 1,
                        }))
                        .expect("stale rename JSON"),
                    ))
                    .expect("stale rename request"),
            )
            .await
            .expect("stale rename response");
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

    #[tokio::test]
    async fn model_api_keeps_credentials_out_of_dtos_and_supports_connection_test() {
        use axum::{
            Router,
            body::Body,
            routing::{get, post},
        };
        use std::net::SocketAddr;

        let provider = Router::new()
            .route(
                "/v1/models",
                get(|headers: HeaderMap| async move {
                    assert_eq!(
                        headers
                            .get("authorization")
                            .and_then(|value| value.to_str().ok()),
                        Some("Bearer not-real")
                    );
                    Json(json!({"data":[{"id":"demo-model","owned_by":"test"}]}))
                }),
            )
            .route(
                "/v1/chat/completions",
                post(|body: Bytes| async move {
                    let payload: serde_json::Value =
                        serde_json::from_slice(&body).expect("completion JSON");
                    assert_eq!(payload["model"], "demo-model");
                    assert_eq!(payload["messages"][0]["content"], "ping");
                    Json(json!({"choices":[{"message":{"content":"pong"}}]}))
                }),
            );
        let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .expect("provider listener");
        let address = listener.local_addr().expect("provider address");
        let provider_task = tokio::spawn(async move {
            axum::serve(listener, provider)
                .await
                .expect("provider server");
        });

        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let secrets = Arc::new(PlatformSecretStore::default());
        let app = router_with_storage_and_secrets(
            RuntimeService::new(HostKind::Web),
            Arc::clone(&storage),
            Arc::clone(&secrets),
        );
        let preview_body = serde_json::json!({
            "provider": "openai-compatible",
            "modelId": "demo-model",
            "displayName": "Unsaved demo",
            "baseUrl": format!("http://{address}"),
            "apiKey": "not-real",
            "allowInsecureHttp": true
        });
        let preview_info = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/models/preview/info")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&preview_body).expect("preview info body"),
                    ))
                    .expect("preview info request"),
            )
            .await
            .expect("preview info response");
        assert_eq!(preview_info.status(), StatusCode::OK);
        let preview_info_json: serde_json::Value = serde_json::from_slice(
            &to_bytes(preview_info.into_body(), usize::MAX)
                .await
                .expect("preview info body"),
        )
        .expect("preview info json");
        assert_eq!(preview_info_json["models"][0]["id"], "demo-model");
        assert!(storage.list_models().expect("preview models").is_empty());

        let preview_test = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/models/preview/test")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&preview_body).expect("preview test body"),
                    ))
                    .expect("preview test request"),
            )
            .await
            .expect("preview test response");
        assert_eq!(preview_test.status(), StatusCode::OK);
        let preview_test_json: serde_json::Value = serde_json::from_slice(
            &to_bytes(preview_test.into_body(), usize::MAX)
                .await
                .expect("preview test body"),
        )
        .expect("preview test json");
        assert_eq!(preview_test_json["ok"], true);
        assert!(
            storage
                .list_models()
                .expect("preview test models")
                .is_empty()
        );

        let create_body = serde_json::json!({
            "provider": "openai-compatible",
            "modelId": "demo-model",
            "displayName": "Demo",
            "baseUrl": format!("http://{address}"),
            "apiKey": "not-real",
            "allowInsecureHttp": true
        });
        let created = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/models")
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&create_body).expect("body")))
                    .expect("create request"),
            )
            .await
            .expect("create response");
        assert_eq!(created.status(), StatusCode::CREATED);
        let created_json: serde_json::Value = serde_json::from_slice(
            &to_bytes(created.into_body(), usize::MAX)
                .await
                .expect("created body"),
        )
        .expect("created json");
        let model_id = created_json["model"]["id"]
            .as_str()
            .expect("model id")
            .to_owned();
        assert!(!created_json.to_string().contains("not-real"));
        assert!(
            created_json["model"]["apiKeyMasked"]
                .as_str()
                .is_some_and(|value| value.contains('•'))
        );
        assert_eq!(created_json["model"]["revision"], 1);

        let alternate_provider = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/models")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&serde_json::json!({
                            "provider": "second-openai-compatible",
                            "modelId": "demo-model",
                            "displayName": "Demo through second provider",
                            "baseUrl": format!("http://{address}"),
                            "apiKey": "not-real",
                            "allowInsecureHttp": true
                        }))
                        .expect("alternate provider body"),
                    ))
                    .expect("alternate provider request"),
            )
            .await
            .expect("alternate provider response");
        assert_eq!(alternate_provider.status(), StatusCode::CREATED);
        let alternate_provider_json: serde_json::Value = serde_json::from_slice(
            &to_bytes(alternate_provider.into_body(), usize::MAX)
                .await
                .expect("alternate provider body"),
        )
        .expect("alternate provider JSON");
        assert_ne!(
            alternate_provider_json["model"]["id"],
            created_json["model"]["id"]
        );
        assert_eq!(alternate_provider_json["model"]["modelId"], "demo-model");
        assert_eq!(
            alternate_provider_json["model"]["provider"],
            "second-openai-compatible"
        );

        let duplicate_name = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/models")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&serde_json::json!({
                            "provider": "third-openai-compatible",
                            "modelId": "another-model",
                            "displayName": "Demo",
                            "baseUrl": format!("http://{address}"),
                            "apiKey": "not-real",
                            "allowInsecureHttp": true
                        }))
                        .expect("duplicate name body"),
                    ))
                    .expect("duplicate name request"),
            )
            .await
            .expect("duplicate name response");
        assert_eq!(duplicate_name.status(), StatusCode::CONFLICT);

        let prefixed_reasoning_model = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/models")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&serde_json::json!({
                            "provider": "openai-codex-oauth",
                            "modelId": "openai-codex-oauth:gpt-5.6-sol",
                            "displayName": "Prefixed GPT",
                            "baseUrl": format!("http://{address}"),
                            "apiKey": "not-real",
                            "allowInsecureHttp": true,
                            "reasoning": "high"
                        }))
                        .expect("prefixed reasoning body"),
                    ))
                    .expect("prefixed reasoning request"),
            )
            .await
            .expect("prefixed reasoning response");
        assert_eq!(prefixed_reasoning_model.status(), StatusCode::CREATED);
        let prefixed_reasoning_json: serde_json::Value = serde_json::from_slice(
            &to_bytes(prefixed_reasoning_model.into_body(), usize::MAX)
                .await
                .expect("prefixed reasoning body"),
        )
        .expect("prefixed reasoning JSON");
        assert_eq!(prefixed_reasoning_json["model"]["reasoning"], "high");
        assert_eq!(
            prefixed_reasoning_json["model"]["capability"]["reasoningSupported"],
            true
        );

        let unsupported_reasoning_model = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/models")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&serde_json::json!({
                            "provider": "custom",
                            "modelId": "plain-model",
                            "displayName": "Plain model",
                            "baseUrl": format!("http://{address}"),
                            "apiKey": "not-real",
                            "allowInsecureHttp": true,
                            "reasoning": "high"
                        }))
                        .expect("unsupported reasoning body"),
                    ))
                    .expect("unsupported reasoning request"),
            )
            .await
            .expect("unsupported reasoning response");
        assert_eq!(
            unsupported_reasoning_model.status(),
            StatusCode::BAD_REQUEST
        );

        let tested = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/models/{model_id}/test"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"mode":"models"}"#))
                    .expect("test request"),
            )
            .await
            .expect("test response");
        assert_eq!(tested.status(), StatusCode::OK);
        let tested_json: serde_json::Value = serde_json::from_slice(
            &to_bytes(tested.into_body(), usize::MAX)
                .await
                .expect("test body"),
        )
        .expect("test json");
        assert_eq!(tested_json["ok"], true);
        assert_eq!(tested_json["kind"], "ok");

        let updated = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/models/{model_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&serde_json::json!({
                            "provider": "openai-compatible",
                            "modelId": "demo-model",
                            "displayName": "Demo updated",
                            "expectedRevision": 1,
                            "baseUrl": format!("http://{address}"),
                            "allowInsecureHttp": true
                        }))
                        .expect("update body"),
                    ))
                    .expect("update request"),
            )
            .await
            .expect("update response");
        assert_eq!(updated.status(), StatusCode::OK);
        let updated_json: serde_json::Value = serde_json::from_slice(
            &to_bytes(updated.into_body(), usize::MAX)
                .await
                .expect("update body"),
        )
        .expect("update json");
        assert_eq!(updated_json["model"]["revision"], 2);

        let defaulted = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/models/{model_id}/default"))
                    .body(Body::empty())
                    .expect("default request"),
            )
            .await
            .expect("default response");
        assert_eq!(defaulted.status(), StatusCode::OK);
        let defaulted_json: serde_json::Value = serde_json::from_slice(
            &to_bytes(defaulted.into_body(), usize::MAX)
                .await
                .expect("default body"),
        )
        .expect("default json");
        assert_eq!(defaulted_json["model"]["isDefault"], true);

        let conflict = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/models/{model_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&serde_json::json!({
                            "provider": "openai-compatible",
                            "modelId": "demo-model",
                            "displayName": "conflict",
                            "expectedRevision": 1
                        }))
                        .expect("conflict body"),
                    ))
                    .expect("conflict request"),
            )
            .await
            .expect("conflict response");
        assert_eq!(conflict.status(), StatusCode::CONFLICT);

        let deleted = app
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/models/{model_id}?expectedRevision=2"))
                    .body(Body::empty())
                    .expect("delete request"),
            )
            .await
            .expect("delete response");
        assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
        provider_task.abort();
    }
    fn compatibility_plan() -> RewritePlan {
        let mut plan = prompt_test_plan(&["cat_a", "cat_z"]);
        plan.target_delta = 1000;
        plan.total_target_delta = 1000;
        for (index, window) in plan.windows.iter_mut().enumerate() {
            window.target_delta = [100, 900][index];
            window.weight = [1, 3][index];
            window.start_byte = index * 12;
            window.end_byte = index * 12 + 12;
            window
                .fixed_facts
                .insert("时间".to_owned(), "上午".to_owned());
        }
        plan
    }
    async fn budget_test_post(
        app: &Router,
        path: &str,
        body: serde_json::Value,
    ) -> serde_json::Value {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(path)
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&body).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(status.is_success(), "{path}: {status} {body}");
        body
    }

    /// The e2957ec golden messages omit the chapter-wide identification list as of 1.0.0.
    /// Exercise the real HTTP provider transport, including allocation-mode
    /// selection and generation, rather than just comparing helper strings.
    #[tokio::test]
    async fn scene_limits_preserve_legacy_generation_rules_on_the_provider_wire() {
        use std::sync::Mutex;
        let requests = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
        let captured = Arc::clone(&requests);
        let provider = Router::new().route("/v1/chat/completions", post(move |Json(body): Json<serde_json::Value>| {
            let captured = Arc::clone(&captured);
            async move {
                let prompt = body["messages"].as_array().unwrap().iter()
                    .find(|message| message["role"] == "user").unwrap()["content"].as_str().unwrap();
                let content = if prompt.contains("只做规划的章节调用") {
                    json!({"groups":[
                        {"windowIds":["window-0"],"budgets":[{"windowId":"window-0","targetDelta":800}]},
                        {"windowIds":["window-1"],"budgets":[{"windowId":"window-1","targetDelta":200}]}
                    ]})
                } else {
                    let id = if prompt.contains("窗口 ID：window-0") { "window-0" } else { "window-1" };
                    json!({"replacements":[{"windowId":id,"replacement":"保留原文事实的中性改写内容"}]})
                };
                captured.lock().unwrap().push(body);
                Json(json!({"choices":[{"message":{"content":content.to_string()}}]}))
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let provider_task = tokio::spawn(async move {
            axum::serve(listener, provider).await.unwrap();
        });
        let directory = TempDir::new().unwrap();
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .unwrap(),
        );
        let fixture = storage
            .create_project("neutral compatibility fixture")
            .unwrap();
        let source = storage.create_source(fixture.id).unwrap();
        storage
            .append_source_revision(source.id, 0, "原文窗口原文窗口".as_bytes(), "UTF-8")
            .unwrap();
        storage
            .append_split_revision(
                source.id,
                1,
                "compatibility-split",
                "{}",
                br#"{"nodes":[]}"#,
                1,
                1,
            )
            .unwrap();
        let (template, revision) = storage
            .create_template_with_revision(
                "Compatibility rules",
                None,
                &serde_json::to_vec(&prompt_test_template()).unwrap(),
            )
            .unwrap();
        let app = router_with_storage(RuntimeService::new(HostKind::Web), Arc::clone(&storage));
        let model = budget_test_post(&app, "/api/models", json!({
            "provider":"openai-compatible", "modelId":"compatibility-model", "displayName":"Compatibility model",
            "baseUrl":format!("http://{address}"), "allowInsecureHttp":true, "apiKey":"not-real",
            "configJson":json!({"maxTokens":4096,"temperature":0.5}).to_string()
        })).await;
        let baseline: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("rewrite_legacy_prompt_fixture.json")).unwrap();
        for (minimum, maximum, mode, expected, source_name, allocation_calls) in [
            (
                0,
                0,
                renovel_domain::RewriteAllocationMode::Model,
                [800, 200],
                "model",
                1,
            ),
            (
                150,
                700,
                renovel_domain::RewriteAllocationMode::Model,
                [700, 200],
                "model",
                1,
            ),
            (
                150,
                0,
                renovel_domain::RewriteAllocationMode::Model,
                [800, 200],
                "model",
                1,
            ),
            (
                0,
                0,
                renovel_domain::RewriteAllocationMode::Proportional,
                [251, 749],
                "proportional",
                0,
            ),
            (
                700,
                0,
                renovel_domain::RewriteAllocationMode::Proportional,
                [700, 749],
                "proportional",
                0,
            ),
        ] {
            requests.lock().unwrap().clear();
            let mut draft = runtime_core::ProjectWizardService::default_draft(uuid::Uuid::new_v4());
            draft.project_name = format!("Compatibility {minimum}/{maximum}/{}", mode.as_str());
            draft.step = 6;
            draft.source_id = Some(source.id);
            draft.source_revision = Some(1);
            draft.split_revision = Some(1);
            draft.model_id = Some(serde_json::from_value(model["model"]["id"].clone()).unwrap());
            draft.template_id = Some(template.id);
            draft.template_revision = Some(revision.revision);
            draft.target_characters = 1000;
            draft.min_scene_expansion_characters = minimum;
            draft.max_scene_expansion_characters = maximum;
            draft.rewrite_allocation_mode = mode;
            let created = budget_test_post(
                &app,
                "/api/project-wizard/create",
                serde_json::to_value(draft).unwrap(),
            )
            .await;
            let project_id = &created["project"]["id"];
            let chapters = json!([{"chapterId":"chapter-4", "text":"原文窗口原文窗口", "protectedRanges":[], "precedingContext":"", "followingContext":"",
                "title":"第四章", "summary":{"plot":"人物在上午讨论安排"},
                "rewriteReason":{"scenes":[{"categoryId":"cat_a","evidence":"已审核证据"},{"categoryId":"cat_z","evidence":"已审核证据"},{"categoryId":"unused","evidence":"C_IDENTIFICATION_ONLY"}]}}]);
            let allocation = budget_test_post(&app, "/api/rewrite/allocate", json!({
                "projectId":project_id,"sourceId":source.id,"sourceRevision":1,"splitRevision":1,
                "plan":compatibility_plan(),"chapters":chapters
            })).await;
            assert_eq!(allocation["budget"]["source"], source_name);
            assert_eq!(allocation["budget"]["allocationMode"], mode.as_str());
            assert_eq!(requests.lock().unwrap().len(), allocation_calls);
            if allocation_calls > 0 {
                assert!(
                    requests.lock().unwrap()[0]
                        .to_string()
                        .contains("C_IDENTIFICATION_ONLY")
                );
            }
            for (index, target) in expected.iter().enumerate() {
                let mut plan = allocation["plan"].clone();
                plan["windows"] = json!([plan["windows"][index].clone()]);
                plan["targetDelta"] = json!(target);
                plan["totalTargetDelta"] = json!(target);
                budget_test_post(&app, "/api/rewrite/generate", json!({
                    "projectId":project_id,"sourceId":source.id,"sourceRevision":1,"splitRevision":1,
                    "plan":plan,"chapters":chapters
                })).await;
                let old_target = [100, 900][index];
                let expected_user = baseline[index]["user"]
                    .as_str()
                    .unwrap()
                    .replace(
                        &format!("必须至少达到 {old_target} 个"),
                        &format!("必须至少达到 {target} 个"),
                    )
                    .replace(
                        &format!("建议净增字符：{old_target}"),
                        &format!("建议净增字符：{target}"),
                    );
                let captured = requests.lock().unwrap();
                let request = captured.last().unwrap();
                assert!(!request.to_string().contains("C_IDENTIFICATION_ONLY"));
                assert!(!request.to_string().contains("UNUSED"));
                assert_eq!(
                    request["messages"],
                    json!([
                        {"role":"system","content":baseline[index]["system"]},
                        {"role":"user","content":expected_user}
                    ]),
                    "only numeric budgets may change; all project rules and context must remain identical"
                );
                assert_eq!(request["model"], "compatibility-model");
                assert_eq!(request["max_tokens"], 4096);
                assert_eq!(request["temperature"], 0.5);
            }
        }
        provider_task.abort();
    }
}
