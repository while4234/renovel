//! Authenticated Web observation is independent of a browser's task scheduler.
//! A phone can therefore observe work started by another browser without
//! downloading chapter bodies, prompts or generated replacements on each tick.
use super::*;
use std::time::{Duration, Instant};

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

const WEB_EXECUTION_LEASE: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(super) struct ExecutionLeases(Mutex<HashMap<EntityId, ExecutionLease>>);

struct ExecutionLease {
    owner: String,
    expires_at: Instant,
}

impl ExecutionLeases {
    pub(super) fn is_active(&self, project_id: EntityId) -> bool {
        let Ok(mut leases) = self.0.lock() else {
            return false;
        };
        let now = Instant::now();
        leases.retain(|_, lease| lease.expires_at > now);
        leases.contains_key(&project_id)
    }

    fn update(&self, project_id: EntityId, owner: &str, action: &str) -> bool {
        let Ok(mut leases) = self.0.lock() else {
            return false;
        };
        let now = Instant::now();
        leases.retain(|_, lease| lease.expires_at > now);
        match action {
            "release" => {
                if leases
                    .get(&project_id)
                    .is_some_and(|lease| lease.owner == owner)
                {
                    leases.remove(&project_id);
                }
                true
            }
            "heartbeat" => {
                let Some(lease) = leases.get_mut(&project_id) else {
                    return false;
                };
                if lease.owner != owner {
                    return false;
                }
                lease.expires_at = now + WEB_EXECUTION_LEASE;
                true
            }
            _ => match leases.entry(project_id) {
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert(ExecutionLease {
                        owner: owner.to_owned(),
                        expires_at: now + WEB_EXECUTION_LEASE,
                    });
                    true
                }
                std::collections::hash_map::Entry::Occupied(mut entry) => {
                    if entry.get().owner != owner {
                        return false;
                    }
                    entry.get_mut().expires_at = now + WEB_EXECUTION_LEASE;
                    true
                }
            },
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ExecutionLeaseRequest {
    owner_id: String,
    #[serde(default)]
    action: String,
}

pub async fn lease(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(request): Json<ExecutionLeaseRequest>,
) -> Response {
    let Some(leases) = state.web_execution else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "Web 执行租约不可用"})),
        )
            .into_response();
    };
    let owner = request.owner_id.trim();
    if owner.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "执行租约 ownerId 不能为空"})),
        )
            .into_response();
    }
    let action = match request.action.trim().to_ascii_lowercase().as_str() {
        "release" => "release",
        "heartbeat" => "heartbeat",
        _ => "acquire",
    };
    let acquired = leases.update(project_id, owner, action);
    (
        StatusCode::OK,
        Json(json!({
            "acquired": acquired,
            "leaseMs": WEB_EXECUTION_LEASE.as_millis(),
        })),
    )
        .into_response()
}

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
    pub(super) fn tasks(&self, project_id: EntityId) -> Vec<serde_json::Value> {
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetryRequest {
    chapter_ids: Option<Vec<String>>,
}

pub async fn retry(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(request): Json<RetryRequest>,
) -> Response {
    match tokio::task::spawn_blocking(move || {
        let wizard = state.service.wizard().ok_or_else(|| {
            renovel_storage::StorageError::Io(std::io::Error::other("task storage unavailable"))
        })?;
        wizard
            .storage()
            .reset_failed_rewrite_activity(project_id, request.chapter_ids.as_deref())
    })
    .await
    {
        Ok(Ok(chapters)) => (StatusCode::OK, Json(json!({"chapterIds": chapters}))).into_response(),
        Ok(Err(error)) => storage_error_response(error).into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": "重试状态重置失败"})),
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
    let processing_mode = state
        .service
        .settings()
        .and_then(|settings| settings.get(project_id).ok())
        .and_then(|settings| {
            serde_json::from_str::<serde_json::Value>(&settings.strategy_json).ok()
        })
        .and_then(|strategy| {
            strategy
                .get("processingMode")
                .or_else(|| strategy.get("processing_mode"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| snapshot.mode.clone());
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
    let scene_order: HashMap<_, _> = checkpoints
        .iter()
        .filter(|row| row.kind == "allocation")
        .map(|row| (row.chapter_id.as_str(), row.window_ids.as_slice()))
        .collect();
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
        if task["kind"] == "scene" {
            if let Some(windows) = task["chapterId"]
                .as_str()
                .and_then(|id| scene_order.get(id))
            {
                task["sceneIndex"] = json!(
                    windows
                        .iter()
                        .position(|id| Some(id.as_str()) == task["windowId"].as_str())
                );
                task["sceneCount"] = json!(windows.len());
            }
        }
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
        let running = tasks.iter().any(|task| {
            task["status"] == "running"
                && task["chapterId"] == checkpoint.chapter_id
                && task["kind"] == checkpoint.kind
                && (checkpoint.kind == "allocation" || task["windowId"] == checkpoint.window_id)
        });
        let windows = scene_order.get(checkpoint.chapter_id.as_str());
        let current_scene = checkpoint.kind != "scene"
            || windows.is_none_or(|windows| {
                windows.is_empty() || windows.contains(&checkpoint.window_id)
            });
        if failure && !running && current_scene {
            tasks.push(json!({"chapterId": checkpoint.chapter_id, "chapterTitle": titles.get(checkpoint.chapter_id.as_str()),
                "stage": 4, "windowId": checkpoint.window_id, "kind": checkpoint.kind,
                "sceneIndex": windows.and_then(|windows| windows.iter().position(|id| id == &checkpoint.window_id)),
                "sceneCount": windows.map(|windows| windows.len()),
                "status": if failure { "error" } else { checkpoint.status.as_str() },
                "retryCount": checkpoint.retry_count, "message": checkpoint.error.as_ref().and_then(|e| e.get("message")),
                "updatedAt": checkpoint.updated_at}));
        }
    }
    let chapters = index.iter().map(|chapter| {
        let summary = summary_by_id.get(chapter.id.as_str());
        let windows = scene_order.get(chapter.id.as_str());
        let scene_rows: Vec<_> = checkpoints.iter().filter(|row| row.chapter_id == chapter.id && row.kind == "scene"
            && windows.is_none_or(|windows| windows.is_empty() || windows.contains(&row.window_id))).collect();
        let scene_tasks: Vec<_> = tasks.iter().filter(|task| task["chapterId"] == chapter.id && task["kind"] == "scene").collect();
        let succeeded = scene_rows.iter().filter(|row| matches!(row.status.as_str(), "succeeded" | "completed" | "published" | "valid" | "reused")).count();
        let running = scene_tasks.iter().filter(|task| task["status"] == "running").count();
        let failed = scene_tasks.iter().filter(|task| task["status"] == "error").count();
        let total = windows.map(|windows| windows.len()).unwrap_or(scene_rows.len()).max(succeeded + running + failed);
        json!({"id": chapter.id,
            "summaryStatus": summary.map(|task| task.summary_status.as_str()).unwrap_or("pending"),
            "identificationStatus": summary.map(|task| task.identification_status.as_str()).unwrap_or("pending"),
            "rewriteStatus": if published.contains(chapter.id.as_str()) { "completed" } else { "pending" },
            "rewriteScenes": {"total": total, "succeeded": succeeded, "running": running, "failed": failed,
                "pending": total.saturating_sub(succeeded + running + failed)}})
    }).collect::<Vec<_>>();
    Ok(json!({"projectId": project_id, "runStatus": run_status,
        "processingMode": processing_mode,
        "sourceId": snapshot.source_id, "sourceRevision": snapshot.source_revision, "splitRevision": snapshot.split_revision,
        "chapters": chapters, "tasks": tasks}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn execution_lease_allows_one_web_owner_and_fences_other_tabs() {
        let leases = ExecutionLeases::default();
        let project_id = EntityId::new_v4();

        assert!(leases.update(project_id, "tab-a", "acquire"));
        assert!(!leases.update(project_id, "tab-b", "acquire"));
        assert!(!leases.update(project_id, "tab-b", "heartbeat"));
        assert!(leases.update(project_id, "tab-a", "heartbeat"));
        assert!(leases.update(project_id, "tab-b", "release"));
        assert!(leases.update(project_id, "tab-a", "release"));
        assert!(leases.update(project_id, "tab-b", "acquire"));
    }
}
