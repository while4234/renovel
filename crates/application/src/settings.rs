//! Project settings, impact previews and field-level derived invalidation.

use std::collections::BTreeSet;
use std::sync::Arc;

use renovel_domain::{
    DerivedInvalidation, EntityId, GlobalConfig, ProjectOperationLock, ProjectSettings,
    ProjectSnapshot,
};
use renovel_storage::{Storage, StorageError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("settings storage failed: {0}")]
    Storage(#[from] StorageError),
    #[error("settings JSON is invalid for {group}: {message}")]
    InvalidJson { group: String, message: String },
    #[error("settings contain a credential; store only a credential reference")]
    RawCredential,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsImpact {
    pub kind: String,
    pub affected_chapters: i64,
    pub affected_results: i64,
    pub chapter_ids: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsImpactPreview {
    pub project_id: EntityId,
    pub current_revision: i64,
    pub expected_revision: i64,
    pub changed_fields: Vec<String>,
    pub impacts: Vec<SettingsImpact>,
    pub lock: Option<ProjectOperationLock>,
    pub can_save: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSettingsPayload {
    pub expected_revision: i64,
    pub base_json: String,
    pub ai_json: String,
    pub strategy_json: String,
    pub config_json: String,
}

#[derive(Clone)]
pub struct SettingsService {
    storage: Arc<Storage>,
}

impl SettingsService {
    pub fn new(storage: Arc<Storage>) -> Self {
        Self { storage }
    }

    pub fn storage(&self) -> &Arc<Storage> {
        &self.storage
    }

    pub fn get(&self, project_id: EntityId) -> Result<ProjectSettings, SettingsError> {
        Ok(self.storage.get_or_create_project_settings(project_id)?)
    }

    /// Resolve the configuration that a newly started task must use.
    ///
    /// Project creation snapshots remain immutable so an already started run
    /// can always be replayed from its original inputs. Project settings are
    /// the mutable binding for future runs; this method overlays the saved
    /// model, template and execution limits onto a clone of that creation
    /// snapshot. Callers persist the returned value in their own run
    /// snapshot, so later settings edits cannot change an active run.
    pub fn execution_snapshot(
        &self,
        project_id: EntityId,
    ) -> Result<ProjectSnapshot, SettingsError> {
        let mut snapshot = self.storage.get_project_snapshot(project_id)?;
        let settings = self.get(project_id)?;
        let ai = parse_group("ai", &settings.ai_json)?;
        if let Some(binding) = optional_role_model_binding(&self.storage, &ai, "rewrite")? {
            snapshot.model_id = binding.model_id;
            snapshot.model_revision = binding.model_revision;
            snapshot.model_config_json = binding.model_config_json;
        }
        // Keep role-specific model bindings inside the immutable config JSON
        // so existing project snapshot columns and older clients remain
        // compatible.  Summary/scene planning and final rewrite requests can
        // then resolve different frozen providers from one run snapshot.
        let mut config = serde_json::from_str::<Value>(&snapshot.config_json)
            .unwrap_or_else(|_| Value::Object(serde_json::Map::new()));
        let Some(config_object) = config.as_object_mut() else {
            return Err(SettingsError::InvalidJson {
                group: "config".to_owned(),
                message: "project snapshot config must be a JSON object".to_owned(),
            });
        };
        if let Some(binding) = optional_role_model_binding(&self.storage, &ai, "rewrite")? {
            insert_role_snapshot(config_object, "rewrite", &binding);
        }
        if let Some(binding) = optional_role_model_binding(&self.storage, &ai, "summary")? {
            insert_role_snapshot(config_object, "summary", &binding);
        }
        let strategy = parse_group("strategy", &settings.strategy_json)?;
        if let Some(value) = strategy
            .get("processingMode")
            .or_else(|| strategy.get("processing_mode"))
        {
            let mode = value
                .as_str()
                .and_then(crate::wizard::normalize_processing_mode)
                .ok_or_else(|| SettingsError::InvalidJson {
                    group: "strategy".to_owned(),
                    message: "processingMode must be automatic or semi_automatic".to_owned(),
                })?;
            snapshot.mode = mode.to_owned();
            config_object.insert("mode".to_owned(), Value::String(mode.to_owned()));
            config_object.insert("processingMode".to_owned(), Value::String(mode.to_owned()));
        }
        let base = parse_group("base", &settings.base_json)?;
        if let Some(retry_count) = strategy
            .get("autoRetryCount")
            .or_else(|| strategy.get("auto_retry_count"))
            .and_then(Value::as_i64)
        {
            if !(0..=10).contains(&retry_count) {
                return Err(SettingsError::InvalidJson {
                    group: "strategy".to_owned(),
                    message: "autoRetryCount must be between 0 and 10".to_owned(),
                });
            }
            config_object.insert("autoRetryCount".to_owned(), Value::from(retry_count));
        }
        // Project-level prompt edits live in role-specific strategy fields.
        // The legacy templateDocument remains a fallback for older projects.
        for key in ["summaryTemplateDocument", "rewriteTemplateDocument"] {
            if let Some(document) = strategy.get(key) {
                config_object.insert(key.to_owned(), document.clone());
            }
        }
        if !config_object.contains_key("summaryTemplateDocument")
            && !config_object.contains_key("rewriteTemplateDocument")
            && let Some(document) = strategy.get("templateDocument")
        {
            config_object.insert("templateDocument".to_owned(), document.clone());
        }

        let read_template_binding = |role: &str,
                                     fallback_id: EntityId,
                                     fallback_revision: i64|
         -> Result<(EntityId, i64), SettingsError> {
            let (id_key, legacy_id_key, revision_key, legacy_revision_key) = if role == "summary" {
                (
                    "summaryTemplateId",
                    "summary_template_id",
                    "summaryTemplateRevision",
                    "summary_template_revision",
                )
            } else {
                (
                    "rewriteTemplateId",
                    "rewrite_template_id",
                    "rewriteTemplateRevision",
                    "rewrite_template_revision",
                )
            };
            let id_value = if role == "rewrite" {
                base.get("templateId")
                    .or_else(|| base.get("template_id"))
                    .or_else(|| base.get(id_key))
                    .or_else(|| base.get(legacy_id_key))
            } else {
                base.get(id_key).or_else(|| base.get(legacy_id_key))
            }
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty());
            let revision_value = if role == "rewrite" {
                base.get("templateRevision")
                    .or_else(|| base.get("template_revision"))
                    .or_else(|| base.get(revision_key))
                    .or_else(|| base.get(legacy_revision_key))
            } else {
                base.get(revision_key)
                    .or_else(|| base.get(legacy_revision_key))
            }
            .and_then(Value::as_i64);
            match (id_value, revision_value) {
                (None, None) => Ok((fallback_id, fallback_revision)),
                (Some(id), Some(revision)) if revision > 0 => {
                    let template_id =
                        id.parse::<EntityId>()
                            .map_err(|_| SettingsError::InvalidJson {
                                group: "base".to_owned(),
                                message: format!("{role}TemplateId must be a valid template ID"),
                            })?;
                    Ok((template_id, revision))
                }
                _ => Err(SettingsError::InvalidJson {
                    group: "base".to_owned(),
                    message: format!(
                        "{role}TemplateId and {role}TemplateRevision must be provided together"
                    ),
                }),
            }
        };
        let (rewrite_template_id, rewrite_template_revision) =
            read_template_binding("rewrite", snapshot.template_id, snapshot.template_revision)?;
        let (summary_template_id, summary_template_revision) =
            read_template_binding("summary", rewrite_template_id, rewrite_template_revision)?;
        let rewrite_template_snapshot = self.storage.create_template_snapshot(
            project_id,
            rewrite_template_id,
            rewrite_template_revision,
        )?;
        let summary_template_snapshot = self.storage.create_template_snapshot(
            project_id,
            summary_template_id,
            summary_template_revision,
        )?;
        snapshot.template_id = rewrite_template_id;
        snapshot.template_revision = rewrite_template_revision;
        snapshot.template_snapshot_id = rewrite_template_snapshot.id;
        config_object.insert(
            "templateId".to_owned(),
            Value::String(rewrite_template_id.to_string()),
        );
        config_object.insert(
            "templateRevision".to_owned(),
            Value::from(rewrite_template_revision),
        );
        config_object.insert(
            "rewriteTemplateId".to_owned(),
            Value::String(rewrite_template_id.to_string()),
        );
        config_object.insert(
            "rewriteTemplateRevision".to_owned(),
            Value::from(rewrite_template_revision),
        );
        config_object.insert(
            "rewriteTemplateSnapshotId".to_owned(),
            Value::String(rewrite_template_snapshot.id.to_string()),
        );
        config_object.insert(
            "summaryTemplateId".to_owned(),
            Value::String(summary_template_id.to_string()),
        );
        config_object.insert(
            "summaryTemplateRevision".to_owned(),
            Value::from(summary_template_revision),
        );
        config_object.insert(
            "summaryTemplateSnapshotId".to_owned(),
            Value::String(summary_template_snapshot.id.to_string()),
        );
        let allocation_config = strategy
            .get("rewriteAllocationMode")
            .or_else(|| config_object.get("rewriteAllocationMode"))
            .cloned()
            .unwrap_or_else(|| Value::String("proportional".to_owned()));
        let minimum = strategy
            .get("minSceneExpansionCharacters")
            .or_else(|| config_object.get("minSceneExpansionCharacters"))
            .cloned()
            .unwrap_or_else(|| Value::from(150));
        if !minimum.as_u64().is_some_and(|value| value <= 20_000) {
            return Err(SettingsError::InvalidJson {
                group: "strategy".to_owned(),
                message: "每场景最低加料字数必须为 0～20000 的整数".to_owned(),
            });
        }
        let maximum = strategy
            .get("maxSceneExpansionCharacters")
            .or_else(|| config_object.get("maxSceneExpansionCharacters"))
            .cloned()
            .unwrap_or_else(|| Value::from(0));
        let maximum_value = maximum
            .as_u64()
            .filter(|value| *value <= 20_000)
            .ok_or_else(|| SettingsError::InvalidJson {
                group: "strategy".to_owned(),
                message: "每场景最高加料字数必须为 0～20000 的整数".to_owned(),
            })?;
        crate::rewrite_budget::validate_scene_expansion_limits(
            minimum.as_u64().unwrap() as usize,
            maximum_value as usize,
        )
        .map_err(|message| SettingsError::InvalidJson {
            group: "strategy".to_owned(),
            message,
        })?;
        let allocation_mode = crate::rewrite_budget::rewrite_allocation_mode(
            &serde_json::json!({ "rewriteAllocationMode": allocation_config }).to_string(),
        )
        .map_err(|message| SettingsError::InvalidJson {
            group: "strategy".to_owned(),
            message,
        })?;
        config_object.insert("minSceneExpansionCharacters".to_owned(), minimum);
        config_object.insert("maxSceneExpansionCharacters".to_owned(), maximum);
        config_object.insert(
            "rewriteAllocationMode".to_owned(),
            Value::String(allocation_mode.as_str().to_owned()),
        );
        snapshot.config_json =
            serde_json::to_string(&config).map_err(|error| SettingsError::InvalidJson {
                group: "config".to_owned(),
                message: error.to_string(),
            })?;

        // Strategy settings are also mutable, but invalid values must not
        // silently replace the valid creation limits used by the snapshot.
        if let Some(concurrency) = positive_i64(&strategy, "concurrency")
            && (1..=64).contains(&concurrency)
        {
            snapshot.concurrency = concurrency;
        }
        if let Some(target) = positive_i64(&strategy, "targetCharacters")
            && (300..=20_000).contains(&target)
        {
            snapshot.target_characters = target;
        }
        Ok(snapshot)
    }

    pub fn preview(
        &self,
        project_id: EntityId,
        payload: &ProjectSettingsPayload,
    ) -> Result<SettingsImpactPreview, SettingsError> {
        let payload = self.canonical_payload(project_id, payload)?;
        self.preview_canonical(project_id, &payload)
    }

    fn preview_canonical(
        &self,
        project_id: EntityId,
        payload: &ProjectSettingsPayload,
    ) -> Result<SettingsImpactPreview, SettingsError> {
        let current = self.get(project_id)?;
        let old_base = parse_group("base", &current.base_json)?;
        let old_ai = parse_group("ai", &current.ai_json)?;
        let old_strategy = parse_group("strategy", &current.strategy_json)?;
        let new_base = parse_group("base", &payload.base_json)?;
        let new_ai = parse_group("ai", &payload.ai_json)?;
        let new_strategy = parse_group("strategy", &payload.strategy_json)?;
        let new_config = parse_group("config", &payload.config_json)?;
        if contains_secret_key(&new_base)
            || contains_secret_key(&new_ai)
            || contains_secret_key(&new_strategy)
            || contains_secret_key(&new_config)
        {
            return Err(SettingsError::RawCredential);
        }
        let mut changed_fields = Vec::new();
        changed_fields.extend(changed_keys("base", &old_base, &new_base));
        changed_fields.extend(changed_keys("ai", &old_ai, &new_ai));
        changed_fields.extend(changed_keys("strategy", &old_strategy, &new_strategy));
        if current.config_json != payload.config_json {
            changed_fields.push("config".to_owned());
        }
        let chapter_count = self.storage.count_project_chapters(project_id)?;
        let mut kinds = BTreeSet::new();
        for field in &changed_fields {
            for kind in dependencies_for_field(field) {
                kinds.insert(*kind);
            }
        }
        let changed_categories = changed_category_ids(&old_strategy, &new_strategy);
        let category_chapters = if changed_categories.is_empty() {
            Vec::new()
        } else {
            self.storage
                .chapters_using_categories(project_id, &changed_categories)?
        };
        let categories_only = !changed_fields.is_empty()
            && changed_fields
                .iter()
                .all(|field| field == "strategy.categoryRules");
        let impacts = kinds
            .into_iter()
            .map(|kind| SettingsImpact {
                kind: kind.to_owned(),
                affected_chapters: if categories_only {
                    category_chapters.len() as i64
                } else {
                    chapter_count
                },
                affected_results: self
                    .storage
                    .count_project_derived_results(project_id, kind)
                    .unwrap_or(0),
                chapter_ids: if categories_only {
                    category_chapters.clone()
                } else {
                    Vec::new()
                },
                reason: invalidation_reason(kind).to_owned(),
            })
            .collect::<Vec<_>>();
        let lock = self.storage.project_operation_lock(project_id)?;
        Ok(SettingsImpactPreview {
            project_id,
            current_revision: current.revision,
            expected_revision: payload.expected_revision,
            changed_fields,
            can_save: lock.is_none() && current.revision == payload.expected_revision,
            impacts,
            lock,
        })
    }

    pub fn save(
        &self,
        project_id: EntityId,
        payload: &ProjectSettingsPayload,
    ) -> Result<ProjectSettings, SettingsError> {
        let payload = self.canonical_payload(project_id, payload)?;
        let preview = self.preview_canonical(project_id, &payload)?;
        if let Some(lock) = preview.lock {
            return Err(SettingsError::Storage(
                StorageError::ProjectOperationLocked {
                    project_id,
                    lock_id: lock.lock_id,
                    kind: lock.kind,
                    reason: lock.reason,
                    affected_chapters: lock.affected_chapters,
                },
            ));
        }
        let invalidations = preview
            .impacts
            .into_iter()
            .flat_map(|impact| {
                if impact.affected_chapters == 0 {
                    return Vec::new();
                }
                if impact.chapter_ids.is_empty() {
                    vec![(impact.kind, None, impact.reason)]
                } else {
                    impact
                        .chapter_ids
                        .into_iter()
                        .map(|chapter_id| {
                            (impact.kind.clone(), Some(chapter_id), impact.reason.clone())
                        })
                        .collect()
                }
            })
            .collect::<Vec<_>>();
        Ok(self.storage.save_project_settings(
            project_id,
            payload.expected_revision,
            &payload.base_json,
            &payload.ai_json,
            &payload.strategy_json,
            &payload.config_json,
            &invalidations,
        )?)
    }

    fn canonical_payload(
        &self,
        project_id: EntityId,
        payload: &ProjectSettingsPayload,
    ) -> Result<ProjectSettingsPayload, SettingsError> {
        // Validate that a selected model is a saved model record and copy its
        // non-secret connection metadata into the project revision.  The
        // credential value never enters this JSON; only its opaque reference
        // is retained by the model record/configuration.
        let ai = parse_group("ai", &payload.ai_json)?;
        let ai_json = canonical_ai_json(&self.storage, ai)?;
        // Older project settings can retain a template revision that was
        // removed during a catalog migration or a scoped sync.  Keep the
        // project editable by rebinding that stale revision to the template's
        // current readable revision before the settings transaction is
        // persisted.  The immutable creation snapshot remains untouched.
        let base = parse_group("base", &payload.base_json)?;
        let base_json = canonical_template_json(&self.storage, base)?;
        let mut strategy = parse_group("strategy", &payload.strategy_json)?;
        let mut strategy_json = payload.strategy_json.clone();
        if let Some(value) = strategy
            .get("processingMode")
            .or_else(|| strategy.get("processing_mode"))
            .cloned()
        {
            let mode = value
                .as_str()
                .and_then(crate::wizard::normalize_processing_mode)
                .ok_or_else(|| SettingsError::InvalidJson {
                    group: "strategy".to_owned(),
                    message: "processingMode must be automatic or semi_automatic".to_owned(),
                })?;
            let object = strategy
                .as_object_mut()
                .expect("strategy JSON is parsed as an object");
            object.insert("processingMode".to_owned(), Value::String(mode.to_owned()));
            object.remove("processing_mode");
            strategy_json = strategy.to_string();
        }
        if strategy
            .get("minSceneExpansionCharacters")
            .is_some_and(|value| !value.as_u64().is_some_and(|value| value <= 20_000))
        {
            return Err(SettingsError::InvalidJson {
                group: "strategy".to_owned(),
                message: "每场景最低加料字数必须为 0～20000 的整数".to_owned(),
            });
        }
        let mut limits: Value = match self.storage.get_project_snapshot(project_id) {
            Ok(snapshot) => parse_group("config", &snapshot.config_json)?,
            Err(StorageError::NotFound { .. }) => serde_json::json!({}),
            Err(error) => return Err(error.into()),
        };
        for key in [
            "minSceneExpansionCharacters",
            "maxSceneExpansionCharacters",
            "rewriteAllocationMode",
        ] {
            if let Some(value) = strategy.get(key) {
                limits[key] = value.clone();
            }
        }
        let limits_json = limits.to_string();
        let minimum = crate::rewrite_budget::min_scene_expansion_characters(&limits_json).map_err(
            |message| SettingsError::InvalidJson {
                group: "strategy".to_owned(),
                message,
            },
        )?;
        let maximum = crate::rewrite_budget::max_scene_expansion_characters(&limits_json).map_err(
            |message| SettingsError::InvalidJson {
                group: "strategy".to_owned(),
                message,
            },
        )?;
        crate::rewrite_budget::validate_scene_expansion_limits(minimum, maximum).map_err(
            |message| SettingsError::InvalidJson {
                group: "strategy".to_owned(),
                message,
            },
        )?;
        crate::rewrite_budget::rewrite_allocation_mode(&limits_json).map_err(|message| {
            SettingsError::InvalidJson {
                group: "strategy".to_owned(),
                message,
            }
        })?;
        if let Some(retry_count) = strategy
            .get("autoRetryCount")
            .or_else(|| strategy.get("auto_retry_count"))
            .and_then(Value::as_i64)
            && !(0..=10).contains(&retry_count)
        {
            return Err(SettingsError::InvalidJson {
                group: "strategy".to_owned(),
                message: "autoRetryCount must be between 0 and 10".to_owned(),
            });
        }
        Ok(ProjectSettingsPayload {
            expected_revision: payload.expected_revision,
            base_json,
            ai_json,
            strategy_json,
            config_json: payload.config_json.clone(),
        })
    }

    pub fn revisions(
        &self,
        project_id: EntityId,
    ) -> Result<Vec<renovel_domain::ProjectSettingsRevision>, SettingsError> {
        Ok(self.storage.list_project_settings_revisions(project_id)?)
    }

    pub fn invalidations(
        &self,
        project_id: EntityId,
    ) -> Result<Vec<DerivedInvalidation>, SettingsError> {
        Ok(self.storage.list_derived_invalidations(project_id)?)
    }

    pub fn global(&self) -> Result<GlobalConfig, SettingsError> {
        Ok(self.storage.get_global_config()?)
    }

    pub fn save_global(
        &self,
        expected_revision: i64,
        provider_json: &str,
        credential_refs_json: &str,
    ) -> Result<GlobalConfig, SettingsError> {
        Ok(self.storage.save_global_config(
            expected_revision,
            provider_json,
            credential_refs_json,
        )?)
    }
}

fn parse_group(group: &str, text: &str) -> Result<Value, SettingsError> {
    serde_json::from_str(text).map_err(|error| SettingsError::InvalidJson {
        group: group.to_owned(),
        message: error.to_string(),
    })
}

#[derive(Debug, Clone)]
struct ModelBinding {
    model_id: EntityId,
    model_revision: i64,
    model_config_json: String,
}

/// Older project archives can retain a role binding whose catalog record was
/// removed on this device.  Reading the workspace must still succeed so the
/// settings editor can replace that stale binding.  Saving remains strict and
/// validates the newly selected model record through `canonical_ai_json`.
fn optional_role_model_binding(
    storage: &Storage,
    ai: &Value,
    role: &str,
) -> Result<Option<ModelBinding>, SettingsError> {
    match role_model_binding(storage, ai, role) {
        Err(SettingsError::Storage(StorageError::NotFound { entity, .. })) if entity == "model" => {
            Ok(None)
        }
        result => result,
    }
}

fn canonical_ai_json(storage: &Storage, ai: Value) -> Result<String, SettingsError> {
    let mut object = match ai {
        Value::Object(object) => object,
        _ => {
            return Err(SettingsError::InvalidJson {
                group: "ai".to_owned(),
                message: "settings group must be a JSON object".to_owned(),
            });
        }
    };
    let Some(rewrite_model_id_value) = object
        .get("modelId")
        .or_else(|| object.get("model_id"))
        .or_else(|| object.get("rewriteModelId"))
        .or_else(|| object.get("rewrite_model_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return serde_json::to_string(&Value::Object(object)).map_err(|error| {
            SettingsError::InvalidJson {
                group: "ai".to_owned(),
                message: error.to_string(),
            }
        });
    };
    let rewrite_model_id =
        rewrite_model_id_value
            .parse::<EntityId>()
            .map_err(|_| SettingsError::InvalidJson {
                group: "ai".to_owned(),
                message: "rewriteModelId must be a saved model ID".to_owned(),
            })?;
    let summary_model_id = object
        .get("summaryModelId")
        .or_else(|| object.get("summary_model_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(rewrite_model_id_value)
        .parse::<EntityId>()
        .map_err(|_| SettingsError::InvalidJson {
            group: "ai".to_owned(),
            message: "summaryModelId must be a saved model ID".to_owned(),
        })?;
    let rewrite_record = storage.get_model_record(rewrite_model_id)?;
    let summary_record = storage.get_model_record(summary_model_id)?;
    if crate::illustrations::is_media_model(&rewrite_record.model)
        || crate::illustrations::is_media_model(&summary_record.model)
    {
        return Err(SettingsError::InvalidJson {
            group: "ai".to_owned(),
            message: "Summary and rewrite roles require text models".to_owned(),
        });
    }
    // Connection metadata belongs to the selected catalog records. Taking it
    // from those records prevents a client that changes one role from carrying
    // the other role's endpoint or credential into the next run.
    object.insert(
        "modelId".to_owned(),
        Value::String(rewrite_model_id.to_string()),
    );
    object.insert(
        "rewriteModelId".to_owned(),
        Value::String(rewrite_model_id.to_string()),
    );
    object.insert(
        "summaryModelId".to_owned(),
        Value::String(summary_model_id.to_string()),
    );
    object.insert(
        "modelRevision".to_owned(),
        Value::from(rewrite_record.model.revision),
    );
    object.insert(
        "provider".to_owned(),
        Value::String(rewrite_record.model.provider.clone()),
    );
    object.insert(
        "modelName".to_owned(),
        Value::String(rewrite_record.model.model_id.clone()),
    );
    object.insert(
        "displayName".to_owned(),
        Value::String(rewrite_record.model.display_name.clone()),
    );
    object.insert(
        "modelConfig".to_owned(),
        frozen_model_config(&rewrite_record, None),
    );
    object.insert(
        "rewriteModelRevision".to_owned(),
        Value::from(rewrite_record.model.revision),
    );
    object.insert(
        "rewriteModelConfig".to_owned(),
        frozen_model_config(&rewrite_record, None),
    );
    object.insert(
        "summaryModelRevision".to_owned(),
        Value::from(summary_record.model.revision),
    );
    object.insert(
        "summaryModelConfig".to_owned(),
        frozen_model_config(&summary_record, None),
    );
    if let Some(reference) = rewrite_record.credential_ref.as_deref() {
        object.insert(
            "credentialRef".to_owned(),
            Value::String(reference.to_owned()),
        );
    } else {
        object.remove("credentialRef");
    }
    serde_json::to_string(&Value::Object(object)).map_err(|error| SettingsError::InvalidJson {
        group: "ai".to_owned(),
        message: error.to_string(),
    })
}

fn canonical_template_json(storage: &Storage, base: Value) -> Result<String, SettingsError> {
    let mut object = match base {
        Value::Object(object) => object,
        value => {
            return serde_json::to_string(&value).map_err(|error| SettingsError::InvalidJson {
                group: "base".to_owned(),
                message: error.to_string(),
            });
        }
    };

    let repair_binding = |object: &mut serde_json::Map<String, Value>, role: &str| {
        let (id_keys, revision_keys): (&[&str], &[&str]) = if role == "rewrite" {
            (
                &[
                    "templateId",
                    "template_id",
                    "rewriteTemplateId",
                    "rewrite_template_id",
                ],
                &[
                    "templateRevision",
                    "template_revision",
                    "rewriteTemplateRevision",
                    "rewrite_template_revision",
                ],
            )
        } else {
            (
                &["summaryTemplateId", "summary_template_id"],
                &["summaryTemplateRevision", "summary_template_revision"],
            )
        };
        let template_id = id_keys
            .iter()
            .find_map(|key| object.get(*key).and_then(Value::as_str))
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .and_then(|value| value.parse::<EntityId>().ok());
        let Some(template_id) = template_id else {
            return;
        };
        let revision = revision_keys
            .iter()
            .find_map(|key| object.get(*key).and_then(Value::as_i64));
        let Some(revision) = revision.filter(|revision| *revision > 0) else {
            return;
        };
        if storage
            .read_template_revision(template_id, revision)
            .is_ok()
        {
            return;
        }
        let Ok(template) = storage.get_template(template_id) else {
            return;
        };
        let current_revision = template.current_revision;
        if current_revision < 1
            || storage
                .read_template_revision(template_id, current_revision)
                .is_err()
        {
            return;
        }
        let primary_revision_key = revision_keys[0];
        object.insert(
            primary_revision_key.to_owned(),
            Value::from(current_revision),
        );
        if role == "rewrite" {
            object.insert("templateRevision".to_owned(), Value::from(current_revision));
            object.insert(
                "rewriteTemplateRevision".to_owned(),
                Value::from(current_revision),
            );
        } else {
            object.insert(
                "summaryTemplateRevision".to_owned(),
                Value::from(current_revision),
            );
        }
    };

    repair_binding(&mut object, "rewrite");
    repair_binding(&mut object, "summary");
    serde_json::to_string(&Value::Object(object)).map_err(|error| SettingsError::InvalidJson {
        group: "base".to_owned(),
        message: error.to_string(),
    })
}

fn role_model_binding(
    storage: &Storage,
    ai: &Value,
    role: &str,
) -> Result<Option<ModelBinding>, SettingsError> {
    let Some(model_id_value) = role_model_id_value(ai, role)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Ok(None);
    };
    let model_id = model_id_value
        .parse::<EntityId>()
        .map_err(|_| SettingsError::InvalidJson {
            group: "ai".to_owned(),
            message: format!("{role}ModelId must be a saved model ID"),
        })?;
    let record = storage.get_model_record(model_id)?;
    if crate::illustrations::is_media_model(&record.model) {
        return Err(SettingsError::InvalidJson {
            group: "ai".to_owned(),
            message: format!("{role} requires a text model"),
        });
    }
    let model_config = frozen_model_config(
        &record,
        compatible_saved_model_config(&record, role_model_config_value(ai, role)),
    );
    let model_config_json =
        serde_json::to_string(&model_config).map_err(|error| SettingsError::InvalidJson {
            group: "ai".to_owned(),
            message: error.to_string(),
        })?;
    let model_revision = role_model_revision_value(ai, role)
        .and_then(Value::as_i64)
        .filter(|revision| *revision > 0)
        .unwrap_or(record.model.revision);
    Ok(Some(ModelBinding {
        model_id,
        model_revision,
        model_config_json,
    }))
}

fn role_model_id_value<'a>(ai: &'a Value, role: &str) -> Option<&'a Value> {
    explicit_role_model_id_value(ai, role).or_else(|| {
        (role == "summary")
            .then(|| ai.get("modelId").or_else(|| ai.get("model_id")))
            .flatten()
    })
}

