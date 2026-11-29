use super::*;

pub(super) fn start(state: &AppState) {
    let (Some(wizard), Ok(runtime)) = (
        state.service.wizard(),
        tokio::runtime::Handle::try_current(),
    ) else {
        return;
    };
    let storage = Arc::downgrade(wizard.storage());
    let wake = Arc::clone(&state.project_cleanup_wake);
    runtime.spawn(async move {
        loop {
            let Some(active_storage) = storage.upgrade() else {
                return;
            };
            let result = tokio::task::spawn_blocking(move || {
                active_storage.collect_pending_project_blobs(32)
            })
            .await;
            match result {
                Ok(Ok(32)) => {
                    tokio::task::yield_now().await;
                    continue;
                }
                Ok(Ok(_)) => {}
                Ok(Err(error)) => eprintln!("Project file cleanup: {error}"),
                Err(error) => eprintln!("Project file cleanup worker: {error}"),
            }
            tokio::select! {
                _ = wake.notified() => {},
                _ = tokio::time::sleep(Duration::from_secs(30)) => {},
            }
        }
    });
}
