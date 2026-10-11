//! Persistent batch orchestration shared by the Web and native hosts.
//!
//! The scheduler itself lives in [`renovel_storage::Storage`]. This module is
//! the small application boundary that turns neutral mock tasks into durable
//! jobs and provides a deterministic worker used by tests and local previews.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use renovel_domain::{EntityId, PipelineJobSpec, PipelineRun};
use renovel_storage::{Storage, StorageError};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PipelineError {
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error("invalid mock task: {0}")]
    InvalidTask(String),
    #[error("mock task payload is invalid: {0}")]
    InvalidPayload(String),
}

/// A neutral provider-free task fixture. It deliberately models failure,
/// delay, and retry-after behavior without making a network request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MockTask {
    pub key: String,
    #[serde(default = "default_stage")]
    pub stage: String,
    #[serde(default)]
    pub provider_scope: Option<String>,
    pub output: String,
    #[serde(default)]
    pub fail_attempts: i64,
    #[serde(default)]
    pub delay_ms: u64,
    #[serde(default = "default_retry_after")]
    pub retry_after_seconds: i64,
}

fn default_stage() -> String {
    "mock".to_owned()
}

fn default_retry_after() -> i64 {
    1
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineRunRequest {
    #[serde(default)]
    pub project_snapshot_id: Option<EntityId>,
    pub snapshot_json: String,
    pub idempotency_key: String,
    pub tasks: Vec<MockTask>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineRunSummary {
    pub run: PipelineRun,
    pub succeeded: usize,
    pub failed: usize,
    pub claimed: usize,
}

#[derive(Clone)]
pub struct PipelineService {
    storage: Arc<Storage>,
    workers: Arc<Mutex<HashMap<EntityId, Arc<AtomicBool>>>>,
}

impl PipelineService {
    pub fn new(storage: Arc<Storage>) -> Self {
        Self {
            storage,
            workers: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn storage(&self) -> &Arc<Storage> {
        &self.storage
    }

    pub fn start_mock_run(
        &self,
        project_id: EntityId,
        request: PipelineRunRequest,
    ) -> Result<PipelineRun, PipelineError> {
        let mut specs = Vec::with_capacity(request.tasks.len());
        for (position, task) in request.tasks.into_iter().enumerate() {
            if task.key.trim().is_empty() || task.stage.trim().is_empty() {
                return Err(PipelineError::InvalidTask(
                    "key and stage are required".to_owned(),
                ));
            }
            if task.fail_attempts < 0 || task.retry_after_seconds < 0 {
                return Err(PipelineError::InvalidTask(
                    "failure and retry values cannot be negative".to_owned(),
                ));
            }
            let payload = serde_json::json!({
                "output": task.output,
                "failAttempts": task.fail_attempts,
                "delayMs": task.delay_ms,
                "retryAfterSeconds": task.retry_after_seconds,
            });
            specs.push(PipelineJobSpec {
                stage: task.stage,
                input_hash: format!("mock-input-{}", task.key),
                provider_scope: task.provider_scope,
                payload_json: payload.to_string(),
                idempotency_key: format!("mock-job-{}", task.key),
                position: position as i64,
            });
        }
        if let Some(snapshot_id) = request.project_snapshot_id {
            let snapshot = self.storage.get_project_snapshot(project_id)?;
            if snapshot.id != snapshot_id {
                return Err(PipelineError::Storage(StorageError::InvalidPipelineConfig(
                    "project snapshot id does not belong to this project".to_owned(),
                )));
            }
            Ok(self.storage.start_pipeline_run_for_snapshot(
                &snapshot,
                &request.idempotency_key,
                &specs,
            )?)
        } else {
            Ok(self.storage.start_pipeline_run(
                project_id,
                &request.snapshot_json,
                &request.idempotency_key,
                &specs,
            )?)
        }
    }

    /// Start a run and immediately attach one durable worker to it. The
    /// worker is detached from the request thread but owns the same storage
    /// state machine, so a process restart can recover and resume it safely.
    pub fn start_mock_run_and_spawn_worker(
        &self,
        project_id: EntityId,
        request: PipelineRunRequest,
    ) -> Result<PipelineRun, PipelineError> {
        let run = self.start_mock_run(project_id, request)?;
        self.spawn_mock_worker(run.id);
        Ok(run)
    }

    fn spawn_mock_worker(&self, run_id: EntityId) {
        let flag = {
            let mut workers = self.workers.lock().expect("pipeline worker registry");
            if workers
                .get(&run_id)
                .is_some_and(|flag| !flag.load(Ordering::SeqCst))
            {
                return;
            }
            let flag = Arc::new(AtomicBool::new(false));
            workers.insert(run_id, Arc::clone(&flag));
            flag
        };
        let service = self.clone();
        let worker_flag = Arc::clone(&flag);
        let _ = thread::Builder::new()
            .name(format!("pipeline-{run_id}"))
            .spawn(move || {
                let concurrency = service
                    .storage
                    .get_pipeline_run(run_id)
                    .ok()
                    .and_then(|run| {
                        serde_json::from_str::<serde_json::Value>(&run.snapshot_json).ok()
                    })
                    .and_then(|snapshot| {
                        snapshot.get("concurrency").and_then(|value| value.as_u64())
                    })
                    .unwrap_or(1)
                    .clamp(1, 64);
                thread::scope(|scope| {
                    for index in 0..concurrency {
                        let service = &service;
                        let worker_flag = &worker_flag;
                        scope.spawn(move || {
                            let _ = service.run_mock_worker_cancellable(
                                run_id,
                                &format!("mock-worker-{index}"),
                                worker_flag,
                            );
                        });
                    }
                });
                let mut workers = service.workers.lock().expect("pipeline worker registry");
                if workers
                    .get(&run_id)
                    .is_some_and(|flag| Arc::ptr_eq(flag, &worker_flag))
                {
                    workers.remove(&run_id);
                }
            });
    }

    /// Process ready mock jobs until the durable queue has no immediately
    /// claimable work. Each loop rechecks the run state and lease fence before
    /// publishing, making a stop request safe even when a task was delayed.
    pub fn run_mock_worker(
        &self,
        run_id: EntityId,
        worker_id: &str,
    ) -> Result<PipelineRunSummary, PipelineError> {
        let flag = Arc::new(AtomicBool::new(false));
        self.run_mock_worker_cancellable(run_id, worker_id, &flag)
    }

    fn run_mock_worker_cancellable(
        &self,
        run_id: EntityId,
        worker_id: &str,
        stop_flag: &AtomicBool,
    ) -> Result<PipelineRunSummary, PipelineError> {
        let mut claimed = 0;
        loop {
            let run = self.storage.get_pipeline_run(run_id)?;
            if stop_flag.load(Ordering::SeqCst)
                || run.stop_requested
                || !matches!(run.status.as_str(), "running")
            {
                break;
            }
            let Some(lease) = self.storage.claim_pipeline_job(run_id, worker_id, 30)? else {
                let jobs = self.storage.list_pipeline_jobs(run_id)?;
                let now = unix_now();
                let next_retry = jobs
                    .iter()
                    .filter(|job| job.status == "retry_wait")
                    .map(|job| job.next_run_at)
                    .min();
                if !jobs.iter().any(|job| {
                    matches!(
                        job.status.as_str(),
                        "queued" | "retry_wait" | "running" | "leased"
                    )
                }) {
                    break;
                }
                let delay = next_retry
                    .map(|retry| (retry - now).max(0) as u64)
                    .unwrap_or(1);
                if !sleep_cancellable(
                    stop_flag,
                    Duration::from_millis((delay * 1_000).clamp(50, 200)),
                ) {
                    break;
                }
                continue;
            };
            claimed += 1;
            let payload: MockPayload = serde_json::from_str(&lease.payload_json)
                .map_err(|error| PipelineError::InvalidPayload(error.to_string()))?;
            if !sleep_cancellable(
                stop_flag,
                Duration::from_millis(payload.delay_ms.min(5_000)),
            ) {
                let _ = self
                    .storage
                    .fail_pipeline_attempt(&lease, "worker_stopped", false, 0);
                break;
            }
            if payload.fail_attempts >= lease.attempt_no {
                match self.storage.fail_pipeline_attempt(
                    &lease,
                    "mock_retryable",
                    true,
                    payload.retry_after_seconds,
                ) {
                    Ok(_) | Err(StorageError::LeaseFenced | StorageError::LeaseExpired) => {}
                    Err(error) => return Err(error.into()),
                }
                continue;
            }
            let publication_key = format!("{}:{}", lease.job_id, lease.attempt_no);
            match self.storage.publish_pipeline_result(
                &lease,
                &publication_key,
                "ready",
                payload.output.as_bytes(),
            ) {
                Ok(_) | Err(StorageError::LeaseFenced | StorageError::LeaseExpired) => {}
                Err(error) => return Err(error.into()),
            }
        }
        let run = self.storage.reconcile_pipeline_run(run_id)?;
        let jobs = self.storage.list_pipeline_jobs(run_id)?;
        let succeeded = jobs.iter().filter(|job| job.status == "succeeded").count();
        let failed = jobs.iter().filter(|job| job.status == "failed").count();
        Ok(PipelineRunSummary {
            run,
            succeeded,
            failed,
            claimed,
        })
    }

    pub fn stop(&self, run_id: EntityId) -> Result<PipelineRun, PipelineError> {
        let run = self.storage.request_pipeline_stop(run_id)?;
        self.request_worker_stop(run_id);
        Ok(run)
    }

    pub fn cancel(&self, run_id: EntityId) -> Result<PipelineRun, PipelineError> {
        let run = self.storage.cancel_pipeline_run(run_id)?;
        self.request_worker_stop(run_id);
        Ok(run)
    }

    pub fn continue_run(&self, run_id: EntityId) -> Result<PipelineRun, PipelineError> {
        let run = self.storage.continue_pipeline_run(run_id)?;
        self.spawn_mock_worker(run.id);
        Ok(run)
    }

    pub fn recover_after_restart(&self) -> Result<usize, PipelineError> {
        let recovered = self.storage.recover_interrupted_runs()?;
        // A killed host can leave a second operation marker (for example a
        // rewrite publication guard) beside the pipeline marker.  The normal
        // pipeline recovery removes its own lock, but must fence every other
        // orphaned marker before trying to reacquire the project lock.  Doing
        // this between the two phases keeps restart recovery deterministic
        // even when the old process died mid-stage.
        self.storage.recover_interrupted_operations()?;
        for run in self.storage.list_pipeline_runs()? {
            if run.status == "interrupted" {
                let resumed = self.storage.continue_pipeline_run(run.id)?;
                self.spawn_mock_worker(resumed.id);
            }
        }
        Ok(recovered)
    }

    fn request_worker_stop(&self, run_id: EntityId) {
        if let Some(flag) = self
            .workers
            .lock()
            .expect("pipeline worker registry")
            .get(&run_id)
        {
            flag.store(true, Ordering::SeqCst);
        }
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after unix epoch")
        .as_secs() as i64
}

fn sleep_cancellable(flag: &AtomicBool, duration: Duration) -> bool {
    let mut remaining = duration;
    while !remaining.is_zero() {
        if flag.load(Ordering::SeqCst) {
            return false;
        }
        let step = remaining.min(Duration::from_millis(50));
        thread::sleep(step);
        remaining = remaining.saturating_sub(step);
    }
    !flag.load(Ordering::SeqCst)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MockPayload {
    output: String,
    #[serde(default)]
    fail_attempts: i64,
    #[serde(default)]
    delay_ms: u64,
    #[serde(default = "default_retry_after")]
    retry_after_seconds: i64,
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn mock_worker_publishes_idempotently() {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let project = storage.create_project("mock").expect("project");
        let service = PipelineService::new(storage);
        let run = service
            .start_mock_run(
                project.id,
                PipelineRunRequest {
                    project_snapshot_id: None,
                    snapshot_json: "{}".to_owned(),
                    idempotency_key: "mock-run".to_owned(),
                    tasks: vec![MockTask {
                        key: "one".to_owned(),
                        stage: "mock".to_owned(),
                        provider_scope: Some("mock".to_owned()),
                        output: "ok".to_owned(),
                        fail_attempts: 0,
                        delay_ms: 0,
                        retry_after_seconds: 0,
                    }],
                },
            )
            .expect("run");
        let summary = service.run_mock_worker(run.id, "worker").expect("worker");
        assert_eq!(summary.succeeded, 1);
        assert_eq!(summary.run.status, "completed");
    }

    #[test]
    fn restart_recovery_fences_orphaned_operation_lock_before_resume() {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let project = storage.create_project("restart-lock").expect("project");
        let service = PipelineService::new(Arc::clone(&storage));
        let run = service
            .start_mock_run(
                project.id,
                PipelineRunRequest {
                    project_snapshot_id: None,
                    snapshot_json: "{}".to_owned(),
                    idempotency_key: "restart-lock-run".to_owned(),
                    tasks: vec![MockTask {
                        key: "chapter".to_owned(),
                        stage: "mock".to_owned(),
                        provider_scope: None,
                        output: "ok".to_owned(),
                        fail_attempts: 0,
                        delay_ms: 0,
                        retry_after_seconds: 0,
                    }],
                },
            )
            .expect("run");

        // Simulate a force-close after the run was created, then a stale
        // rewrite guard left by the same process.  The next host must clear
        // the guard before it tries to reacquire the pipeline lock.
        assert_eq!(storage.recover_interrupted_runs().expect("fence"), 1);
        storage
            .acquire_project_operation_lock(project.id, "rewrite-publication", "stale", 1)
            .expect("stale lock");

        service
            .recover_after_restart()
            .expect("resume despite stale lock");
        let resumed = storage.get_pipeline_run(run.id).expect("resumed run");
        assert!(matches!(resumed.status.as_str(), "running" | "completed"));
    }

    #[test]
    fn automatic_worker_retries_and_stop_cancels_backoff_or_delay() {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let project = storage.create_project("automatic").expect("project");
        let service = PipelineService::new(Arc::clone(&storage));
        let run = service
            .start_mock_run_and_spawn_worker(
                project.id,
                PipelineRunRequest {
                    project_snapshot_id: None,
                    snapshot_json: "{}".to_owned(),
                    idempotency_key: "automatic-retry".to_owned(),
                    tasks: vec![MockTask {
                        key: "retry".to_owned(),
                        stage: "mock".to_owned(),
                        provider_scope: Some("mock".to_owned()),
                        output: "ok".to_owned(),
                        fail_attempts: 1,
                        delay_ms: 0,
                        retry_after_seconds: 1,
                    }],
                },
            )
            .expect("run");
        for _ in 0..60 {
            if storage.get_pipeline_run(run.id).expect("run").status == "completed" {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(
            storage.get_pipeline_run(run.id).expect("run").status,
            "completed"
        );
        assert_eq!(
            storage
                .list_pipeline_attempts(storage.list_pipeline_jobs(run.id).expect("jobs")[0].id)
                .expect("attempts")
                .len(),
            2
        );

        let delayed = service
            .start_mock_run_and_spawn_worker(
                project.id,
                PipelineRunRequest {
                    project_snapshot_id: None,
                    snapshot_json: "{}".to_owned(),
                    idempotency_key: "automatic-stop".to_owned(),
                    tasks: vec![MockTask {
                        key: "delayed".to_owned(),
                        stage: "mock".to_owned(),
                        provider_scope: None,
                        output: "late".to_owned(),
                        fail_attempts: 1,
                        delay_ms: 0,
                        retry_after_seconds: 10,
                    }],
                },
            )
            .expect("delayed run");
        thread::sleep(Duration::from_millis(100));
        service.stop(delayed.id).expect("stop");
        thread::sleep(Duration::from_millis(200));
        assert_eq!(
            storage.get_pipeline_run(delayed.id).expect("run").status,
            "paused"
        );
        assert!(
            storage
                .list_pipeline_results(delayed.id)
                .expect("results")
                .is_empty()
        );
    }
}