fn explicit_role_model_id_value<'a>(ai: &'a Value, role: &str) -> Option<&'a Value> {
    match role {
        "summary" => ai
            .get("summaryModelId")
            .or_else(|| ai.get("summary_model_id")),
        _ => ai
            .get("rewriteModelId")
            .or_else(|| ai.get("rewrite_model_id"))
            .or_else(|| ai.get("modelId"))
            .or_else(|| ai.get("model_id")),
    }
}

fn role_model_config_value<'a>(ai: &'a Value, role: &str) -> Option<&'a Value> {
    let role_config = match role {
        "summary" => ai
            .get("summaryModelConfig")
            .or_else(|| ai.get("summary_model_config")),
        _ => ai
            .get("rewriteModelConfig")
            .or_else(|| ai.get("rewrite_model_config")),
    };
    role_config.or_else(|| {
        // A legacy `modelConfig` is safe only when both roles still point to
        // the same model.  Otherwise it is the rewrite role's endpoint and
        // must not leak into an independently selected summary binding.
        if role == "summary" && roles_use_different_models(ai) {
            None
        } else {
            ai.get("modelConfig")
        }
    })
}

fn roles_use_different_models(ai: &Value) -> bool {
    let rewrite = role_model_id_value(ai, "rewrite")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let summary = explicit_role_model_id_value(ai, "summary")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());
    summary.is_some_and(|summary| rewrite.is_some_and(|rewrite| summary != rewrite))
}

