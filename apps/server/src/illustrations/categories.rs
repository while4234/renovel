use super::*;
use renovel_storage::StorageError;

fn parse(value: &str) -> Result<Value, Response> {
    serde_json::from_str(value).map_err(|_| invalid("项目总结模板配置无法读取"))
}

fn binding(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

/// Only the effective summary document supplies the catalogue. Recursively
/// searching project JSON can accidentally mix rewrite and old template rules.
pub(super) fn summary_categories(store: &Storage, project_id: EntityId) -> Result<Value, Response> {
    let settings = match store.get_project_settings(project_id) {
        Ok(settings) => Some(settings),
        Err(StorageError::NotFound { .. }) => None,
        Err(err) => return Err(error(err.into())),
    };
    let strategy = settings
        .as_ref()
        .map(|s| parse(&s.strategy_json))
        .transpose()?
        .unwrap_or(json!({}));
    let base = settings
        .as_ref()
        .map(|s| parse(&s.base_json))
        .transpose()?
        .unwrap_or(json!({}));
    let snapshot = match store.get_project_snapshot(project_id) {
        Ok(snapshot) => Some(snapshot),
        Err(StorageError::NotFound { .. }) => None,
        Err(err) => return Err(error(err.into())),
    };
    let config = snapshot
        .as_ref()
        .map(|s| parse(&s.config_json))
        .transpose()?
        .unwrap_or(json!({}));
    let configured_id =
        binding(&base, "summaryTemplateId").or_else(|| binding(&base, "summary_template_id"));
    let frozen_id = binding(&config, "summaryTemplateId")
        .or_else(|| snapshot.as_ref().map(|s| s.template_id.to_string()));
    let template_id = configured_id.clone().or(frozen_id.clone());
    let local = strategy
        .get("summaryTemplateDocument")
        .or_else(|| strategy.get("templateDocument"))
        .or_else(|| {
            if configured_id.is_none() || configured_id == frozen_id {
                config
                    .get("summaryTemplateDocument")
                    .or_else(|| config.get("templateDocument"))
            } else {
                None
            }
        });
    let bytes = if let Some(document) = local {
        match document {
            Value::String(text) => text.as_bytes().to_vec(),
            _ => serde_json::to_vec(document).map_err(|_| invalid("项目总结模板无法解析"))?,
        }
    } else if let Some(id) = &template_id {
        let id: EntityId = id.parse().map_err(|_| invalid("项目总结模板标识无效"))?;
        let revision = base
            .get("summaryTemplateRevision")
            .or_else(|| base.get("summary_template_revision"))
            .and_then(Value::as_i64)
            .or_else(|| {
                config
                    .get("summaryTemplateRevision")
                    .and_then(Value::as_i64)
            })
            .or_else(|| snapshot.as_ref().map(|s| s.template_revision))
            .ok_or_else(|| invalid("项目总结模板版本缺失"))?;
        match store.get_template_snapshot(project_id, id, revision) {
            Ok(saved) => store.read_blob(&saved.blob_hash),
            Err(StorageError::NotFound { .. }) => store.read_template_revision(id, revision),
            Err(err) => Err(err),
        }
        .map_err(|err| error(err.into()))?
    } else {
        return Ok(json!({"templateId":null,"categories":[]}));
    };
    let raw: Value = serde_json::from_slice(&bytes).map_err(|_| invalid("项目总结模板无法解析"))?;
    // Legacy V1 parsing assigns a fresh document ID. Use the saved binding or
    // project identity instead, so preferences survive reopening the dialog.
    let identity = template_id
        .or_else(|| binding(&raw, "id"))
        .unwrap_or_else(|| format!("project-summary:{project_id}"));
    let mut document = renovel_templates::parse_template(&bytes)
        .map_err(|err| invalid(format!("项目总结模板无法解析：{err}")))?
        .document;
    document
        .identification
        .categories
        .sort_by_key(|category| category.order);
    let categories: Vec<_> = document
        .identification
        .categories
        .into_iter()
        .map(|category| json!({"id":category.id,"name":category.name}))
        .collect();
    Ok(json!({"templateId":identity,"categories":categories}))
}
