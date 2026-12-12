//! Shared application use cases for native and web hosts.
//!
//! The runtime surface is deliberately small in PR-01. Both hosts call the
//! same service methods; host adapters only translate transport details.

use runtime_contracts::{
    CONTRACT_VERSION, HealthResponse, HostKind, RuntimePort, RuntimeResponse, SERVICE_NAME,
};

pub mod character_merging;
mod export;
pub mod illustrations;
mod pipeline;
pub mod reader;
mod remote;
mod rewrite;
mod rewrite_plan;
mod rewrite_quality;
mod scene_review;
mod settings;
mod source;
mod split;
mod summary;
mod wizard;

pub use export::{
    ExportArtifact, ExportConflictPolicy, ExportDestination, ExportError, ExportMode,
    ExportOverview, ExportPreview, ExportRequest, ExportResult, ExportService,
    compute_export_statistics,
};
pub use illustrations::*;

pub use pipeline::{
    MockTask, PipelineError, PipelineRunRequest, PipelineRunSummary, PipelineService,
};
pub use remote::{DestinationError, DestinationPolicy, ValidatedDestination};
pub use renovel_domain::{
    PatchSet, RewriteByteRange, RewriteCategoryRule, RewriteChapter, RewritePatch, RewritePlan,
    RewritePlanRequest, RewriteRevision, RewriteWindow, RewriteWindowCacheEntry,
};
pub use rewrite::{
    ChapterQualityResult, ModelWindowReplacements, PatchInput, RewriteError,
    RewritePublicationRequest, RewritePublicationResult, RewriteService, WindowReplacement,
    apply_patch_set, apply_patch_set_streaming, build_patch_set, build_patch_sets,
    build_patch_sets_with_tolerance, classify_retry_failure, parse_model_response, sha256_hex,
    validate_patch_set, validate_replacement,
};
pub use rewrite_plan::{RewritePlanError, RewritePlanService, build_rewrite_plan};
mod rewrite_budget;
pub use rewrite_budget::{
    REWRITE_BUDGET_VERSION, finalize_rewrite_budget, finalize_rewrite_budget_with_mode,
    max_scene_expansion_characters, min_scene_expansion_characters,
    proportional_rewrite_allocations, rewrite_allocation_mode, validate_scene_expansion_limits,
};
pub use rewrite_quality::{
    ChapterExecutionStatus, ChapterRetryState, DEFAULT_TOLERANCE_PERCENT,
    MAX_QUALITY_REPAIR_ROUNDS, MAX_TARGET_DELTA, MIN_TARGET_DELTA, QUALITY_METRIC_VERSION,
    QualityAdjustment, QualityBounds, QualityError, QualityEvaluation, QualityRepairBudget,
    QualityStatus, QualityTolerance, RetryFailureKind, RetryKind, RetrySets, allocate_adjustment,
    count_characters, count_graphemes_non_whitespace, evaluate_no_scene, evaluate_quality,
    evaluate_quality_with_tolerance, net_grapheme_delta, quality_adjustment, quality_bounds,
    quality_bounds_with_tolerance, select_quality_retry_chapters, select_retry_sets,
    select_technical_retry_chapters, validate_target_delta,
};
pub use scene_review::{
    SceneCategoryRule, SceneDecision, SceneReviewError, SceneReviewQuery, SceneReviewRequest,
    SceneReviewService,
};
pub use settings::{
    ProjectSettingsPayload, SettingsError, SettingsImpact, SettingsImpactPreview, SettingsService,
};
pub use source::{
    IngestedSource, InputFile, InputFileError, InputFilePort, InputFileRequest, InputOrigin,
    NativeInputFilePort, OwnedBytesInputFilePort, SourceIngestionError, SourceIngestionService,
};
pub use split::{SavedSplit, SplitService, SplitServiceError};
pub use summary::{
    DeterministicSummaryModel, SummaryError, SummaryModel, SummaryModelError, SummaryModelInput,
    SummaryModelOutput, SummaryOptions, SummaryPlan, SummaryProcessStage, SummaryRunRequest,
    SummaryRunResult, SummaryService, SummaryTaskKind, SummaryWarning,
};
pub use wizard::{
    CreatedProject, FIRST_STEP, LAST_STEP, MAX_CONCURRENCY, MAX_TARGET_CHARACTERS, MIN_CONCURRENCY,
    MIN_TARGET_CHARACTERS, ProjectWizardError, ProjectWizardOptions, ProjectWizardService,
    WizardValidation,
};