fn compatible_saved_model_config<'a>(
    record: &renovel_storage::ModelRecord,
    saved_config: Option<&'a Value>,
) -> Option<&'a Value> {
    let saved_config = saved_config?;
    let object = saved_config.as_object()?;
    let model_name = object
        .get("modelName")
        .or_else(|| object.get("model_name"))
        .or_else(|| object.get("modelId"))
        .or_else(|| object.get("model_id"))
        .and_then(Value::as_str)?;
    (model_name == record.model.model_id).then_some(saved_config)
}

fn role_model_revision_value<'a>(ai: &'a Value, role: &str) -> Option<&'a Value> {
    let role_revision = match role {
        "summary" => ai
            .get("summaryModelRevision")
            .or_else(|| ai.get("summary_model_revision")),
        _ => ai
            .get("rewriteModelRevision")
            .or_else(|| ai.get("rewrite_model_revision")),
    };
    role_revision.or_else(|| {
        if role == "summary" && roles_use_different_models(ai) {
            None
        } else {
            ai.get("modelRevision")
        }
    })
}

fn insert_role_snapshot(
    object: &mut serde_json::Map<String, Value>,
    role: &str,
    binding: &ModelBinding,
) {
    let prefix = if role == "summary" {
        "summary"
    } else {
        "rewrite"
    };
    object.insert(
        format!("{prefix}ModelId"),
        Value::String(binding.model_id.to_string()),
    );
    object.insert(
        format!("{prefix}ModelRevision"),
        Value::from(binding.model_revision),
    );
    object.insert(
        format!("{prefix}ModelConfig"),
        serde_json::from_str(&binding.model_config_json).unwrap_or(Value::Null),
    );
}

