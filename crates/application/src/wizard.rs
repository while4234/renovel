use std::sync::Arc;

use renovel_domain::{
    DEFAULT_AUTO_RETRY_COUNT, EntityId, Project, ProjectCreationRequest, ProjectSnapshot,
    ProjectWizardDraft,
};
use renovel_storage::{Storage, StorageError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;

pub const FIRST_STEP: i64 = 1;
pub const LAST_STEP: i64 = 6;
pub const MIN_TARGET_CHARACTERS: i64 = 300;
pub const MAX_TARGET_CHARACTERS: i64 = 20_000;
pub const MIN_CONCURRENCY: i64 = 1;
pub const MAX_CONCURRENCY: i64 = 64;
pub const MIN_AUTO_RETRY_COUNT: i64 = 0;
pub const MAX_AUTO_RETRY_COUNT: i64 = 10;
pub const SEMI_AUTOMATIC_MODE: &str = "semi_automatic";
pub const AUTOMATIC_MODE: &str = "automatic";

pub fn normalize_processing_mode(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "automatic" | "auto" => Some(AUTOMATIC_MODE),
        "semi_automatic" | "semi-automatic" | "semi-auto" | "semiautomatic" => {
            Some(SEMI_AUTOMATIC_MODE)
        }
        _ => None,
    }
}

