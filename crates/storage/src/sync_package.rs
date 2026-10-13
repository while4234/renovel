//! Allowlisted logical project packages. All rows and immutable blobs are
//! validated before a single database transaction publishes the project.

use std::collections::{BTreeMap, BTreeSet};

use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use rusqlite::{
    Connection, OptionalExtension, params, params_from_iter,
    types::{Value as SqlValue, ValueRef},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::{
    EntityId, SCHEMA_VERSION, Storage, StorageError, SyncEntityRecord,
    ensure_project_settings_unlocked_tx, sync_sha256_hex,
};

const SOURCE: &str = "SELECT id FROM sources WHERE project_id = ?1";
const RUN: &str = "SELECT id FROM runs WHERE project_id = ?1";
const PIPELINE: &str = "SELECT id FROM pipeline_runs WHERE project_id = ?1";
const SUMMARY: &str = "SELECT id FROM summary_runs WHERE project_id = ?1";
const SNAPSHOT_TEMPLATE: &str = "SELECT template_id FROM template_snapshots WHERE project_id = ?1";
const SNAPSHOT_MODEL: &str = "SELECT model_id FROM project_snapshots WHERE project_id = ?1";

fn project_tables() -> Vec<(&'static str, String)> {
    vec![
        ("projects", "id = ?1".into()),
        ("sources", "project_id = ?1".into()),
        ("source_revisions", "project_id = ?1".into()),
        ("split_revisions", format!("source_id IN ({SOURCE})")),
        ("source_dependents", format!("source_id IN ({SOURCE})")),
        ("template_snapshots", "project_id = ?1".into()),
        ("project_snapshots", "project_id = ?1".into()),
        ("workbench_checkpoints", "project_id = ?1".into()),
        ("project_settings", "project_id = ?1".into()),
        ("project_settings_revisions", "project_id = ?1".into()),
        ("derived_invalidations", "project_id = ?1".into()),
        ("runs", "project_id = ?1".into()),
        ("jobs", format!("run_id IN ({RUN})")),
        (
            "results",
            format!("job_id IN (SELECT id FROM jobs WHERE run_id IN ({RUN}))"),
        ),
        ("pipeline_runs", "project_id = ?1".into()),
        ("pipeline_jobs", format!("run_id IN ({PIPELINE})")),
        (
            "pipeline_attempts",
            format!("job_id IN (SELECT id FROM pipeline_jobs WHERE run_id IN ({PIPELINE}))"),
        ),
        ("pipeline_results", format!("run_id IN ({PIPELINE})")),
        ("pipeline_events", format!("run_id IN ({PIPELINE})")),
        ("summary_runs", "project_id = ?1".into()),
        ("summary_chapters", format!("run_id IN ({SUMMARY})")),
        ("summary_revisions", format!("run_id IN ({SUMMARY})")),
        (
            "summary_attempts",
            format!("task_id IN (SELECT id FROM summary_chapters WHERE run_id IN ({SUMMARY}))"),
        ),
        ("approved_scene_sets", "project_id = ?1".into()),
        (
            "approved_scene_set_chapters",
            "set_id IN (SELECT id FROM approved_scene_sets WHERE project_id = ?1)".into(),
        ),
        ("rewrite_revisions", "project_id = ?1".into()),
        ("rewrite_current", format!("source_id IN ({SOURCE})")),
        ("rewrite_window_cache", "project_id = ?1".into()),
        ("export_snapshots", "project_id = ?1".into()),
    ]
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProjectPackage {
    package_version: u32,
    schema_version: i64,
    project_id: String,
    #[serde(default)]
    sync_key: String,
    #[serde(default)]
    source_hash: Option<String>,
    #[serde(default)]
    split_revision: Option<i64>,
    #[serde(default)]
    chapter_count: i64,
    #[serde(default)]
    rewritten_chapter_count: i64,
    tables: BTreeMap<String, Vec<Map<String, Value>>>,
    blobs: BTreeMap<String, String>,
}

impl Storage {
    pub(super) fn export_sync_project_package(
        &self,
        project_id: EntityId,
        include_models: bool,
        include_templates: bool,
    ) -> Result<Value, StorageError> {
        let sync_key = self.get_or_create_sync_project_key(project_id)?;
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        ensure_project_settings_unlocked_tx(&transaction, project_id)?;
        let mut tables = BTreeMap::new();
        for (table, condition) in project_tables() {
            tables.insert(
                table.to_owned(),
                dump_rows(&transaction, table, &condition, &project_id.to_string())?,
            );
        }
        if include_models {
            let mut model_ids = referenced_ids(&tables, &["modelId", "model_id"]);
            model_ids.extend(query_ids(
                &transaction,
                SNAPSHOT_MODEL,
                &project_id.to_string(),
            )?);
            tables.insert(
                "models".into(),
                dump_rows_by_ids(&transaction, "models", "id", &model_ids)?,
            );
        }
        if include_templates {
            let mut template_ids = referenced_ids(&tables, &["templateId", "template_id"]);
            template_ids.extend(query_ids(
                &transaction,
                SNAPSHOT_TEMPLATE,
                &project_id.to_string(),
            )?);
            tables.insert(
                "templates".into(),
                dump_rows_by_ids(&transaction, "templates", "id", &template_ids)?,
            );
            tables.insert(
                "template_revisions".into(),
                dump_rows_by_ids(
                    &transaction,
                    "template_revisions",
                    "template_id",
                    &template_ids,
                )?,
            );
        }
        let mut hashes = BTreeSet::new();
        for rows in tables.values() {
            for row in rows {
                for (column, value) in row {
                    if column.ends_with("hash") {
                        if let Some(hash) = value.as_str() {
                            if transaction
                                .query_row("SELECT 1 FROM blobs WHERE hash = ?1", [hash], |row| {
                                    row.get::<_, i64>(0)
                                })
                                .optional()?
                                .is_some()
                            {
                                hashes.insert(hash.to_owned());
                            }
                        }
                    }
                }
            }
        }
        let mut blobs = BTreeMap::new();
        for hash in hashes {
            blobs.insert(hash.clone(), BASE64.encode(self.blobs.read(&hash)?));
        }
        let (source_hash, split_revision, chapter_count) = transaction.query_row(
            "SELECT sr.blob_hash, s.current_split_revision, COALESCE((SELECT chapter_count FROM split_revisions sp WHERE sp.source_id=s.id AND sp.revision=s.current_split_revision),0) FROM sources s LEFT JOIN source_revisions sr ON sr.source_id=s.id AND sr.revision=s.current_revision WHERE s.project_id=?1",
            [project_id.to_string()],
            |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?)),
        ).optional()?.unwrap_or((None, 0, 0));
        let rewritten_chapter_count: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM rewrite_current rc JOIN sources s ON s.id=rc.source_id WHERE s.project_id=?1",
            [project_id.to_string()], |row| row.get(0)
        ).unwrap_or(0);
        transaction.commit()?;
        serde_json::to_value(ProjectPackage {
            package_version: 2,
            schema_version: SCHEMA_VERSION,
            project_id: project_id.to_string(),
            sync_key,
            source_hash,
            split_revision: Some(split_revision),
            chapter_count,
            rewritten_chapter_count,
            tables,
            blobs,
        })
        .map_err(invalid_package)
    }

    pub(super) fn import_sync_project_package(
        &self,
        entity: &SyncEntityRecord,
    ) -> Result<(), StorageError> {
        let payload = entity
            .payload_json
            .as_deref()
            .ok_or_else(|| invalid_package("missing project package"))?;
        let mut package: ProjectPackage = serde_json::from_str(payload).map_err(invalid_package)?;
        if !matches!(package.package_version, 1 | 2) || package.schema_version != SCHEMA_VERSION {
            return Err(invalid_package("unsupported project package version"));
        }
        let project_id = EntityId::parse_str(&entity.entity_id).map_err(invalid_package)?;
        let owned_tables = project_tables();
        let allowed = owned_tables
            .iter()
            .map(|(table, _)| *table)
            .chain(["models", "templates", "template_revisions"])
            .collect::<BTreeSet<_>>();
        if package
            .tables
            .keys()
            .any(|table| !allowed.contains(table.as_str()))
        {
            return Err(invalid_package("unexpected project table"));
        }
        if package.package_version >= 2 {
            let source_rows = package
                .tables
                .get("sources")
                .map(Vec::as_slice)
                .unwrap_or_default();
            if source_rows.len() != 1 {
                return Err(invalid_package(
                    "project package must contain exactly one source",
                ));
            }
            let source = &source_rows[0];
            let current_revision = source
                .get("current_revision")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let current_split = source
                .get("current_split_revision")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            if current_revision <= 0
                || (current_split <= 0 && package.chapter_count > 0)
                || package.split_revision != Some(current_split)
            {
                return Err(invalid_package(
                    "source current revision or split revision is incomplete",
                ));
            }
            let split_count = package
                .tables
                .get("split_revisions")
                .into_iter()
                .flatten()
                .find(|row| row.get("revision").and_then(Value::as_i64) == Some(current_split))
                .and_then(|row| row.get("chapter_count").and_then(Value::as_i64))
                .unwrap_or(-1);
            if current_split > 0 && split_count != package.chapter_count {
                return Err(invalid_package(
                    "chapter count does not match split revision",
                ));
            }
            if package.source_hash.is_none() || package.sync_key.trim().is_empty() {
                return Err(invalid_package("project package identity is incomplete"));
            }
        }
        if package
            .tables
            .get("projects")
            .is_none_or(|rows| rows.len() != 1)
        {
            return Err(invalid_package(
                "project package must contain exactly one root",
            ));
        }
        // Publish immutable files first. A rollback may leave collectible
        // files, but cannot leave any visible half-project database records.
        let mut published = Vec::new();
        for (hash, encoded) in &package.blobs {
            let bytes = BASE64.decode(encoded).map_err(invalid_package)?;
            if sync_sha256_hex(&bytes) != *hash {
                return Err(invalid_package("project blob checksum mismatch"));
            }
            published.push(self.blobs.publish(&bytes)?);
        }
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        transaction.execute_batch("PRAGMA defer_foreign_keys = ON;")?;
        ensure_project_settings_unlocked_tx(&transaction, project_id)?;
        ensure_dependency_placeholders(&transaction, &mut package.tables)?;
        // Import dependencies without overwriting independently newer model
        // or prompt catalogs. A unique name association supplies a local ID.
        let mut mapping = BTreeMap::new();
        mapping.insert(package.project_id.clone(), project_id.to_string());
        for (table, name_column) in [("templates", "name"), ("models", "display_name")] {
            for row in package.tables.get(table).into_iter().flatten() {
                let Some(id) = row.get("id").and_then(Value::as_str) else {
                    return Err(invalid_package("dependency missing id"));
                };
                let name = row
                    .get(name_column)
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let existing: Option<String> = transaction.query_row(&format!("SELECT id FROM {table} WHERE id = ?1 OR lower(trim({name_column})) = lower(trim(?2)) ORDER BY (id = ?1) DESC LIMIT 1"), params![id, name], |row| row.get(0)).optional()?;
                if let Some(existing) = existing {
                    mapping.insert(id.to_owned(), existing);
                }
            }
        }
        for rows in package.tables.values_mut() {
            for row in rows {
                for value in row.values_mut() {
                    remap_value(value, &mapping);
                }
            }
        }
        for table in ["pipeline_runs", "summary_runs"] {
            if package.tables.get(table).into_iter().flatten().any(|row| {
                row.get("status")
                    .and_then(Value::as_str)
                    .is_some_and(|status| matches!(status, "queued" | "running" | "stopping"))
            }) {
                return Err(invalid_package("running project packages are prohibited"));
            }
        }
        for blob in published {
            transaction.execute(
                "INSERT OR IGNORE INTO blobs(hash, byte_len, created_at) VALUES (?1, ?2, ?3)",
                params![blob.hash, blob.byte_len, super::now()],
            )?;
        }
        // Clear in reverse dependency order. All related rows are selected
        // using the existing local root; global catalog dependencies remain.
        for (table, condition) in owned_tables.iter().rev() {
            transaction.execute(
                &format!("DELETE FROM {table} WHERE {condition}"),
                [project_id.to_string()],
            )?;
        }
        for table in ["models", "templates", "template_revisions"] {
            insert_rows(
                &transaction,
                table,
                package
                    .tables
                    .get(table)
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
                true,
            )?;
        }
        for (table, _) in &owned_tables {
            insert_rows(
                &transaction,
                table,
                package
                    .tables
                    .get(*table)
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
                false,
            )?;
        }
        if package.package_version >= 2 && !package.sync_key.trim().is_empty() {
            transaction.execute(
                "INSERT INTO sync_project_keys(project_id,sync_key,created_at) VALUES (?1,?2,?3) ON CONFLICT(project_id) DO UPDATE SET sync_key=excluded.sync_key",
                params![project_id.to_string(), package.sync_key, super::now()],
            )?;
        }
        if package.package_version >= 2 {
            let actual: i64 = transaction.query_row(
                "SELECT COALESCE((SELECT chapter_count FROM split_revisions sp JOIN sources s ON s.id=sp.source_id WHERE s.project_id=?1 AND sp.revision=s.current_split_revision),0)",
                [project_id.to_string()], |row| row.get(0)
            )?;
            if actual != package.chapter_count {
                return Err(invalid_package("post-import chapter count mismatch"));
            }
            let actual_rewrites: i64 = transaction.query_row(
                "SELECT COUNT(*) FROM rewrite_current rc JOIN sources s ON s.id=rc.source_id WHERE s.project_id=?1",
                [project_id.to_string()], |row| row.get(0)
            )?;
            if actual_rewrites != package.rewritten_chapter_count {
                return Err(invalid_package(
                    "post-import rewritten chapter count mismatch",
                ));
            }
            let actual_source_hash: Option<String> = transaction.query_row(
                "SELECT sr.blob_hash FROM source_revisions sr JOIN sources s ON s.id=sr.source_id WHERE s.project_id=?1 AND sr.revision=s.current_revision",
                [project_id.to_string()], |row| row.get(0)
            ).optional()?;
            if actual_source_hash != package.source_hash {
                return Err(invalid_package("post-import source hash mismatch"));
            }
        }
        transaction.commit()?;
        Ok(())
    }
}