fn frozen_model_config(
    record: &renovel_storage::ModelRecord,
    saved_config: Option<&Value>,
) -> Value {
    let mut config = saved_config
        .filter(|value| value.is_object())
        .cloned()
        .or_else(|| serde_json::from_str(&record.model.config_json).ok())
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
    let object = config
        .as_object_mut()
        .expect("model configuration must be an object");
    // These fields are metadata for the frozen run snapshot. Provider
    // adapters ignore them, while the server uses modelName to prevent a
    // later catalog edit from changing an already-created run.
    object.insert(
        "modelId".to_owned(),
        Value::String(record.model.model_id.clone()),
    );
    object.insert(
        "modelName".to_owned(),
        Value::String(record.model.model_id.clone()),
    );
    object.insert(
        "provider".to_owned(),
        Value::String(record.model.provider.clone()),
    );
    object.insert(
        "modelRevision".to_owned(),
        Value::from(record.model.revision),
    );
    if let Some(reference) = record.credential_ref.as_deref() {
        object.insert(
            "credentialRef".to_owned(),
            Value::String(reference.to_owned()),
        );
    } else {
        object.remove("credentialRef");
        object.remove("credential_ref");
    }
    config
}

fn positive_i64(value: &Value, key: &str) -> Option<i64> {
    value
        .get(key)
        .and_then(Value::as_i64)
        .filter(|value| *value > 0)
}

