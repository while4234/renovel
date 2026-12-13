//! Traceable chapter summaries and source anchored scene identification.
//!
//! Summary and identification are intentionally separate model tasks.  The
//! application validates the model's final text, performs at most one format
//! repair request, and computes all source coordinates from immutable chapter
//! text.  No reasoning field is inspected or persisted.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

use renovel_domain::{
    ChapterSummary, EntityId, LocatedScene, LocatedSceneAssessment, SceneAssessment, SceneEvidence,
    SummaryChapterTask, SummaryFailureKind, SummaryRevision, SummaryRun,
};
use renovel_storage::{Storage, StorageError, SummaryChapterSpec};
use renovel_text::{SplitDocument, TextPart, split_text_balanced};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio_util::sync::CancellationToken;
use unicode_segmentation::UnicodeSegmentation;

const DEFAULT_CHUNK_CHARS: usize = 12_000;
const DEFAULT_OVERLAP_CHARS: usize = 500;
const DEFAULT_CONTEXT_CHARS: usize = 16_000;
const DEFAULT_OUTPUT_CHARS: usize = 100_000;
const MODEL_INPUT_FIXED_CHARS: usize = 512;
// Identification carries the chapter summary and may carry a previous
// candidate during the audit/repair pass. Reserve a bounded cushion while
// choosing parts so a long summary cannot make the first identification part
// fail after summary generation has already succeeded.
const IDENTIFICATION_AUXILIARY_CHARS: usize = 4_096;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryOptions {
    #[serde(default = "default_chunk_chars")]
    pub max_chunk_chars: usize,
    #[serde(default = "default_overlap_chars")]
    pub overlap_chars: usize,
    #[serde(default = "default_context_chars")]
    pub max_context_chars: usize,
    #[serde(default = "default_output_chars")]
    pub max_output_chars: usize,
}

fn default_chunk_chars() -> usize {
    DEFAULT_CHUNK_CHARS
}

fn default_overlap_chars() -> usize {
    DEFAULT_OVERLAP_CHARS
}

fn default_context_chars() -> usize {
    DEFAULT_CONTEXT_CHARS
}

fn default_output_chars() -> usize {
    DEFAULT_OUTPUT_CHARS
}

impl Default for SummaryOptions {
    fn default() -> Self {
        Self {
            max_chunk_chars: DEFAULT_CHUNK_CHARS,
            overlap_chars: DEFAULT_OVERLAP_CHARS,
            max_context_chars: DEFAULT_CONTEXT_CHARS,
            max_output_chars: DEFAULT_OUTPUT_CHARS,
        }
    }
}