fn dump_rows(
    connection: &Connection,
    table: &str,
    condition: &str,
    project_id: &str,
) -> Result<Vec<Map<String, Value>>, StorageError> {
    let project_id = project_id.replace('\'', "''");
    let condition = condition.replace("?1", &format!("'{project_id}'"));
    let mut statement = connection.prepare(&format!("SELECT * FROM {table} WHERE {condition}"))?;
    let columns = statement
        .column_names()
        .iter()
        .map(|name| (*name).to_owned())
        .collect::<Vec<_>>();
    let rows = statement.query_map([], |row| {
        let mut object = Map::new();
        for (index, column) in columns.iter().enumerate() {
            let value = match row.get_ref(index)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(number) => json!(number),
                ValueRef::Real(number) => json!(number),
                ValueRef::Text(bytes) => Value::String(String::from_utf8_lossy(bytes).into_owned()),
                ValueRef::Blob(bytes) => json!({"sqliteBlob": BASE64.encode(bytes)}),
            };
            object.insert(column.clone(), value);
        }
        Ok(object)
    })?;
    let mut rows = rows.collect::<Result<Vec<_>, _>>()?;
    rows.sort_by_cached_key(|row| serde_json::to_string(row).unwrap_or_default());
    Ok(rows)
}

fn dump_rows_by_ids(
    connection: &Connection,
    table: &str,
    column: &str,
    ids: &BTreeSet<String>,
) -> Result<Vec<Map<String, Value>>, StorageError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let quoted = ids
        .iter()
        .map(|id| format!("'{}'", id.replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(",");
    dump_rows(connection, table, &format!("{column} IN ({quoted})"), "")
}

fn query_ids(
    connection: &Connection,
    query: &str,
    project_id: &str,
) -> Result<BTreeSet<String>, StorageError> {
    let mut statement = connection.prepare(query)?;
    let rows = statement.query_map([project_id], |row| row.get::<_, String>(0))?;
    Ok(rows.collect::<Result<BTreeSet<_>, _>>()?)
}

fn referenced_ids(
    tables: &BTreeMap<String, Vec<Map<String, Value>>>,
    keys: &[&str],
) -> BTreeSet<String> {
    fn visit(value: &Value, keys: &[&str], ids: &mut BTreeSet<String>) {
        match value {
            Value::Object(map) => {
                for (key, value) in map {
                    if keys.iter().any(|candidate| key == candidate) {
                        if let Some(id) = value.as_str() {
                            if uuid::Uuid::parse_str(id).is_ok() {
                                ids.insert(id.to_owned());
                            }
                        }
                    }
                    visit(value, keys, ids);
                }
            }
            Value::Array(values) => values.iter().for_each(|value| visit(value, keys, ids)),
            Value::String(text) => {
                if let Ok(parsed) = serde_json::from_str::<Value>(text) {
                    visit(&parsed, keys, ids);
                }
            }
            _ => {}
        }
    }
    let mut ids = BTreeSet::new();
    for rows in tables.values() {
        for row in rows {
            visit(&Value::Object(row.clone()), keys, &mut ids);
        }
    }
    ids
}

/// A project package may intentionally omit global model/template catalogs.
/// Keep the project snapshot's foreign keys valid with empty local bindings;
/// users can replace them from project settings after the import. These rows
/// carry no provider configuration, template content, or credential reference.
fn ensure_dependency_placeholders(
    transaction: &rusqlite::Transaction<'_>,
    tables: &mut BTreeMap<String, Vec<Map<String, Value>>>,
) -> Result<(), StorageError> {
    let model_ids = referenced_ids(tables, &["modelId", "model_id"]);
    let model_rows = tables.entry("models".to_owned()).or_default();
    for id in model_ids {
        if model_rows
            .iter()
            .any(|row| row.get("id").and_then(Value::as_str) == Some(id.as_str()))
        {
            continue;
        }
        let exists = transaction
            .query_row("SELECT 1 FROM models WHERE id = ?1", [&id], |row| {
                row.get::<_, i64>(0)
            })
            .optional()?;
        if exists.is_some() {
            continue;
        }
        let short_id = id.chars().take(8).collect::<String>();
        model_rows.push(Map::from_iter([
            ("id".to_owned(), Value::String(id.clone())),
            ("provider".to_owned(), Value::String("custom".to_owned())),
            (
                "model_id".to_owned(),
                Value::String(format!("imported-{short_id}")),
            ),
            (
                "display_name".to_owned(),
                Value::String(format!("待配置模型 {short_id}")),
            ),
            ("config_json".to_owned(), Value::String("{}".to_owned())),
            ("revision".to_owned(), Value::from(1)),
            ("credential_ref".to_owned(), Value::String(String::new())),
            ("is_default".to_owned(), Value::from(0)),
            (
                "config_hash".to_owned(),
                Value::String(sync_sha256_hex(b"{}")),
            ),
        ]));
    }

    let template_ids = referenced_ids(tables, &["templateId", "template_id"]);
    let template_rows = tables.entry("templates".to_owned()).or_default();
    for id in template_ids {
        if template_rows
            .iter()
            .any(|row| row.get("id").and_then(Value::as_str) == Some(id.as_str()))
        {
            continue;
        }
        let exists = transaction
            .query_row("SELECT 1 FROM templates WHERE id = ?1", [&id], |row| {
                row.get::<_, i64>(0)
            })
            .optional()?;
        if exists.is_some() {
            continue;
        }
        let short_id = id.chars().take(8).collect::<String>();
        template_rows.push(Map::from_iter([
            ("id".to_owned(), Value::String(id)),
            (
                "name".to_owned(),
                Value::String(format!("待配置模板 {short_id}")),
            ),
            ("current_revision".to_owned(), Value::from(0)),
            ("current_revision_id".to_owned(), Value::Null),
            ("external_id".to_owned(), Value::Null),
            ("deleted_at".to_owned(), Value::Null),
        ]));
    }
    Ok(())
}

fn insert_rows(
    connection: &Connection,
    table: &str,
    rows: &[Map<String, Value>],
    ignore_existing: bool,
) -> Result<(), StorageError> {
    let mut statement = connection.prepare(&format!("PRAGMA table_info({table})"))?;
    let columns = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<BTreeSet<_>, _>>()?;
    for row in rows {
        if row.is_empty() || row.keys().any(|column| !columns.contains(column)) {
            return Err(invalid_package("project row contains unexpected columns"));
        }
        let names = row
            .keys()
            .map(|name| format!("\"{name}\""))
            .collect::<Vec<_>>()
            .join(",");
        let placeholders = vec!["?"; row.len()].join(",");
        let values = row.values().map(sql_value).collect::<Result<Vec<_>, _>>()?;
        let conflict = if ignore_existing { "OR IGNORE " } else { "" };
        connection.execute(
            &format!("INSERT {conflict}INTO {table}({names}) VALUES ({placeholders})"),
            params_from_iter(values),
        )?;
    }
    Ok(())
}

fn sql_value(value: &Value) -> Result<SqlValue, StorageError> {
    match value {
        Value::Null => Ok(SqlValue::Null),
        Value::Bool(value) => Ok(SqlValue::Integer(i64::from(*value))),
        Value::Number(value) if value.is_i64() => {
            Ok(SqlValue::Integer(value.as_i64().unwrap_or_default()))
        }
        Value::Number(value) => value
            .as_f64()
            .map(SqlValue::Real)
            .ok_or_else(|| invalid_package("invalid number")),
        Value::String(value) => Ok(SqlValue::Text(value.clone())),
        Value::Object(map) if map.len() == 1 && map.contains_key("sqliteBlob") => BASE64
            .decode(map["sqliteBlob"].as_str().unwrap_or_default())
            .map(SqlValue::Blob)
            .map_err(invalid_package),
        _ => Err(invalid_package("project row is not a scalar")),
    }
}

fn remap_value(value: &mut Value, mapping: &BTreeMap<String, String>) {
    match value {
        Value::String(text) => {
            if let Some(replacement) = mapping.get(text) {
                *text = replacement.clone();
            } else if (text.starts_with('{') || text.starts_with('['))
                && let Ok(mut nested) = serde_json::from_str::<Value>(text)
            {
                remap_value(&mut nested, mapping);
                *text = nested.to_string();
            }
        }
        Value::Array(values) => values
            .iter_mut()
            .for_each(|value| remap_value(value, mapping)),
        Value::Object(map) => map
            .values_mut()
            .for_each(|value| remap_value(value, mapping)),
        _ => {}
    }
}

fn invalid_package(error: impl std::fmt::Display) -> StorageError {
    StorageError::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        error.to_string(),
    ))
}
