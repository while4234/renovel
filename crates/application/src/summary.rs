//! Traceable chapter summaries and source anchored scene identification.
//!
//! Summary and identification are intentionally separate model tasks.  The
//! application validates the model's final text, performs at most one format
//! repair request, and computes all source coordinates from immutable chapter
//! text.  No reasoning field is inspected or persisted.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};

use renovel_domain::{
    ChapterSummary, EntityId, LocatedScene, LocatedSceneAssessment, SceneAssessment, SceneEvidence,
    SummaryChapterTask, SummaryFailureKind, SummaryRevision, SummaryRun,
};
use renovel_storage::{Storage, StorageError, SummaryChapterSpec};
use renovel_text::SplitDocument;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use thiserror::Error;
use unicode_segmentation::UnicodeSegmentation;

const DEFAULT_CHUNK_CHARS: usize = 12_000;
const DEFAULT_OVERLAP_CHARS: usize = 500;
const DEFAULT_CONTEXT_CHARS: usize = 16_000;
const DEFAULT_OUTPUT_CHARS: usize = 100_000;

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
            SummaryTaskKind::Identification | SummaryTaskKind::RepairIdentification => {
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
}

#[derive(Clone)]
pub struct SummaryService {
    storage: Arc<Storage>,
    model: Arc<dyn SummaryModel>,
    options: Arc<Mutex<HashMap<EntityId, SummaryOptions>>>,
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
        let tasks = self.storage.list_summary_chapters(run_id)?;
        let run = self.storage.get_summary_run(run_id)?;
        let _operation_lock = SummaryOperationGuard::acquire(
            Arc::clone(&self.storage),
            run.project_id,
            "summary",
            "summary and scene identification are running",
            tasks.len() as i64,
        )?;
        for task in tasks {
            let current = self.storage.get_summary_run(run_id)?;
            if current.stop_requested || current.status == "stopping" || current.status == "paused"
            {
                break;
            }
            self.process_chapter_with_mode(run_id, &task.chapter_id, false)?;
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
        let _operation_lock = SummaryOperationGuard::acquire(
            Arc::clone(&self.storage),
            run.project_id,
            "summary-chapter",
            &format!("single chapter summary is running: {chapter_id}"),
            1,
        )?;
        self.process_chapter_with_mode(run_id, chapter_id, false)
    }

