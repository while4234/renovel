//! Safe template documents and the V1/V2 compatibility boundary.
//!
//! The parser is deliberately data-only.  Imported prompt text is retained
//! for editing and export, but this crate never evaluates a prompt or sends it
//! to a model.  Legacy `rewriteTemplate` and `identifyTemplate` values are
//! parsed as JSON strings exactly once after the outer document is parsed.

use std::collections::{BTreeMap, BTreeSet};

use renovel_domain::{EntityId, Template, TemplateSnapshot};
use renovel_storage::{Storage, StorageError};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;
use uuid::Uuid;

pub const TEMPLATE_SCHEMA_VERSION: u8 = 2;
pub const MAX_TEMPLATE_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_TEXT_BYTES: usize = 512 * 1024;
pub const MAX_JSON_DEPTH: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateDocument {
    #[serde(rename = "schemaVersion")]
    pub schema_version: u8,
    pub id: String,
    pub name: String,
    pub revision: i64,
    #[serde(rename = "systemPrompt")]
    pub system_prompt: String,
    /// Optional instructions appended after the complete model context.
    /// Legacy templates omit this field and therefore default to an empty string.
    #[serde(default, rename = "systemPromptAfter")]
    pub system_prompt_after: String,
    #[serde(rename = "summaryPrompt")]
    pub summary_prompt: String,
    pub identification: Identification,
    pub rewriting: Rewriting,
    #[serde(flatten)]
    pub extensions: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Identification {
    pub categories: Vec<Category>,
    #[serde(flatten)]
    pub extensions: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Category {
    pub id: String,
    pub name: String,
    pub conditions: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub order: i32,
    #[serde(flatten)]
    pub extensions: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Rewriting {
    #[serde(rename = "commonPrompt")]
    pub common_prompt: String,
    #[serde(rename = "categoryPrompts")]
    pub category_prompts: BTreeMap<String, String>,
    #[serde(flatten)]
    pub extensions: BTreeMap<String, Value>,
}

fn default_enabled() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateFormat {
    V1,
    V2,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedTemplate {
    pub document: TemplateDocument,
    pub source_format: TemplateFormat,
    /// Risky rules remain in this isolated preview metadata and are never
    /// treated as executable application policy.
    pub risk_flags: Vec<RiskFlag>,
    pub isolated_preview: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RiskFlag {
    SensitiveInstructionText,
    UnsupportedExecutionField(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictStrategy {
    Overwrite,
    Rename,
    Skip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportStatus {
    Created,
    Overwritten,
    Renamed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportResult {
    pub status: ImportStatus,
    pub template_id: Option<EntityId>,
    pub revision: Option<i64>,
    pub parsed: ParsedTemplate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateExport {
    pub format: TemplateFormat,
    pub bytes: Vec<u8>,
    pub lost_metadata: Vec<String>,
}

#[derive(Debug, Error)]
pub enum TemplateError {
    #[error("template input exceeds {MAX_TEMPLATE_BYTES} bytes")]
    InputTooLarge,
    #[error("template input is not UTF-8")]
    InvalidUtf8,
    #[error("template JSON is invalid: {0}")]
    InvalidJson(String),
    #[error("template JSON nesting exceeds {MAX_JSON_DEPTH} levels")]
    TooDeep,
    #[error("template contains forbidden key {0}")]
    ForbiddenKey(String),
    #[error("template field {field} exceeds the text size limit")]
    TextTooLarge { field: String },
    #[error("template field {0} is required")]
    MissingField(String),
    #[error("template validation failed: {0}")]
    InvalidDocument(String),
    #[error("legacy field {field} contains invalid JSON: {message}")]
    InvalidNestedJson { field: String, message: String },
    #[error("template is not found: {0}")]
    NotFound(EntityId),
    #[error("storage error: {0}")]
    Storage(#[from] StorageError),
    #[error("JSON serialization failed: {0}")]
    Serialize(String),
}

#[derive(Debug, Deserialize)]
struct LegacyEnvelope {
    name: String,
    /// Older legacy exports omit a summary prompt.  Keep the
    /// legacy field optional so importing those documents does not require a
    /// fabricated prompt; the current document model represents the missing
    /// value as an empty summary prompt.
    #[serde(default, rename = "summaryTemplate")]
    summary_template: Option<String>,
    #[serde(rename = "rewriteTemplate")]
    rewrite_template: String,
    #[serde(rename = "identifyTemplate")]
    identify_template: String,
    #[serde(rename = "breakthroughTemplate")]
    breakthrough_template: String,
    #[serde(default, rename = "breakthroughTemplateAfter")]
    breakthrough_template_after: String,
    #[serde(flatten)]
    extensions: BTreeMap<String, Value>,
}

#[derive(Debug, Deserialize)]
struct LegacyCategory {
    id: String,
    name: String,
    conditions: String,
    #[serde(flatten)]
    extensions: BTreeMap<String, Value>,
}

#[derive(Debug, Deserialize)]
struct LegacyIdentification {
    categories: Vec<LegacyCategory>,
    #[serde(flatten)]
    extensions: BTreeMap<String, Value>,
}

#[derive(Debug, Deserialize)]
struct LegacyRewriting {
    #[serde(rename = "commonPrompt")]
    common_prompt: String,
    #[serde(rename = "categoryPrompts")]
    category_prompts: BTreeMap<String, String>,
    #[serde(flatten)]
    extensions: BTreeMap<String, Value>,
}

/// Parse either a fenced fixture or a plain JSON file.
pub fn parse_template(bytes: &[u8]) -> Result<ParsedTemplate, TemplateError> {
    if bytes.len() > MAX_TEMPLATE_BYTES {
        return Err(TemplateError::InputTooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| TemplateError::InvalidUtf8)?;
    let text = strip_code_fence(text);
    let value: Value = serde_json::from_str(text)
        .map_err(|error| TemplateError::InvalidJson(error.to_string()))?;
    validate_json_safety(&value, 0)?;
    let object = value
        .as_object()
        .ok_or_else(|| TemplateError::InvalidDocument("top-level JSON must be an object".into()))?;

    let (document, source_format) = match object.get("schemaVersion") {
        None => (parse_v1(value)?, TemplateFormat::V1),
        Some(version) if version.as_u64() == Some(u64::from(TEMPLATE_SCHEMA_VERSION)) => {
            (parse_v2(value)?, TemplateFormat::V2)
        }
        Some(version) => {
            let version = version
                .as_u64()
                .map_or_else(|| version.to_string(), |version| version.to_string());
            return Err(TemplateError::InvalidDocument(format!(
                "unsupported schemaVersion {version}"
            )));
        }
    };
    validate_document(&document)?;
    let risk_flags = collect_risk_flags(&document);
    Ok(ParsedTemplate {
        document,
        source_format,
        isolated_preview: !risk_flags.is_empty(),
        risk_flags,
    })
}

fn parse_v2(value: Value) -> Result<TemplateDocument, TemplateError> {
    serde_json::from_value(value).map_err(|error| TemplateError::InvalidDocument(error.to_string()))
}

fn parse_v1(value: Value) -> Result<TemplateDocument, TemplateError> {
    let legacy: LegacyEnvelope = serde_json::from_value(value)
        .map_err(|error| TemplateError::InvalidDocument(error.to_string()))?;
    let identification: LegacyIdentification =
        parse_nested_json("identifyTemplate", &legacy.identify_template)?;
    let rewriting: LegacyRewriting =
        parse_nested_json("rewriteTemplate", &legacy.rewrite_template)?;
    let categories = identification
        .categories
        .into_iter()
        .enumerate()
        .map(|(order, category)| Category {
            id: category.id,
            name: category.name,
            conditions: category.conditions,
            enabled: true,
            order: order as i32,
            extensions: category.extensions,
        })
        .collect();
    let mut extensions = legacy.extensions;
    if !identification.extensions.is_empty() {
        extensions.insert(
            "legacyIdentificationExtensions".to_owned(),
            Value::Object(Map::from_iter(identification.extensions)),
        );
    }
    if !rewriting.extensions.is_empty() {
        extensions.insert(
            "legacyRewritingExtensions".to_owned(),
            Value::Object(Map::from_iter(rewriting.extensions)),
        );
    }
    Ok(TemplateDocument {
        schema_version: TEMPLATE_SCHEMA_VERSION,
        id: Uuid::new_v4().to_string(),
        name: legacy.name,
        revision: 1,
        system_prompt: legacy.breakthrough_template,
        system_prompt_after: legacy.breakthrough_template_after,
        summary_prompt: legacy.summary_template.unwrap_or_default(),
        identification: Identification {
            categories,
            extensions: BTreeMap::new(),
        },
        rewriting: Rewriting {
            common_prompt: rewriting.common_prompt,
            category_prompts: rewriting.category_prompts,
            extensions: BTreeMap::new(),
        },
        extensions,
    })
}

fn parse_nested_json<T: for<'de> Deserialize<'de>>(
    field: &str,
    text: &str,
) -> Result<T, TemplateError> {
    let value: Value =
        serde_json::from_str(text).map_err(|error| TemplateError::InvalidNestedJson {
            field: field.to_owned(),
            message: error.to_string(),
        })?;
    validate_json_safety(&value, 0)?;
    serde_json::from_value(value).map_err(|error| TemplateError::InvalidNestedJson {
        field: field.to_owned(),
        message: error.to_string(),
    })
}

fn strip_code_fence(input: &str) -> &str {
    let trimmed = input.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let rest = rest.strip_prefix("json").unwrap_or(rest);
        if let Some(rest) = rest
            .strip_prefix("\r\n")
            .or_else(|| rest.strip_prefix('\n'))
        {
            let mut body = rest.trim();
            if let Some(without_marker) = body.strip_suffix("---") {
                body = without_marker.trim();
            }
            if let Some(without_fence) = body.strip_suffix("```") {
                body = without_fence.trim();
            }
            return body;
        }
    }
    trimmed
}

fn validate_json_safety(value: &Value, depth: usize) -> Result<(), TemplateError> {
    if depth > MAX_JSON_DEPTH {
        return Err(TemplateError::TooDeep);
    }
    match value {
        Value::Object(object) => {
            for (key, value) in object {
                if matches!(key.as_str(), "__proto__" | "constructor" | "prototype") {
                    return Err(TemplateError::ForbiddenKey(key.clone()));
                }
                validate_json_safety(value, depth + 1)?;
            }
        }
        Value::Array(items) => {
            for item in items {
                validate_json_safety(item, depth + 1)?;
            }
        }
        Value::String(text) if text.len() > MAX_TEXT_BYTES => {
            return Err(TemplateError::TextTooLarge {
                field: "JSON string".to_owned(),
            });
        }
        _ => {}
    }
    Ok(())
}

fn validate_document(document: &TemplateDocument) -> Result<(), TemplateError> {
    if document.schema_version != TEMPLATE_SCHEMA_VERSION {
        return Err(TemplateError::InvalidDocument(format!(
            "unsupported schemaVersion {}",
            document.schema_version
        )));
    }
    if document.id.trim().is_empty() {
        return Err(TemplateError::MissingField("id".to_owned()));
    }
    if document.name.trim().is_empty() {
        return Err(TemplateError::MissingField("name".to_owned()));
    }
    for (field, value) in [
        ("systemPrompt", &document.system_prompt),
        ("systemPromptAfter", &document.system_prompt_after),
        ("summaryPrompt", &document.summary_prompt),
        ("rewriting.commonPrompt", &document.rewriting.common_prompt),
    ] {
        if value.len() > MAX_TEXT_BYTES {
            return Err(TemplateError::TextTooLarge {
                field: field.to_owned(),
            });
        }
    }
    let mut ids = BTreeSet::new();
    for category in &document.identification.categories {
        if category.id.trim().is_empty() || category.name.trim().is_empty() {
            return Err(TemplateError::InvalidDocument(
                "category id and name must not be empty".to_owned(),
            ));
        }
        if !ids.insert(category.id.clone()) {
            return Err(TemplateError::InvalidDocument(format!(
                "duplicate category id {}",
                category.id
            )));
        }
        if category.conditions.len() > MAX_TEXT_BYTES {
            return Err(TemplateError::TextTooLarge {
                field: format!("category {} conditions", category.id),
            });
        }
    }
    Ok(())
}

fn collect_risk_flags(document: &TemplateDocument) -> Vec<RiskFlag> {
    let mut flags = Vec::new();
    let text = serde_json::to_string(document)
        .unwrap_or_default()
        .to_ascii_lowercase();
    if [
        "nsfw",
        "explicit",
        "non-consensual",
        "nonconsensual",
        "sexual",
        "色情",
        "露骨",
    ]
    .iter()
    .any(|marker| text.contains(marker))
    {
        flags.push(RiskFlag::SensitiveInstructionText);
    }
    for key in document.extensions.keys() {
        if key.to_ascii_lowercase().contains("execute")
            || key.to_ascii_lowercase().contains("tool")
            || key.to_ascii_lowercase().contains("credential")
        {
            flags.push(RiskFlag::UnsupportedExecutionField(key.clone()));
        }
    }
    flags
}

pub fn normalize_name(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub fn export_v2(document: &TemplateDocument) -> Result<TemplateExport, TemplateError> {
    validate_document(document)?;
    let bytes = serde_json::to_vec_pretty(document)
        .map_err(|error| TemplateError::Serialize(error.to_string()))?;
    Ok(TemplateExport {
        format: TemplateFormat::V2,
        bytes,
        lost_metadata: Vec::new(),
    })
}

pub fn export_v1(document: &TemplateDocument) -> Result<TemplateExport, TemplateError> {
    validate_document(document)?;
    let identification = document
        .identification
        .categories
        .iter()
        .map(|category| {
            serde_json::json!({
                "id": category.id,
                "name": category.name,
                "conditions": category.conditions,
            })
        })
        .collect::<Vec<_>>();
    let identify_json = serde_json::to_string(&serde_json::json!({ "categories": identification }))
        .map_err(|error| TemplateError::Serialize(error.to_string()))?;
    let rewrite_json = serde_json::to_string(&serde_json::json!({
        "commonPrompt": document.rewriting.common_prompt,
        "categoryPrompts": document.rewriting.category_prompts,
    }))
    .map_err(|error| TemplateError::Serialize(error.to_string()))?;
    let value = serde_json::json!({
        "name": document.name,
        "summaryTemplate": document.summary_prompt,
        "rewriteTemplate": rewrite_json,
        "identifyTemplate": identify_json,
        "breakthroughTemplate": document.system_prompt,
        "breakthroughTemplateAfter": document.system_prompt_after,
    });
    let bytes = serde_json::to_vec_pretty(&value)
        .map_err(|error| TemplateError::Serialize(error.to_string()))?;
    Ok(TemplateExport {
        format: TemplateFormat::V1,
        bytes,
        lost_metadata: vec![
            "schemaVersion/id/revision are unavailable in V1".to_owned(),
            "category enabled/order and extensions are unavailable in V1".to_owned(),
            "unknown V2 extension fields are unavailable in V1".to_owned(),
        ],
    })
}

pub struct TemplateManager<'a> {
    storage: &'a Storage,
}

impl<'a> TemplateManager<'a> {
    pub const fn new(storage: &'a Storage) -> Self {
        Self { storage }
    }

    pub fn create(&self, mut document: TemplateDocument) -> Result<(Template, i64), TemplateError> {
        prepare_document(&mut document, 1)?;
        let name = document.name.clone();
        let external_id = document.id.clone();
        let bytes = export_v2(&document)?.bytes;
        let (template, revision) =
            self.storage
                .create_template_with_revision(&name, Some(&external_id), &bytes)?;
        Ok((template, revision.revision))
    }

    pub fn import(
        &self,
        bytes: &[u8],
        strategy: ConflictStrategy,
    ) -> Result<ImportResult, TemplateError> {
        let parsed = parse_template(bytes)?;
        let document = parsed.document.clone();
        let identity_match = self.storage.find_template_by_external_id(&document.id)?;
        let identity_match = match identity_match {
            Some(template) => Some(template),
            None => self
                .storage
                .find_template_by_external_id_including_deleted(&document.id)?,
        };
        let name_match = self.storage.find_template_by_name(&document.name)?;
        let name_match = match name_match {
            Some(template) => Some(template),
            None => self
                .storage
                .find_template_by_name_including_deleted(&document.name)?,
        };
        let identity_was_found = identity_match.is_some();
        let name_was_found = name_match.is_some();
        let existing = match identity_match {
            Some(template) => Some(template),
            None if parsed.source_format == TemplateFormat::V1 => name_match,
            // A V2 document with another stable ID must never overwrite a
            // same-named template.  Rename/skip can still resolve the local
            // unique-name constraint explicitly.
            None if matches!(strategy, ConflictStrategy::Rename | ConflictStrategy::Skip) => {
                name_match
            }
            None => {
                return Err(TemplateError::InvalidDocument(
                    "template name is already used by another stable ID; choose rename or skip"
                        .to_owned(),
                ));
            }
        };
        let Some(template) = existing else {
            let (template, revision) = self.create(document)?;
            return Ok(ImportResult {
                status: ImportStatus::Created,
                template_id: Some(template.id),
                revision: Some(revision),
                parsed,
            });
        };

        // A deleted row remains the stable owner of its snapshots and
        // revision history.  Re-importing that same identity should revive
        // the row with a new immutable revision instead of creating a
        // visible `(1)` copy.  A different V2 identity that only collides by
        // name still gets a fresh row under the requested rename strategy.
        if self.storage.template_is_deleted(template.id)? {
            return match strategy {
                ConflictStrategy::Skip => Ok(ImportResult {
                    status: ImportStatus::Skipped,
                    template_id: Some(template.id),
                    revision: Some(template.current_revision),
                    parsed,
                }),
                ConflictStrategy::Overwrite | ConflictStrategy::Rename => {
                    let can_restore = identity_was_found
                        || (parsed.source_format == TemplateFormat::V1 && name_was_found);
                    if can_restore {
                        let external_id = self.storage.template_external_id(template.id)?;
                        let bytes = export_v2(&document)?.bytes;
                        let revision = self.storage.restore_deleted_template_with_revision(
                            template.id,
                            template.current_revision,
                            &document.name,
                            external_id.as_deref().or(Some(document.id.as_str())),
                            &bytes,
                        )?;
                        return Ok(ImportResult {
                            status: ImportStatus::Overwritten,
                            template_id: Some(template.id),
                            revision: Some(revision.revision),
                            parsed,
                        });
                    }
                    let mut document = document;
                    document.id = Uuid::new_v4().to_string();
                    document.name = unique_name(self.storage, &document.name)?;
                    let (template, revision) = self.create(document)?;
                    Ok(ImportResult {
                        status: ImportStatus::Renamed,
                        template_id: Some(template.id),
                        revision: Some(revision),
                        parsed,
                    })
                }
            };
        }

        match strategy {
            ConflictStrategy::Skip => Ok(ImportResult {
                status: ImportStatus::Skipped,
                template_id: Some(template.id),
                revision: Some(template.current_revision),
                parsed,
            }),
            ConflictStrategy::Overwrite => {
                let mut document = document;
                if let Some(external_id) = self.storage.template_external_id(template.id)? {
                    document.id = external_id;
                }
                let revision = self.update(template.id, template.current_revision, document)?;
                Ok(ImportResult {
                    status: ImportStatus::Overwritten,
                    template_id: Some(template.id),
                    revision: Some(revision),
                    parsed,
                })
            }
            ConflictStrategy::Rename => {
                let mut document = document;
                document.name = unique_name(self.storage, &document.name)?;
                document.id = Uuid::new_v4().to_string();
                let (template, revision) = self.create(document)?;
                Ok(ImportResult {
                    status: ImportStatus::Renamed,
                    template_id: Some(template.id),
                    revision: Some(revision),
                    parsed,
                })
            }
        }
    }

    pub fn get(&self, template_id: EntityId) -> Result<TemplateDocument, TemplateError> {
        let template = self.storage.get_template(template_id)?;
        let bytes = self
            .storage
            .read_template_revision(template_id, template.current_revision)?;
        let mut document = parse_template(&bytes)?.document;
        document.revision = template.current_revision;
        if let Some(external_id) = self.storage.template_external_id(template_id)? {
            document.id = external_id;
        }
        Ok(document)
    }

    pub fn update(
        &self,
        template_id: EntityId,
        expected_revision: i64,
        mut document: TemplateDocument,
    ) -> Result<i64, TemplateError> {
        prepare_document(&mut document, expected_revision + 1)?;
        let template = self.storage.get_template(template_id)?;
        let external_id = self.storage.template_external_id(template_id)?;
        document.id = external_id.unwrap_or(document.id);
        let revision = self.append_document(&template, document, expected_revision)?;
        Ok(revision)
    }

    pub fn update_summary(
        &self,
        template_id: EntityId,
        expected_revision: i64,
        summary_prompt: String,
    ) -> Result<i64, TemplateError> {
        let mut document = self.get(template_id)?;
        document.summary_prompt = summary_prompt;
        self.update(template_id, expected_revision, document)
    }

    pub fn duplicate(
        &self,
        template_id: EntityId,
        name: &str,
    ) -> Result<(Template, i64), TemplateError> {
        let mut document = self.get(template_id)?;
        document.id = Uuid::new_v4().to_string();
        document.name = name.to_owned();
        document.revision = 1;
        self.create(document)
    }

    pub fn soft_delete(
        &self,
        template_id: EntityId,
        expected_revision: i64,
    ) -> Result<(), TemplateError> {
        self.storage
            .soft_delete_template(template_id, expected_revision)
            .map_err(TemplateError::from)
    }

    pub fn restore_deleted(
        &self,
        template_id: EntityId,
        expected_revision: i64,
    ) -> Result<Template, TemplateError> {
        Ok(self
            .storage
            .restore_deleted_template(template_id, expected_revision)?)
    }

    pub fn restore_revision(
        &self,
        template_id: EntityId,
        expected_revision: i64,
        source_revision: i64,
    ) -> Result<i64, TemplateError> {
        let mut document = {
            let bytes = self
                .storage
                .read_template_revision(template_id, source_revision)?;
            parse_template(&bytes)?.document
        };
        document.revision = expected_revision + 1;
        self.update(template_id, expected_revision, document)
    }

    pub fn export(
        &self,
        template_id: EntityId,
        format: TemplateFormat,
    ) -> Result<TemplateExport, TemplateError> {
        let document = self.get(template_id)?;
        match format {
            TemplateFormat::V1 => export_v1(&document),
            TemplateFormat::V2 => export_v2(&document),
        }
    }

    pub fn snapshot_for_project(
        &self,
        project_id: EntityId,
        template_id: EntityId,
    ) -> Result<TemplateSnapshot, TemplateError> {
        let template = self.storage.get_template(template_id)?;
        Ok(self.storage.create_template_snapshot(
            project_id,
            template_id,
            template.current_revision,
        )?)
    }

    fn append_document(
        &self,
        template: &Template,
        mut document: TemplateDocument,
        expected_revision: i64,
    ) -> Result<i64, TemplateError> {
        document.revision = expected_revision + 1;
        let name = document.name.clone();
        let bytes = export_v2(&document)?.bytes;
        Ok(self
            .storage
            .append_template_revision_with_name(template.id, expected_revision, &name, &bytes)?
            .revision)
    }
}

fn prepare_document(document: &mut TemplateDocument, revision: i64) -> Result<(), TemplateError> {
    document.schema_version = TEMPLATE_SCHEMA_VERSION;
    if document.id.trim().is_empty() {
        document.id = Uuid::new_v4().to_string();
    }
    document.revision = revision;
    validate_document(document)
}

fn unique_name(storage: &Storage, base: &str) -> Result<String, TemplateError> {
    if storage
        .find_template_by_name_including_deleted(base)?
        .is_none()
    {
        return Ok(base.to_owned());
    }
    for suffix in 2..=10_000 {
        let candidate = format!("{base} ({suffix})");
        if storage
            .find_template_by_name_including_deleted(&candidate)?
            .is_none()
        {
            return Ok(candidate);
        }
    }
    Err(TemplateError::InvalidDocument(
        "unable to choose a unique template name".to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        fs::read(format!("../../docs/rebuild-plan/fixtures/{name}")).expect("fixture")
    }

    fn sample_document(name: &str) -> TemplateDocument {
        TemplateDocument {
            schema_version: TEMPLATE_SCHEMA_VERSION,
            id: "template-test".to_owned(),
            name: name.to_owned(),
            revision: 1,
            system_prompt: "system".to_owned(),
            system_prompt_after: String::new(),
            summary_prompt: "summary".to_owned(),
            identification: Identification {
                categories: vec![Category {
                    id: "cat-one".to_owned(),
                    name: "One".to_owned(),
                    conditions: "condition".to_owned(),
                    enabled: true,
                    order: 0,
                    extensions: BTreeMap::new(),
                }],
                extensions: BTreeMap::new(),
            },
            rewriting: Rewriting {
                common_prompt: "common".to_owned(),
                category_prompts: BTreeMap::from([("cat-one".to_owned(), "rule".to_owned())]),
                extensions: BTreeMap::new(),
            },
            extensions: BTreeMap::from([(
                "futureField".to_owned(),
                Value::String("preserved".to_owned()),
            )]),
        }
    }

    fn storage() -> (TempDir, Storage) {
        let directory = TempDir::new().expect("temporary storage directory");
        let storage = Storage::open(
            directory.path().join("renovel.db"),
            directory.path().join("blobs"),
        )
        .expect("storage");
        (directory, storage)
    }

    #[test]
    fn v2_fixture_round_trips_unknown_extensions() {
        let parsed = parse_template(&fixture("template-v2.example.json")).expect("v2 fixture");
        assert_eq!(parsed.source_format, TemplateFormat::V2);
        assert_eq!(parsed.document.identification.categories.len(), 13);
        let exported = export_v2(&parsed.document).expect("export");
        let reparsed = parse_template(&exported.bytes).expect("round trip");
        assert_eq!(reparsed.document, parsed.document);
    }

    #[test]
    fn v1_nested_json_is_parsed_and_summary_is_retained() {
        let parsed = parse_template(&fixture("legacy-safe-template.json")).expect("v1 fixture");
        assert_eq!(parsed.source_format, TemplateFormat::V1);
        assert!(!parsed.document.summary_prompt.is_empty());
        assert!(parsed.document.system_prompt_after.is_empty());
        assert_eq!(parsed.document.identification.categories.len(), 13);
        let exported = export_v1(&parsed.document).expect("v1 export");
        let reparsed = parse_template(&exported.bytes).expect("v1 reimport");
        assert_eq!(
            reparsed.document.summary_prompt,
            parsed.document.summary_prompt
        );
    }

    #[test]
    fn v2_preserves_system_prompt_after_and_v1_exports_it_for_legacy_clients() {
        let mut document = sample_document("with suffix");
        document.system_prompt_after = "tail instructions".to_owned();

        let v2 = export_v2(&document).expect("v2 export");
        let parsed_v2 = parse_template(&v2.bytes).expect("v2 reimport");
        assert_eq!(parsed_v2.document.system_prompt_after, "tail instructions");

        let v1 = export_v1(&document).expect("v1 export");
        let parsed_v1 = parse_template(&v1.bytes).expect("v1 reimport");
        assert_eq!(parsed_v1.document.system_prompt_after, "tail instructions");
    }

    #[test]
    fn malformed_nested_json_is_reported_at_the_second_parse() {
        let input = br#"{"name":"bad","summaryTemplate":"summary","rewriteTemplate":"{","identifyTemplate":"{\"categories\":[]}","breakthroughTemplate":"system"}"#;
        assert!(matches!(
            parse_template(input),
            Err(TemplateError::InvalidNestedJson { field, .. }) if field == "rewriteTemplate"
        ));
    }

    #[test]
    fn legacy_template_without_summary_prompt_maps_all_required_concepts() {
        let input = serde_json::json!({
            "name": "legacy",
            "rewriteTemplate": serde_json::json!({
                "commonPrompt": "common",
                "categoryPrompts": {"scene": "scene rule"},
            })
            .to_string(),
            "identifyTemplate": serde_json::json!({
                "categories": [{
                    "id": "scene",
                    "name": "Scene",
                    "conditions": "condition",
                }],
            })
            .to_string(),
            "breakthroughTemplate": "system",
        });
        let parsed = parse_template(&serde_json::to_vec(&input).expect("legacy JSON"))
            .expect("legacy template should import");

        assert_eq!(parsed.source_format, TemplateFormat::V1);
        assert_eq!(parsed.document.schema_version, TEMPLATE_SCHEMA_VERSION);
        assert_eq!(parsed.document.summary_prompt, "");
        assert_eq!(parsed.document.system_prompt, "system");
        assert_eq!(parsed.document.identification.categories.len(), 1);
        assert_eq!(parsed.document.rewriting.common_prompt, "common");
        assert_eq!(
            parsed.document.rewriting.category_prompts.get("scene"),
            Some(&"scene rule".to_owned())
        );
    }

    #[test]
    fn explicit_unsupported_schema_version_is_rejected_before_legacy_parsing() {
        let input = br#"{"schemaVersion":3,"name":"future"}"#;
        assert!(matches!(
            parse_template(input),
            Err(TemplateError::InvalidDocument(message))
                if message == "unsupported schemaVersion 3"
        ));
    }

    #[test]
    fn configured_external_template_round_trips_without_logging_prompt_text() {
        let Some(path) = std::env::var_os("RENOVEL_TEMPLATE_FIXTURE") else {
            return;
        };
        let bytes = fs::read(path).expect("configured template fixture");
        let parsed = parse_template(&bytes).expect("configured template should import");
        assert_eq!(parsed.source_format, TemplateFormat::V1);
        assert!(!parsed.document.name.is_empty());
        assert!(!parsed.document.system_prompt.is_empty());
        assert!(!parsed.document.identification.categories.is_empty());
        assert!(!parsed.document.rewriting.common_prompt.is_empty());

        let exported = export_v2(&parsed.document).expect("v2 export");
        let reparsed = parse_template(&exported.bytes).expect("v2 re-read");
        assert_eq!(reparsed.document.name, parsed.document.name);
        assert_eq!(
            reparsed.document.identification.categories.len(),
            parsed.document.identification.categories.len()
        );
        assert_eq!(
            reparsed.document.rewriting.category_prompts.len(),
            parsed.document.rewriting.category_prompts.len()
        );
    }

    #[test]
    fn conflict_strategies_and_revision_restore_are_real_storage_operations() {
        let (_directory, storage) = storage();
        let manager = TemplateManager::new(&storage);
        let (template, revision) = manager.create(sample_document("Same")).expect("create");
        assert_eq!(revision, 1);
        let input = export_v2(&sample_document("Same")).expect("export").bytes;
        let skipped = manager
            .import(&input, ConflictStrategy::Skip)
            .expect("skip");
        assert_eq!(skipped.status, ImportStatus::Skipped);
        let renamed = manager
            .import(&input, ConflictStrategy::Rename)
            .expect("rename");
        assert_eq!(renamed.status, ImportStatus::Renamed);
        let overwritten = manager
            .import(&input, ConflictStrategy::Overwrite)
            .expect("overwrite");
        assert_eq!(overwritten.status, ImportStatus::Overwritten);
        let overwrite_revision = overwritten.revision.expect("overwrite revision");
        let second = manager
            .update_summary(template.id, overwrite_revision, "changed".to_owned())
            .expect("summary update");
        assert_eq!(second, overwrite_revision + 1);
        let mut renamed_document = manager.get(template.id).expect("get for rename");
        renamed_document.name = "Same renamed".to_owned();
        let renamed_revision = manager
            .update(template.id, second, renamed_document)
            .expect("edit name");
        assert_eq!(
            storage.get_template(template.id).expect("template").name,
            "Same renamed"
        );
        let restored = manager
            .restore_revision(template.id, renamed_revision, 1)
            .expect("restore old revision");
        assert_eq!(restored, renamed_revision + 1);
        assert_eq!(
            manager.get(template.id).expect("get").summary_prompt,
            "summary"
        );
    }

    #[test]
    fn project_snapshot_stays_on_old_revision_after_global_edit_and_delete_is_soft() {
        let (_directory, storage) = storage();
        let manager = TemplateManager::new(&storage);
        let project = storage.create_project("book").expect("project");
        let (template, _) = manager.create(sample_document("Snapshot")).expect("create");
        let snapshot = manager
            .snapshot_for_project(project.id, template.id)
            .expect("snapshot");
        let revision = manager
            .update_summary(template.id, 1, "new summary".to_owned())
            .expect("update");
        assert_eq!(revision, 2);
        let old_bytes = storage
            .read_template_snapshot(snapshot.id)
            .expect("snapshot bytes");
        assert_eq!(
            parse_template(&old_bytes)
                .expect("snapshot JSON")
                .document
                .summary_prompt,
            "summary"
        );
        manager
            .soft_delete(template.id, revision)
            .expect("soft delete");
        assert!(
            storage
                .list_templates(false)
                .expect("active list")
                .is_empty()
        );
        assert_eq!(storage.list_templates(true).expect("history list").len(), 1);
        manager
            .restore_deleted(template.id, revision)
            .expect("restore deleted");
        assert_eq!(storage.list_templates(false).expect("active list").len(), 1);
    }

    #[test]
    fn importing_a_soft_deleted_template_reuses_the_stable_row() {
        let (_directory, storage) = storage();
        let manager = TemplateManager::new(&storage);
        let (template, revision) = manager
            .create(sample_document("Deleted import"))
            .expect("create");
        let input = export_v2(&sample_document("Deleted import"))
            .expect("export")
            .bytes;
        manager
            .soft_delete(template.id, revision)
            .expect("soft delete");

        let renamed = manager
            .import(&input, ConflictStrategy::Rename)
            .expect("restore deleted template");
        assert_eq!(renamed.status, ImportStatus::Overwritten);
        assert_eq!(renamed.template_id, Some(template.id));
        assert_eq!(renamed.revision, Some(revision + 1));
        assert!(
            !storage
                .template_is_deleted(template.id)
                .expect("active row")
        );

        let overwritten = manager
            .import(&input, ConflictStrategy::Overwrite)
            .expect("overwrite active template");
        assert_eq!(overwritten.status, ImportStatus::Overwritten);
        assert_eq!(overwritten.template_id, Some(template.id));
        assert_eq!(overwritten.revision, Some(revision + 2));
        assert!(
            !storage
                .template_is_deleted(template.id)
                .expect("active row")
        );
        let active = storage.list_templates(false).expect("active templates");
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, template.id);
    }

    #[test]
    fn v2_stable_id_prevents_name_only_overwrite() {
        let (_directory, storage) = storage();
        let manager = TemplateManager::new(&storage);
        manager.create(sample_document("Stable")).expect("create");
        let mut another = sample_document("Stable");
        another.id = "another-stable-id".to_owned();
        let input = export_v2(&another).expect("export").bytes;
        assert!(matches!(
            manager.import(&input, ConflictStrategy::Overwrite),
            Err(TemplateError::InvalidDocument(message)) if message.contains("stable ID")
        ));
        let renamed = manager
            .import(&input, ConflictStrategy::Rename)
            .expect("rename");
        assert_eq!(renamed.status, ImportStatus::Renamed);
        assert_eq!(storage.list_templates(false).expect("list").len(), 2);
    }

    #[test]
    fn forbidden_keys_and_deep_json_are_rejected_without_execution() {
        let forbidden = br#"{"schemaVersion":2,"id":"x","name":"x","revision":1,"systemPrompt":"","summaryPrompt":"","identification":{"categories":[]},"rewriting":{"commonPrompt":"","categoryPrompts":{}},"__proto__":{}}"#;
        assert!(matches!(
            parse_template(forbidden),
            Err(TemplateError::ForbiddenKey(key)) if key == "__proto__"
        ));
    }
}
