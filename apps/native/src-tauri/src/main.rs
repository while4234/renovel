use renovel_domain::{EntityId, ProjectSettings};
use renovel_text::EncodingKind;
use renovel_text::split::{SplitOptions, SplitPreview};
use runtime_contracts::{HealthResponse, HostKind, RuntimePort, RuntimeResponse};
use runtime_core::{
    ExportPreview, ExportRequest, ExportResult, InputFilePort, InputFileRequest, InputOrigin,
    OwnedBytesInputFilePort, ProjectSettingsPayload, RuntimeService, SettingsImpactPreview,
};
use tauri::State;
use tokio_util::sync::CancellationToken;

struct AppState {
    service: RuntimeService,
}

#[tauri::command]
fn health(state: State<'_, AppState>) -> HealthResponse {
    state.service.health()
}

#[tauri::command]
fn runtime(state: State<'_, AppState>) -> RuntimeResponse {
    state.service.runtime()
}

#[tauri::command]
fn ingest_source(
    state: State<'_, AppState>,
    source_id: EntityId,
    expected_revision: i64,
    display_name: String,
    bytes: Vec<u8>,
    encoding: Option<EncodingKind>,
) -> Result<runtime_core::IngestedSource, String> {
    let service = state
        .service
        .source_ingestion()
        .ok_or_else(|| "source ingestion storage is not configured".to_owned())?;
    let input = OwnedBytesInputFilePort
        .acquire(InputFileRequest {
            display_name,
            bytes,
            origin: InputOrigin::NativeFilePicker,
        })
        .map_err(|error| error.to_string())?;
    service
        .ingest(
            source_id,
            expected_revision,
            input,
            encoding,
            &CancellationToken::new(),
        )
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn preview_split(
    state: State<'_, AppState>,
    source_id: EntityId,
    source_revision: i64,
    options: SplitOptions,
) -> Result<SplitPreview, String> {
    let service = state
        .service
        .splitter()
        .ok_or_else(|| "split storage is not configured".to_owned())?;
    service
        .preview(
            source_id,
            source_revision,
            options,
            &CancellationToken::new(),
        )
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn confirm_split(
    state: State<'_, AppState>,
    source_id: EntityId,
    source_revision: i64,
    options: SplitOptions,
    preview: SplitPreview,
) -> Result<runtime_core::SavedSplit, String> {
    let service = state
        .service
        .splitter()
        .ok_or_else(|| "split storage is not configured".to_owned())?;
    service
        .save_confirmed(
            source_id,
            source_revision,
            &options,
            preview,
            &CancellationToken::new(),
        )
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn get_project_settings(
    state: State<'_, AppState>,
    project_id: EntityId,
) -> Result<ProjectSettings, String> {
    state
        .service
        .settings()
        .ok_or_else(|| "project settings storage is not configured".to_owned())?
        .get(project_id)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn preview_project_settings(
    state: State<'_, AppState>,
    project_id: EntityId,
    payload: ProjectSettingsPayload,
) -> Result<SettingsImpactPreview, String> {
    state
        .service
        .settings()
        .ok_or_else(|| "project settings storage is not configured".to_owned())?
        .preview(project_id, &payload)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn save_project_settings(
    state: State<'_, AppState>,
    project_id: EntityId,
    payload: ProjectSettingsPayload,
) -> Result<ProjectSettings, String> {
    state
        .service
        .settings()
        .ok_or_else(|| "project settings storage is not configured".to_owned())?
        .save(project_id, &payload)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn preview_export(
    state: State<'_, AppState>,
    request: ExportRequest,
) -> Result<ExportPreview, String> {
    state
        .service
        .export()
        .ok_or_else(|| "export storage is not configured".to_owned())?
        .preview(&request)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn create_export(
    state: State<'_, AppState>,
    request: ExportRequest,
) -> Result<ExportResult, String> {
    state
        .service
        .export()
        .ok_or_else(|| "export storage is not configured".to_owned())?
        .export(&request)
        .map_err(|error| error.to_string())
}

fn main() {
    let state = AppState {
        service: RuntimeService::new(HostKind::Native),
    };

    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            health,
            runtime,
            ingest_source,
            preview_split,
            confirm_split,
            get_project_settings,
            preview_project_settings,
            save_project_settings,
            preview_export,
            create_export
        ])
        .run(tauri::generate_context!())
        .expect("error while running Renovel");
}
