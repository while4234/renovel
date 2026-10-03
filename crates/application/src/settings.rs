//! Project settings, impact previews and field-level derived invalidation.

use std::collections::BTreeSet;
use std::sync::Arc;

use renovel_domain::{
    DerivedInvalidation, EntityId, GlobalConfig, ProjectOperationLock, ProjectSettings,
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

    pub fn preview(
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
        let preview = self.preview(project_id, payload)?;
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
}
