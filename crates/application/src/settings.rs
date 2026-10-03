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
    /// can always be replayed from its original inputs.  Project settings are
    /// the mutable binding for future runs; this method overlays the saved
    /// model binding and execution limits onto a clone of that creation
    /// snapshot.  Callers persist the returned value in their own run
    /// snapshot, so later settings/model edits cannot change an active run.
    pub fn execution_snapshot(
        &self,
        project_id: EntityId,
    ) -> Result<ProjectSnapshot, SettingsError> {
        let mut snapshot = self.storage.get_project_snapshot(project_id)?;
        let settings = self.get(project_id)?;
        let ai = parse_group("ai", &settings.ai_json)?;
        if let Some(binding) = model_binding(&self.storage, &ai)? {
            snapshot.model_id = binding.model_id;
            snapshot.model_revision = binding.model_revision;
            snapshot.model_config_json = binding.model_config_json;
        }

        // Strategy settings are also mutable, but invalid values must not
        // silently replace the valid creation limits used by the snapshot.
        let strategy = parse_group("strategy", &settings.strategy_json)?;
        if let Some(concurrency) = positive_i64(&strategy, "concurrency")
            && (1..=64).contains(&concurrency)
        {
            snapshot.concurrency = concurrency;
        }
        if let Some(target) = positive_i64(&strategy, "targetCharacters")
            && (500..=20_000).contains(&target)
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
        let _ = project_id; // retained in the signature for future project-scoped validation
        Ok(ProjectSettingsPayload {
            expected_revision: payload.expected_revision,
            base_json: payload.base_json.clone(),
            ai_json,
            strategy_json: payload.strategy_json.clone(),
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
    let Some(model_id_value) = object
        .get("modelId")
        .or_else(|| object.get("model_id"))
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
    let model_id = model_id_value
        .parse::<EntityId>()
        .map_err(|_| SettingsError::InvalidJson {
            group: "ai".to_owned(),
            message: "modelId must be a saved model ID".to_owned(),
        })?;
    let record = storage.get_model_record(model_id)?;
    // Connection metadata belongs to the selected catalog record. Taking it
    // from the record here prevents a legacy client that sends only a new
    // modelId from carrying the previous model's endpoint or credential into
    // the next run.
    let config = frozen_model_config(&record, None);
    object.insert("modelId".to_owned(), Value::String(model_id.to_string()));
    object.insert(
        "modelRevision".to_owned(),
        Value::from(record.model.revision),
    );
    object.insert(
        "provider".to_owned(),
        Value::String(record.model.provider.clone()),
    );
    object.insert(
        "modelName".to_owned(),
        Value::String(record.model.model_id.clone()),
    );
    object.insert(
        "displayName".to_owned(),
        Value::String(record.model.display_name.clone()),
    );
    object.insert("modelConfig".to_owned(), config);
    if let Some(reference) = record.credential_ref.as_deref() {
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

fn model_binding(storage: &Storage, ai: &Value) -> Result<Option<ModelBinding>, SettingsError> {
    let Some(model_id_value) = ai
        .get("modelId")
        .or_else(|| ai.get("model_id"))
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
            message: "modelId must be a saved model ID".to_owned(),
        })?;
    let record = storage.get_model_record(model_id)?;
    let model_config = frozen_model_config(&record, ai.get("modelConfig"));
    let model_config_json =
        serde_json::to_string(&model_config).map_err(|error| SettingsError::InvalidJson {
            group: "ai".to_owned(),
            message: error.to_string(),
        })?;
    let model_revision = ai
        .get("modelRevision")
        .or_else(|| ai.get("model_revision"))
        .and_then(Value::as_i64)
        .filter(|revision| *revision > 0)
        .unwrap_or(record.model.revision);
    Ok(Some(ModelBinding {
        model_id,
        model_revision,
        model_config_json,
    }))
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
        | "ai.timeout"
        | "ai.timeoutSeconds"
        | "base.timeout"
        | "base.timeoutSeconds"
        | "strategy.timeout"
        | "strategy.timeoutSeconds" => &[],
        "base.targetCharacters"
        | "base.tolerancePercent"
        | "strategy.targetCharacters"
        | "strategy.tolerancePercent"
        | "strategy.target" => &["quality"],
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
        | "base.templateId"
        | "base.templateRevision" => &[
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
    fn target_only_change_invalidates_quality_only() {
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
            vec!["quality"]
        );
    }

    #[test]
    fn field_invalidation_matrix_covers_each_dependency_class() {
        let cases = [
            ("base.timeout", Vec::<&str>::new()),
            ("base.concurrency", Vec::<&str>::new()),
            ("strategy.targetCharacters", vec!["quality"]),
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
                    strategy_json: r#"{"concurrency":3,"targetCharacters":1000}"#.to_owned(),
                    config_json: current.config_json.clone(),
                },
            )
            .expect("save model settings");
        assert_eq!(saved.revision, current.revision + 1);

        let effective = service
            .execution_snapshot(creation_snapshot.project_id)
            .expect("effective snapshot");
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

        // Existing runs retain their serialized creation snapshot. Changing
        // settings must never mutate the model used by an already-started run.
        assert_eq!(creation_snapshot.model_id, old_model.id);
        assert_eq!(creation_snapshot.model_id != effective.model_id, true);
    }
}