impl SummaryOptions {
    pub fn validate(&self) -> Result<(), SummaryError> {
        if self.max_chunk_chars < 1
            || self.max_context_chars < 1
            || self.max_output_chars < 1
            || self.overlap_chars >= self.max_chunk_chars
        {
            return Err(SummaryError::InvalidOptions(
                "chunk, context and output budgets must be positive; overlap must be smaller than chunk size".to_owned(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryRunRequest {
    pub source_id: EntityId,
    pub source_revision: i64,
    pub split_revision: i64,
    pub snapshot_json: String,
    pub idempotency_key: String,
    #[serde(default)]
    pub options: SummaryOptions,
}

/// Selects the model work owned by the current workbench stage. Older hosts
/// keep the combined path while semi-automatic hosts cross a durable boundary
/// between summary and identification.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SummaryProcessStage {
    #[default]
    All,
    Summary,
    Identification,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChapterRefresh {
    Reuse,
    Summary,
    Identification,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryWarning {
    pub chapter_id: String,
    pub warning: String,
    pub estimated_chars: usize,
    pub budget_chars: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryPlan {
    pub chapter_count: usize,
    pub chunk_count: usize,
    pub warnings: Vec<SummaryWarning>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SummaryTaskKind {
    Summary,
    Identification,
    IdentificationAudit,
    RepairSummary,
    RepairIdentification,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryModelInput {
    pub task: SummaryTaskKind,
    pub chapter_id: String,
    pub chunk_index: usize,
    pub chunk_count: usize,
    pub source_hash: String,
    pub source_text: String,
    /// The same chunk annotated with chapter-wide paragraph IDs. Titles and
    /// non-empty lines keep the IDs used by the evidence locator, even in
    /// later chunks; annotation labels are not part of the source quotes.
    pub numbered_source_text: String,
    pub summary_json: Option<String>,
    pub candidate_json: Option<String>,
    pub validation_error: Option<String>,
    pub snapshot_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryModelOutput {
    pub text: String,
    pub finish_reason: Option<String>,
    pub refusal: Option<String>,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SummaryModelError {
    #[error("summary model transport failed: {0}")]
    Transport(String),
    #[error("summary model context budget exceeded")]
    ContextBudgetExceeded,
    #[error("summary model request was cancelled")]
    Cancelled,
}

/// A synchronous boundary keeps this use case usable by the native host and
/// by deterministic tests.  A real provider adapter can implement this trait
/// by translating `SummaryModelInput` into its protocol request.
pub trait SummaryModel: Send + Sync {
    fn generate(&self, input: &SummaryModelInput) -> Result<SummaryModelOutput, SummaryModelError>;

    /// Generate one model response while observing a run-scoped cancellation
    /// token. Existing deterministic/test models keep the synchronous method;
    /// provider adapters override this hook to interrupt their transport.
    fn generate_with_cancellation(
        &self,
        input: &SummaryModelInput,
        cancellation: &CancellationToken,
    ) -> Result<SummaryModelOutput, SummaryModelError> {
        if cancellation.is_cancelled() {
            return Err(SummaryModelError::Cancelled);
        }
        let output = self.generate(input)?;
        if cancellation.is_cancelled() {
            return Err(SummaryModelError::Cancelled);
        }
        Ok(output)
    }
}

/// Provider-free neutral model used by the HTTP/UI preview and tests.  It
/// never invents scene candidates and emits only facts visible in the chunk.
#[derive(Debug, Default)]
pub struct DeterministicSummaryModel;

impl SummaryModel for DeterministicSummaryModel {
    fn generate(&self, input: &SummaryModelInput) -> Result<SummaryModelOutput, SummaryModelError> {
        let text = match input.task {
            SummaryTaskKind::Summary | SummaryTaskKind::RepairSummary => {
                let characters = candidate_characters(&input.source_text);
                let lines = non_empty_lines(&input.source_text);
                let plot = lines.iter().take(2).copied().collect::<Vec<_>>().join(" ");
                serde_json::json!({
                    "characters": characters,
                    "keyEvents": lines.iter().take(8).copied().collect::<Vec<_>>(),
                    "plot": plot.as_str(),
                })
                .to_string()
            }
            SummaryTaskKind::Identification
            | SummaryTaskKind::IdentificationAudit
            | SummaryTaskKind::RepairIdentification => {
                serde_json::json!({ "scenes": [] }).to_string()
            }
        };
        Ok(SummaryModelOutput {
            text,
            finish_reason: Some("stop".to_owned()),
            refusal: None,
        })
    }
}

#[derive(Debug, Error)]
pub enum SummaryError {
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error("invalid summary options: {0}")]
    InvalidOptions(String),
    #[error("summary source has no confirmed chapter: {0}")]
    NoChapters(String),
    #[error("summary chapter is not present in the source snapshot: {0}")]
    ChapterNotFound(String),
    #[error("summary model failed: {0}")]
    Model(#[from] SummaryModelError),
    #[error("summary output {kind:?}: {message}")]
    Output {
        kind: SummaryFailureKind,
        message: String,
    },
    #[error("summary run is stopped")]
    Stopped,
    #[error("summary source snapshot changed")]
    SourceChanged,
    #[error("scene identification requires a completed summary: {0}")]
    IdentificationPrerequisite(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryRunResult {
    pub run: SummaryRun,
    pub chapters: Vec<SummaryChapterTask>,
    pub warnings: Vec<SummaryWarning>,
}

#[derive(Debug, Clone)]
struct ChapterData {
    id: String,
    order: i64,
    text: String,
    source_hash: String,
}

#[derive(Debug, Clone)]
struct Chunk {
    index: usize,
    text: String,
    numbered_text: String,
}

#[derive(Clone)]
pub struct SummaryService {
    storage: Arc<Storage>,
    model: Arc<dyn SummaryModel>,
    options: Arc<Mutex<HashMap<EntityId, SummaryOptions>>>,
    cancellations: Arc<Mutex<HashMap<EntityId, Arc<RunCancellation>>>>,
}

struct RunCancellation {
    token: CancellationToken,
    active_workers: AtomicUsize,
}

struct RunCancellationGuard {
    cancellations: Arc<Mutex<HashMap<EntityId, Arc<RunCancellation>>>>,
    run_id: EntityId,
    state: Arc<RunCancellation>,
}

impl Drop for RunCancellationGuard {
    fn drop(&mut self) {
        if self.state.active_workers.fetch_sub(1, Ordering::AcqRel) != 1 {
            return;
        }
        if let Ok(mut cancellations) = self.cancellations.lock()
            && cancellations
                .get(&self.run_id)
                .is_some_and(|current| Arc::ptr_eq(current, &self.state))
        {
            cancellations.remove(&self.run_id);
        }
    }
}

struct SummaryOperationGuard {
    storage: Arc<Storage>,
    project_id: EntityId,
    lock_id: EntityId,
}

impl SummaryOperationGuard {
    fn acquire(
        storage: Arc<Storage>,
        project_id: EntityId,
        kind: &str,
        reason: &str,
        affected_chapters: i64,
    ) -> Result<Self, SummaryError> {
        let lock =
            storage.acquire_project_operation_lock(project_id, kind, reason, affected_chapters)?;
        Ok(Self {
            storage,
            project_id,
            lock_id: lock.lock_id,
        })
    }
}

impl Drop for SummaryOperationGuard {
    fn drop(&mut self) {
        let _ = self
            .storage
            .release_project_operation_lock(self.project_id, self.lock_id);
    }
}

impl SummaryService {
    pub fn new(storage: Arc<Storage>) -> Self {
        Self::with_model(storage, Arc::new(DeterministicSummaryModel))
    }

    pub fn with_model(storage: Arc<Storage>, model: Arc<dyn SummaryModel>) -> Self {
        Self {
            storage,
            model,
            options: Arc::new(Mutex::new(HashMap::new())),
            cancellations: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Reuse the service's durable run/options registry with a host-selected
    /// model.  Native and Web hosts can therefore choose a provider from the
    /// immutable project snapshot without changing the storage contract.
    pub fn using_model(&self, model: Arc<dyn SummaryModel>) -> Self {
        Self {
            storage: Arc::clone(&self.storage),
            model,
            options: Arc::clone(&self.options),
            cancellations: Arc::clone(&self.cancellations),
        }
    }

    fn begin_cancellation(&self, run_id: EntityId) -> (CancellationToken, RunCancellationGuard) {
        let state = self
            .cancellations
            .lock()
            .ok()
            .and_then(|mut cancellations| {
                let state = cancellations
                    .entry(run_id)
                    .or_insert_with(|| {
                        Arc::new(RunCancellation {
                            token: CancellationToken::new(),
                            active_workers: AtomicUsize::new(0),
                        })
                    })
                    .clone();
                state.active_workers.fetch_add(1, Ordering::AcqRel);
                Some(state)
            })
            .unwrap_or_else(|| {
                Arc::new(RunCancellation {
                    token: CancellationToken::new(),
                    active_workers: AtomicUsize::new(1),
                })
            });
        let token = state.token.clone();
        (
            token,
            RunCancellationGuard {
                cancellations: Arc::clone(&self.cancellations),
                run_id,
                state,
            },
        )
    }

    fn cancel_run(&self, run_id: EntityId) {
        if let Ok(cancellations) = self.cancellations.lock()
            && let Some(state) = cancellations.get(&run_id)
        {
            state.token.cancel();
        }
    }

    pub fn storage(&self) -> &Arc<Storage> {
        &self.storage
    }

    pub fn plan(&self, request: &SummaryRunRequest) -> Result<SummaryPlan, SummaryError> {
        request.options.validate()?;
        let chapters = self.load_chapters(
            request.source_id,
            request.source_revision,
            request.split_revision,
        )?;
        Ok(plan_chapters(&chapters, &request.options))
    }

    pub fn start(
        &self,
        project_id: EntityId,
        request: SummaryRunRequest,
    ) -> Result<SummaryRun, SummaryError> {
        request.options.validate()?;
        let chapters = self.load_chapters(
            request.source_id,
            request.source_revision,
            request.split_revision,
        )?;
        if chapters.is_empty() {
            return Err(SummaryError::NoChapters(
                "the confirmed split contains no chapter nodes".to_owned(),
            ));
        }
        let source = self
            .storage
            .get_source_revision(request.source_id, request.source_revision)?;
        let source_hash = source.working_blob_hash;
        let snapshot_hash = hash_text(&request.snapshot_json);
        let specs = chapters
            .iter()
            .map(|chapter| SummaryChapterSpec {
                chapter_id: chapter.id.clone(),
                chapter_order: chapter.order,
                source_hash: chapter.source_hash.clone(),
            })
            .collect::<Vec<_>>();
        let run = self.storage.start_summary_run(
            project_id,
            request.source_id,
            request.source_revision,
            request.split_revision,
            &source_hash,
            &snapshot_hash,
            &request.snapshot_json,
            &request.idempotency_key,
            &specs,
        )?;
        self.options
            .lock()
            .map_err(|_| {
                SummaryError::InvalidOptions("summary option registry is unavailable".to_owned())
            })?
            .entry(run.id)
            .or_insert(request.options);
        Ok(run)
    }

    pub fn run(&self, run_id: EntityId) -> Result<SummaryRunResult, SummaryError> {
        self.run_stage(run_id, SummaryProcessStage::All)
    }

    pub fn run_stage(
        &self,
        run_id: EntityId,
        stage: SummaryProcessStage,
    ) -> Result<SummaryRunResult, SummaryError> {
        self.run_stage_for_chapters(run_id, stage, &[])
    }

    /// Process an explicit chapter subset. Automatic mode uses this narrow
    /// entry point as one unit of its project scheduler, so a provider worker
    /// cannot silently claim every queued chapter and bypass rewrite priority.
    pub fn run_stage_for_chapters(
        &self,
        run_id: EntityId,
        stage: SummaryProcessStage,
        chapter_ids: &[String],
    ) -> Result<SummaryRunResult, SummaryError> {
        self.run_stage_for_chapters_with_mode(run_id, stage, chapter_ids, None)
    }

    /// Run one scheduler-owned slice using the current project mode when
    /// available. The summary run still owns its immutable model/template
    /// snapshot; mode only controls server-side scheduling and operation
    /// locking for this request.
    pub fn run_stage_for_chapters_with_mode(
        &self,
        run_id: EntityId,
        stage: SummaryProcessStage,
        chapter_ids: &[String],
        automatic_mode: Option<bool>,
    ) -> Result<SummaryRunResult, SummaryError> {
        let all_tasks = self.storage.list_summary_chapters(run_id)?;
        let selected = if chapter_ids.is_empty() {
            all_tasks
        } else {
            let requested = chapter_ids.iter().collect::<std::collections::HashSet<_>>();
            let tasks = all_tasks
                .into_iter()
                .filter(|task| requested.contains(&task.chapter_id))
                .collect::<Vec<_>>();
            if tasks.len() != requested.len() {
                let missing = chapter_ids
                    .iter()
                    .find(|chapter_id| !tasks.iter().any(|task| &task.chapter_id == *chapter_id))
                    .cloned()
                    .unwrap_or_default();
                return Err(SummaryError::ChapterNotFound(missing));
            }
            tasks
        };
        let tasks = selected;
        let run = self.storage.get_summary_run(run_id)?;
        if run.stop_requested || matches!(run.status.as_str(), "stopping" | "paused" | "cancelled")
        {
            return Err(SummaryError::Stopped);
        }
        if stage == SummaryProcessStage::Identification {
            for task in &tasks {
                self.require_completed_summary(task)?;
            }
        }
        let (cancellation, _cancellation_guard) = self.begin_cancellation(run_id);
        if cancellation.is_cancelled() {
            return Err(SummaryError::Stopped);
        }
        let snapshot = serde_json::from_str::<Value>(&run.snapshot_json).unwrap_or(Value::Null);
        let automatic_mode = automatic_mode.unwrap_or_else(|| {
            snapshot
                .get("mode")
                .or_else(|| snapshot.get("processingMode"))
                .and_then(Value::as_str)
                .is_some_and(|value| matches!(value, "automatic" | "auto"))
        });
        // The desktop automatic scheduler owns the shared priority pool for
        // summary, identification, and rewrite requests.  A direct/full
        // summary request must still honor the configured project limit; it
        // cannot unconditionally reserve a rewrite slot because there may be
        // no ready rewrite chapter (and older callers do not share the bridge
        // pool).  Reserving one here made an automatic run with concurrency 3
        // look permanently capped at two workers.
        // Concurrency is a scheduling limit, not part of the immutable model
        // input. A paused run keeps its source/model/template snapshot, but
        // its next worker pool must use the project's latest saved limit.
        // Read only this project's strategy so another project's settings or
        // active workers cannot change this run's pool.
        let configured_concurrency = project_concurrency(&self.storage, run.project_id, &snapshot);
        let summary_concurrency = configured_concurrency;
        // Semi-automatic runs retain the existing project-wide operation lock.
        // Automatic runs are fenced by the durable summary run and settings
        // lock, while rewrite publication takes short-lived chapter locks so
        // both lanes can progress concurrently.
        let _operation_lock = if automatic_mode {
            None
        } else {
            Some(SummaryOperationGuard::acquire(
                Arc::clone(&self.storage),
                run.project_id,
                "summary",
                "summary and scene identification are running",
                tasks.len() as i64,
            )?)
        };
        self.storage.mark_summary_run_stage(
            run_id,
            match stage {
                SummaryProcessStage::Identification => "identification",
                SummaryProcessStage::Summary | SummaryProcessStage::All => "summary",
            },
        )?;
        let mut pending = Vec::new();
        for task in tasks {
            let revision = self.storage.current_summary_revision(task.id)?;
            let summary_ready = matches!(
                task.summary_status.as_str(),
                "succeeded" | "succeeded_with_review"
            ) && revision
                .as_ref()
                .is_some_and(|revision| revision.summary_json.is_some());
            let identification_ready = task.identification_status == "succeeded"
                && revision
                    .as_ref()
                    .is_some_and(|revision| revision.identification_json.is_some());
            let ready = match stage {
                SummaryProcessStage::Summary => summary_ready,
                SummaryProcessStage::Identification => identification_ready,
                SummaryProcessStage::All => summary_ready && identification_ready,
            };
            if !ready {
                pending.push(task);
            }
        }
        if automatic_mode && stage == SummaryProcessStage::All {
            // A chapter with a usable summary only needs scene identification;
            // schedule that work before chapters that still need the more
            // expensive summary request. The automatic bridge uses the same
            // ordering across its rewrite, identification, and summary slots;
            // this combined path preserves that order for older callers.
            pending.sort_by_key(|task| {
                let summary_ready = matches!(
                    task.summary_status.as_str(),
                    "succeeded" | "succeeded_with_review"
                );
                let identification_ready = task.identification_status == "succeeded";
                let priority = if summary_ready && !identification_ready {
                    0
                } else {
                    1
                };
                (priority, task.chapter_order, task.id)
            });
        }
        self.storage.begin_summary_processing(
            run_id,
            &pending.iter().map(|task| task.id).collect::<Vec<_>>(),
        )?;
        let chapter_ids = pending
            .into_iter()
            .map(|task| task.chapter_id)
            .collect::<VecDeque<_>>();
        let queue = Arc::new(Mutex::new(chapter_ids));
        let first_error = Arc::new(Mutex::new(None));
        let worker_count = queue.lock().map(|items| items.len()).unwrap_or(0);
        let worker_count = summary_concurrency.min(worker_count.max(1));

        // Each worker takes the next chapter as soon as it finishes its
        // current one.  This keeps the configured parallel pool full instead
        // of waiting for a whole batch before scheduling replacements.
        thread::scope(|scope| {
            for _ in 0..worker_count {
                let queue = Arc::clone(&queue);
                let first_error = Arc::clone(&first_error);
                let cancellation = cancellation.clone();
                scope.spawn(move || {
                    loop {
                        let chapter_id = queue.lock().ok().and_then(|mut items| items.pop_front());
                        let Some(chapter_id) = chapter_id else {
                            break;
                        };
                        let should_stop = self
                            .storage
                            .get_summary_run(run_id)
                            .map(|current| {
                                current.stop_requested
                                    || matches!(current.status.as_str(), "stopping" | "paused")
                            })
                            .unwrap_or(false);
                        if should_stop {
                            break;
                        }
                        if let Err(error) = self.process_chapter_stage(
                            run_id,
                            &chapter_id,
                            stage,
                            ChapterRefresh::Reuse,
                            &cancellation,
                        ) && let Ok(mut first) = first_error.lock()
                            && first.is_none()
                        {
                            *first = Some(error);
                        }
                    }
                });
            }
        });
        // A stop can arrive while a model call is in flight. The worker
        // deliberately fences that late result with `Stopped`; still settle
        // the durable run before returning so continue can retry its stage.
        if self.storage.get_summary_run(run_id)?.stop_requested {
            return self.result(self.storage.settle_summary_stop(run_id)?);
        }
        if let Ok(mut error) = first_error.lock()
            && let Some(error) = error.take()
        {
            return Err(error);
        }
        let run = self.storage.reconcile_summary_run(run.id)?;
        self.result(run)
    }

    /// Process one chapter only.  This is used for out-of-order completion,
    /// single-chapter regeneration, and identification-only retry.
    pub fn process_chapter(
        &self,
        run_id: EntityId,
        chapter_id: &str,
    ) -> Result<SummaryChapterTask, SummaryError> {
        let run = self.storage.get_summary_run(run_id)?;
        let (cancellation, _cancellation_guard) = self.begin_cancellation(run_id);
        let _operation_lock = SummaryOperationGuard::acquire(
            Arc::clone(&self.storage),
            run.project_id,
            "summary-chapter",
            &format!("single chapter summary is running: {chapter_id}"),
            1,
        )?;
        let result = self.process_chapter_stage(
            run_id,
            chapter_id,
            SummaryProcessStage::All,
            ChapterRefresh::Reuse,
            &cancellation,
        );
        if self.storage.get_summary_run(run_id)?.stop_requested {
            self.storage.settle_summary_stop(run_id)?;
        }
        result
    }

    fn require_completed_summary(&self, task: &SummaryChapterTask) -> Result<(), SummaryError> {
        let revision = self.storage.current_summary_revision(task.id)?;
        if !matches!(
            task.summary_status.as_str(),
            "succeeded" | "succeeded_with_review"
        ) || revision
            .as_ref()
            .and_then(|revision| revision.summary_json.as_ref())
            .is_none()
        {
            return Err(SummaryError::IdentificationPrerequisite(
                task.chapter_id.clone(),
            ));
        }
        Ok(())
    }

    fn process_chapter_stage(
        &self,
        run_id: EntityId,
        chapter_id: &str,
        stage: SummaryProcessStage,
        refresh: ChapterRefresh,
        cancellation: &CancellationToken,
    ) -> Result<SummaryChapterTask, SummaryError> {
        let run = self.storage.get_summary_run(run_id)?;
        if cancellation.is_cancelled()
            || run.stop_requested
            || matches!(run.status.as_str(), "stopping" | "paused" | "cancelled")
        {
            return Err(SummaryError::Stopped);
        }
        let task = self.storage.get_summary_chapter_by_id(run_id, chapter_id)?;
        let chapter = self.chapter_for_run(&run, chapter_id)?;
        if chapter.source_hash != task.source_hash {
            return Err(SummaryError::SourceChanged);
        }
        let options = self.options_for(run_id);
        let history = self.storage.list_summary_revisions(task.id)?;
        // `created_at` is second-resolution, so two revisions published in
        // one request can sort unpredictably by UUID.  The task's current
        // revision pointer is the authoritative read model; only fall back
        // to history for legacy rows that have no current pointer.
        let current_revision = self.storage.current_summary_revision(task.id)?;
        let latest = current_revision.as_ref().or_else(|| history.last());
        let mut summary_json = latest.and_then(|revision| revision.summary_json.clone());
        let mut summary_status = latest
            .map(|revision| revision.summary_status.clone())
            .unwrap_or_else(|| task.summary_status.clone());
        let mut identification_json =
            latest.and_then(|revision| revision.identification_json.clone());
        let mut identification_status = latest
            .map(|revision| revision.identification_status.clone())
            .unwrap_or_else(|| task.identification_status.clone());
        if stage == SummaryProcessStage::Identification {
            self.require_completed_summary(&task)?;
        }
        if refresh == ChapterRefresh::Summary {
            summary_json = None;
            summary_status = "queued".to_owned();
            identification_json = None;
            identification_status = "queued".to_owned();
        } else if refresh == ChapterRefresh::Identification {
            identification_json = None;
            identification_status = "queued".to_owned();
        } else if summary_json.is_some()
            && matches!(
                summary_status.as_str(),
                "succeeded" | "succeeded_with_review"
            )
            && (stage == SummaryProcessStage::Summary
                || (identification_json.is_some() && identification_status == "succeeded"))
        {
            return Ok(task);
        }
        let mut failure: Option<(SummaryFailureKind, String)> = None;
        let mut summary_generated = false;

        if stage != SummaryProcessStage::Identification
            && (summary_json.is_none()
                || !matches!(
                    summary_status.as_str(),
                    "succeeded" | "succeeded_with_review"
                ))
        {
            self.storage
                .mark_summary_chapter_processing(task.id, "summary")?;
            let _ = self
                .storage
                .record_summary_attempt(task.id, "summary", "started", None)?;
            let summary_chunks = chunks_for_model(&chapter.text, &options, 0);
            let (summary, status, error) = self.generate_summary(
                &run,
                &task,
                &chapter,
                &summary_chunks,
                &options,
                cancellation,
            )?;
            summary_status = status;
            if let Some(summary) = summary {
                summary_json = Some(summary);
                summary_generated = true;
                // A regenerated summary invalidates any identification that
                // was bound to the previous summary revision. The next
                // phase must rebuild it from the new summary payload.
                identification_json = None;
                identification_status = "queued".to_owned();
            }
            failure = error;
            let _ = self.storage.record_summary_attempt(
                task.id,
                "summary",
                if failure.is_none() {
                    "succeeded"
                } else {
                    "failed"
                },
                failure.as_ref().map(|(kind, _)| kind.as_str()),
            )?;
        }

        if stage != SummaryProcessStage::Summary
            && failure.is_none()
            && (identification_json.is_none()
                || !matches!(identification_status.as_str(), "succeeded"))
        {
            self.storage
                .mark_summary_run_stage(run_id, "identification")?;
            self.storage
                .mark_summary_chapter_processing(task.id, "identification")?;
            // Publish the summary as soon as its own model work succeeds.
            // Identification can take considerably longer (or fail on its
            // provider) and must not hide a usable chapter summary from
            // workspace readers during that interval.  A retry also creates
            // a fresh processing revision so stale error metadata is cleared
            // while the previous summary remains active.
            if summary_generated
                || latest.is_some_and(|revision| {
                    revision.summary_json.is_some()
                        && !matches!(revision.identification_status.as_str(), "succeeded")
                })
            {
                self.storage.append_summary_revision(
                    task.id,
                    &summary_status,
                    "processing",
                    "processing",
                    summary_json.as_deref(),
                    None,
                    None,
                    None,
                    true,
                )?;
            }
            let _ =
                self.storage
                    .record_summary_attempt(task.id, "identification", "started", None)?;
            let identification_auxiliary = summary_json
                .as_deref()
                .map_or(0, |value| value.chars().count())
                .saturating_add(IDENTIFICATION_AUXILIARY_CHARS);
            let identification_chunks =
                chunks_for_model(&chapter.text, &options, identification_auxiliary);
            let (identification, status, error) = self.generate_identification(
                &run,
                &task,
                &chapter,
                &identification_chunks,
                &options,
                summary_json.as_deref(),
                cancellation,
            )?;
            identification_status = status;
            if let Some(identification) = identification {
                identification_json = Some(identification);
            }
            failure = error;
            let _ = self.storage.record_summary_attempt(
                task.id,
                "identification",
                if failure.is_none() {
                    "succeeded"
                } else {
                    "failed"
                },
                failure.as_ref().map(|(kind, _)| kind.as_str()),
            )?;
        }

        let status = if failure.is_some() {
            "failed"
        } else if summary_status == "succeeded_with_review"
            || identification_status == "succeeded_with_review"
        {
            "succeeded_with_review"
        } else {
            "succeeded"
        };
        let latest_run = self.storage.get_summary_run(run_id)?;
        if cancellation.is_cancelled()
            || latest_run.stop_requested
            || matches!(
                latest_run.status.as_str(),
                "stopping" | "paused" | "cancelled"
            )
        {
            return Err(SummaryError::Stopped);
        }
        let (error_kind, error_message) = failure
            .as_ref()
            .map(|(kind, message)| (Some(kind.as_str()), Some(message.as_str())))
            .unwrap_or((None, None));
        let revision = self.storage.append_summary_revision(
            task.id,
            &summary_status,
            &identification_status,
            status,
            summary_json.as_deref(),
            identification_json.as_deref(),
            error_kind,
            error_message,
            failure.is_none() || summary_json.is_some(),
        )?;
        let _ = revision;
        if failure.is_some() {
            let _ = self.storage.reconcile_summary_run(run_id)?;
        }
        Ok(self.storage.get_summary_chapter(task.id)?)
    }

    pub fn regenerate_chapter(
        &self,
        run_id: EntityId,
        chapter_id: &str,
    ) -> Result<SummaryChapterTask, SummaryError> {
        self.regenerate_chapter_stage(run_id, chapter_id, SummaryProcessStage::All)
    }

    pub fn regenerate_chapter_stage(
        &self,
        run_id: EntityId,
        chapter_id: &str,
        stage: SummaryProcessStage,
    ) -> Result<SummaryChapterTask, SummaryError> {
        let task = self.storage.get_summary_chapter_by_id(run_id, chapter_id)?;
        let run = self.storage.get_summary_run(run_id)?;
        let (cancellation, _cancellation_guard) = self.begin_cancellation(run_id);
        let _operation_lock = SummaryOperationGuard::acquire(
            Arc::clone(&self.storage),
            run.project_id,
            "summary-chapter-regeneration",
            &format!("single chapter regeneration is running: {chapter_id}"),
            1,
        )?;
        let chapter = self.chapter_for_run(&run, chapter_id)?;
        if chapter.source_hash != task.source_hash {
            return Err(SummaryError::SourceChanged);
        }
        // A failed identification already has a usable summary revision.  Do
        // not throw that summary away when the user retries the chapter: the
        // identification request is the failing operation, and regenerating
        // the summary only makes a gateway timeout more likely.  Keep the
        // explicit full regeneration behavior for chapters whose summary is
        // missing/failed or whose two stages already succeeded.
        let refresh = match stage {
            SummaryProcessStage::Summary => ChapterRefresh::Summary,
            SummaryProcessStage::Identification => ChapterRefresh::Identification,
            SummaryProcessStage::All => {
                if !matches!(
                    task.summary_status.as_str(),
                    "succeeded" | "succeeded_with_review"
                ) || task.identification_status == "succeeded"
                {
                    ChapterRefresh::Summary
                } else {
                    ChapterRefresh::Reuse
                }
            }
        };
        self.storage.begin_summary_processing(run_id, &[task.id])?;
        let result = self.process_chapter_stage(run_id, chapter_id, stage, refresh, &cancellation);
        if self.storage.get_summary_run(run_id)?.stop_requested {
            self.storage.settle_summary_stop(run_id)?;
        }
        if result.is_ok() {
            self.storage
                .invalidate_approved_scene_sets_for_chapter(run_id, chapter_id)?;
        }
        result
    }

    /// Retry only scene identification while retaining a valid chapter
    /// summary. Automatic mode uses this path when a model returned an
    /// unlocatable or otherwise invalid scene anchor.
    pub fn retry_identification(
        &self,
        run_id: EntityId,
        chapter_id: &str,
    ) -> Result<SummaryChapterTask, SummaryError> {
        self.regenerate_chapter_stage(run_id, chapter_id, SummaryProcessStage::Identification)
    }

    pub fn stop(&self, run_id: EntityId) -> Result<SummaryRun, SummaryError> {
        self.cancel_run(run_id);
        Ok(self.storage.request_summary_stop(run_id)?)
    }

    pub fn continue_run(&self, run_id: EntityId) -> Result<SummaryRun, SummaryError> {
        Ok(self.storage.continue_summary_run(run_id)?)
    }

    pub fn check(&self, run_id: EntityId) -> Result<SummaryRunResult, SummaryError> {
        self.result(self.storage.reconcile_summary_run(run_id)?)
    }

    pub fn history(&self, task_id: EntityId) -> Result<Vec<SummaryRevision>, SummaryError> {
        Ok(self.storage.list_summary_revisions(task_id)?)
    }

    fn result(&self, run: SummaryRun) -> Result<SummaryRunResult, SummaryError> {
        let chapters = self.storage.list_summary_chapters(run.id)?;
        let options = self.options_for(run.id);
        let data = self.load_chapters(run.source_id, run.source_revision, run.split_revision)?;
        Ok(SummaryRunResult {
            run,
            chapters,
            warnings: plan_chapters(&data, &options).warnings,
        })
    }

    fn options_for(&self, run_id: EntityId) -> SummaryOptions {
        self.options
            .lock()
            .ok()
            .and_then(|options| options.get(&run_id).cloned())
            .unwrap_or_default()
    }

    fn load_chapters(
        &self,
        source_id: EntityId,
        source_revision: i64,
        split_revision: i64,
    ) -> Result<Vec<ChapterData>, SummaryError> {
        let split = self.storage.get_split_revision(source_id, split_revision)?;
        if split.source_revision != source_revision {
            return Err(SummaryError::SourceChanged);
        }
        let bytes = self.storage.read_blob(&split.node_blob_hash)?;
        let split: SplitDocument =
            serde_json::from_slice(&bytes).map_err(|error| SummaryError::Output {
                kind: SummaryFailureKind::SchemaError,
                message: format!("split revision is invalid: {error}"),
            })?;
        let _ = self
            .storage
            .get_source_revision(source_id, source_revision)?;
        Ok(split
            .nodes
            .iter()
            .filter(|node| node.is_chapter())
            .enumerate()
            .map(|(index, node)| ChapterData {
                id: format!("chapter-{}", node.chapter_index.unwrap_or(index)),
                order: node.chapter_index.unwrap_or(index) as i64,
                text: node.text.clone(),
                source_hash: hash_text(&node.text),
            })
            .collect())
    }

    fn chapter_for_run(
        &self,
        run: &SummaryRun,
        chapter_id: &str,
    ) -> Result<ChapterData, SummaryError> {
        self.load_chapters(run.source_id, run.source_revision, run.split_revision)?
            .into_iter()
            .find(|chapter| chapter.id == chapter_id)
            .ok_or_else(|| SummaryError::ChapterNotFound(chapter_id.to_owned()))
    }

    #[allow(clippy::type_complexity)]
    fn generate_summary(
        &self,
        run: &SummaryRun,
        task: &SummaryChapterTask,
        chapter: &ChapterData,
        chunks: &[Chunk],
        options: &SummaryOptions,
        cancellation: &CancellationToken,
    ) -> Result<(Option<String>, String, Option<(SummaryFailureKind, String)>), SummaryError> {
        let mut summaries = Vec::with_capacity(chunks.len());
        for chunk in chunks {
            if cancellation.is_cancelled() {
                return Err(SummaryError::Stopped);
            }
            let input = SummaryModelInput {
                task: SummaryTaskKind::Summary,
                chapter_id: task.chapter_id.clone(),
                chunk_index: chunk.index,
                chunk_count: chunks.len(),
                source_hash: chapter.source_hash.clone(),
                source_text: chunk.text.clone(),
                numbered_source_text: chunk.numbered_text.clone(),
                summary_json: None,
                candidate_json: None,
                validation_error: None,
                snapshot_json: run.snapshot_json.clone(),
            };
            let output = match self.generate_checked(&input, options, cancellation) {
                Ok(output) => output,
                Err(SummaryError::Output { kind, message }) => {
                    return Ok((None, kind.as_str().to_owned(), Some((kind, message))));
                }
                Err(error) => return Err(error),
            };
            match parse_summary_output(&output, options.max_output_chars) {
                Ok(summary) => summaries.push(summary),
                Err(first) => {
                    let repair_input = SummaryModelInput {
                        task: SummaryTaskKind::RepairSummary,
                        candidate_json: Some(output.text.clone()),
                        validation_error: Some(first.message.clone()),
                        ..input.clone()
                    };
                    let _ = self.storage.record_summary_attempt(
                        task.id,
                        "repair_summary",
                        "started",
                        Some(first.kind.as_str()),
                    )?;
                    let repaired = match self.generate_checked(&repair_input, options, cancellation)
                    {
                        Ok(output) => output,
                        Err(SummaryError::Output { kind, message }) => {
                            return Ok((None, kind.as_str().to_owned(), Some((kind, message))));
                        }
                        Err(error) => {
                            return Ok((
                                None,
                                SummaryFailureKind::ProviderError.as_str().to_owned(),
                                Some((SummaryFailureKind::ProviderError, error.to_string())),
                            ));
                        }
                    };
                    match parse_summary_output(&repaired, options.max_output_chars) {
                        Ok(summary) => summaries.push(summary),
                        Err(second) => {
                            let _ = self.storage.record_summary_attempt(
                                task.id,
                                "repair_summary",
                                "failed",
                                Some(second.kind.as_str()),
                            )?;
                            return Ok((
                                None,
                                second.kind.as_str().to_owned(),
                                Some((second.kind, second.message)),
                            ));
                        }
                    }
                }
            }
        }
        let merged = merge_summaries(summaries);
        Ok((
            Some(
                serde_json::to_string(&merged).map_err(|error| SummaryError::Output {
                    kind: SummaryFailureKind::SchemaError,
                    message: error.to_string(),
                })?,
            ),
            "succeeded".to_owned(),
            None,
        ))
    }

    #[allow(clippy::type_complexity)]
    fn generate_identification(
        &self,
        run: &SummaryRun,
        task: &SummaryChapterTask,
        chapter: &ChapterData,
        chunks: &[Chunk],
        options: &SummaryOptions,
        summary_json: Option<&str>,
        cancellation: &CancellationToken,
    ) -> Result<(Option<String>, String, Option<(SummaryFailureKind, String)>), SummaryError> {
        let mut scenes = Vec::new();
        let mut chunk_assessments = Vec::with_capacity(chunks.len());
        for chunk in chunks {
            if cancellation.is_cancelled() {
                return Err(SummaryError::Stopped);
            }
            let input = SummaryModelInput {
                task: SummaryTaskKind::Identification,
                chapter_id: task.chapter_id.clone(),
                chunk_index: chunk.index,
                chunk_count: chunks.len(),
                source_hash: chapter.source_hash.clone(),
                source_text: chunk.text.clone(),
                numbered_source_text: chunk.numbered_text.clone(),
                summary_json: summary_json.map(str::to_owned),
                candidate_json: None,
                validation_error: None,
                snapshot_json: run.snapshot_json.clone(),
            };
            let output = match self.generate_checked(&input, options, cancellation) {
                Ok(output) => output,
                Err(SummaryError::Output { kind, message }) => {
                    return Ok((None, kind.as_str().to_owned(), Some((kind, message))));
                }
                Err(error) => return Err(error),
            };
            let assessment = match parse_identification_output(&output, options.max_output_chars) {
                Ok(assessment) => assessment,
                Err(first) => {
                    let repair_input = SummaryModelInput {
                        task: SummaryTaskKind::RepairIdentification,
                        candidate_json: Some(output.text.clone()),
                        validation_error: Some(first.message.clone()),
                        ..input.clone()
                    };
                    let _ = self.storage.record_summary_attempt(
                        task.id,
                        "repair_identification",
                        "started",
                        Some(first.kind.as_str()),
                    )?;
                    let repaired = match self.generate_checked(&repair_input, options, cancellation)
                    {
                        Ok(output) => output,
                        Err(SummaryError::Output { kind, message }) => {
                            return Ok((None, kind.as_str().to_owned(), Some((kind, message))));
                        }
                        Err(error) => {
                            return Ok((
                                None,
                                SummaryFailureKind::ProviderError.as_str().to_owned(),
                                Some((SummaryFailureKind::ProviderError, error.to_string())),
                            ));
                        }
                    };
                    match parse_identification_output(&repaired, options.max_output_chars) {
                        Ok(assessment) => assessment,
                        Err(second) => {
                            let _ = self.storage.record_summary_attempt(
                                task.id,
                                "repair_identification",
                                "failed",
                                Some(second.kind.as_str()),
                            )?;
                            return Ok((
                                None,
                                second.kind.as_str().to_owned(),
                                Some((second.kind, second.message)),
                            ));
                        }
                    }
                }
            };
            scenes.extend(assessment.scenes.clone());
            chunk_assessments.push(assessment.clone());

            // A single exhaustive pass is prone to returning only the first
            // salient category in long chapters.  Run one bounded, independent
            // coverage pass and union only evidence that can still be located
            // against the immutable source.  The audit is best-effort: a
            // refusal or malformed response must not discard a valid primary
            // identification result.
            if let Some(audit) =
                self.audit_identification(task.id, &input, &assessment, options, cancellation)?
            {
                scenes.extend(audit.scenes);
            }
        }
        // Coverage/audit passes can report the same paragraph window with a
        // shorter, repeated quote. Prefer an evidence record that uniquely
        // resolves against the immutable source before applying category
        // specificity; otherwise a high-priority audit candidate can replace
        // a valid primary anchor and force an unnecessary review failure.
        deduplicate_scene_evidence(&mut scenes, Some(&chapter.text));
        let located = locate_scenes(&chapter.text, scenes, &chapter.source_hash);
        let mut final_located = located;
        let unresolved_before_retry = unresolved_scene_count(&final_located);
        // A syntactically valid identification can still contain stale pN
        // labels or quotes that do not belong to those paragraphs.  Treat
        // that as a summary-stage validation failure and give the provider a
        // bounded semantic repair pass before publishing a review-required
        // result.  This keeps the rewrite stage from becoming the first place
        // where a model location error is discovered.
        if unresolved_before_retry > 0 && chunk_assessments.len() == chunks.len() {
            let validation_error = format_location_validation_error(unresolved_before_retry);
            let mut repaired_scenes = Vec::new();
            for (chunk, previous) in chunks.iter().zip(chunk_assessments.iter()) {
                let candidate_json =
                    serde_json::to_string(previous).map_err(|error| SummaryError::Output {
                        kind: SummaryFailureKind::SchemaError,
                        message: format!("identification candidate serialization failed: {error}"),
                    })?;
                let repair_input = SummaryModelInput {
                    task: SummaryTaskKind::RepairIdentification,
                    chapter_id: task.chapter_id.clone(),
                    chunk_index: chunk.index,
                    chunk_count: chunks.len(),
                    source_hash: chapter.source_hash.clone(),
                    source_text: chunk.text.clone(),
                    numbered_source_text: chunk.numbered_text.clone(),
                    summary_json: summary_json.map(str::to_owned),
                    candidate_json: Some(candidate_json),
                    validation_error: Some(validation_error.clone()),
                    snapshot_json: run.snapshot_json.clone(),
                };
                let _ = self.storage.record_summary_attempt(
                    task.id,
                    "repair_identification",
                    "started",
                    Some(SummaryFailureKind::EvidenceReviewRequired.as_str()),
                )?;
                let repaired = match self.generate_checked(&repair_input, options, cancellation) {
                    Ok(output) => output,
                    Err(SummaryError::Output { kind, message }) => {
                        let _ = self.storage.record_summary_attempt(
                            task.id,
                            "repair_identification",
                            "failed",
                            Some(kind.as_str()),
                        )?;
                        return Ok((None, kind.as_str().to_owned(), Some((kind, message))));
                    }
                    Err(error) => {
                        let _ = self.storage.record_summary_attempt(
                            task.id,
                            "repair_identification",
                            "failed",
                            Some(SummaryFailureKind::ProviderError.as_str()),
                        )?;
                        return Ok((
                            None,
                            SummaryFailureKind::ProviderError.as_str().to_owned(),
                            Some((SummaryFailureKind::ProviderError, error.to_string())),
                        ));
                    }
                };
                match parse_identification_output(&repaired, options.max_output_chars) {
                    Ok(assessment) => repaired_scenes.extend(assessment.scenes),
                    Err(error) => {
                        let _ = self.storage.record_summary_attempt(
                            task.id,
                            "repair_identification",
                            "failed",
                            Some(error.kind.as_str()),
                        )?;
                        return Ok((
                            None,
                            error.kind.as_str().to_owned(),
                            Some((error.kind, error.message)),
                        ));
                    }
                }
                let _ = self.storage.record_summary_attempt(
                    task.id,
                    "repair_identification",
                    "succeeded",
                    None,
                )?;
            }
            let repaired_located =
                locate_scenes(&chapter.text, repaired_scenes, &chapter.source_hash);
            if unresolved_scene_count(&repaired_located) < unresolved_before_retry {
                final_located = repaired_located;
            }
        }
        let status = if final_located
            .scenes
            .iter()
            .any(|scene| scene.review_required)
        {
            "succeeded_with_review"
        } else {
            "succeeded"
        };
        Ok((
            Some(
                serde_json::to_string(&final_located).map_err(|error| SummaryError::Output {
                    kind: SummaryFailureKind::SchemaError,
                    message: error.to_string(),
                })?,
            ),
            status.to_owned(),
            None,
        ))
    }

    fn audit_identification(
        &self,
        task_id: EntityId,
        input: &SummaryModelInput,
        previous: &SceneAssessment,
        options: &SummaryOptions,
        cancellation: &CancellationToken,
    ) -> Result<Option<SceneAssessment>, SummaryError> {
        let candidate_json =
            serde_json::to_string(previous).map_err(|error| SummaryError::Output {
                kind: SummaryFailureKind::SchemaError,
                message: format!("identification audit serialization failed: {error}"),
            })?;
        let audit_input = SummaryModelInput {
            task: SummaryTaskKind::IdentificationAudit,
            candidate_json: Some(candidate_json),
            validation_error: Some(
                "覆盖复核：上一轮候选仅作去重参考，不代表完整结果。请重新逐段、逐类检查整块原文，补充上一轮遗漏的所有有证据场景；保留当前/过去/回忆/事后语义，不能合并不连续窗口。".to_owned(),
            ),
            ..input.clone()
        };
        let _ = self
            .storage
            .record_summary_attempt(task_id, "identification", "started", None)?;
        let result = match self.generate_checked(&audit_input, options, cancellation) {
            Ok(output) => match parse_identification_output(&output, options.max_output_chars) {
                Ok(assessment) => {
                    let _ = self.storage.record_summary_attempt(
                        task_id,
                        "identification",
                        "succeeded",
                        None,
                    )?;
                    Some(assessment)
                }
                Err(error) => {
                    let _ = self.storage.record_summary_attempt(
                        task_id,
                        "identification",
                        "failed",
                        Some(error.kind.as_str()),
                    )?;
                    None
                }
            },
            Err(error) => {
                let kind = match &error {
                    SummaryError::Output { kind, .. } => kind.as_str(),
                    _ => SummaryFailureKind::ProviderError.as_str(),
                };
                let _ = self.storage.record_summary_attempt(
                    task_id,
                    "identification",
                    "failed",
                    Some(kind),
                )?;
                None
            }
        };
        Ok(result)
    }

    fn generate_checked(
        &self,
        input: &SummaryModelInput,
        options: &SummaryOptions,
        cancellation: &CancellationToken,
    ) -> Result<SummaryModelOutput, SummaryError> {
        let estimated = input
            .source_text
            .chars()
            .count()
            .max(input.numbered_source_text.chars().count())
            + input
                .summary_json
                .as_deref()
                .map_or(0, |value| value.chars().count())
            + input
                .candidate_json
                .as_deref()
                .map_or(0, |value| value.chars().count())
            + input
                .validation_error
                .as_deref()
                .map_or(0, |value| value.chars().count())
            + 512;
        if estimated > options.max_context_chars {
            return Err(SummaryError::Output {
                kind: SummaryFailureKind::ContextBudgetExceeded,
                message: format!(
                    "estimated input {estimated} chars exceeds {}",
                    options.max_context_chars
                ),
            });
        }
        self.model
            .generate_with_cancellation(input, cancellation)
            .map_err(|error| match error {
                SummaryModelError::ContextBudgetExceeded => SummaryError::Output {
                    kind: SummaryFailureKind::ContextBudgetExceeded,
                    message:
                        "provider rejected the request because its context budget was exceeded"
                            .to_owned(),
                },
                SummaryModelError::Transport(message) => SummaryError::Output {
                    kind: SummaryFailureKind::ProviderError,
                    message,
                },
                SummaryModelError::Cancelled => SummaryError::Stopped,
            })
    }
}

fn parse_summary_output(
    output: &SummaryModelOutput,
    max_output_chars: usize,
) -> Result<ChapterSummary, OutputFailure> {
    classify_response(output, max_output_chars)?;
    let value: Value = parse_json_document(&output.text).map_err(|error| OutputFailure {
        kind: SummaryFailureKind::JsonError,
        message: error.to_string(),
    })?;
    serde_json::from_value(value).map_err(|error| OutputFailure {
        kind: SummaryFailureKind::SchemaError,
        message: error.to_string(),
    })
}

fn parse_identification_output(
    output: &SummaryModelOutput,
    max_output_chars: usize,
) -> Result<SceneAssessment, OutputFailure> {
    classify_response(output, max_output_chars)?;
    let mut value: Value = parse_json_document(&output.text).map_err(|error| OutputFailure {
        kind: SummaryFailureKind::JsonError,
        message: error.to_string(),
    })?;
    // The legacy workbench enriches scene rows with display-only category and
    // evidence labels. Some providers copy those fields back into their JSON
    // response, even though the model contract only needs categoryId and
    // source-bound evidence. Strip that presentation metadata before strict
    // schema validation so it cannot make an otherwise valid candidate
    // unretryable. Keep `deny_unknown_fields` on the domain type for every
    // other unexpected field, which still catches genuine contract drift.
    drop_identification_display_fields(&mut value);
    serde_json::from_value(value).map_err(|error| OutputFailure {
        kind: SummaryFailureKind::SchemaError,
        message: error.to_string(),
    })
}

fn drop_identification_display_fields(value: &mut Value) {
    let Some(scenes) = value.get_mut("scenes").and_then(Value::as_array_mut) else {
        return;
    };
    for scene in scenes {
        if let Some(object) = scene.as_object_mut() {
            for field in ["categoryName", "expandDescription", "description"] {
                object.remove(field);
            }
        }
    }
}

fn classify_response(
    output: &SummaryModelOutput,
    max_output_chars: usize,
) -> Result<(), OutputFailure> {
    if output.refusal.is_some()
        || output
            .finish_reason
            .as_deref()
            .is_some_and(|reason| reason.eq_ignore_ascii_case("refusal"))
    {
        return Err(OutputFailure {
            kind: SummaryFailureKind::Refused,
            message: output
                .refusal
                .clone()
                .unwrap_or_else(|| "provider refused the request".to_owned()),
        });
    }
    if output.text.trim().is_empty() {
        return Err(OutputFailure {
            kind: SummaryFailureKind::Empty,
            message: "provider returned an empty answer".to_owned(),
        });
    }
    if output.text.chars().count() > max_output_chars
        || output.finish_reason.as_deref().is_some_and(|reason| {
            ["length", "max_tokens", "truncated"]
                .iter()
                .any(|candidate| reason.eq_ignore_ascii_case(candidate))
        })
    {
        return Err(OutputFailure {
            kind: SummaryFailureKind::Truncated,
            message: "provider output was truncated by the output budget".to_owned(),
        });
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OutputFailure {
    kind: SummaryFailureKind,
    message: String,
}

fn merge_summaries(summaries: Vec<ChapterSummary>) -> ChapterSummary {
    let mut characters = Vec::new();
    let mut events = Vec::new();
    let mut character_seen = HashSet::new();
    let mut event_seen = HashSet::new();
    let mut plots = Vec::new();
    for summary in summaries {
        for character in summary.characters {
            if character_seen.insert(character.clone()) {
                characters.push(character);
            }
        }
        for event in summary.key_events {
            if event_seen.insert(event.clone()) {
                events.push(event);
            }
        }
        if !summary.plot.trim().is_empty() && !plots.contains(&summary.plot) {
            plots.push(summary.plot);
        }
    }
    ChapterSummary {
        characters,
        key_events: events,
        plot: plots.join(" "),
    }
}

pub(crate) fn locate_scenes(
    text: &str,
    scenes: Vec<SceneEvidence>,
    source_hash: &str,
) -> LocatedSceneAssessment {
    let paragraphs = paragraphs(text);
    let located = scenes
        .into_iter()
        .map(|scene| {
            let start = paragraphs
                .iter()
                .find(|paragraph| paragraph.0 == scene.start_paragraph_id);
            let end = paragraphs
                .iter()
                .find(|paragraph| paragraph.0 == scene.end_paragraph_id);
            let mut review_required = start.is_none() || end.is_none();
            let (start_byte, end_byte) = match (start, end) {
                (Some(start), Some(end)) if start.1 <= end.1 => {
                    let start_quote = unique_quote(text, &scene.start_quote, start.1, start.2);
                    let end_quote = unique_quote(text, &scene.end_quote, end.1, end.2);
                    if start_quote.is_none() || end_quote.is_none() {
                        review_required = true;
                    }
                    match (start_quote, end_quote) {
                        (Some((start_byte, _)), Some((_, end_byte)))
                            if start_byte < end_byte
                                && text.is_char_boundary(start_byte)
                                && text.is_char_boundary(end_byte) =>
                        {
                            (Some(start_byte), Some(end_byte))
                        }
                        (Some(_), Some(_)) => {
                            review_required = true;
                            (None, None)
                        }
                        _ => (None, None),
                    }
                }
                _ => {
                    review_required = true;
                    (None, None)
                }
            };
            LocatedScene {
                source: scene,
                start_byte,
                end_byte,
                review_required,
            }
        })
        .collect();
    LocatedSceneAssessment {
        scenes: located,
        source_hash: source_hash.to_owned(),
    }
}

fn unresolved_scene_count(assessment: &LocatedSceneAssessment) -> usize {
    assessment
        .scenes
        .iter()
        .filter(|scene| scene.review_required)
        .count()
}

fn format_location_validation_error(count: usize) -> String {
    format!(
        "上一轮输出有 {count} 个场景无法唯一绑定到原文。请重新检查章节范围内的 [pN] 段落编号与逐字引用；startQuote 和 endQuote 必须分别出现在对应段落，无法确认时不要猜测。"
    )
}

fn deduplicate_scene_evidence(scenes: &mut Vec<SceneEvidence>, source_text: Option<&str>) {
    // Models often describe one continuous window from several category
    // angles, sometimes with different quotes for the same paragraph range.
    // Keep one source-bound candidate per paragraph window and prefer the
    // most specific category.  Distinct paragraph windows (including a
    // post-reset/recollection window) remain separate.
    let mut unique = Vec::with_capacity(scenes.len());
    for scene in scenes.drain(..) {
        let duplicate = unique.iter().position(|existing: &SceneEvidence| {
            existing.start_paragraph_id == scene.start_paragraph_id
                && existing.end_paragraph_id == scene.end_paragraph_id
        });
        if let Some(index) = duplicate {
            let should_replace = match source_text {
                Some(text) => {
                    let scene_is_bound = scene_is_source_bound(text, &scene);
                    let existing_is_bound = scene_is_source_bound(text, &unique[index]);
                    (scene_is_bound && !existing_is_bound)
                        || (scene_is_bound == existing_is_bound
                            && scene_category_specificity(&scene.category_id)
                                > scene_category_specificity(&unique[index].category_id))
                }
                None => {
                    scene_category_specificity(&scene.category_id)
                        > scene_category_specificity(&unique[index].category_id)
                }
            };
            if should_replace {
                unique[index] = scene;
            }
        } else {
            unique.push(scene);
        }
    }
    *scenes = unique;
}

fn scene_is_source_bound(text: &str, scene: &SceneEvidence) -> bool {
    locate_scenes(text, vec![scene.clone()], "")
        .scenes
        .first()
        .is_some_and(|located| !located.review_required)
}

fn scene_category_specificity(category_id: &str) -> u8 {
    match category_id {
        // Female supernatural/body-horror contact is the narrowest match.
        "cat_1775000000008" => 100,
        "cat_1773666462532" => 90,
        "cat_1775000000006" => 85,
        "cat_1775000000003" => 80,
        "cat_1772521879421" => 75,
        "cat_1775000000004" => 70,
        "cat_1772426253406" => 65,
        "cat_1772426241398" => 60,
        "cat_1772426282389" => 55,
        "cat_1772426282742" => 50,
        "cat_1772426281246" => 45,
        "cat_1775000000002" => 40,
        "cat_1775000000001" => 35,
        "cat_1772521947906" => 30,
        "cat_1774323431828" => 25,
        "cat_1772426227957" => 20,
        "cat_1772422371559" => 15,
        _ => 1,
    }
}

fn paragraphs(text: &str) -> Vec<(String, usize, usize)> {
    let mut paragraphs = Vec::new();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let end = start + line.len();
        if !line.trim().is_empty() {
            paragraphs.push((format!("p{}", paragraphs.len() + 1), start, end));
        }
        start = end;
    }
    if start < text.len() && !text[start..].trim().is_empty() {
        paragraphs.push((format!("p{}", paragraphs.len() + 1), start, text.len()));
    }
    paragraphs
}

fn unique_quote(text: &str, quote: &str, start: usize, end: usize) -> Option<(usize, usize)> {
    if quote.trim().is_empty() || !text.is_char_boundary(start) || !text.is_char_boundary(end) {
        return None;
    }
    let scope = &text[start..end];
    let mut matches = scope
        .match_indices(quote)
        .map(|(offset, _)| (start + offset, start + offset + quote.len()));
    let first = matches.next()?;
    if matches.next().is_some()
        || !is_grapheme_boundary(text, first.0)
        || !is_grapheme_boundary(text, first.1)
    {
        None
    } else {
        Some(first)
    }
}

fn is_grapheme_boundary(text: &str, offset: usize) -> bool {
    offset == 0
        || offset == text.len()
        || text
            .grapheme_indices(true)
            .any(|(index, _)| index == offset)
}

fn project_concurrency(storage: &Storage, project_id: EntityId, snapshot: &Value) -> usize {
    storage
        .get_project_settings(project_id)
        .ok()
        .and_then(|settings| serde_json::from_str::<Value>(&settings.strategy_json).ok())
        .and_then(|strategy| {
            strategy
                .get("concurrency")
                .or_else(|| strategy.get("maxConcurrency"))
                .and_then(Value::as_u64)
        })
        .or_else(|| {
            snapshot
                .get("concurrency")
                .or_else(|| snapshot.get("maxConcurrency"))
                .and_then(Value::as_u64)
        })
        .unwrap_or(1)
        .clamp(1, 64) as usize
}

fn chunk_text(text: &str, options: &SummaryOptions) -> Vec<Chunk> {
    chunks_for_model(text, options, 0)
}

/// Build model-sized parts after reserving space for stage-specific metadata.
/// The retry loop is intentional: paragraph labels and configured overlap add
/// a small amount of text that cannot be known from the raw character budget
/// alone.  We shrink the natural parts until every generated input fits the
/// same local guard used immediately before the provider call.
fn chunks_for_model(text: &str, options: &SummaryOptions, reserved_chars: usize) -> Vec<Chunk> {
    if text.is_empty() {
        return vec![Chunk {
            index: 0,
            text: String::new(),
            numbered_text: String::new(),
        }];
    }
    let available = options
        .max_context_chars
        .saturating_sub(reserved_chars.saturating_add(MODEL_INPUT_FIXED_CHARS))
        .max(1);
    let mut max_chars = options.max_chunk_chars.max(1).min(available);
    loop {
        let parts = split_text_balanced(text, max_chars);
        let chunks = chunks_from_parts(text, &parts, options.overlap_chars);
        let fits = chunks.iter().all(|chunk| {
            chunk
                .text
                .chars()
                .count()
                .max(chunk.numbered_text.chars().count())
                .saturating_add(reserved_chars)
                .saturating_add(MODEL_INPUT_FIXED_CHARS)
                <= options.max_context_chars
        });
        if fits || max_chars == 1 {
            return chunks;
        }
        let reduced = max_chars.saturating_mul(9) / 10;
        max_chars = reduced.max(1).min(max_chars.saturating_sub(1).max(1));
    }
}

fn chunks_from_parts(text: &str, parts: &[TextPart], overlap_chars: usize) -> Vec<Chunk> {
    parts
        .iter()
        .enumerate()
        .map(|(index, part)| {
            let start = if index == 0 {
                part.start_byte
            } else {
                byte_before_chars(text, part.start_byte, overlap_chars)
            };
            let end = part.end_byte;
            Chunk {
                index,
                text: text[start..end].to_owned(),
                numbered_text: numbered_chunk_text(text, start, end),
            }
        })
        .collect()
}

fn byte_before_chars(text: &str, byte: usize, count: usize) -> usize {
    if count == 0 || byte == 0 {
        return byte;
    }
    text[..byte]
        .char_indices()
        .rev()
        .nth(count.saturating_sub(1))
        .map_or(0, |(index, _)| index)
}

fn numbered_chunk_text(text: &str, start: usize, end: usize) -> String {
    paragraphs(text)
        .into_iter()
        .filter_map(|(id, paragraph_start, paragraph_end)| {
            let fragment_start = start.max(paragraph_start);
            let fragment_end = end.min(paragraph_end);
            (fragment_start < fragment_end)
                .then(|| format!("[{id}]\n{}", &text[fragment_start..fragment_end]))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn plan_chapters(chapters: &[ChapterData], options: &SummaryOptions) -> SummaryPlan {
    let mut warnings = Vec::new();
    let mut chunk_count = 0;
    for chapter in chapters {
        let chunks = chunk_text(&chapter.text, options);
        chunk_count += chunks.len();
        let largest = chunks
            .iter()
            .map(|chunk| chunk.numbered_text.chars().count() + 512)
            .max()
            .unwrap_or(0);
        if largest > options.max_context_chars {
            warnings.push(SummaryWarning {
                chapter_id: chapter.id.clone(),
                warning: "context budget is smaller than the prompt plus a planned chunk; this chapter will be reported without silent truncation".to_owned(),
                estimated_chars: largest,
                budget_chars: options.max_context_chars,
            });
        } else if largest.saturating_mul(10) >= options.max_context_chars.saturating_mul(9) {
            warnings.push(SummaryWarning {
                chapter_id: chapter.id.clone(),
                warning: "planned chunk is close to the context budget".to_owned(),
                estimated_chars: largest,
                budget_chars: options.max_context_chars,
            });
        }
    }
    SummaryPlan {
        chapter_count: chapters.len(),
        chunk_count,
        warnings,
    }
}

fn candidate_characters(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for token in text.split(|character: char| {
        character.is_whitespace()
            || matches!(
                character,
                '，' | '。'
                    | '！'
                    | '？'
                    | '；'
                    | '：'
                    | '、'
                    | '"'
                    | '\''
                    | '('
                    | ')'
                    | '（'
                    | '）'
                    | '与'
                    | '和'
                    | '及'
                    | '在'
                    | '将'
                    | '把'
            )
    }) {
        let token = token.trim();
        let length = token.chars().count();
        if (2..=4).contains(&length) && seen.insert(token.to_owned()) {
            result.push(token.to_owned());
        }
        if result.len() >= 8 {
            break;
        }
    }
    result
}

fn non_empty_lines(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect()
}

fn hash_text(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Reasoning compatible gateways can prepend a short planning trace even when
/// the requested response format is JSON.  Parse the first complete JSON
/// value while keeping the downstream schema validation unchanged.
fn parse_json_document<T: DeserializeOwned>(text: &str) -> Result<T, serde_json::Error> {
    let trimmed = text.trim();
    if let Ok(value) = serde_json::from_str(trimmed) {
        return Ok(value);
    }
    let bytes = trimmed.as_bytes();
    for start in 0..bytes.len() {
        if !matches!(bytes[start], b'{' | b'[') {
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
                b'{' | b'[' => depth += 1,
                b'}' | b']' => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                    if depth == 0 {
                        if let Ok(value) = serde_json::from_slice(&bytes[start..=end]) {
                            return Ok(value);
                        }
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    serde_json::from_str(trimmed)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, Sender};
    use std::sync::{Condvar, Mutex};
    use std::time::Duration;

    use tempfile::TempDir;

    use super::*;
    use renovel_text::split::{SplitOptions, preview};

    #[derive(Debug)]
    struct RetryIdentificationModel {
        summary_calls: AtomicUsize,
        identification_calls: AtomicUsize,
    }

    impl SummaryModel for RetryIdentificationModel {
        fn generate(
            &self,
            input: &SummaryModelInput,
        ) -> Result<SummaryModelOutput, SummaryModelError> {
            match input.task {
                SummaryTaskKind::Summary | SummaryTaskKind::RepairSummary => {
                    self.summary_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(SummaryModelOutput {
                        text: r#"{"characters":[],"keyEvents":["事件"],"plot":"剧情"}"#.to_owned(),
                        finish_reason: Some("stop".to_owned()),
                        refusal: None,
                    })
                }
                SummaryTaskKind::Identification | SummaryTaskKind::IdentificationAudit => {
                    let call = self.identification_calls.fetch_add(1, Ordering::SeqCst);
                    if call == 0 {
                        Ok(SummaryModelOutput {
                            text: String::new(),
                            finish_reason: Some("refusal".to_owned()),
                            refusal: Some("mock refusal".to_owned()),
                        })
                    } else {
                        Ok(SummaryModelOutput {
                            text: r#"{"scenes":[]}"#.to_owned(),
                            finish_reason: Some("stop".to_owned()),
                            refusal: None,
                        })
                    }
                }
                SummaryTaskKind::RepairIdentification => Ok(SummaryModelOutput {
                    text: String::new(),
                    finish_reason: Some("refusal".to_owned()),
                    refusal: Some("mock refusal".to_owned()),
                }),
            }
        }
    }

    #[derive(Debug, Default)]
    struct InvalidLocationThenRepairModel {
        repair_calls: AtomicUsize,
    }

    impl SummaryModel for InvalidLocationThenRepairModel {
        fn generate(
            &self,
            input: &SummaryModelInput,
        ) -> Result<SummaryModelOutput, SummaryModelError> {
            let text = match input.task {
                SummaryTaskKind::Summary | SummaryTaskKind::RepairSummary => {
                    r#"{"characters":["林舟"],"keyEvents":["整理地图"],"plot":"剧情"}"#
                }
                SummaryTaskKind::Identification | SummaryTaskKind::IdentificationAudit => {
                    r#"{"scenes":[{"categoryId":"cat","startParagraphId":"p99","endParagraphId":"p99","startQuote":"不存在","endQuote":"不存在","evidence":"待定位"}]}"#
                }
                SummaryTaskKind::RepairIdentification => {
                    self.repair_calls.fetch_add(1, Ordering::SeqCst);
                    r#"{"scenes":[{"categoryId":"cat","startParagraphId":"p2","endParagraphId":"p2","startQuote":"林舟整理地图。","endQuote":"林舟整理地图。","evidence":"已绑定到原文"}]}"#
                }
            };
            Ok(SummaryModelOutput {
                text: text.to_owned(),
                finish_reason: Some("stop".to_owned()),
                refusal: None,
            })
        }
    }

    #[derive(Debug, Default)]
    struct MalformedThenRepairModel {
        summary_calls: AtomicUsize,
        repair_calls: AtomicUsize,
    }

    impl SummaryModel for MalformedThenRepairModel {
        fn generate(
            &self,
            input: &SummaryModelInput,
        ) -> Result<SummaryModelOutput, SummaryModelError> {
            match input.task {
                SummaryTaskKind::Summary => {
                    if self.summary_calls.fetch_add(1, Ordering::SeqCst) == 0 {
                        Ok(SummaryModelOutput {
                            text: r#"{"characters": ["林舟"]"#.to_owned(),
                            finish_reason: Some("stop".to_owned()),
                            refusal: None,
                        })
                    } else {
                        Ok(SummaryModelOutput {
                            text: r#"{"characters": [], "keyEvents": ["事件"], "plot": "剧情"}"#
                                .to_owned(),
                            finish_reason: Some("stop".to_owned()),
                            refusal: None,
                        })
                    }
                }
                SummaryTaskKind::RepairSummary => {
                    self.repair_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(SummaryModelOutput {
                        text: r#"{"characters": ["林舟"], "keyEvents": ["事件"], "plot": "剧情"}"#
                            .to_owned(),
                        finish_reason: Some("stop".to_owned()),
                        refusal: None,
                    })
                }
                SummaryTaskKind::Identification
                | SummaryTaskKind::IdentificationAudit
                | SummaryTaskKind::RepairIdentification => Ok(SummaryModelOutput {
                    text: r#"{"scenes": []}"#.to_owned(),
                    finish_reason: Some("stop".to_owned()),
                    refusal: None,
                }),
            }
        }
    }

    #[derive(Debug, Default)]
    struct ParallelSummaryModel {
        active: AtomicUsize,
        max_active: AtomicUsize,
    }

    #[derive(Debug, Default)]
    struct ConcurrentSliceSummaryModel {
        active: AtomicUsize,
        max_active: AtomicUsize,
        arrivals: Mutex<usize>,
        both_arrived: Condvar,
    }

    impl SummaryModel for ConcurrentSliceSummaryModel {
        fn generate(
            &self,
            input: &SummaryModelInput,
        ) -> Result<SummaryModelOutput, SummaryModelError> {
            let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_active.fetch_max(active, Ordering::SeqCst);
            let mut arrivals = self.arrivals.lock().expect("arrival lock");
            *arrivals += 1;
            self.both_arrived.notify_all();
            let arrivals = self
                .both_arrived
                .wait_timeout_while(arrivals, Duration::from_secs(5), |arrivals| *arrivals < 2)
                .expect("arrival wait")
                .0;
            drop(arrivals);
            self.active.fetch_sub(1, Ordering::SeqCst);

            let text = match input.task {
                SummaryTaskKind::Summary | SummaryTaskKind::RepairSummary => {
                    r#"{"characters":[],"keyEvents":["事件"],"plot":"剧情"}"#
                }
                SummaryTaskKind::Identification
                | SummaryTaskKind::IdentificationAudit
                | SummaryTaskKind::RepairIdentification => r#"{"scenes":[]}"#,
            };
            Ok(SummaryModelOutput {
                text: text.to_owned(),
                finish_reason: Some("stop".to_owned()),
                refusal: None,
            })
        }
    }

    impl SummaryModel for ParallelSummaryModel {
        fn generate(
            &self,
            input: &SummaryModelInput,
        ) -> Result<SummaryModelOutput, SummaryModelError> {
            let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_active.fetch_max(active, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(40));
            self.active.fetch_sub(1, Ordering::SeqCst);
            let text = match input.task {
                SummaryTaskKind::Summary | SummaryTaskKind::RepairSummary => {
                    r#"{"characters":[],"keyEvents":["事件"],"plot":"剧情"}"#
                }
                SummaryTaskKind::Identification
                | SummaryTaskKind::IdentificationAudit
                | SummaryTaskKind::RepairIdentification => r#"{"scenes":[]}"#,
            };
            Ok(SummaryModelOutput {
                text: text.to_owned(),
                finish_reason: Some("stop".to_owned()),
                refusal: None,
            })
        }
    }

    #[derive(Debug, Default)]
    struct PrioritySummaryModel {
        calls: Mutex<Vec<String>>,
    }

    impl SummaryModel for PrioritySummaryModel {
        fn generate(
            &self,
            input: &SummaryModelInput,
        ) -> Result<SummaryModelOutput, SummaryModelError> {
            let phase = match input.task {
                SummaryTaskKind::Summary | SummaryTaskKind::RepairSummary => "summary",
                SummaryTaskKind::Identification
                | SummaryTaskKind::IdentificationAudit
                | SummaryTaskKind::RepairIdentification => "identification",
            };
            self.calls
                .lock()
                .expect("priority call log")
                .push(format!("{}:{phase}", input.chapter_id));
            let text = if phase == "summary" {
                r#"{"characters":[],"keyEvents":["事件"],"plot":"剧情"}"#
            } else {
                r#"{"scenes":[]}"#
            };
            Ok(SummaryModelOutput {
                text: text.to_owned(),
                finish_reason: Some("stop".to_owned()),
                refusal: None,
            })
        }
    }

    #[derive(Debug, Default)]
    struct RegenerationFailureModel {
        calls: AtomicUsize,
    }

    impl SummaryModel for RegenerationFailureModel {
        fn generate(
            &self,
            input: &SummaryModelInput,
        ) -> Result<SummaryModelOutput, SummaryModelError> {
            let call = self.calls.fetch_add(1, Ordering::SeqCst);
            if call >= 2 {
                return Ok(SummaryModelOutput {
                    text: String::new(),
                    finish_reason: Some("refusal".to_owned()),
                    refusal: Some("regeneration failed".to_owned()),
                });
            }
            let text = match input.task {
                SummaryTaskKind::Summary | SummaryTaskKind::RepairSummary => {
                    r#"{"characters":[],"keyEvents":["事件"],"plot":"剧情"}"#
                }
                SummaryTaskKind::Identification
                | SummaryTaskKind::IdentificationAudit
                | SummaryTaskKind::RepairIdentification => r#"{"scenes":[]}"#,
            };
            Ok(SummaryModelOutput {
                text: text.to_owned(),
                finish_reason: Some("stop".to_owned()),
                refusal: None,
            })
        }
    }

    #[derive(Debug, Default)]
    struct BatchFailureModel;

    impl SummaryModel for BatchFailureModel {
        fn generate(
            &self,
            input: &SummaryModelInput,
        ) -> Result<SummaryModelOutput, SummaryModelError> {
            if input.chapter_id == "chapter-0"
                && matches!(
                    input.task,
                    SummaryTaskKind::Identification
                        | SummaryTaskKind::IdentificationAudit
                        | SummaryTaskKind::RepairIdentification
                )
            {
                return Err(SummaryModelError::Transport(
                    "mock identification timeout".to_owned(),
                ));
            }
            let text = match input.task {
                SummaryTaskKind::Summary | SummaryTaskKind::RepairSummary => {
                    r#"{"characters":[],"keyEvents":["事件"],"plot":"剧情"}"#
                }
                SummaryTaskKind::Identification
                | SummaryTaskKind::IdentificationAudit
                | SummaryTaskKind::RepairIdentification => r#"{"scenes":[]}"#,
            };
            Ok(SummaryModelOutput {
                text: text.to_owned(),
                finish_reason: Some("stop".to_owned()),
                refusal: None,
            })
        }
    }

    #[derive(Debug)]
    struct StagedSummaryModel {
        identification_started: Sender<()>,
        release_identification: Mutex<Receiver<()>>,
    }

    impl SummaryModel for StagedSummaryModel {
        fn generate(
            &self,
            input: &SummaryModelInput,
        ) -> Result<SummaryModelOutput, SummaryModelError> {
            if matches!(
                input.task,
                SummaryTaskKind::Identification | SummaryTaskKind::RepairIdentification
            ) {
                self.identification_started
                    .send(())
                    .expect("identification observer");
                self.release_identification
                    .lock()
                    .expect("release lock")
                    .recv()
                    .expect("release identification");
            }
            let text = match input.task {
                SummaryTaskKind::Summary | SummaryTaskKind::RepairSummary => {
                    r#"{"characters":["林舟"],"keyEvents":["整理地图"],"plot":"剧情"}"#
                }
                SummaryTaskKind::Identification
                | SummaryTaskKind::IdentificationAudit
                | SummaryTaskKind::RepairIdentification => r#"{"scenes":[]}"#,
            };
            Ok(SummaryModelOutput {
                text: text.to_owned(),
                finish_reason: Some("stop".to_owned()),
                refusal: None,
            })
        }
    }

    #[derive(Debug)]
    struct CancellationAwareSummaryModel {
        started: Sender<()>,
    }

    impl SummaryModel for CancellationAwareSummaryModel {
        fn generate(
            &self,
            _input: &SummaryModelInput,
        ) -> Result<SummaryModelOutput, SummaryModelError> {
            unreachable!("the cancellation-aware test model must receive a token")
        }

        fn generate_with_cancellation(
            &self,
            _input: &SummaryModelInput,
            cancellation: &CancellationToken,
        ) -> Result<SummaryModelOutput, SummaryModelError> {
            self.started.send(()).expect("model started");
            while !cancellation.is_cancelled() {
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(SummaryModelError::Cancelled)
        }
    }

    fn fixture() -> (TempDir, Arc<Storage>, EntityId, EntityId) {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("summary.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let project = storage.create_project("summary fixture").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let text = "Chapter 1\n林舟整理地图。\nChapter 2\n周宁等待雨停。";
        storage
            .append_source_revision(source.id, 0, text.as_bytes(), "UTF-8")
            .expect("source revision");
        let split = preview(text, &SplitOptions::default())
            .expect("split preview")
            .confirm()
            .expect("split confirmation");
        let nodes = serde_json::to_vec(&split).expect("split JSON");
        storage
            .append_split_revision(
                source.id,
                1,
                "summary-fixture",
                "{}",
                &nodes,
                split.nodes.len() as i64,
                split.chapter_count as i64,
            )
            .expect("split revision");
        (directory, storage, project.id, source.id)
    }
    #[test]
    fn chunk_plan_covers_long_chapters_without_gaps() {
        let text = "甲".repeat(30_000);
        let options = SummaryOptions {
            max_chunk_chars: 1_000,
            overlap_chars: 100,
            ..SummaryOptions::default()
        };
        let chunks = chunk_text(&text, &options);
        let reconstructed: String = chunks.iter().map(|chunk| chunk.text.as_str()).collect();
        assert!(chunks.len() > 20);
        assert!(reconstructed.len() > text.len());
        assert_eq!(chunks.first().expect("first").text, &text[..1_000 * 3]);
        assert_eq!(chunks.last().expect("last").text.chars().last(), Some('甲'));
    }

    #[test]
    fn identification_parts_reserve_summary_and_keep_natural_boundaries() {
        let text =
            "甲".repeat(4_000) + "。" + &"乙".repeat(4_000) + "。" + &"丙".repeat(4_000) + "。";
        let options = SummaryOptions {
            max_chunk_chars: 12_000,
            max_context_chars: 16_000,
            overlap_chars: 0,
            ..SummaryOptions::default()
        };
        let chunks = chunks_for_model(&text, &options, 4_096);
        assert!(chunks.len() >= 2);
        assert!(chunks.iter().all(|chunk| {
            chunk
                .text
                .chars()
                .count()
                .max(chunk.numbered_text.chars().count())
                + 4_096
                + MODEL_INPUT_FIXED_CHARS
                <= options.max_context_chars
        }));
        assert!(chunks.iter().all(|chunk| {
            chunk.text.starts_with("甲")
                || chunk.text.starts_with("乙")
                || chunk.text.starts_with("丙")
        }));
        let total: usize = chunks.iter().map(|chunk| chunk.text.chars().count()).sum();
        assert_eq!(total, text.chars().count());
        let lengths = chunks
            .iter()
            .map(|chunk| chunk.text.chars().count())
            .collect::<Vec<_>>();
        assert!(
            lengths
                .iter()
                .max()
                .unwrap()
                .abs_diff(*lengths.iter().min().unwrap())
                < 2_000
        );
    }

    #[test]
    fn summary_run_refills_a_parallel_worker_pool() {
        let (_directory, storage, project_id, source_id) = fixture();
        let model = Arc::new(ParallelSummaryModel::default());
        let service = SummaryService::with_model(storage, model.clone());
        let run = service
            .start(
                project_id,
                SummaryRunRequest {
                    source_id,
                    source_revision: 1,
                    split_revision: 1,
                    snapshot_json: r#"{"concurrency":2}"#.to_owned(),
                    idempotency_key: "summary-parallel".to_owned(),
                    options: SummaryOptions::default(),
                },
            )
            .expect("run");

        let result = service.run(run.id).expect("parallel run");
        assert_eq!(result.chapters.len(), 2);
        assert!(
            result
                .chapters
                .iter()
                .all(|chapter| chapter.status == "succeeded")
        );
        assert!(model.max_active.load(Ordering::SeqCst) >= 2);
    }

    #[test]
    fn current_automatic_mode_allows_parallel_slices_on_a_legacy_semi_run() {
        let (_directory, storage, project_id, source_id) = fixture();
        let model = Arc::new(ConcurrentSliceSummaryModel::default());
        let service = SummaryService::with_model(storage, model.clone());
        let run = service
            .start(
                project_id,
                SummaryRunRequest {
                    source_id,
                    source_revision: 1,
                    split_revision: 1,
                    snapshot_json: r#"{"mode":"semi_automatic","concurrency":2,"templateId":"frozen-template"}"#.to_owned(),
                    idempotency_key: "legacy-semi-auto-resume".to_owned(),
                    options: SummaryOptions::default(),
                },
            )
            .expect("legacy semi-automatic run");

        let run_id = run.id;
        let chapter_zero = service.clone();
        let first = thread::spawn(move || {
            chapter_zero.run_stage_for_chapters_with_mode(
                run_id,
                SummaryProcessStage::Summary,
                &["chapter-0".to_owned()],
                Some(true),
            )
        });
        let chapter_one = service.clone();
        let second = thread::spawn(move || {
            chapter_one.run_stage_for_chapters_with_mode(
                run_id,
                SummaryProcessStage::Summary,
                &["chapter-1".to_owned()],
                Some(true),
            )
        });

        assert!(first.join().expect("first worker").is_ok());
        assert!(second.join().expect("second worker").is_ok());
        assert!(model.max_active.load(Ordering::SeqCst) >= 2);
        let unchanged = service
            .storage()
            .get_summary_run(run_id)
            .expect("run snapshot");
        let snapshot: Value =
            serde_json::from_str(&unchanged.snapshot_json).expect("snapshot JSON");
        assert_eq!(snapshot["mode"], "semi_automatic");
        assert_eq!(snapshot["templateId"], "frozen-template");
    }

    #[test]
    fn stopping_an_inflight_model_cancels_the_call_and_releases_the_lock() {
        let (_directory, storage, project_id, source_id) = fixture();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let service = SummaryService::with_model(
            Arc::clone(&storage),
            Arc::new(CancellationAwareSummaryModel {
                started: started_tx,
            }),
        );
        let run = service
            .start(
                project_id,
                SummaryRunRequest {
                    source_id,
                    source_revision: 1,
                    split_revision: 1,
                    snapshot_json: r#"{"concurrency":1}"#.to_owned(),
                    idempotency_key: "summary-cancellation".to_owned(),
                    options: SummaryOptions::default(),
                },
            )
            .expect("run");
        let worker_service = service.clone();
        let worker = std::thread::spawn(move || worker_service.run(run.id));

        started_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("provider call started");
        let requested = service.stop(run.id).expect("stop");
        assert!(matches!(requested.status.as_str(), "stopping" | "paused"));
        let result = worker.join().expect("worker join").expect("paused result");
        assert_eq!(result.run.status, "paused");
        assert!(
            storage
                .project_operation_lock(project_id)
                .expect("operation lock")
                .is_none(),
            "a cancelled provider call must release the settings lock"
        );
    }

    #[test]
    fn automatic_summary_queue_prioritizes_identification_before_summary() {
        let (_directory, storage, project_id, source_id) = fixture();
        let model = Arc::new(PrioritySummaryModel::default());
        let model_for_service: Arc<dyn SummaryModel> = model.clone();
        let service = SummaryService::with_model(Arc::clone(&storage), model_for_service);
        let run = service
            .start(
                project_id,
                SummaryRunRequest {
                    source_id,
                    source_revision: 1,
                    split_revision: 1,
                    snapshot_json: r#"{"mode":"automatic","concurrency":1}"#.to_owned(),
                    idempotency_key: "summary-priority".to_owned(),
                    options: SummaryOptions::default(),
                },
            )
            .expect("run");
        let chapter = storage
            .get_summary_chapter_by_id(run.id, "chapter-0")
            .expect("chapter");
        storage
            .append_summary_revision(
                chapter.id,
                "succeeded",
                "failed",
                "failed",
                Some(r#"{"characters":[],"keyEvents":["旧总结"],"plot":"旧剧情"}"#),
                None,
                Some("provider_error"),
                Some("旧识别失败"),
                true,
            )
            .expect("failed identification checkpoint");

        service.run(run.id).expect("automatic run");
        let calls = model.calls.lock().expect("calls").clone();
        assert_eq!(
            calls.first().map(String::as_str),
            Some("chapter-0:identification")
        );
        let chapter_one_summary = calls
            .iter()
            .position(|call| call == "chapter-1:summary")
            .expect("chapter one summary call");
        assert!(
            calls[..chapter_one_summary]
                .iter()
                .all(|call| call == "chapter-0:identification")
        );
    }

    #[test]
    fn resumed_summary_run_uses_latest_project_concurrency() {
        let (_directory, storage, project_id, source_id) = fixture();
        let model = Arc::new(ParallelSummaryModel::default());
        let service = SummaryService::with_model(Arc::clone(&storage), model.clone());
        let run = service
            .start(
                project_id,
                SummaryRunRequest {
                    source_id,
                    source_revision: 1,
                    split_revision: 1,
                    snapshot_json: r#"{"mode":"automatic","concurrency":1}"#.to_owned(),
                    idempotency_key: "summary-concurrency-restart".to_owned(),
                    options: SummaryOptions::default(),
                },
            )
            .expect("run");

        // Pause first so a settings edit is a legal durable operation, then
        // change only the scheduling limit. Source/model/template inputs in
        // the run snapshot remain frozen while the resumed worker sees 3.
        storage.request_summary_stop(run.id).expect("stop");
        storage.settle_summary_stop(run.id).expect("pause");
        let settings = storage
            .get_or_create_project_settings(project_id)
            .expect("settings");
        storage
            .save_project_settings(
                project_id,
                settings.revision,
                &settings.base_json,
                &settings.ai_json,
                r#"{"concurrency":3}"#,
                &settings.config_json,
                &[],
            )
            .expect("save concurrency");

        service.continue_run(run.id).expect("continue");
        let result = service.run(run.id).expect("resumed run");
        assert_eq!(result.chapters.len(), 2);
        assert!(
            model.max_active.load(Ordering::SeqCst) >= 2,
            "the resumed run must use the latest project pool instead of the frozen value 1"
        );
    }

    #[test]
    fn project_concurrency_is_isolated_between_settings_rows() {
        let (_directory, storage, project_one, _source_id) = fixture();
        let project_two = storage
            .create_project("summary concurrency two")
            .expect("project");
        let settings_one = storage
            .get_or_create_project_settings(project_one)
            .expect("settings one");
        let settings_two = storage
            .get_or_create_project_settings(project_two.id)
            .expect("settings two");
        storage
            .save_project_settings(
                project_one,
                settings_one.revision,
                &settings_one.base_json,
                &settings_one.ai_json,
                r#"{"concurrency":3}"#,
                &settings_one.config_json,
                &[],
            )
            .expect("save one");
        storage
            .save_project_settings(
                project_two.id,
                settings_two.revision,
                &settings_two.base_json,
                &settings_two.ai_json,
                r#"{"concurrency":1}"#,
                &settings_two.config_json,
                &[],
            )
            .expect("save two");

        let frozen_snapshot = serde_json::json!({ "mode": "automatic", "concurrency": 1 });
        assert_eq!(
            project_concurrency(&storage, project_one, &frozen_snapshot),
            3
        );
        assert_eq!(
            project_concurrency(&storage, project_two.id, &frozen_snapshot),
            1
        );
    }

    #[test]
    fn summary_stage_publishes_without_identification_until_phase_two() {
        let (_directory, storage, project_id, source_id) = fixture();
        let model = Arc::new(RetryIdentificationModel {
            summary_calls: AtomicUsize::new(0),
            identification_calls: AtomicUsize::new(0),
        });
        let service = SummaryService::with_model(storage.clone(), model.clone());
        let run = service
            .start(
                project_id,
                SummaryRunRequest {
                    source_id,
                    source_revision: 1,
                    split_revision: 1,
                    snapshot_json: r#"{"mode":"semi_automatic"}"#.to_owned(),
                    idempotency_key: "summary-phase-boundary".to_owned(),
                    options: SummaryOptions::default(),
                },
            )
            .expect("run");

        let summary = service
            .run_stage(run.id, SummaryProcessStage::Summary)
            .expect("summary stage");
        assert_eq!(model.summary_calls.load(Ordering::SeqCst), 2);
        assert_eq!(model.identification_calls.load(Ordering::SeqCst), 0);
        assert_eq!(summary.run.status, "completed");
        assert!(summary.chapters.iter().all(|chapter| {
            chapter.summary_status == "succeeded" && chapter.identification_status == "queued"
        }));

        let identification = service
            .run_stage(run.id, SummaryProcessStage::Identification)
            .expect("identification stage");
        assert!(model.identification_calls.load(Ordering::SeqCst) > 0);
        assert_eq!(model.summary_calls.load(Ordering::SeqCst), 2);
        assert!(identification.chapters.iter().all(|chapter| {
            chapter.summary_status == "succeeded"
                && matches!(
                    chapter.identification_status.as_str(),
                    "refused" | "succeeded"
                )
        }));
    }

    #[test]
    fn identification_stage_requires_a_completed_summary() {
        let (_directory, storage, project_id, source_id) = fixture();
        let service =
            SummaryService::with_model(storage, Arc::new(ParallelSummaryModel::default()));
        let run = service
            .start(
                project_id,
                SummaryRunRequest {
                    source_id,
                    source_revision: 1,
                    split_revision: 1,
                    snapshot_json: "{}".to_owned(),
                    idempotency_key: "identification-prerequisite".to_owned(),
                    options: SummaryOptions::default(),
                },
            )
            .expect("run");
        assert!(matches!(
            service.run_stage(run.id, SummaryProcessStage::Identification),
            Err(SummaryError::IdentificationPrerequisite(_))
        ));
    }

    #[test]
    fn response_classification_distinguishes_empty_truncated_and_refused() {
        let empty = SummaryModelOutput {
            text: String::new(),
            finish_reason: Some("stop".to_owned()),
            refusal: None,
        };
        assert!(matches!(
            parse_summary_output(&empty, 100),
            Err(OutputFailure {
                kind: SummaryFailureKind::Empty,
                ..
            })
        ));
        let truncated = SummaryModelOutput {
            text: "{}".to_owned(),
            finish_reason: Some("length".to_owned()),
            refusal: None,
        };
        assert!(matches!(
            parse_summary_output(&truncated, 100),
            Err(OutputFailure {
                kind: SummaryFailureKind::Truncated,
                ..
            })
        ));
        let refused = SummaryModelOutput {
            text: String::new(),
            finish_reason: Some("refusal".to_owned()),
            refusal: Some("blocked".to_owned()),
        };
        assert!(matches!(
            parse_summary_output(&refused, 100),
            Err(OutputFailure {
                kind: SummaryFailureKind::Refused,
                ..
            })
        ));
    }

    #[test]
    fn reasoning_prefix_before_json_is_accepted_after_schema_validation() {
        let output = SummaryModelOutput {
            text: "**planning**\n{\"characters\":[],\"keyEvents\":[\"事件\"],\"plot\":\"剧情\"}"
                .to_owned(),
            finish_reason: Some("completed".to_owned()),
            refusal: None,
        };
        let parsed = parse_summary_output(&output, 500).expect("embedded JSON");
        assert_eq!(parsed.key_events, vec!["事件"]);
    }

    #[test]
    fn identification_ignores_legacy_display_category_name() {
        let output = SummaryModelOutput {
            text: r#"{"scenes":[{"categoryId":"cat","categoryName":"展示名称","expandDescription":"展示证据","description":"旧版描述","startParagraphId":"p1","endParagraphId":"p1","startQuote":"第一段","endQuote":"第一段","evidence":"原文证据"}]}"#.to_owned(),
            finish_reason: Some("stop".to_owned()),
            refusal: None,
        };
        let parsed =
            parse_identification_output(&output, 1_000).expect("display metadata is ignored");
        assert_eq!(parsed.scenes.len(), 1);
        assert_eq!(parsed.scenes[0].category_id, "cat");
    }

    #[test]
    fn identification_still_rejects_unrecognized_contract_fields() {
        let output = SummaryModelOutput {
            text: r#"{"scenes":[{"categoryId":"cat","startParagraphId":"p1","endParagraphId":"p1","startQuote":"第一段","endQuote":"第一段","evidence":"原文证据","unexpected":"不要接受"}]}"#.to_owned(),
            finish_reason: Some("stop".to_owned()),
            refusal: None,
        };
        assert!(matches!(
            parse_identification_output(&output, 1_000),
            Err(OutputFailure {
                kind: SummaryFailureKind::SchemaError,
                ..
            })
        ));
    }

    #[test]
    fn malformed_summary_is_repaired_once_and_empty_character_lists_are_valid() {
        let (_directory, storage, project_id, source_id) = fixture();
        let model = Arc::new(MalformedThenRepairModel::default());
        let service = SummaryService::with_model(storage.clone(), model.clone());
        let run = service
            .start(
                project_id,
                SummaryRunRequest {
                    source_id,
                    source_revision: 1,
                    split_revision: 1,
                    snapshot_json: r#"{"model":"repair-test"}"#.to_owned(),
                    idempotency_key: "summary-repair".to_owned(),
                    options: SummaryOptions {
                        max_chunk_chars: 10_000,
                        overlap_chars: 10,
                        max_context_chars: 12_000,
                        max_output_chars: 10_000,
                    },
                },
            )
            .expect("run");
        let task = service
            .process_chapter(run.id, "chapter-0")
            .expect("chapter");
        assert_eq!(task.summary_status, "succeeded");
        let current = storage
            .current_summary_revision(task.id)
            .expect("current revision")
            .expect("revision");
        assert_eq!(
            serde_json::from_str::<ChapterSummary>(
                current.summary_json.as_deref().expect("summary JSON")
            )
            .expect("summary schema")
            .characters,
            vec!["林舟"]
        );
        assert_eq!(model.summary_calls.load(Ordering::SeqCst), 1);
        assert_eq!(model.repair_calls.load(Ordering::SeqCst), 1);
        assert!(
            storage
                .list_summary_attempts(task.id)
                .expect("attempts")
                .iter()
                .any(|attempt| attempt.stage == "repair_summary" && attempt.status == "started")
        );
    }

    #[test]
    fn batch_continues_after_provider_failure_and_reconciles_terminal_statuses() {
        let (_directory, storage, project_id, source_id) = fixture();
        let service = SummaryService::with_model(storage.clone(), Arc::new(BatchFailureModel));
        let run = service
            .start(
                project_id,
                SummaryRunRequest {
                    source_id,
                    source_revision: 1,
                    split_revision: 1,
                    snapshot_json: r#"{"model":"batch-failure"}"#.to_owned(),
                    idempotency_key: "summary-batch-failure".to_owned(),
                    options: SummaryOptions {
                        max_chunk_chars: 10_000,
                        overlap_chars: 10,
                        max_context_chars: 12_000,
                        max_output_chars: 10_000,
                    },
                },
            )
            .expect("run");

        let result = service.run(run.id).expect("batch run");
        assert_eq!(result.run.status, "completed_with_issues");
        assert_eq!(result.chapters.len(), 2);
        let first = result
            .chapters
            .iter()
            .find(|task| task.chapter_id == "chapter-0")
            .expect("failed chapter");
        assert_eq!(first.status, "failed");
        assert_eq!(first.error_kind.as_deref(), Some("provider_error"));
        let second = result
            .chapters
            .iter()
            .find(|task| task.chapter_id == "chapter-1")
            .expect("remaining chapter");
        assert_eq!(second.status, "succeeded");
        assert!(result.chapters.iter().all(|task| task.status != "queued"));
    }

    #[test]
    fn summary_revision_is_visible_while_identification_is_in_flight() {
        let (_directory, storage, project_id, source_id) = fixture();
        let (identification_started_tx, identification_started_rx) = std::sync::mpsc::channel();
        let (release_identification_tx, release_identification_rx) = std::sync::mpsc::channel();
        let model = Arc::new(StagedSummaryModel {
            identification_started: identification_started_tx,
            release_identification: Mutex::new(release_identification_rx),
        });
        let service = SummaryService::with_model(storage.clone(), model);
        let run = service
            .start(
                project_id,
                SummaryRunRequest {
                    source_id,
                    source_revision: 1,
                    split_revision: 1,
                    snapshot_json: r#"{"concurrency":1}"#.to_owned(),
                    idempotency_key: "summary-visible-before-identification".to_owned(),
                    options: SummaryOptions {
                        max_chunk_chars: 10_000,
                        overlap_chars: 10,
                        max_context_chars: 12_000,
                        max_output_chars: 10_000,
                    },
                },
            )
            .expect("run");
        let worker_service = service.clone();
        let worker = std::thread::spawn(move || {
            worker_service
                .process_chapter(run.id, "chapter-0")
                .expect("staged chapter")
        });

        identification_started_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("identification started");
        let task = storage
            .get_summary_chapter_by_id(run.id, "chapter-0")
            .expect("task");
        assert_eq!(task.summary_status, "succeeded");
        assert_eq!(task.identification_status, "processing");
        assert_eq!(task.status, "processing");
        let revision = storage
            .current_summary_revision(task.id)
            .expect("current revision")
            .expect("summary revision");
        assert_eq!(revision.status, "processing");
        assert_eq!(revision.summary_status, "succeeded");
        assert_eq!(revision.identification_status, "processing");
        assert!(revision.summary_json.is_some());
        assert!(revision.identification_json.is_none());

        release_identification_tx
            .send(())
            .expect("release identification");
        let completed = worker.join().expect("worker join");
        assert_eq!(completed.status, "succeeded");
        assert_eq!(completed.identification_status, "succeeded");
    }

    #[test]
    fn plan_reports_context_budget_warnings_before_processing() {
        let (_directory, storage, _project_id, source_id) = fixture();
        let service = SummaryService::new(storage);
        let plan = service
            .plan(&SummaryRunRequest {
                source_id,
                source_revision: 1,
                split_revision: 1,
                snapshot_json: "{}".to_owned(),
                idempotency_key: "plan-warning".to_owned(),
                options: SummaryOptions {
                    max_chunk_chars: 64,
                    overlap_chars: 4,
                    max_context_chars: 128,
                    max_output_chars: 2_000,
                },
            })
            .expect("plan");
        assert_eq!(plan.chapter_count, 2);
        assert!(plan.chunk_count >= plan.chapter_count);
        assert_eq!(plan.warnings.len(), plan.chapter_count);
        assert!(
            plan.warnings
                .iter()
                .all(|warning| warning.estimated_chars > warning.budget_chars)
        );
    }

    #[test]
    fn failed_regeneration_keeps_the_previous_current_revision() {
        let (_directory, storage, project_id, source_id) = fixture();
        let model = Arc::new(RegenerationFailureModel::default());
        let service = SummaryService::with_model(storage.clone(), model);
        let run = service
            .start(
                project_id,
                SummaryRunRequest {
                    source_id,
                    source_revision: 1,
                    split_revision: 1,
                    snapshot_json: "{}".to_owned(),
                    idempotency_key: "summary-regeneration".to_owned(),
                    options: SummaryOptions::default(),
                },
            )
            .expect("run");
        let first = service
            .process_chapter(run.id, "chapter-0")
            .expect("first chapter");
        let first_revision = first.current_revision_id.expect("first revision");
        let regenerated = service
            .regenerate_chapter(run.id, "chapter-0")
            .expect("regeneration response");
        assert_eq!(regenerated.status, "failed");
        assert_eq!(regenerated.error_kind.as_deref(), Some("refused"));
        assert_eq!(regenerated.current_revision_id, Some(first_revision));
        assert_eq!(
            storage
                .list_summary_revisions(first.id)
                .expect("history")
                .len(),
            3
        );
    }

    #[test]
    fn source_evidence_maps_to_utf8_byte_ranges_and_marks_unknown_ids_for_review() {
        let text = "第一段\n第二段\n";
        let scene = SceneEvidence {
            category_id: "cat".to_owned(),
            start_paragraph_id: "p1".to_owned(),
            end_paragraph_id: "p2".to_owned(),
            start_quote: "第一段".to_owned(),
            end_quote: "第二段".to_owned(),
            evidence: "两段".to_owned(),
        };
        let located = locate_scenes(text, vec![scene], &hash_text(text));
        assert_eq!(located.scenes[0].start_byte, Some(0));
        assert_eq!(located.scenes[0].end_byte, Some("第一段\n第二段".len()));
        let unknown = SceneEvidence {
            category_id: "cat".to_owned(),
            start_paragraph_id: "p9".to_owned(),
            end_paragraph_id: "p9".to_owned(),
            start_quote: "x".to_owned(),
            end_quote: "x".to_owned(),
            evidence: "?".to_owned(),
        };
        assert!(locate_scenes(text, vec![unknown], &hash_text(text)).scenes[0].review_required);
        let reversed = SceneEvidence {
            category_id: "cat".to_owned(),
            start_paragraph_id: "p1".to_owned(),
            end_paragraph_id: "p1".to_owned(),
            start_quote: "段".to_owned(),
            end_quote: "第".to_owned(),
            evidence: "反向".to_owned(),
        };
        let reversed = locate_scenes(text, vec![reversed], &hash_text(text)).scenes[0].clone();
        assert!(reversed.review_required);
        assert_eq!(reversed.start_byte, None);
        assert_eq!(reversed.end_byte, None);
    }

    #[test]
    fn duplicate_scene_windows_keep_the_most_specific_category() {
        let mut scenes = vec![
            SceneEvidence {
                category_id: "cat_1775000000002".to_owned(),
                start_paragraph_id: "p4".to_owned(),
                end_paragraph_id: "p9".to_owned(),
                start_quote: "身体".to_owned(),
                end_quote: "身体".to_owned(),
                evidence: "观察".to_owned(),
            },
            SceneEvidence {
                category_id: "cat_1775000000008".to_owned(),
                start_paragraph_id: "p4".to_owned(),
                end_paragraph_id: "p9".to_owned(),
                start_quote: "诡异".to_owned(),
                end_quote: "诡异".to_owned(),
                evidence: "超自然接触".to_owned(),
            },
            SceneEvidence {
                category_id: "cat_1775000000002".to_owned(),
                start_paragraph_id: "p10".to_owned(),
                end_paragraph_id: "p10".to_owned(),
                start_quote: "另一段".to_owned(),
                end_quote: "另一段".to_owned(),
                evidence: "独立窗口".to_owned(),
            },
        ];
        deduplicate_scene_evidence(&mut scenes, None);
        assert_eq!(scenes.len(), 2);
        assert_eq!(scenes[0].category_id, "cat_1775000000008");
        assert_eq!(scenes[1].start_paragraph_id, "p10");
    }

    #[test]
    fn duplicate_scene_window_prefers_unique_anchor_over_ambiguous_specific_category() {
        let text = "Begin. Contact. Middle. Contact. Finish.";
        let mut scenes = vec![
            SceneEvidence {
                category_id: "generic".to_owned(),
                start_paragraph_id: "p1".to_owned(),
                end_paragraph_id: "p1".to_owned(),
                start_quote: "Begin.".to_owned(),
                end_quote: "Finish.".to_owned(),
                evidence: "unique primary anchor".to_owned(),
            },
            SceneEvidence {
                category_id: "cat_1775000000008".to_owned(),
                start_paragraph_id: "p1".to_owned(),
                end_paragraph_id: "p1".to_owned(),
                start_quote: "Contact.".to_owned(),
                end_quote: "Contact.".to_owned(),
                evidence: "ambiguous audit anchor".to_owned(),
            },
        ];
        let ambiguous = scenes[1].clone();
        assert!(
            locate_scenes(text, vec![ambiguous], &hash_text(text)).scenes[0].review_required,
            "repeated quotes remain review-required when no unique alternative exists"
        );

        deduplicate_scene_evidence(&mut scenes, Some(text));

        assert_eq!(scenes.len(), 1);
        assert_eq!(scenes[0].category_id, "generic");
        let located = locate_scenes(text, scenes, &hash_text(text));
        assert!(!located.scenes[0].review_required);
        assert_eq!(located.scenes[0].start_byte, Some(0));
        assert_eq!(located.scenes[0].end_byte, Some(text.len()));
    }

    #[test]
    fn identification_failure_retries_without_repeating_a_successful_summary() {
        let (_directory, storage, project_id, source_id) = fixture();
        let model = Arc::new(RetryIdentificationModel {
            summary_calls: AtomicUsize::new(0),
            identification_calls: AtomicUsize::new(0),
        });
        let service = SummaryService::with_model(storage.clone(), model.clone());
        let run = service
            .start(
                project_id,
                SummaryRunRequest {
                    source_id,
                    source_revision: 1,
                    split_revision: 1,
                    snapshot_json: r#"{"model":"mock"}"#.to_owned(),
                    idempotency_key: "summary-retry".to_owned(),
                    options: SummaryOptions {
                        max_chunk_chars: 10_000,
                        overlap_chars: 10,
                        max_context_chars: 12_000,
                        max_output_chars: 10_000,
                    },
                },
            )
            .expect("run");
        let first = service
            .process_chapter(run.id, "chapter-0")
            .expect("first chapter");
        assert_eq!(first.summary_status, "succeeded");
        assert_eq!(first.identification_status, "refused");
        assert_eq!(model.summary_calls.load(Ordering::SeqCst), 1);
        // The user-facing retry endpoint calls regenerate_chapter.  It must
        // take the identification-only path when the existing summary is
        // still valid, otherwise every retry repeats the expensive summary
        // request that already succeeded.
        let second = service
            .regenerate_chapter(run.id, "chapter-0")
            .expect("identification retry");
        assert_eq!(second.summary_status, "succeeded");
        assert_eq!(second.identification_status, "succeeded");
        assert_eq!(model.summary_calls.load(Ordering::SeqCst), 1);
        assert_eq!(model.identification_calls.load(Ordering::SeqCst), 3);
        assert_eq!(
            storage
                .list_summary_revisions(first.id)
                .expect("history")
                .len(),
            4
        );
    }

    #[test]
    fn invalid_scene_locations_are_repaired_during_identification() {
        let (_directory, storage, project_id, source_id) = fixture();
        let model = Arc::new(InvalidLocationThenRepairModel::default());
        let service = SummaryService::with_model(storage.clone(), model.clone());
        let run = service
            .start(
                project_id,
                SummaryRunRequest {
                    source_id,
                    source_revision: 1,
                    split_revision: 1,
                    snapshot_json: r#"{"model":"mock"}"#.to_owned(),
                    idempotency_key: "summary-location-repair".to_owned(),
                    options: SummaryOptions {
                        max_chunk_chars: 10_000,
                        overlap_chars: 10,
                        max_context_chars: 16_000,
                        max_output_chars: 10_000,
                    },
                },
            )
            .expect("run");
        let chapter = service
            .process_chapter(run.id, "chapter-0")
            .expect("chapter");
        assert_eq!(chapter.summary_status, "succeeded");
        assert_eq!(chapter.identification_status, "succeeded");
        assert_eq!(model.repair_calls.load(Ordering::SeqCst), 1);
        let revision = storage
            .current_summary_revision(chapter.id)
            .expect("current revision")
            .expect("revision");
        let identification = revision
            .identification_json
            .as_deref()
            .and_then(|value| serde_json::from_str::<LocatedSceneAssessment>(value).ok())
            .expect("located identification");
        assert_eq!(identification.scenes.len(), 1);
        assert!(!identification.scenes[0].review_required);
        assert_eq!(
            identification.scenes[0].start_byte,
            Some("Chapter 1\n".len())
        );
        assert!(
            storage
                .list_summary_attempts(chapter.id)
                .expect("attempts")
                .iter()
                .any(|attempt| attempt.stage == "repair_identification"
                    && attempt.status == "succeeded")
        );
    }

    #[test]
    fn ordered_display_is_independent_of_completion_order_and_keeps_snapshot_hashes() {
        let (_directory, storage, project_id, source_id) = fixture();
        let service = SummaryService::new(storage.clone());
        let run = service
            .start(
                project_id,
                SummaryRunRequest {
                    source_id,
                    source_revision: 1,
                    split_revision: 1,
                    snapshot_json: r#"{"model":"mock","revision":1}"#.to_owned(),
                    idempotency_key: "summary-order".to_owned(),
                    options: SummaryOptions::default(),
                },
            )
            .expect("run");
        service
            .process_chapter(run.id, "chapter-1")
            .expect("second");
        let first = service.process_chapter(run.id, "chapter-0").expect("first");
        let repeated = service
            .process_chapter(run.id, "chapter-0")
            .expect("idempotent repeat");
        assert_eq!(repeated.current_revision_id, first.current_revision_id);
        assert_eq!(
            storage
                .list_summary_revisions(first.id)
                .expect("history")
                .len(),
            2
        );
        let result = service.check(run.id).expect("check");
        assert_eq!(
            result
                .chapters
                .iter()
                .map(|task| task.chapter_id.as_str())
                .collect::<Vec<_>>(),
            vec!["chapter-0", "chapter-1"]
        );
        assert!(
            result
                .chapters
                .iter()
                .all(|task| task.snapshot_hash == hash_text(&run.snapshot_json))
        );
        assert!(
            result
                .chapters
                .iter()
                .all(|task| !task.source_hash.is_empty())
        );
    }
}