fn changed_keys(group: &str, old: &Value, new: &Value) -> Vec<String> {
    let (Value::Object(old), Value::Object(new)) = (old, new) else {
        return (old != new)
            .then(|| format!("{group}.*"))
            .into_iter()
            .collect();
    };
    let keys = old
        .keys()
        .chain(new.keys())
        .cloned()
        .collect::<BTreeSet<_>>();
    keys.into_iter()
        .filter(|key| old.get(key) != new.get(key))
        .map(|key| format!("{group}.{key}"))
        .collect()
}

fn invalidation_reason(kind: &str) -> &'static str {
    match kind {
        "source" => "基础设置变化使源输入依赖失效",
        "split" => "基础设置变化使拆分边界失效",
        "summary" => "设置变化使章节总结输入失效",
        "identification" => "识别规则变化使场景识别输入失效；章节总结保留",
        "scenes" => "设置变化使场景识别与审核失效",
        "rewrite_plan" => "设置变化使改写计划失效",
        "rewrite_output" => "设置变化使旧候选结果失效；历史版本仍保留",
        "quality" => "策略目标变化只需要重新计算质量",
        _ => "设置变化使派生结果需要重新验证",
    }
}

fn dependencies_for_field(field: &str) -> &'static [&'static str] {
    match field {
        "base.name"
        | "base.projectName"
        | "base.concurrency"
        | "strategy.concurrency"
        | "strategy.processingMode"
        | "strategy.autoRetryCount"
        | "ai.timeout"
        | "ai.timeoutSeconds"
        | "base.timeout"
        | "base.timeoutSeconds"
        | "strategy.timeout"
        | "strategy.timeoutSeconds" => &[],
        "base.targetCharacters"
        | "strategy.targetCharacters"
        | "strategy.minSceneExpansionCharacters"
        | "strategy.maxSceneExpansionCharacters"
        | "strategy.rewriteAllocationMode" => &["rewrite_plan", "quality"],
        "base.tolerancePercent" | "strategy.tolerancePercent" | "strategy.target" => &["quality"],
        "strategy.generalRules" | "strategy.categoryRules" | "strategy.rewriteRules" => {
            &["rewrite_plan", "rewrite_output", "quality"]
        }
        "strategy.identificationRules"
        | "strategy.categories"
        | "strategy.identificationTemplate" => &[
            "identification",
            "scenes",
            "rewrite_plan",
            "rewrite_output",
            "quality",
        ],
        "strategy.summaryTemplate"
        | "strategy.systemPrompt"
        | "strategy.templateDocument"
        | "strategy.summaryTemplateDocument"
        | "strategy.rewriteTemplateDocument"
        | "base.templateId"
        | "base.templateRevision"
        | "base.summaryTemplateId"
        | "base.summaryTemplateRevision"
        | "base.rewriteTemplateId"
        | "base.rewriteTemplateRevision" => &[
            "summary",
            "identification",
            "scenes",
            "rewrite_plan",
            "rewrite_output",
            "quality",
        ],
        "base.sourceId"
        | "base.sourceRevision"
        | "base.encoding"
        | "base.splitRevision"
        | "base.splitOptions" => &[
            "split",
            "summary",
            "identification",
            "scenes",
            "rewrite_plan",
            "rewrite_output",
            "quality",
        ],
        field if field.starts_with("ai.") => &[
            "summary",
            "identification",
            "scenes",
            "rewrite_plan",
            "rewrite_output",
            "quality",
        ],
        // Unknown configuration changes fail closed; future settings must be
        // explicitly classified before they can retain existing results.
        _ => &[
            "summary",
            "identification",
            "scenes",
            "rewrite_plan",
            "rewrite_output",
            "quality",
        ],
    }
}

