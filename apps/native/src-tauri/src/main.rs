use renovel_domain::EntityId;
use renovel_text::EncodingKind;
use runtime_contracts::{HealthResponse, HostKind, RuntimePort, RuntimeResponse};
use runtime_core::{
    InputFilePort, InputFileRequest, InputOrigin, OwnedBytesInputFilePort, RuntimeService,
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

fn main() {
    let state = AppState {
        service: RuntimeService::new(HostKind::Native),
    };

    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![health, runtime, ingest_source])
        .run(tauri::generate_context!())
        .expect("error while running Renovel");
}