use renovel_storage::Storage;
use std::sync::Arc;

#[derive(Clone)]
pub struct RuntimeService {
    host: HostKind,
    source_ingestion: Option<SourceIngestionService>,
    splitter: Option<SplitService>,
    wizard: Option<ProjectWizardService>,
    pipeline: Option<PipelineService>,
    summary: Option<SummaryService>,
    scene_review: Option<SceneReviewService>,
    rewrite_plan: Option<RewritePlanService>,
    rewrite: Option<RewriteService>,
    settings: Option<SettingsService>,
    export: Option<ExportService>,
}

impl RuntimeService {
    pub const fn new(host: HostKind) -> Self {
        Self {
            host,
            source_ingestion: None,
            splitter: None,
            wizard: None,
            pipeline: None,
            summary: None,
            scene_review: None,
            rewrite_plan: Some(RewritePlanService::new()),
            rewrite: None,
            settings: None,
            export: None,
        }
    }

    pub fn with_storage(host: HostKind, storage: Arc<Storage>) -> Self {
        let _ = storage.recover_image_jobs();
        let _ = storage.recover_illustration_prompt_tasks();
        let _ = storage.recover_character_merge_analyses();
        // Fence summary workers before resuming pipeline runs.  A force-stop
        // can persist a running summary alongside an interrupted pipeline;
        // clearing that summary marker first prevents the pipeline restart
        // from racing an orphaned operation lock.
        let _ = storage.recover_interrupted_summary_runs();
        let pipeline = PipelineService::new(Arc::clone(&storage));
        let _ = pipeline.recover_after_restart();
        // Native and web hosts may be rebuilt while the previous UI process
        // is gone. Fence every durable in-flight marker on startup, including
        // summary locks left by a force-stop and rewrite publication guards
        // whose Drop handler never ran. Published chapter revisions remain
        // intact and the next start resumes only queued work.
        let _ = storage.recover_interrupted_operations();
        let summary = SummaryService::new(Arc::clone(&storage));
        let scene_review = SceneReviewService::new(Arc::clone(&storage));
        let rewrite = RewriteService::new(Arc::clone(&storage));
        let settings = SettingsService::new(Arc::clone(&storage));
        let export = ExportService::new(Arc::clone(&storage));
        Self {
            host,
            source_ingestion: Some(SourceIngestionService::new(Arc::clone(&storage))),
            splitter: Some(SplitService::new(Arc::clone(&storage))),
            wizard: Some(ProjectWizardService::new(Arc::clone(&storage))),
            pipeline: Some(pipeline),
            summary: Some(summary),
            scene_review: Some(scene_review),
            rewrite_plan: Some(RewritePlanService::new()),
            rewrite: Some(rewrite),
            settings: Some(settings),
            export: Some(export),
        }
    }

    pub const fn host(&self) -> HostKind {
        self.host
    }

    pub fn source_ingestion(&self) -> Option<&SourceIngestionService> {
        self.source_ingestion.as_ref()
    }

    pub fn splitter(&self) -> Option<&SplitService> {
        self.splitter.as_ref()
    }

    pub fn wizard(&self) -> Option<&ProjectWizardService> {
        self.wizard.as_ref()
    }

    pub fn pipeline(&self) -> Option<&PipelineService> {
        self.pipeline.as_ref()
    }

    pub fn summary(&self) -> Option<&SummaryService> {
        self.summary.as_ref()
    }