fn changed_category_ids(old: &Value, new: &Value) -> Vec<String> {
    let old_rules = old.get("categoryRules").and_then(Value::as_object);
    let new_rules = new.get("categoryRules").and_then(Value::as_object);
    let keys = old_rules
        .into_iter()
        .flat_map(|rules| rules.keys())
        .chain(new_rules.into_iter().flat_map(|rules| rules.keys()))
        .cloned()
        .collect::<BTreeSet<_>>();
    keys.into_iter()
        .filter(|key| {
            old_rules.and_then(|rules| rules.get(key)) != new_rules.and_then(|rules| rules.get(key))
        })
        .collect()
}

fn contains_secret_key(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.iter().any(|(key, child)| {
            let key = key.to_ascii_lowercase();
            key.contains("apikey")
                || key.contains("api_key")
                || key == "token"
                || key.contains("secret")
                || key.contains("password")
                || contains_secret_key(child)
        }),
        Value::Array(values) => values.iter().any(contains_secret_key),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use renovel_domain::ProjectCreationRequest;
    use tempfile::TempDir;

    #[test]
    fn target_change_invalidates_allocation_and_quality() {
        let directory = TempDir::new().expect("directory");
        let storage =
            Arc::new(Storage::open_in_memory(directory.path().join("blobs")).expect("storage"));
        let project = storage.create_project("settings").expect("project");
        let service = SettingsService::new(storage);
        let current = service.get(project.id).expect("settings");
        let preview = service
            .preview(
                project.id,
                &ProjectSettingsPayload {
                    expected_revision: current.revision,
                    base_json: current.base_json.clone(),
                    ai_json: current.ai_json.clone(),
                    strategy_json: r#"{"targetCharacters":9000}"#.to_owned(),
                    config_json: current.config_json.clone(),
                },
            )
            .expect("preview");
        assert_eq!(
            preview
                .impacts
                .iter()
                .map(|impact| impact.kind.as_str())
                .collect::<Vec<_>>(),
            vec!["quality", "rewrite_plan"]
        );
    }

    #[test]
    fn execution_snapshot_survives_a_missing_historical_role_model() {
        let directory = TempDir::new().unwrap();
        let storage = Arc::new(Storage::open_in_memory(directory.path().join("blobs")).unwrap());
        let project = storage.create_project("stale model binding").unwrap();
        let source = storage.create_source(project.id).unwrap();
        let source_revision = storage
            .append_source_revision(source.id, 0, b"fixture chapter", "UTF-8")
            .unwrap();
        let split_revision = storage
            .append_split_revision(
                source.id,
                source_revision.revision,
                "stale-model-split",
                "{}",
                br#"{"nodes":[{"kind":"chapter","title":"fixture","text":"fixture chapter","byte_start":0,"byte_end":15,"chapter_index":0}]}"#,
                1,
                1,
            )
            .unwrap();
        let model = storage
            .create_model("mock", "fixture-model", "Fixture model", "{}")
            .unwrap();
        let (template, revision) = storage
            .create_template_with_revision("fixture template", None, br#"{}"#)
            .unwrap();
        let snapshot = storage
            .create_project_snapshot(&ProjectCreationRequest {
                project_name: "stale model binding snapshot".into(),
                source_id: source.id,
                source_revision: source_revision.revision,
                split_revision: split_revision.revision,
                model_id: model.id,
                template_id: template.id,
                template_revision: revision.revision,
                mode: "automatic".into(),
                concurrency: 1,
                target_characters: 300,
                config_json: "{}".into(),
                idempotency_key: "stale-model-binding".into(),
            })
            .unwrap();
        let settings = storage
            .get_or_create_project_settings(snapshot.project_id)
            .unwrap();
        let mut ai: Value = serde_json::from_str(&settings.ai_json).unwrap();
        ai["summaryModelId"] = Value::String(EntityId::new_v4().to_string());
        storage
            .save_project_settings(
                snapshot.project_id,
                settings.revision,
                &settings.base_json,
                &ai.to_string(),
                &settings.strategy_json,
                &settings.config_json,
                &[],
            )
            .unwrap();

        let service = SettingsService::new(storage);
        let effective = service.execution_snapshot(snapshot.project_id).unwrap();
        assert_eq!(effective.model_id, model.id);
    }

    #[test]
    fn scene_limits_validate_and_persist_without_invalidating_identification() {
        let directory = TempDir::new().unwrap();
        let storage = Arc::new(Storage::open_in_memory(directory.path().join("blobs")).unwrap());
        let project = storage.create_project("limits").unwrap();
        let service = SettingsService::new(storage);
        let settings = service.get(project.id).unwrap();
        let mut payload = ProjectSettingsPayload {
            expected_revision: settings.revision,
            base_json: settings.base_json,
            ai_json: settings.ai_json,
            strategy_json: r#"{"minSceneExpansionCharacters":150,"maxSceneExpansionCharacters":700,"rewriteAllocationMode":"model"}"#.to_owned(),
            config_json: settings.config_json,
        };
        let preview = service.preview(project.id, &payload).unwrap();
        assert_eq!(
            preview
                .impacts
                .iter()
                .map(|impact| impact.kind.as_str())
                .collect::<Vec<_>>(),
            vec!["quality", "rewrite_plan"]
        );
        for invalid in [
            r#"{"maxSceneExpansionCharacters":149}"#,
            r#"{"maxSceneExpansionCharacters":700.5}"#,
            r#"{"maxSceneExpansionCharacters":-1}"#,
            r#"{"rewriteAllocationMode":"random"}"#,
        ] {
            payload.strategy_json = invalid.to_owned();
            assert!(service.preview(project.id, &payload).is_err());
        }
        payload.strategy_json = r#"{"minSceneExpansionCharacters":0,"maxSceneExpansionCharacters":0,"rewriteAllocationMode":"model"}"#.to_owned();
        service.save(project.id, &payload).unwrap();
        let saved: Value =
            serde_json::from_str(&service.get(project.id).unwrap().strategy_json).unwrap();
        assert_eq!(saved["minSceneExpansionCharacters"], 0);
        assert_eq!(saved["maxSceneExpansionCharacters"], 0);
        assert_eq!(saved["rewriteAllocationMode"], "model");
    }

    #[test]
    fn field_invalidation_matrix_covers_each_dependency_class() {
        let cases = [
            ("base.timeout", Vec::<&str>::new()),
            ("base.concurrency", Vec::<&str>::new()),
            ("strategy.targetCharacters", vec!["rewrite_plan", "quality"]),
            (
                "strategy.rewriteAllocationMode",
                vec!["rewrite_plan", "quality"],
            ),
            (
                "strategy.minSceneExpansionCharacters",
                vec!["rewrite_plan", "quality"],
            ),
            ("strategy.processingMode", vec![]),
            (
                "strategy.generalRules",
                vec!["rewrite_plan", "rewrite_output", "quality"],
            ),
            (
                "strategy.identificationRules",
                vec![
                    "identification",
                    "scenes",
                    "rewrite_plan",
                    "rewrite_output",
                    "quality",
                ],
            ),
            (
                "strategy.summaryTemplate",
                vec![
                    "summary",
                    "identification",
                    "scenes",
                    "rewrite_plan",
                    "rewrite_output",
                    "quality",
                ],
            ),
            (
                "base.sourceRevision",
                vec![
                    "split",
                    "summary",
                    "identification",
                    "scenes",
                    "rewrite_plan",
                    "rewrite_output",
                    "quality",
                ],
            ),
            (
                "ai.modelId",
                vec![
                    "summary",
                    "identification",
                    "scenes",
                    "rewrite_plan",
                    "rewrite_output",
                    "quality",
                ],
            ),
        ];
        for (field, expected) in cases {
            let actual = dependencies_for_field(field).to_vec();
            assert_eq!(actual, expected, "matrix entry {field}");
        }
    }

    #[test]
    fn saved_model_binding_is_used_for_new_execution_snapshot() {
        let directory = TempDir::new().expect("directory");
        let storage =
            Arc::new(Storage::open_in_memory(directory.path().join("blobs")).expect("storage"));
        let project = storage.create_project("model binding").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let source_revision = storage
            .append_source_revision(source.id, 0, b"fixture chapter", "UTF-8")
            .expect("source revision");
        let split_revision = storage
            .append_split_revision(
                source.id,
                source_revision.revision,
                "model-binding-split",
                "{}",
                br#"{"nodes":[{"kind":"chapter","title":"fixture","text":"fixture chapter","byte_start":0,"byte_end":15,"chapter_index":0}]}"#,
                1,
                1,
            )
            .expect("split revision");
        let old_model = storage
            .create_model(
                "mock",
                "old-wire-model",
                "Old model",
                r#"{"baseUrl":"http://127.0.0.1:1","protocol":"openai_chat_completions"}"#,
            )
            .expect("old model");
        let new_model = storage
            .create_model(
                "mock",
                "new-wire-model",
                "New model",
                r#"{"baseUrl":"http://127.0.0.1:2","protocol":"openai_responses"}"#,
            )
            .expect("new model");
        let (template, template_revision) = storage
            .create_template_with_revision("model binding", None, br#"{"prompt":"fixture"}"#)
            .expect("template");
        let creation_snapshot = storage
            .create_project_snapshot(&ProjectCreationRequest {
                project_name: "model binding snapshot".to_owned(),
                source_id: source.id,
                source_revision: source_revision.revision,
                split_revision: split_revision.revision,
                model_id: old_model.id,
                template_id: template.id,
                template_revision: template_revision.revision,
                mode: "automatic".to_owned(),
                concurrency: 2,
                target_characters: 500,
                config_json: "{}".to_owned(),
                idempotency_key: "model-binding-snapshot".to_owned(),
            })
            .expect("creation snapshot");
        let service = SettingsService::new(Arc::clone(&storage));
        let current = service.get(creation_snapshot.project_id).expect("settings");
        let mut ai = parse_group("ai", &current.ai_json).expect("ai");
        ai["modelId"] = Value::String(new_model.id.to_string());
        let saved = service
            .save(
                creation_snapshot.project_id,
                &ProjectSettingsPayload {
                    expected_revision: current.revision,
                    base_json: current.base_json.clone(),
                    ai_json: serde_json::to_string(&ai).expect("ai json"),
                    strategy_json: r#"{"concurrency":3,"targetCharacters":1000,"processingMode":"semi_automatic"}"#.to_owned(),
                    config_json: current.config_json.clone(),
                },
            )
            .expect("save model settings");
        assert_eq!(saved.revision, current.revision + 1);

        let effective = service
            .execution_snapshot(creation_snapshot.project_id)
            .expect("effective snapshot");
        assert_eq!(effective.mode, "semi_automatic");
        let effective_config: Value =
            serde_json::from_str(&effective.config_json).expect("effective config");
        assert_eq!(effective_config["mode"], "semi_automatic");
        assert_eq!(effective_config["processingMode"], "semi_automatic");
        assert_eq!(effective.model_id, new_model.id);
        assert_eq!(effective.concurrency, 3);
        assert_eq!(effective.target_characters, 1000);
        let frozen_config: Value =
            serde_json::from_str(&effective.model_config_json).expect("frozen model config");
        // This is the wire value a fake provider receives; it proves that a
        // later run cannot fall back to the old creation snapshot's model.
        assert_eq!(frozen_config["modelName"], "new-wire-model");
        assert_eq!(frozen_config["modelId"], "new-wire-model");
        assert_eq!(frozen_config["baseUrl"], "http://127.0.0.1:2");
        assert_eq!(frozen_config["protocol"], "openai_responses");

        let saved_lower_target = service
            .save(
                creation_snapshot.project_id,
                &ProjectSettingsPayload {
                    expected_revision: saved.revision,
                    base_json: saved.base_json.clone(),
                    ai_json: saved.ai_json.clone(),
                    strategy_json:
                        r#"{"concurrency":3,"targetCharacters":300,"processingMode":"automatic"}"#
                            .to_owned(),
                    config_json: saved.config_json.clone(),
                },
            )
            .expect("save lower target");
        let lower_target_effective = service
            .execution_snapshot(creation_snapshot.project_id)
            .expect("effective lower target snapshot");
        assert_eq!(saved_lower_target.revision, saved.revision + 1);
        assert_eq!(lower_target_effective.target_characters, 300);
        assert_eq!(lower_target_effective.mode, "automatic");

        // Existing runs retain their serialized creation snapshot. Changing
        // settings must never mutate the model used by an already-started run.
        assert_eq!(creation_snapshot.model_id, old_model.id);
        assert_eq!(creation_snapshot.model_id != effective.model_id, true);
    }

    #[test]
    fn saved_template_binding_is_used_for_new_execution_snapshot() {
        let directory = TempDir::new().expect("directory");
        let storage =
            Arc::new(Storage::open_in_memory(directory.path().join("blobs")).expect("storage"));
        let project = storage.create_project("template binding").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let source_revision = storage
            .append_source_revision(source.id, 0, b"fixture chapter", "UTF-8")
            .expect("source revision");
        let split_revision = storage
            .append_split_revision(
                source.id,
                source_revision.revision,
                "template-binding-split",
                "{}",
                br#"{"nodes":[{"kind":"chapter","title":"fixture","text":"fixture chapter","byte_start":0,"byte_end":15,"chapter_index":0}]}"#,
                1,
                1,
            )
            .expect("split revision");
        let model = storage
            .create_model(
                "mock",
                "template-binding-model",
                "Template binding model",
                r#"{"baseUrl":"http://127.0.0.1:1","protocol":"openai_chat_completions"}"#,
            )
            .expect("model");
        let (old_template, old_revision) = storage
            .create_template_with_revision("old template", None, br#"{"schemaVersion":2}"#)
            .expect("old template");
        let (new_template, new_revision) = storage
            .create_template_with_revision("new template", None, br#"{"schemaVersion":2}"#)
            .expect("new template");
        let creation_snapshot = storage
            .create_project_snapshot(&ProjectCreationRequest {
                project_name: "template binding snapshot".to_owned(),
                source_id: source.id,
                source_revision: source_revision.revision,
                split_revision: split_revision.revision,
                model_id: model.id,
                template_id: old_template.id,
                template_revision: old_revision.revision,
                mode: "automatic".to_owned(),
                concurrency: 2,
                target_characters: 500,
                config_json: "{}".to_owned(),
                idempotency_key: "template-binding-snapshot".to_owned(),
            })
            .expect("creation snapshot");
        let service = SettingsService::new(Arc::clone(&storage));
        let current = service.get(creation_snapshot.project_id).expect("settings");
        let mut base = parse_group("base", &current.base_json).expect("base");
        base["templateId"] = Value::String(new_template.id.to_string());
        base["templateRevision"] = Value::from(new_revision.revision);
        service
            .save(
                creation_snapshot.project_id,
                &ProjectSettingsPayload {
                    expected_revision: current.revision,
                    base_json: serde_json::to_string(&base).expect("base json"),
                    ai_json: current.ai_json.clone(),
                    strategy_json: current.strategy_json.clone(),
                    config_json: current.config_json.clone(),
                },
            )
            .expect("save template settings");

        let effective = service
            .execution_snapshot(creation_snapshot.project_id)
            .expect("effective snapshot");
        assert_eq!(effective.template_id, new_template.id);
        assert_eq!(effective.template_revision, new_revision.revision);
        assert_ne!(
            effective.template_snapshot_id,
            creation_snapshot.template_snapshot_id
        );
        // Existing creation snapshots remain immutable for replay/audit.
        assert_eq!(creation_snapshot.template_id, old_template.id);
        assert_eq!(creation_snapshot.template_revision, old_revision.revision);
    }

    #[test]
    fn stale_template_revision_is_rebound_when_settings_are_saved() {
        let directory = TempDir::new().expect("directory");
        let storage =
            Arc::new(Storage::open_in_memory(directory.path().join("blobs")).expect("storage"));
        let project = storage
            .create_project("stale template binding")
            .expect("project");
        let (template, revision) = storage
            .create_template_with_revision("current template", None, br#"{"prompt":"current"}"#)
            .expect("template");
        let service = SettingsService::new(storage);
        let current = service.get(project.id).expect("settings");
        let base = serde_json::json!({
            "templateId": template.id,
            "templateRevision": 109,
            "rewriteTemplateId": template.id,
            "rewriteTemplateRevision": 109,
            "summaryTemplateId": template.id,
            "summaryTemplateRevision": 109,
        });

        let saved = service
            .save(
                project.id,
                &ProjectSettingsPayload {
                    expected_revision: current.revision,
                    base_json: base.to_string(),
                    ai_json: current.ai_json,
                    strategy_json: current.strategy_json,
                    config_json: current.config_json,
                },
            )
            .expect("save settings with stale revision");
        let saved_base: Value = serde_json::from_str(&saved.base_json).expect("saved base");
        assert_eq!(saved_base["templateRevision"], revision.revision);
        assert_eq!(saved_base["rewriteTemplateRevision"], revision.revision);
        assert_eq!(saved_base["summaryTemplateRevision"], revision.revision);
    }

    #[test]
    fn summary_and_rewrite_bindings_are_frozen_independently() {
        let directory = TempDir::new().expect("directory");
        let storage =
            Arc::new(Storage::open_in_memory(directory.path().join("blobs")).expect("storage"));
        let project = storage
            .create_project("independent roles")
            .expect("project");
        let source = storage.create_source(project.id).expect("source");
        let source_revision = storage
            .append_source_revision(source.id, 0, b"fixture chapter", "UTF-8")
            .expect("source revision");
        let split_revision = storage
            .append_split_revision(
                source.id,
                source_revision.revision,
                "independent-roles-split",
                "{}",
                br#"{"nodes":[{"kind":"chapter","title":"fixture","text":"fixture chapter","byte_start":0,"byte_end":15,"chapter_index":0}]}"#,
                1,
                1,
            )
            .expect("split revision");
        let rewrite_model = storage
            .create_model(
                "mock",
                "rewrite-wire-model",
                "Rewrite model",
                r#"{"baseUrl":"http://127.0.0.1:3","protocol":"openai_chat_completions","temperature":0.4}"#,
            )
            .expect("rewrite model");
        let summary_model = storage
            .create_model(
                "mock",
                "summary-wire-model",
                "Summary model",
                r#"{"baseUrl":"http://127.0.0.1:4","protocol":"openai_responses","maxTokens":2048}"#,
            )
            .expect("summary model");
        let (template, template_revision) = storage
            .create_template_with_revision("independent roles", None, br#"{"prompt":"fixture"}"#)
            .expect("template");
        let (summary_template, summary_template_revision) = storage
            .create_template_with_revision(
                "independent summary template",
                None,
                br#"{"prompt":"summary"}"#,
            )
            .expect("summary template");
        let creation_snapshot = storage
            .create_project_snapshot(&ProjectCreationRequest {
                project_name: "independent roles snapshot".to_owned(),
                source_id: source.id,
                source_revision: source_revision.revision,
                split_revision: split_revision.revision,
                model_id: rewrite_model.id,
                template_id: template.id,
                template_revision: template_revision.revision,
                mode: "automatic".to_owned(),
                concurrency: 2,
                target_characters: 500,
                config_json: serde_json::json!({
                    "modelId": rewrite_model.id,
                    "rewriteModelId": rewrite_model.id,
                    "summaryModelId": summary_model.id,
                    "rewriteTemplateId": template.id,
                    "rewriteTemplateRevision": template_revision.revision,
                    "summaryTemplateId": summary_template.id,
                    "summaryTemplateRevision": summary_template_revision.revision,
                })
                .to_string(),
                idempotency_key: "independent-role-snapshot".to_owned(),
            })
            .expect("creation snapshot");
        let service = SettingsService::new(Arc::clone(&storage));
        let current = service.get(creation_snapshot.project_id).expect("settings");
        let mut ai = parse_group("ai", &current.ai_json).expect("ai");
        ai["modelId"] = Value::String(rewrite_model.id.to_string());
        ai["rewriteModelId"] = Value::String(rewrite_model.id.to_string());
        ai["summaryModelId"] = Value::String(summary_model.id.to_string());
        service
            .save(
                creation_snapshot.project_id,
                &ProjectSettingsPayload {
                    expected_revision: current.revision,
                    base_json: current.base_json.clone(),
                    ai_json: serde_json::to_string(&ai).expect("ai json"),
                    strategy_json: current.strategy_json.clone(),
                    config_json: current.config_json.clone(),
                },
            )
            .expect("save independent roles");

        let effective = service
            .execution_snapshot(creation_snapshot.project_id)
            .expect("effective snapshot");
        assert_eq!(effective.model_id, rewrite_model.id);
        let rewrite_config: Value =
            serde_json::from_str(&effective.model_config_json).expect("rewrite config");
        assert_eq!(rewrite_config["modelName"], "rewrite-wire-model");
        assert_eq!(rewrite_config["baseUrl"], "http://127.0.0.1:3");
        let snapshot_config: Value =
            serde_json::from_str(&effective.config_json).expect("snapshot config");
        assert_eq!(
            snapshot_config["rewriteModelId"],
            rewrite_model.id.to_string()
        );
        assert_eq!(
            snapshot_config["summaryModelId"],
            summary_model.id.to_string()
        );
        assert_eq!(
            snapshot_config["summaryModelConfig"]["modelName"],
            "summary-wire-model"
        );
        assert_eq!(
            snapshot_config["summaryModelConfig"]["baseUrl"],
            "http://127.0.0.1:4"
        );
        assert_eq!(
            snapshot_config["summaryModelConfig"]["protocol"],
            "openai_responses"
        );
        assert_eq!(
            snapshot_config["rewriteTemplateId"],
            template.id.to_string()
        );
        assert_eq!(
            snapshot_config["summaryTemplateId"],
            summary_template.id.to_string()
        );
        assert_ne!(
            snapshot_config["rewriteTemplateSnapshotId"],
            snapshot_config["summaryTemplateSnapshotId"]
        );
    }
}