#[derive(Debug, Error)]
pub enum ProjectWizardError {
    #[error("storage error: {0}")]
    Storage(#[from] StorageError),
    #[error("wizard validation failed: {0}")]
    Validation(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WizardValidation {
    pub valid: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub source_current_revision: Option<i64>,
    pub split_current_revision: Option<i64>,
    pub model_name: Option<String>,
    pub template_name: Option<String>,
    #[serde(default)]
    pub summary_template_name: Option<String>,
    #[serde(default)]
    pub rewrite_template_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatedProject {
    pub project: Project,
    pub snapshot: ProjectSnapshot,
    pub workspace_path: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectWizardOptions {
    pub export_format: Option<String>,
    pub summary_template_document: Option<serde_json::Map<String, Value>>,
    pub rewrite_template_document: Option<serde_json::Map<String, Value>>,
}

#[derive(Clone)]
pub struct ProjectWizardService {
    storage: Arc<Storage>,
}

impl ProjectWizardService {
    pub fn new(storage: Arc<Storage>) -> Self {
        Self { storage }
    }

    pub fn storage(&self) -> &Arc<Storage> {
        &self.storage
    }

    pub fn default_draft(id: EntityId) -> ProjectWizardDraft {
        ProjectWizardDraft {
            id,
            step: FIRST_STEP,
            project_name: String::new(),
            parsed_title: None,
            parsed_author: None,
            detected_encoding: None,
            source_id: None,
            source_revision: None,
            split_revision: None,
            summary_model_id: None,
            rewrite_model_id: None,
            model_id: None,
            summary_template_id: None,
            summary_template_revision: None,
            rewrite_template_id: None,
            rewrite_template_revision: None,
            template_id: None,
            template_revision: None,
            mode: SEMI_AUTOMATIC_MODE.to_owned(),
            auto_retry_count: DEFAULT_AUTO_RETRY_COUNT,
            concurrency: 4,
            target_characters: 5_000,
            min_scene_expansion_characters: renovel_domain::default_min_scene_expansion_characters(
            ),
            max_scene_expansion_characters: 0,
            rewrite_allocation_mode: renovel_domain::RewriteAllocationMode::Proportional,
            idempotency_key: String::new(),
            created_at: 0,
            updated_at: 0,
            revision: 0,
        }
    }

    pub fn get_draft(
        &self,
        id: EntityId,
    ) -> Result<Option<ProjectWizardDraft>, ProjectWizardError> {
        Ok(self.storage.get_wizard_draft(id)?)
    }

    pub fn save_draft(
        &self,
        mut draft: ProjectWizardDraft,
    ) -> Result<ProjectWizardDraft, ProjectWizardError> {
        Self::normalize_draft(&mut draft)?;
        Ok(self.storage.save_wizard_draft(&draft)?)
    }

    pub fn delete_draft(&self, id: EntityId) -> Result<(), ProjectWizardError> {
        Ok(self.storage.delete_wizard_draft(id)?)
    }

    pub fn validate(
        &self,
        draft: &ProjectWizardDraft,
    ) -> Result<WizardValidation, ProjectWizardError> {
        let mut effective = draft.clone();
        self.apply_global_defaults(&mut effective)?;
        self.validate_explicit(&effective)
    }

    fn validate_explicit(
        &self,
        draft: &ProjectWizardDraft,
    ) -> Result<WizardValidation, ProjectWizardError> {
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        if !(FIRST_STEP..=LAST_STEP).contains(&draft.step) {
            errors.push(format!("step must be between {FIRST_STEP} and {LAST_STEP}"));
        }
        if draft.project_name.trim().is_empty() {
            errors.push("project name is required".to_owned());
        } else if draft.project_name.trim().len() > 120 {
            errors.push("project name must be at most 120 characters".to_owned());
        }
        if normalize_processing_mode(&draft.mode).is_none() {
            errors.push("processing mode must be semi_automatic or automatic".to_owned());
        }
        if !(MIN_AUTO_RETRY_COUNT..=MAX_AUTO_RETRY_COUNT).contains(&draft.auto_retry_count) {
            errors.push(format!(
                "automatic retry count must be between {MIN_AUTO_RETRY_COUNT} and {MAX_AUTO_RETRY_COUNT}"
            ));
        }
        if !(MIN_CONCURRENCY..=MAX_CONCURRENCY).contains(&draft.concurrency) {
            errors.push(format!(
                "concurrency must be between {MIN_CONCURRENCY} and {MAX_CONCURRENCY}"
            ));
        }
        if !(MIN_TARGET_CHARACTERS..=MAX_TARGET_CHARACTERS).contains(&draft.target_characters) {
            errors.push(format!(
                "target characters must be between {MIN_TARGET_CHARACTERS} and {MAX_TARGET_CHARACTERS}"
            ));
        }

        if !(0..=20_000).contains(&draft.min_scene_expansion_characters) {
            errors.push("每场景最低加料字数必须为 0～20000 的整数".to_owned());
        }

        if !(0..=20_000).contains(&draft.max_scene_expansion_characters) {
            errors.push("每场景最高加料字数必须为 0～20000 的整数".to_owned());
        } else if draft.max_scene_expansion_characters > 0
            && draft.max_scene_expansion_characters < draft.min_scene_expansion_characters
        {
            errors.push("每场景最高加料字数不能低于最低加料字数".to_owned());
        }
        let mut source_current_revision = None;
        let mut split_current_revision = None;
        if let (Some(source_id), Some(source_revision), Some(split_revision)) =
            (draft.source_id, draft.source_revision, draft.split_revision)
        {
            match self.storage.get_source(source_id) {
                Ok(source) => {
                    source_current_revision = Some(source.current_revision);
                    split_current_revision = Some(source.current_split_revision);
                    if source.current_revision != source_revision {
                        errors.push("source revision changed; choose the file again".to_owned());
                    }
                    if source.current_split_revision != split_revision {
                        errors.push(
                            "split preview is stale; preview the current source again".to_owned(),
                        );
                    }
                    if let Ok(split) = self.storage.get_split_revision(source_id, split_revision) {
                        if split.source_revision != source_revision {
                            errors.push(
                                "split revision does not belong to the selected source".to_owned(),
                            );
                        }
                    } else {
                        errors.push("split revision is missing".to_owned());
                    }
                }
                Err(StorageError::NotFound { .. }) => errors.push("source is missing".to_owned()),
                Err(error) => return Err(error.into()),
            }
        } else {
            errors.push("source and split revision are required".to_owned());
        }

        let rewrite_model_id = draft.rewrite_model_id.or(draft.model_id);
        let summary_model_id = draft.summary_model_id.or(rewrite_model_id);
        let mut model_names = Vec::new();
        for (role, model_id) in [("rewrite", rewrite_model_id), ("summary", summary_model_id)] {
            match model_id {
                Some(model_id) => match self.storage.get_model(model_id) {
                    Ok(model) => {
                        if crate::illustrations::is_media_model(&model) {
                            errors.push(format!("{role} requires a text model; image models cannot summarize or rewrite"));
                        } else {
                            model_names.push(format!("{role}: {}", model.display_name));
                        }
                    }
                    Err(StorageError::NotFound { .. }) => {
                        errors.push(format!("{role} model is missing; add or select a model"));
                    }
                    Err(error) => return Err(error.into()),
                },
                None => errors.push(format!("{role} model is required")),
            }
        }
        let model_name = (!model_names.is_empty()).then(|| model_names.join(" / "));

        let rewrite_template_id = draft.rewrite_template_id.or(draft.template_id);
        let rewrite_template_revision = draft.rewrite_template_revision.or(draft.template_revision);
        let summary_template_id = draft.summary_template_id.or(rewrite_template_id);
        let summary_template_revision = draft
            .summary_template_revision
            .or(rewrite_template_revision);
        let validate_template = |role: &str,
                                 template_id: Option<EntityId>,
                                 template_revision: Option<i64>,
                                 errors: &mut Vec<String>,
                                 storage: &Storage|
         -> Result<Option<String>, ProjectWizardError> {
            match (template_id, template_revision) {
                (Some(template_id), Some(template_revision)) if template_revision >= 1 => {
                    match storage.get_template(template_id) {
                        Ok(template) => {
                            if storage
                                .read_template_revision(template_id, template_revision)
                                .is_err()
                            {
                                errors.push(format!("{role} template revision is missing"));
                            }
                            Ok(Some(template.name))
                        }
                        Err(StorageError::NotFound { .. }) => {
                            errors.push(format!("{role} template is missing; select a template"));
                            Ok(None)
                        }
                        Err(error) => Err(error.into()),
                    }
                }
                _ => {
                    errors.push(format!("{role} template is required"));
                    Ok(None)
                }
            }
        };
        let rewrite_template_name = validate_template(
            "rewrite",
            rewrite_template_id,
            rewrite_template_revision,
            &mut errors,
            &self.storage,
        )?;
        let summary_template_name = validate_template(
            "summary",
            summary_template_id,
            summary_template_revision,
            &mut errors,
            &self.storage,
        )?;
        let template_name = match (rewrite_template_name.clone(), summary_template_name.clone()) {
            (Some(rewrite), Some(summary)) if rewrite == summary => Some(rewrite),
            (Some(rewrite), Some(summary)) => {
                Some(format!("rewrite: {rewrite} / summary: {summary}"))
            }
            (Some(rewrite), None) => Some(format!("rewrite: {rewrite}")),
            (None, Some(summary)) => Some(format!("summary: {summary}")),
            (None, None) => None,
        };

        if draft.step < LAST_STEP && errors.is_empty() {
            warnings.push("review the immutable snapshot before creating".to_owned());
        }
        Ok(WizardValidation {
            valid: errors.is_empty(),
            errors,
            warnings,
            source_current_revision,
            split_current_revision,
            model_name,
            template_name,
            summary_template_name,
            rewrite_template_name,
        })
    }

    pub fn create(&self, draft: &ProjectWizardDraft) -> Result<CreatedProject, ProjectWizardError> {
        self.create_with_options(draft, ProjectWizardOptions::default())
    }

    pub fn find_created(&self, key: &str) -> Result<Option<CreatedProject>, ProjectWizardError> {
        self.storage
            .find_project_snapshot_by_creation_key(key)?
            .map(|snapshot| self.created_project(snapshot))
            .transpose()
    }

    pub fn create_with_options(
        &self,
        draft: &ProjectWizardDraft,
        options: ProjectWizardOptions,
    ) -> Result<CreatedProject, ProjectWizardError> {
        if !draft.idempotency_key.is_empty() {
            if let Some(created) = self.find_created(&draft.idempotency_key)? {
                return Ok(created);
            }
        }
        let mut effective = draft.clone();
        self.apply_global_defaults(&mut effective)?;
        let validation = self.validate_explicit(&effective)?;
        if !validation.valid {
            return Err(ProjectWizardError::Validation(validation.errors.join("; ")));
        }
        let source_id = effective.source_id.expect("validated source id");
        let source_revision = effective
            .source_revision
            .expect("validated source revision");
        let split_revision = effective.split_revision.expect("validated split revision");
        let rewrite_model_id = effective
            .rewrite_model_id
            .or(effective.model_id)
            .expect("validated rewrite model id");
        let summary_model_id = effective
            .summary_model_id
            .or(Some(rewrite_model_id))
            .expect("validated summary model id");
        let rewrite_template_id = effective
            .rewrite_template_id
            .or(effective.template_id)
            .expect("validated rewrite template id");
        let rewrite_template_revision = effective
            .rewrite_template_revision
            .or(effective.template_revision)
            .expect("validated rewrite template revision");
        let summary_template_id = effective
            .summary_template_id
            .or(Some(rewrite_template_id))
            .expect("validated summary template id");
        let summary_template_revision = effective
            .summary_template_revision
            .or(Some(rewrite_template_revision))
            .expect("validated summary template revision");
        let idempotency_key = if effective.idempotency_key.trim().is_empty() {
            derive_idempotency_key(&effective)
        } else {
            effective.idempotency_key.clone()
        };
        let mut config = json!({
            "schemaVersion": 1,
            "parsedTitle": effective.parsed_title,
            "parsedAuthor": effective.parsed_author,
            "detectedEncoding": effective.detected_encoding,
            "mode": effective.mode,
            "processingMode": normalize_processing_mode(&effective.mode).unwrap_or(SEMI_AUTOMATIC_MODE),
            "autoRetryCount": effective.auto_retry_count,
            "concurrency": effective.concurrency,
            "targetCharacters": effective.target_characters,
            "minSceneExpansionCharacters": effective.min_scene_expansion_characters,
            "maxSceneExpansionCharacters": effective.max_scene_expansion_characters,
            "rewriteAllocationMode": effective.rewrite_allocation_mode.as_str(),
            "sourceRevision": source_revision,
            "splitRevision": split_revision,
            // Keep modelId as the legacy alias for the rewrite role.  The
            // role-specific IDs/configurations below are immutable snapshot
            // input and let old clients continue to read the project.
            "modelId": rewrite_model_id,
            "rewriteModelId": rewrite_model_id,
            "summaryModelId": summary_model_id,
            // `templateId` remains the rewrite alias for older clients.
            "templateId": rewrite_template_id,
            "templateRevision": rewrite_template_revision,
            "rewriteTemplateId": rewrite_template_id,
            "rewriteTemplateRevision": rewrite_template_revision,
            "summaryTemplateId": summary_template_id,
            "summaryTemplateRevision": summary_template_revision,
        });
        if let Some(format) = options.export_format {
            if !matches!(format.as_str(), "txt" | "epub") {
                return Err(ProjectWizardError::Validation("导出格式无效".to_owned()));
            }
            config["exportFormat"] = Value::String(format);
        }
        if let Some(document) = options.summary_template_document {
            config["summaryTemplateDocument"] = Value::Object(document);
        }
        if let Some(document) = options.rewrite_template_document {
            config["rewriteTemplateDocument"] = Value::Object(document);
        }
        let config_json = config.to_string();
        let snapshot = self
            .storage
            .create_project_snapshot(&ProjectCreationRequest {
                project_name: effective.project_name.trim().to_owned(),
                source_id,
                source_revision,
                split_revision,
                model_id: rewrite_model_id,
                template_id: rewrite_template_id,
                template_revision: rewrite_template_revision,
                mode: normalize_processing_mode(&effective.mode)
                    .unwrap_or(SEMI_AUTOMATIC_MODE)
                    .to_owned(),
                concurrency: effective.concurrency,
                target_characters: effective.target_characters,
                config_json,
                idempotency_key,
            })?;
        // Source promotion already clears the wizard draft in the project transaction.
        self.created_project(snapshot)
    }

    fn created_project(
        &self,
        snapshot: ProjectSnapshot,
    ) -> Result<CreatedProject, ProjectWizardError> {
        Ok(CreatedProject {
            project: self.storage.get_project(snapshot.project_id)?,
            workspace_path: format!("/projects/{}/workspace", snapshot.project_id),
            snapshot,
        })
    }

    /// Fill only omitted wizard bindings from the user-wide defaults.  The
    /// wizard still owns the final immutable snapshot, so a later defaults
    /// change cannot affect an already-created project.
    fn apply_global_defaults(
        &self,
        draft: &mut ProjectWizardDraft,
    ) -> Result<(), ProjectWizardError> {
        let global = self.storage.get_global_config()?;
        let provider =
            serde_json::from_str::<Value>(&global.provider_json).unwrap_or_else(|_| json!({}));
        let defaults = provider
            .get("defaults")
            .or_else(|| provider.get("defaultConfig"))
            .or_else(|| provider.get("default_config"))
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let model_defaults = defaults
            .get("models")
            .or_else(|| defaults.get("model"))
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let template_defaults = defaults
            .get("templates")
            .or_else(|| defaults.get("template"))
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let text = |object: &serde_json::Map<String, Value>, keys: &[&str]| {
            keys.iter()
                .find_map(|key| object.get(*key).and_then(Value::as_str))
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(ToOwned::to_owned)
        };
        let parse_id = |value: Option<&str>| value.and_then(|value| value.parse::<EntityId>().ok());

        let model_records = self.storage.list_model_records()?;
        let fallback_model_id = model_records
            .iter()
            .find(|record| record.is_default)
            .or_else(|| model_records.first())
            .map(|record| record.model.id);
        let configured_rewrite_model = text(
            &defaults,
            &[
                "rewriteModelId",
                "rewrite_model_id",
                "rewriteProviderId",
                "rewrite_provider_id",
            ],
        )
        .or_else(|| {
            text(
                &model_defaults,
                &[
                    "rewriteModelId",
                    "rewrite_model_id",
                    "rewriteProviderId",
                    "rewrite_provider_id",
                ],
            )
        });
        let configured_summary_model = text(
            &defaults,
            &[
                "summaryModelId",
                "summary_model_id",
                "summaryProviderId",
                "summary_provider_id",
            ],
        )
        .or_else(|| {
            text(
                &model_defaults,
                &[
                    "summaryModelId",
                    "summary_model_id",
                    "summaryProviderId",
                    "summary_provider_id",
                ],
            )
        });
        if draft.rewrite_model_id.is_none() {
            draft.rewrite_model_id = draft
                .model_id
                .or_else(|| parse_id(configured_rewrite_model.as_deref()))
                .or(fallback_model_id);
        }
        if draft.model_id.is_none() {
            draft.model_id = draft.rewrite_model_id;
        }
        if draft.summary_model_id.is_none() {
            draft.summary_model_id =
                parse_id(configured_summary_model.as_deref()).or(draft.rewrite_model_id);
        }

        let templates = self.storage.list_templates(false)?;
        let fallback_template = templates.first().cloned();
        let configured_rewrite_template =
            text(&defaults, &["rewriteTemplateId", "rewrite_template_id"]).or_else(|| {
                text(
                    &template_defaults,
                    &["rewriteTemplateId", "rewrite_template_id"],
                )
            });
        let configured_summary_template =
            text(&defaults, &["summaryTemplateId", "summary_template_id"]).or_else(|| {
                text(
                    &template_defaults,
                    &["summaryTemplateId", "summary_template_id"],
                )
            });
        if draft.rewrite_template_id.is_none() {
            draft.rewrite_template_id = draft
                .template_id
                .or_else(|| parse_id(configured_rewrite_template.as_deref()))
                .or_else(|| fallback_template.as_ref().map(|template| template.id));
        }
        if draft.template_id.is_none() {
            draft.template_id = draft.rewrite_template_id;
        }
        if draft.rewrite_template_revision.is_none() {
            draft.rewrite_template_revision = draft.template_revision.or_else(|| {
                draft.rewrite_template_id.and_then(|id| {
                    self.storage
                        .get_template(id)
                        .ok()
                        .map(|template| template.current_revision)
                })
            });
        }
        if draft.template_revision.is_none() {
            draft.template_revision = draft.rewrite_template_revision;
        }
        if draft.summary_template_id.is_none() {
            draft.summary_template_id =
                parse_id(configured_summary_template.as_deref()).or(draft.rewrite_template_id);
        }
        if draft.summary_template_revision.is_none() {
            draft.summary_template_revision = draft
                .summary_template_id
                .and_then(|id| {
                    self.storage
                        .get_template(id)
                        .ok()
                        .map(|template| template.current_revision)
                })
                .or(draft.rewrite_template_revision);
        }
        Ok(())
    }

    fn normalize_draft(draft: &mut ProjectWizardDraft) -> Result<(), ProjectWizardError> {
        if !(FIRST_STEP..=LAST_STEP).contains(&draft.step) {
            return Err(ProjectWizardError::Validation(format!(
                "step must be between {FIRST_STEP} and {LAST_STEP}"
            )));
        }
        draft.project_name = draft.project_name.trim().to_owned();
        draft.mode = normalize_processing_mode(&draft.mode)
            .unwrap_or(SEMI_AUTOMATIC_MODE)
            .to_owned();
        draft.auto_retry_count = draft
            .auto_retry_count
            .clamp(MIN_AUTO_RETRY_COUNT, MAX_AUTO_RETRY_COUNT);
        if draft.id == EntityId::nil() {
            draft.id = Uuid::new_v4();
        }
        Ok(())
    }
}

fn derive_idempotency_key(draft: &ProjectWizardDraft) -> String {
    let mut hasher = Sha256::new();
    hasher.update(draft.id.as_bytes());
    hasher.update(draft.project_name.as_bytes());
    hasher.update(
        draft
            .source_id
            .map(|value| value.to_string())
            .unwrap_or_default(),
    );
    hasher.update(draft.source_revision.unwrap_or_default().to_le_bytes());
    hasher.update(draft.split_revision.unwrap_or_default().to_le_bytes());
    hasher.update(
        draft
            .rewrite_model_id
            .or(draft.model_id)
            .map(|value| value.to_string())
            .unwrap_or_default(),
    );
    hasher.update(
        draft
            .summary_model_id
            .or(draft.rewrite_model_id)
            .or(draft.model_id)
            .map(|value| value.to_string())
            .unwrap_or_default(),
    );
    hasher.update(
        draft
            .rewrite_template_id
            .or(draft.template_id)
            .map(|value| value.to_string())
            .unwrap_or_default(),
    );
    hasher.update(
        draft
            .rewrite_template_revision
            .or(draft.template_revision)
            .unwrap_or_default()
            .to_le_bytes(),
    );
    hasher.update(
        draft
            .summary_template_id
            .or(draft.rewrite_template_id)
            .or(draft.template_id)
            .map(|value| value.to_string())
            .unwrap_or_default(),
    );
    hasher.update(
        draft
            .summary_template_revision
            .or(draft.rewrite_template_revision)
            .or(draft.template_revision)
            .unwrap_or_default()
            .to_le_bytes(),
    );
    hasher.update(draft.concurrency.to_le_bytes());
    hasher.update(draft.target_characters.to_le_bytes());
    hasher.update(draft.min_scene_expansion_characters.to_le_bytes());
    hasher.update(draft.max_scene_expansion_characters.to_le_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tempfile::TempDir;

    use super::*;

    fn fixture() -> (
        TempDir,
        Arc<Storage>,
        ProjectWizardService,
        ProjectWizardDraft,
    ) {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let wizard = ProjectWizardService::new(Arc::clone(&storage));
        let draft = ProjectWizardService::default_draft(Uuid::new_v4());
        (directory, storage, wizard, draft)
    }

    #[test]
    fn draft_round_trip_and_creation_are_idempotent() {
        let (_directory, storage, wizard, mut draft) = fixture();
        draft.project_name = "Snapshot book".to_owned();
        draft.max_scene_expansion_characters = 700;
        wizard.save_draft(draft.clone()).expect("draft");
        let source = storage
            .ensure_wizard_source(draft.id)
            .expect("staging source");
        storage
            .append_source_revision(source.id, 0, b"Chapter 1\ntext", "UTF-8")
            .expect("source revision");
        let split = storage
            .append_split_revision(source.id, 1, "split-input", "{}", br#"{"nodes":[]}"#, 1, 1)
            .expect("split revision");
        let model = storage
            .create_model("mock", "writer", "Mock writer", r#"{"temperature":0.2}"#)
            .expect("model");
        let summary_model = storage
            .create_model(
                "mock",
                "summarizer",
                "Mock summarizer",
                r#"{"temperature":0.1}"#,
            )
            .expect("summary model");
        let (_template, template_revision) = storage
            .create_template_with_revision("Summary", None, br#"{"prompt":"neutral"}"#)
            .expect("template");
        draft.source_id = Some(source.id);
        draft.source_revision = Some(1);
        draft.split_revision = Some(split.revision);
        draft.model_id = Some(model.id);
        draft.rewrite_model_id = Some(model.id);
        draft.summary_model_id = Some(summary_model.id);
        draft.template_id = Some(template_revision.template_id);
        draft.template_revision = Some(template_revision.revision);
        draft.step = LAST_STEP;
        let created = wizard.create(&draft).expect("created");
        let repeated = wizard.create(&draft).expect("repeat is idempotent");
        assert_eq!(created.snapshot.id, repeated.snapshot.id);
        assert_eq!(storage.list_projects().expect("projects").len(), 1);
        assert_eq!(
            storage
                .get_project_snapshot(created.project.id)
                .expect("snapshot")
                .model_revision,
            1
        );
        let snapshot_config: serde_json::Value =
            serde_json::from_str(&created.snapshot.config_json).expect("snapshot config");
        assert_eq!(snapshot_config["rewriteAllocationMode"], "proportional");
        assert_eq!(snapshot_config["minSceneExpansionCharacters"], 150);
        assert_eq!(snapshot_config["maxSceneExpansionCharacters"], 700);
        assert_eq!(snapshot_config["rewriteModelId"], model.id.to_string());
        assert_eq!(
            snapshot_config["summaryModelId"],
            summary_model.id.to_string()
        );
        assert_eq!(
            snapshot_config["rewriteTemplateId"],
            template_revision.template_id.to_string()
        );
        assert_eq!(
            snapshot_config["summaryTemplateId"],
            template_revision.template_id.to_string()
        );
        storage
            .append_template_revision(template_revision.template_id, 1, br#"{"prompt":"changed"}"#)
            .expect("global template edit");
        assert_eq!(
            storage
                .read_template_snapshot(created.snapshot.template_snapshot_id)
                .expect("snapshot content"),
            br#"{"prompt":"neutral"}"#
        );
    }

    #[test]
    fn omitted_bindings_inherit_independent_global_defaults() {
        let (_directory, storage, wizard, mut draft) = fixture();
        draft.project_name = "Inherited defaults".to_owned();
        draft.step = LAST_STEP;
        let source = storage
            .ensure_wizard_source(draft.id)
            .expect("staging source");
        storage
            .append_source_revision(source.id, 0, b"Chapter 1\ntext", "UTF-8")
            .expect("source revision");
        let split = storage
            .append_split_revision(source.id, 1, "split-input", "{}", br#"{"nodes":[]}"#, 1, 1)
            .expect("split revision");
        let rewrite_model = storage
            .create_model("mock", "writer", "Rewrite model", r#"{"temperature":0.2}"#)
            .expect("rewrite model");
        let summary_model = storage
            .create_model(
                "mock",
                "summarizer",
                "Summary model",
                r#"{"temperature":0.1}"#,
            )
            .expect("summary model");
        let (_rewrite_template, rewrite_revision) = storage
            .create_template_with_revision("Rewrite template", None, br#"{"prompt":"rewrite"}"#)
            .expect("rewrite template");
        let (_summary_template, summary_revision) = storage
            .create_template_with_revision("Summary template", None, br#"{"prompt":"summary"}"#)
            .expect("summary template");

        let global = storage.get_global_config().expect("global config");
        storage
            .save_global_config(
                global.revision,
                &serde_json::json!({
                    "defaults": {
                        "summaryModelId": summary_model.id,
                        "rewriteModelId": rewrite_model.id,
                        "summaryTemplateId": summary_revision.template_id,
                        "rewriteTemplateId": rewrite_revision.template_id,
                    }
                })
                .to_string(),
                "[]",
            )
            .expect("save global defaults");

        draft.source_id = Some(source.id);
        draft.source_revision = Some(1);
        draft.split_revision = Some(split.revision);
        draft.idempotency_key = "inherited-defaults".to_owned();

        let validation = wizard
            .validate(&draft)
            .expect("validate inherited defaults");
        assert!(
            validation.valid,
            "validation errors: {:?}",
            validation.errors
        );
        assert_eq!(
            validation.summary_template_name.as_deref(),
            Some("Summary template")
        );
        assert_eq!(
            validation.rewrite_template_name.as_deref(),
            Some("Rewrite template")
        );

        let created = wizard.create(&draft).expect("create inherited defaults");
        let snapshot_config: serde_json::Value =
            serde_json::from_str(&created.snapshot.config_json).expect("snapshot config");
        assert_eq!(
            snapshot_config["summaryModelId"],
            summary_model.id.to_string()
        );
        assert_eq!(
            snapshot_config["rewriteModelId"],
            rewrite_model.id.to_string()
        );
        assert_eq!(
            snapshot_config["summaryTemplateId"],
            summary_revision.template_id.to_string()
        );
        assert_eq!(
            snapshot_config["rewriteTemplateId"],
            rewrite_revision.template_id.to_string()
        );
    }

    #[test]
    fn invalid_values_and_stale_split_are_rejected_without_projects() {
        let (_directory, storage, wizard, mut draft) = fixture();
        draft.project_name = "Invalid".to_owned();
        draft.target_characters = 299;
        let validation = wizard.validate(&draft).expect("validation result");
        assert!(!validation.valid);
        assert!(validation.errors.iter().any(|error| error.contains("300")));
        assert!(storage.list_projects().expect("projects").is_empty());
    }
}
