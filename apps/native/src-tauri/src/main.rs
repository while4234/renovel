use runtime_contracts::{HealthResponse, HostKind, RuntimePort, RuntimeResponse};
use runtime_core::RuntimeService;
use tauri::State;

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

fn main() {
    let state = AppState {
        service: RuntimeService::new(HostKind::Native),
    };

    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![health, runtime])
        .run(tauri::generate_context!())
        .expect("error while running Renovel");
}
