//! Authenticated Web observation is independent of a browser's task scheduler.
//! A phone can therefore observe work started by another browser without
//! downloading chapter bodies, prompts or generated replacements on each tick.
use super::*;

fn failed(status: &str) -> bool {
    matches!(
        status,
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
    )
}

#[derive(Default)]
pub(super) struct ActiveRequests(Mutex<HashMap<EntityId, (EntityId, Vec<serde_json::Value>)>>);

impl ActiveRequests {
    pub(super) fn begin(
        self: &Arc<Self>,
        project_id: EntityId,
        plan: &RewritePlan,
        kind: &str,
    ) -> ActivityGuard {
        let id = uuid::Uuid::new_v4();
        let rows = plan
            .windows
            .iter()
            .map(|window| {
                json!({"chapterId": window.chapter_id, "windowId": window.window_id,
            "stage": 4, "status": "running", "kind": kind})
            })
            .collect();
        if let Ok(mut requests) = self.0.lock() {
            requests.insert(id, (project_id, rows));
        }
        ActivityGuard {
            requests: Arc::clone(self),
            id,
        }
    }
    fn tasks(&self, project_id: EntityId) -> Vec<serde_json::Value> {
        self.0
            .lock()
            .map(|requests| {
                requests
                    .values()
                    .filter(|(project, _)| *project == project_id)
                    .flat_map(|(_, tasks)| tasks.clone())
                    .collect()
            })
            .unwrap_or_default()
    }
}

pub(super) struct ActivityGuard {
    requests: Arc<ActiveRequests>,
    id: EntityId,
}
impl Drop for ActivityGuard {
    fn drop(&mut self) {
        if let Ok(mut requests) = self.requests.0.lock() {
            requests.remove(&self.id);
        }
    }
}

pub async fn get(State(state): State<AppState>, Path(project_id): Path<EntityId>) -> Response {
    match tokio::task::spawn_blocking(move || read(&state, project_id)).await {
        Ok(Ok(value)) => (StatusCode::OK, Json(value)).into_response(),
        Ok(Err(error)) => storage_error_response(error).into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": "任务状态读取失败"})),
        )
            .into_response(),
    }
}

pub(super) fn read(
    state: &AppState,
    project_id: EntityId,
) -> Result<serde_json::Value, renovel_storage::StorageError> {
    let Some(wizard) = state.service.wizard() else {
        return Ok(json!({"chapters": [], "tasks": []}));
    };
    let storage = wizard.storage();
    let snapshot = storage.get_project_snapshot(project_id)?;
    let split = storage.get_split_revision(snapshot.source_id, snapshot.split_revision)?;
    let index = storage.split_chapter_index(&split.node_blob_hash)?;
    let runs = storage.list_summary_runs(project_id)?;
    let run = runs.iter().rev().find(|run| {
        run.source_id == snapshot.source_id
            && run.source_revision == snapshot.source_revision
            && run.split_revision == snapshot.split_revision
    });
    let summaries = match run {
        Some(run) => storage.list_summary_chapters(run.id)?,
        None => Vec::new(),
    };
    let summary_by_id = summaries
        .iter()
        .map(|task| (task.chapter_id.as_str(), task))
        .collect::<HashMap<_, _>>();
    let rewrites =
        storage.list_current_rewrite_revisions(snapshot.source_id, snapshot.source_revision)?;
    let published = rewrites
        .iter()
        .filter(|item| item.split_revision == snapshot.split_revision)
        .map(|item| item.chapter_id.as_str())
        .collect::<HashSet<_>>();
    let checkpoints = storage.rewrite_activity(
        project_id,
        snapshot.source_id,
        snapshot.source_revision,
        snapshot.split_revision,
    )?;
    let titles = index
        .iter()
        .map(|chapter| {
            (
                chapter.id.as_str(),
                chapter.title.as_deref().unwrap_or(&chapter.id),
            )
        })
        .collect::<HashMap<_, _>>();
    let run_status = run.map(|run| run.status.as_str()).unwrap_or("pending");
    let run_active = matches!(run_status, "running" | "queued" | "stopping");
    let mut tasks = state
        .web_activity
        .as_ref()
        .map(|activity| activity.tasks(project_id))
        .unwrap_or_default();
    for task in &mut tasks {
        let title = task["chapterId"]
            .as_str()
            .and_then(|id| titles.get(id))
            .copied()
            .unwrap_or_default()
            .to_owned();
        task["chapterTitle"] = json!(title);
    }
    for chapter in &summaries {
        for (stage, status) in [
            (2, &chapter.summary_status),
            (3, &chapter.identification_status),
        ] {
            let failure = failed(status) || (stage == 3 && status == "succeeded_with_review");
            if failure || (run_active && status == "running") {
                tasks.push(json!({"chapterId": chapter.chapter_id, "chapterTitle": titles.get(chapter.chapter_id.as_str()),
                    "stage": stage, "status": if failure { "error" } else { "running" },
                    "message": if failure { chapter.error_message.as_deref() } else { None }, "updatedAt": chapter.updated_at}));
            }
        }
    }
    for checkpoint in &checkpoints {
        // A successful publication supersedes failed scene attempts from its
        // prior generation. Replacing those attempts is not required to read it.
        if published.contains(checkpoint.chapter_id.as_str()) {
            continue;
        }
        let failure = failed(&checkpoint.status);
        if failure {
            tasks.push(json!({"chapterId": checkpoint.chapter_id, "chapterTitle": titles.get(checkpoint.chapter_id.as_str()),
                "stage": 4, "windowId": checkpoint.window_id, "kind": checkpoint.kind,
                "status": if failure { "error" } else { checkpoint.status.as_str() },
                "retryCount": checkpoint.retry_count, "message": checkpoint.error.as_ref().and_then(|e| e.get("message")),
                "updatedAt": checkpoint.updated_at}));
        }
    }
    let chapters = index.iter().map(|chapter| {
        let summary = summary_by_id.get(chapter.id.as_str());
        json!({"id": chapter.id,
            "summaryStatus": summary.map(|task| task.summary_status.as_str()).unwrap_or("pending"),
            "identificationStatus": summary.map(|task| task.identification_status.as_str()).unwrap_or("pending"),
            "rewriteStatus": if published.contains(chapter.id.as_str()) { "completed" } else { "pending" }})
    }).collect::<Vec<_>>();
    Ok(json!({"projectId": project_id, "runStatus": run_status,
        "sourceId": snapshot.source_id, "sourceRevision": snapshot.source_revision, "splitRevision": snapshot.split_revision,
        "chapters": chapters, "tasks": tasks}))
}