    pub fn scene_review(&self) -> Option<&SceneReviewService> {
        self.scene_review.as_ref()
    }

    pub fn rewrite_plan(&self) -> Option<&RewritePlanService> {
        self.rewrite_plan.as_ref()
    }

    pub fn rewrite(&self) -> Option<&RewriteService> {
        self.rewrite.as_ref()
    }

    pub fn settings(&self) -> Option<&SettingsService> {
        self.settings.as_ref()
    }

    pub fn export(&self) -> Option<&ExportService> {
        self.export.as_ref()
    }

    fn capabilities(&self) -> Vec<String> {
        let mut capabilities = vec!["runtime.health".to_owned(), "runtime.info".to_owned()];
        if self.source_ingestion.is_some() {
            capabilities.push("source.ingest".to_owned());
        }
        if self.splitter.is_some() {
            capabilities.push("split.preview".to_owned());
            capabilities.push("split.save".to_owned());
        }
        if self.wizard.is_some() {
            capabilities.push("project.wizard".to_owned());
            capabilities.push("project.snapshot".to_owned());
        }
        if self.pipeline.is_some() {
            capabilities.push("pipeline.runs".to_owned());
            capabilities.push("pipeline.events".to_owned());
        }
        if self.summary.is_some() {
            capabilities.push("summary.runs".to_owned());
            capabilities.push("summary.history".to_owned());
            capabilities.push("summary.source-evidence".to_owned());
        }
        if self.scene_review.is_some() {
            capabilities.push("summary.scene-review".to_owned());
        }
        if self.rewrite_plan.is_some() {
            capabilities.push("rewrite.plan".to_owned());
        }
        if self.rewrite.is_some() {
            capabilities.push("rewrite.publish".to_owned());
            capabilities.push("rewrite.technical-retry".to_owned());
            capabilities.push("rewrite.quality-retry".to_owned());
            capabilities.push("rewrite.regenerate".to_owned());
        }
        if self.settings.is_some() {
            capabilities.push("project.settings".to_owned());
            capabilities.push("project.settings-impact".to_owned());
        }
        if self.export.is_some() {
            capabilities.push("export.partial".to_owned());
            capabilities.push("export.snapshot".to_owned());
            capabilities.push("export.browser-download".to_owned());
            capabilities.push("export.native-directory".to_owned());
        }
        capabilities
    }
}

impl RuntimePort for RuntimeService {
    fn health(&self) -> HealthResponse {
        HealthResponse {
            status: "ok".to_owned(),
            service: SERVICE_NAME.to_owned(),
            contract_version: CONTRACT_VERSION.to_owned(),
            host: self.host,
        }
    }

    fn runtime(&self) -> RuntimeResponse {
        RuntimeResponse {
            contract_version: CONTRACT_VERSION.to_owned(),
            service: SERVICE_NAME.to_owned(),
            host: self.host,
            mode: self.host.mode().to_owned(),
            capabilities: self.capabilities(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use renovel_storage::Storage;
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn native_and_web_hosts_share_the_same_use_case_contract() {
        let native = RuntimeService::new(HostKind::Native);
        let web = RuntimeService::new(HostKind::Web);

        assert_eq!(native.health().status, web.health().status);
        assert_eq!(
            native.runtime().contract_version,
            web.runtime().contract_version
        );
        assert_eq!(native.runtime().capabilities, web.runtime().capabilities);
        assert_eq!(native.host(), HostKind::Native);
        assert_eq!(web.host(), HostKind::Web);
    }

    #[test]
    fn native_and_web_storage_hosts_expose_identical_pipeline_capabilities() {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let native = RuntimeService::with_storage(HostKind::Native, Arc::clone(&storage));
        let web = RuntimeService::with_storage(HostKind::Web, storage);
        assert_eq!(native.runtime().capabilities, web.runtime().capabilities);
        assert!(
            native
                .runtime()
                .capabilities
                .iter()
                .any(|capability| capability == "pipeline.runs")
        );
    }
}