    fn process_chapter_with_mode(
        &self,
        run_id: EntityId,
        chapter_id: &str,
        force_regenerate: bool,
    ) -> Result<SummaryChapterTask, SummaryError> {
        let run = self.storage.get_summary_run(run_id)?;
        if run.stop_requested || matches!(run.status.as_str(), "stopping" | "paused" | "cancelled")
        {
            return Err(SummaryError::Stopped);
        }
        let task = self.storage.get_summary_chapter_by_id(run_id, chapter_id)?;
        let chapter = self.chapter_for_run(&run, chapter_id)?;
        if chapter.source_hash != task.source_hash {
            return Err(SummaryError::SourceChanged);
        }
        let options = self.options_for(run_id);
        let chunks = chunk_text(&chapter.text, &options);
        let history = self.storage.list_summary_revisions(task.id)?;
        let latest = history.last();
        let mut summary_json = latest.and_then(|revision| revision.summary_json.clone());
        let mut summary_status = task.summary_status.clone();
        let mut identification_json =
            latest.and_then(|revision| revision.identification_json.clone());
        let mut identification_status = task.identification_status.clone();
        if force_regenerate {
            summary_json = None;
            summary_status = "queued".to_owned();
            identification_json = None;
            identification_status = "queued".to_owned();
        } else if summary_json.is_some()
            && identification_json.is_some()
            && matches!(
                summary_status.as_str(),
                "succeeded" | "succeeded_with_review"
            )
            && matches!(
                identification_status.as_str(),
                "succeeded" | "succeeded_with_review"
            )
        {
            return Ok(task);
        }
        let mut failure: Option<(SummaryFailureKind, String)> = None;

        if summary_json.is_none()
            || !matches!(
                summary_status.as_str(),
                "succeeded" | "succeeded_with_review"
            )
        {
            let (summary, status, error) =
                self.generate_summary(&run, &task, &chapter, &chunks, &options)?;
            summary_status = status;
            if let Some(summary) = summary {
                summary_json = Some(summary);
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

        if failure.is_none()
            && (identification_json.is_none()
                || !matches!(
                    identification_status.as_str(),
                    "succeeded" | "succeeded_with_review"
                ))
        {
            let (identification, status, error) = self.generate_identification(
                &run,
                &task,
                &chapter,
                &chunks,
                &options,
                summary_json.as_deref(),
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
        if latest_run.stop_requested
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
        let task = self.storage.get_summary_chapter_by_id(run_id, chapter_id)?;
        let run = self.storage.get_summary_run(run_id)?;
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
        let result = self.process_chapter_with_mode(run_id, chapter_id, true);
        if result.is_ok() {
            self.storage
                .invalidate_approved_scene_sets_for_chapter(run_id, chapter_id)?;
        }
        result
    }

    pub fn stop(&self, run_id: EntityId) -> Result<SummaryRun, SummaryError> {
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
    ) -> Result<(Option<String>, String, Option<(SummaryFailureKind, String)>), SummaryError> {
        let mut summaries = Vec::with_capacity(chunks.len());
        for chunk in chunks {
            let input = SummaryModelInput {
                task: SummaryTaskKind::Summary,
                chapter_id: task.chapter_id.clone(),
                chunk_index: chunk.index,
                chunk_count: chunks.len(),
                source_hash: chapter.source_hash.clone(),
                source_text: chunk.text.clone(),
                summary_json: None,
                candidate_json: None,
                validation_error: None,
                snapshot_json: run.snapshot_json.clone(),
            };
            let output = match self.generate_checked(&input, options) {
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
                    let repaired = match self.generate_checked(&repair_input, options) {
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
    ) -> Result<(Option<String>, String, Option<(SummaryFailureKind, String)>), SummaryError> {
        let mut scenes = Vec::new();
        for chunk in chunks {
            let input = SummaryModelInput {
                task: SummaryTaskKind::Identification,
                chapter_id: task.chapter_id.clone(),
                chunk_index: chunk.index,
                chunk_count: chunks.len(),
                source_hash: chapter.source_hash.clone(),
                source_text: chunk.text.clone(),
                summary_json: summary_json.map(str::to_owned),
                candidate_json: None,
                validation_error: None,
                snapshot_json: run.snapshot_json.clone(),
            };
            let output = match self.generate_checked(&input, options) {
                Ok(output) => output,
                Err(SummaryError::Output { kind, message }) => {
                    return Ok((None, kind.as_str().to_owned(), Some((kind, message))));
                }
                Err(error) => return Err(error),
            };
            match parse_identification_output(&output, options.max_output_chars) {
                Ok(assessment) => scenes.extend(assessment.scenes),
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
                    let repaired = match self.generate_checked(&repair_input, options) {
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
                        Ok(assessment) => scenes.extend(assessment.scenes),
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
            }
        }
        let located = locate_scenes(&chapter.text, scenes, &chapter.source_hash);
        let status = if located.scenes.iter().any(|scene| scene.review_required) {
            "succeeded_with_review"
        } else {
            "succeeded"
        };
        Ok((
            Some(
                serde_json::to_string(&located).map_err(|error| SummaryError::Output {
                    kind: SummaryFailureKind::SchemaError,
                    message: error.to_string(),
                })?,
            ),
            status.to_owned(),
            None,
        ))
    }

    fn generate_checked(
        &self,
        input: &SummaryModelInput,
        options: &SummaryOptions,
    ) -> Result<SummaryModelOutput, SummaryError> {
        let estimated = input.source_text.chars().count()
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
        self.model.generate(input).map_err(|error| match error {
            SummaryModelError::ContextBudgetExceeded => SummaryError::Output {
                kind: SummaryFailureKind::ContextBudgetExceeded,
                message: "provider rejected the request because its context budget was exceeded"
                    .to_owned(),
            },
            SummaryModelError::Transport(message) => SummaryError::Output {
                kind: SummaryFailureKind::ProviderError,
                message,
            },
            SummaryModelError::Cancelled => SummaryError::Output {
                kind: SummaryFailureKind::ProviderError,
                message: "summary model request was cancelled".to_owned(),
            },
        })
    }
}

fn parse_summary_output(
    output: &SummaryModelOutput,
    max_output_chars: usize,
) -> Result<ChapterSummary, OutputFailure> {
    classify_response(output, max_output_chars)?;
    let value: Value = serde_json::from_str(&output.text).map_err(|error| OutputFailure {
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
    let value: Value = serde_json::from_str(&output.text).map_err(|error| OutputFailure {
        kind: SummaryFailureKind::JsonError,
        message: error.to_string(),
    })?;
    serde_json::from_value(value).map_err(|error| OutputFailure {
        kind: SummaryFailureKind::SchemaError,
        message: error.to_string(),
    })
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

fn chunk_text(text: &str, options: &SummaryOptions) -> Vec<Chunk> {
    if text.is_empty() {
        return vec![Chunk {
            index: 0,
            text: String::new(),
        }];
    }
    let boundaries = text
        .char_indices()
        .map(|(index, _)| index)
        .chain(std::iter::once(text.len()))
        .collect::<Vec<_>>();
    let max_chars = options.max_chunk_chars.max(1);
    let overlap = options.overlap_chars.min(max_chars.saturating_sub(1));
    let mut start_char = 0usize;
    let mut chunks = Vec::new();
    while start_char < boundaries.len() - 1 {
        let end_char = (start_char + max_chars).min(boundaries.len() - 1);
        let start = boundaries[start_char];
        let end = boundaries[end_char];
        chunks.push(Chunk {
            index: chunks.len(),
            text: text[start..end].to_owned(),
        });
        if end_char == boundaries.len() - 1 {
            break;
        }
        start_char = end_char.saturating_sub(overlap).max(start_char + 1);
    }
    chunks
}

fn plan_chapters(chapters: &[ChapterData], options: &SummaryOptions) -> SummaryPlan {
    let mut warnings = Vec::new();
    let mut chunk_count = 0;
    for chapter in chapters {
        let chunks = chunk_text(&chapter.text, options);
        chunk_count += chunks.len();
        let largest = chunks
            .iter()
            .map(|chunk| chunk.text.chars().count() + 512)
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

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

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
                SummaryTaskKind::Identification => {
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
                SummaryTaskKind::Identification | SummaryTaskKind::RepairIdentification => {
                    Ok(SummaryModelOutput {
                        text: r#"{"scenes": []}"#.to_owned(),
                        finish_reason: Some("stop".to_owned()),
                        refusal: None,
                    })
                }
            }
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
                SummaryTaskKind::Identification | SummaryTaskKind::RepairIdentification => {
                    r#"{"scenes":[]}"#
                }
            };
            Ok(SummaryModelOutput {
                text: text.to_owned(),
                finish_reason: Some("stop".to_owned()),
                refusal: None,
            })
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
            2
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
        let second = service
            .process_chapter(run.id, "chapter-0")
            .expect("identification retry");
        assert_eq!(second.summary_status, "succeeded");
        assert_eq!(second.identification_status, "succeeded");
        assert_eq!(model.summary_calls.load(Ordering::SeqCst), 1);
        assert_eq!(model.identification_calls.load(Ordering::SeqCst), 2);
        assert_eq!(
            storage
                .list_summary_revisions(first.id)
                .expect("history")
                .len(),
            2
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
            1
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
