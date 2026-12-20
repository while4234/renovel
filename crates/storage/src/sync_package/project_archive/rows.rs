use std::collections::{HashMap, HashSet};

use super::*;
use rusqlite::Transaction;

type Row = Map<String, Value>;
type Tables = BTreeMap<String, Vec<Row>>;

#[derive(Default)]
struct ModelIdentity {
    provider: String,
    model_id: String,
    display_name: String,
}

#[derive(Default)]
struct PreparedTemplates {
    ids: BTreeMap<String, String>,
    revisions: BTreeMap<(String, i64), i64>,
    fallback_revisions: BTreeMap<String, i64>,
    current_updates: Vec<(String, i64)>,
}

const TEMPLATE_BINDINGS: &[(&str, &str)] = &[
    ("templateId", "templateRevision"),
    ("template_id", "template_revision"),
    ("rewriteTemplateId", "rewriteTemplateRevision"),
    ("rewrite_template_id", "rewrite_template_revision"),
    ("summaryTemplateId", "summaryTemplateRevision"),
    ("summary_template_id", "summary_template_revision"),
    ("firstFrameTemplateId", "firstFrameTemplateRevision"),
    ("videoTemplateId", "videoTemplateRevision"),
    ("promptTemplateId", "promptTemplateRevision"),
    ("prompt_template_id", "prompt_template_revision"),
    (
        "illustrationPromptTemplateId",
        "illustrationPromptTemplateRevision",
    ),
];

fn owned_tables() -> Vec<(&'static str, String)> {
    let mut tables = project_tables();
    tables.extend([
        (
            "video_job_dismissals",
            "job_id IN (SELECT id FROM video_jobs WHERE project_id = ?1)".into(),
        ),
        ("rewrite_checkpoints", "project_id = ?1".into()),
        ("illustration_batches", "project_id = ?1".into()),
        ("illustration_batch_scenes", "project_id = ?1".into()),
        ("illustration_batch_characters", "project_id = ?1".into()),
        ("illustration_deleted_batches", "project_id = ?1".into()),
        ("character_merge_analyses", "project_id = ?1".into()),
    ]);
    tables
}

fn progress_condition(table: &str, owned_condition: String) -> String {
    const CURRENT_APPROVALS: &str = "SELECT a.id FROM approved_scene_sets a
        JOIN sources s ON s.id = a.source_id AND s.project_id = a.project_id
        WHERE a.project_id = ?1 AND a.status = 'current'
          AND a.source_revision = s.current_revision AND a.split_revision = s.current_split_revision";
    const CURRENT_REWRITES: &str = "SELECT c.revision_id FROM rewrite_current c
        JOIN rewrite_revisions r ON r.id = c.revision_id
        JOIN sources s ON s.id = c.source_id AND s.project_id = r.project_id
        WHERE s.project_id = ?1 AND c.source_revision = s.current_revision
          AND r.split_revision = s.current_split_revision AND r.status = 'current'";
    // Older archives can still restore all their rows. Only a new export
    // selects the material needed to resume work on this source and split.
    match table {
        "approved_scene_sets" => format!("id IN ({CURRENT_APPROVALS})"),
        "approved_scene_set_chapters" => format!("set_id IN ({CURRENT_APPROVALS})"),
        "rewrite_revisions" => format!("id IN ({CURRENT_REWRITES})"),
        "rewrite_current" => format!("revision_id IN ({CURRENT_REWRITES})"),
        "rewrite_checkpoints" => "project_id = ?1 AND (source_id, source_revision, split_revision) IN
            (SELECT id, current_revision, current_split_revision FROM sources WHERE project_id = ?1)"
            .into(),
        "rewrite_window_cache" | "export_snapshots" | "export_snapshot_images" => "0".into(),
        _ => owned_condition,
    }
}

fn sql<T>(result: rusqlite::Result<T>) -> Result<T, ProjectArchiveError> {
    result.map_err(StorageError::from).map_err(Into::into)
}

fn table_rows<'a>(tables: &'a Tables, table: &str) -> &'a [Row] {
    tables.get(table).map(Vec::as_slice).unwrap_or_default()
}

fn value<'a>(row: &'a Row, key: &str) -> Option<&'a str> {
    row.get(key).and_then(Value::as_str)
}

pub(super) fn name(project: &ProjectPackage) -> Result<String, ProjectArchiveError> {
    table_rows(&project.tables, "projects")
        .first()
        .and_then(|row| value(row, "name"))
        .filter(|name| !name.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| invalid("项目包缺少项目名称。"))
}

fn template_ids(tables: &Tables) -> BTreeSet<String> {
    let project_rows = tables
        .iter()
        .filter(|(table, _)| !matches!(table.as_str(), "templates" | "template_revisions"))
        .flat_map(|(_, rows)| rows);
    let keys: Vec<_> = TEMPLATE_BINDINGS.iter().map(|&(key, _)| key).collect();
    let mut ids = referenced_ids_in_rows(project_rows, &keys);
    ids.extend(referenced_drawing_template_ids(tables));
    ids
}

type TemplateRevisions = BTreeSet<(String, i64)>;

fn collect_revision(row: &Row, id: &str, revision: &str, needed: &mut TemplateRevisions) {
    if let (Some(id), Some(revision)) = (value(row, id), row.get(revision).and_then(Value::as_i64))
    {
        needed.insert((id.to_owned(), revision));
    }
}

fn collect_template_bindings(row: &Row, needed: &mut TemplateRevisions) {
    for &(id, revision) in TEMPLATE_BINDINGS {
        collect_revision(row, id, revision, needed);
    }
    if let Some(template) = row.get("promptTemplate").and_then(Value::as_object) {
        collect_revision(template, "id", "revision", needed);
    }
}

fn visit_template_bindings(value: &Value, needed: &mut TemplateRevisions) {
    match value {
        Value::Object(row) => {
            collect_template_bindings(row, needed);
            for value in row.values() {
                visit_template_bindings(value, needed);
            }
        }
        Value::Array(values) => {
            for value in values {
                visit_template_bindings(value, needed);
            }
        }
        _ => {}
    }
}

fn required_template_revisions(tables: &Tables) -> TemplateRevisions {
    let mut needed = BTreeSet::new();
    for template in table_rows(tables, "templates") {
        collect_revision(template, "id", "current_revision", &mut needed);
    }
    for row in tables.values().flatten() {
        collect_template_bindings(row, &mut needed);
        for (key, value) in row {
            if (key.ends_with("_json") || key == "structural_fingerprint")
                && let Some(json) = value.as_str()
                && let Ok(document) = serde_json::from_str(json)
            {
                visit_template_bindings(&document, &mut needed);
            }
        }
    }
    needed
}

fn drop_unavailable_template_history(tables: &Tables, revisions: &mut Vec<Row>, blob_root: &Path) {
    let mut required = None;
    revisions.retain(|row| {
        let Some(hash) = value(row, "blob_hash").filter(|hash| valid_hash(hash)) else {
            return true;
        };
        if !matches!(fs::metadata(blob_root.join(hash)), Err(error) if error.kind() == io::ErrorKind::NotFound)
        {
            return true;
        }
        let (Some(id), Some(revision)) = (
            value(row, "template_id"),
            row.get("revision").and_then(Value::as_i64),
        ) else {
            return true;
        };
        // Older catalog transfers could leave metadata for revisions whose
        // bytes were never copied. Keep the current and project-bound versions.
        required
            .get_or_insert_with(|| required_template_revisions(tables))
            .contains(&(id.to_owned(), revision))
    });
}

fn model_ids(tables: &Tables) -> BTreeSet<String> {
    referenced_ids(
        tables,
        &[
            "modelId",
            "model_id",
            "summaryModelId",
            "summary_model_id",
            "rewriteModelId",
            "rewrite_model_id",
            "promptModelId",
            "prompt_model_id",
            "imageModelId",
            "image_model_id",
            "videoModelId",
            "video_model_id",
        ],
    )
}

fn model_identity_from_config(config: &Value) -> Option<ModelIdentity> {
    let config = config.as_object()?;
    let provider = value(config, "provider").unwrap_or_default().trim();
    let model_id = value(config, "modelId")
        .or_else(|| value(config, "model_id"))
        .or_else(|| value(config, "modelName"))
        .or_else(|| value(config, "model_name"))
        .unwrap_or_default()
        .trim();
    let display_name = value(config, "displayName")
        .or_else(|| value(config, "display_name"))
        .or_else(|| value(config, "modelName"))
        .or_else(|| value(config, "model_name"))
        .unwrap_or_default()
        .trim();
    if provider.is_empty() && model_id.is_empty() && display_name.is_empty() {
        return None;
    }
    Some(ModelIdentity {
        provider: provider.to_owned(),
        model_id: model_id.to_owned(),
        display_name: display_name.to_owned(),
    })
}

fn parsed_json(value: &Value) -> Option<Value> {
    value
        .as_str()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
}

fn remember_model_identity(
    identities: &mut BTreeMap<String, ModelIdentity>,
    id: &str,
    identity: ModelIdentity,
) {
    let replace_placeholder = identities
        .get(id)
        .is_some_and(|current| current.model_id.starts_with("imported-"));
    if replace_placeholder || !identities.contains_key(id) {
        identities.insert(id.to_owned(), identity);
    }
}

fn collect_model_identities_from_value(
    value: &Value,
    identities: &mut BTreeMap<String, ModelIdentity>,
) {
    let Value::Object(object) = value else {
        if let Some(parsed) = parsed_json(value) {
            collect_model_identities_from_value(&parsed, identities);
        }
        return;
    };

    for (id_keys, config_keys) in [
        (
            ["modelId", "model_id"].as_slice(),
            ["modelConfig", "model_config"].as_slice(),
        ),
        (
            ["summaryModelId", "summary_model_id"].as_slice(),
            ["summaryModelConfig", "summary_model_config"].as_slice(),
        ),
        (
            ["rewriteModelId", "rewrite_model_id"].as_slice(),
            ["rewriteModelConfig", "rewrite_model_config"].as_slice(),
        ),
    ] {
        let Some(id) = id_keys
            .iter()
            .find_map(|key| object.get(*key).and_then(Value::as_str))
            .filter(|id| EntityId::parse_str(id).is_ok())
        else {
            continue;
        };
        let config = config_keys
            .iter()
            .find_map(|key| object.get(*key))
            .and_then(|value| {
                value
                    .as_object()
                    .map(|_| value.clone())
                    .or_else(|| parsed_json(value))
            });
        if let Some(config) = config.and_then(|value| model_identity_from_config(&value)) {
            remember_model_identity(identities, id, config);
        }
    }

    for value in object.values() {
        collect_model_identities_from_value(value, identities);
    }
}

fn model_identities(tables: &Tables) -> BTreeMap<String, ModelIdentity> {
    let mut identities = BTreeMap::new();
    // Only inspect the model/config columns. Prompt documents and novel text
    // are arbitrary JSON and must never be treated as model metadata.
    for table in [
        "project_snapshots",
        "project_settings",
        "project_settings_revisions",
        "summary_runs",
    ] {
        for row in table_rows(tables, table) {
            if let (Some(id), Some(config)) = (
                value(row, "model_id").filter(|id| EntityId::parse_str(id).is_ok()),
                row.get("model_config_json").and_then(|value| {
                    value
                        .as_object()
                        .map(|_| value.clone())
                        .or_else(|| parsed_json(value))
                }),
            ) && let Some(identity) = model_identity_from_config(&config)
            {
                remember_model_identity(&mut identities, id, identity);
            }
            for key in [
                "config_json",
                "ai_json",
                "strategy_json",
                "snapshot_json",
                "model_config_json",
            ] {
                if let Some(value) = row.get(key) {
                    if let Some(parsed) = value
                        .as_object()
                        .cloned()
                        .map(Value::Object)
                        .or_else(|| parsed_json(value))
                    {
                        collect_model_identities_from_value(&parsed, &mut identities);
                    }
                }
            }
        }
    }
    identities
}

fn existing_dependency_mapping(
    connection: &Connection,
    tables: &Tables,
) -> Result<BTreeMap<String, String>, ProjectArchiveError> {
    let mut mapping = BTreeMap::new();
    for row in table_rows(tables, "templates") {
        let (Some(id), Some(name)) = (value(row, "id"), value(row, "name")) else {
            continue;
        };
        let existing: Option<String> = sql(connection
            .query_row(
                "SELECT id FROM templates WHERE lower(trim(name)) = lower(trim(?1)) ORDER BY (deleted_at IS NULL) DESC, id LIMIT 1",
                [name],
                |row| row.get(0),
            )
            .optional())?;
        if let Some(existing) = existing {
            mapping.insert(id.to_owned(), existing);
        }
    }

    // Stable IDs are the strongest association. This also handles older
    // archives that omitted the global model catalog entirely.
    for id in model_ids(tables) {
        let existing: Option<String> = sql(connection
            .query_row(
                "SELECT id FROM models WHERE id = ?1 AND deleted_at IS NULL",
                [id.as_str()],
                |row| row.get(0),
            )
            .optional())?;
        if let Some(existing) = existing {
            mapping.insert(id, existing);
        }
    }

    for (id, identity) in model_identities(tables) {
        if mapping.contains_key(&id) {
            continue;
        }
        let mut candidates = Vec::new();
        if !identity.provider.is_empty() && !identity.model_id.is_empty() {
            let mut statement = sql(connection.prepare(
                "SELECT id FROM models WHERE deleted_at IS NULL AND lower(trim(provider)) = lower(trim(?1)) AND model_id = ?2 ORDER BY id",
            ))?;
            candidates = sql(statement
                .query_map(params![identity.provider, identity.model_id], |row| {
                    row.get::<_, String>(0)
                }))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)?;
        }
        if candidates.len() != 1 && !identity.display_name.is_empty() {
            let mut statement = sql(connection.prepare(
                "SELECT id FROM models WHERE deleted_at IS NULL AND lower(trim(display_name)) = lower(trim(?1)) ORDER BY id",
            ))?;
            candidates = sql(
                statement.query_map([identity.display_name.as_str()], |row| {
                    row.get::<_, String>(0)
                }),
            )?
            .collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)?;
        }
        if candidates.len() == 1 {
            mapping.insert(id, candidates.remove(0));
        }
    }
    Ok(mapping)
}

fn rewrite_template_bindings(
    value: &mut Value,
    mapping: &BTreeMap<String, String>,
    revisions: &BTreeMap<(String, i64), i64>,
    fallback_revisions: &BTreeMap<String, i64>,
    parse_json_strings: bool,
) {
    match value {
        Value::Object(object) => {
            for (id_key, revision_key) in TEMPLATE_BINDINGS {
                let Some(id) = object
                    .get(*id_key)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                else {
                    continue;
                };
                if let Some(target) = mapping.get(&id) {
                    if let Some(value) = object.get_mut(*id_key) {
                        *value = Value::String(target.clone());
                    }
                    if let Some(source_revision) = object.get(*revision_key).and_then(Value::as_i64)
                        && let Some(revision) = revisions.get(&(id.clone(), source_revision))
                        && let Some(value) = object.get_mut(*revision_key)
                    {
                        *value = Value::from(*revision);
                    } else if let Some(revision) = fallback_revisions.get(&id)
                        && let Some(value) = object.get_mut(*revision_key)
                    {
                        *value = Value::from(*revision);
                    }
                }
            }
            if let Some(id) = object
                .get("template_id")
                .and_then(Value::as_str)
                .map(str::to_owned)
                && let Some(target) = mapping.get(&id)
            {
                object.insert("template_id".to_owned(), Value::String(target.clone()));
                if let Some(source_revision) =
                    object.get("template_revision").and_then(Value::as_i64)
                    && let Some(revision) = revisions.get(&(id.clone(), source_revision))
                {
                    object.insert("template_revision".to_owned(), Value::from(*revision));
                } else if let Some(revision) = fallback_revisions.get(&id)
                    && object.contains_key("template_revision")
                {
                    object.insert("template_revision".to_owned(), Value::from(*revision));
                }
            }
            if let Some(template) = object.get_mut("promptTemplate") {
                if let Some(template) = template.as_object_mut() {
                    if let Some(id) = template
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        && let Some(target) = mapping.get(&id)
                    {
                        template.insert("id".to_owned(), Value::String(target.clone()));
                        if let Some(source_revision) =
                            template.get("revision").and_then(Value::as_i64)
                            && let Some(revision) = revisions.get(&(id.clone(), source_revision))
                        {
                            template.insert("revision".to_owned(), Value::from(*revision));
                        } else if let Some(revision) = fallback_revisions.get(&id) {
                            template.insert("revision".to_owned(), Value::from(*revision));
                        }
                    }
                }
                rewrite_template_bindings(template, mapping, revisions, fallback_revisions, true);
            }
            if let (Some(id), Some(source_revision)) = (
                object.get("id").and_then(Value::as_str).map(str::to_owned),
                object.get("revision").and_then(Value::as_i64),
            ) && object.contains_key("schemaVersion")
                && let Some(target) = mapping.get(&id)
            {
                object.insert("id".to_owned(), Value::String(target.clone()));
                if let Some(revision) = revisions.get(&(id.clone(), source_revision)) {
                    object.insert("revision".to_owned(), Value::from(*revision));
                } else if let Some(revision) = fallback_revisions.get(&id) {
                    object.insert("revision".to_owned(), Value::from(*revision));
                }
            }
            for (key, value) in object.iter_mut() {
                let parse = parse_json_strings
                    || key.ends_with("_json")
                    || key == "structural_fingerprint"
                    || key == "promptTemplate";
                rewrite_template_bindings(value, mapping, revisions, fallback_revisions, parse);
            }
        }
        Value::Array(values) => {
            for value in values {
                rewrite_template_bindings(
                    value,
                    mapping,
                    revisions,
                    fallback_revisions,
                    parse_json_strings,
                );
            }
        }
        Value::String(text)
            if parse_json_strings && (text.starts_with('{') || text.starts_with('[')) =>
        {
            if let Ok(mut parsed) = serde_json::from_str::<Value>(text) {
                rewrite_template_bindings(
                    &mut parsed,
                    mapping,
                    revisions,
                    fallback_revisions,
                    true,
                );
                *text = parsed.to_string();
            }
        }
        _ => {}
    }
}

fn prepare_template_dependencies(
    connection: &Connection,
    tables: &mut Tables,
    dependency_mapping: &BTreeMap<String, String>,
) -> Result<PreparedTemplates, ProjectArchiveError> {
    let source_templates = table_rows(tables, "templates").to_vec();
    let source_revisions = table_rows(tables, "template_revisions").to_vec();
    let mut prepared = PreparedTemplates::default();
    let mut planned_hashes = BTreeMap::<(String, String), i64>::new();
    let mut rows_to_append = Vec::new();

    for template in &source_templates {
        let Some(source_id) = value(template, "id") else {
            continue;
        };
        let Some(target_id) = dependency_mapping.get(source_id) else {
            continue;
        };
        prepared.ids.insert(source_id.to_owned(), target_id.clone());
        let (current, deleted): (i64, bool) = sql(connection.query_row(
            "SELECT current_revision, deleted_at IS NOT NULL FROM templates WHERE id = ?1",
            [target_id.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ))?;
        if deleted {
            sql(connection.execute(
                "UPDATE templates SET deleted_at = NULL WHERE id = ?1",
                [target_id.as_str()],
            ))?;
        }
        let mut next_revision: i64 = sql(connection.query_row(
            "SELECT COALESCE(MAX(revision), 0) FROM template_revisions WHERE template_id = ?1",
            [target_id.as_str()],
            |row| row.get(0),
        ))?;
        for revision in source_revisions
            .iter()
            .filter(|row| value(row, "template_id") == Some(source_id))
        {
            let Some(source_revision) = revision.get("revision").and_then(Value::as_i64) else {
                continue;
            };
            let Some(hash) = value(revision, "blob_hash") else {
                continue;
            };
            let key = (target_id.clone(), hash.to_owned());
            let target_revision = if let Some(existing) = planned_hashes.get(&key) {
                *existing
            } else {
                let existing: Option<i64> = sql(connection.query_row(
                    "SELECT revision FROM template_revisions WHERE template_id = ?1 AND blob_hash = ?2 ORDER BY revision LIMIT 1",
                    params![target_id, hash],
                    |row| row.get(0),
                ).optional())?;
                let target_revision = existing.unwrap_or_else(|| {
                    next_revision += 1;
                    next_revision
                });
                planned_hashes.insert(key, target_revision);
                if existing.is_none() {
                    let mut row = revision.clone();
                    row.insert("template_id".to_owned(), Value::String(target_id.clone()));
                    row.insert("revision".to_owned(), Value::from(target_revision));
                    rows_to_append.push(row);
                }
                target_revision
            };
            prepared
                .revisions
                .insert((source_id.to_owned(), source_revision), target_revision);
        }
        let source_current = template
            .get("current_revision")
            .and_then(Value::as_i64)
            .filter(|revision| *revision >= 1);
        if let Some(source_current) = source_current {
            let target_current = prepared
                .revisions
                .get(&(source_id.to_owned(), source_current))
                .copied()
                .unwrap_or(current);
            prepared
                .fallback_revisions
                .insert(source_id.to_owned(), target_current);
            if deleted {
                prepared
                    .current_updates
                    .push((target_id.clone(), target_current));
            }
        } else if current >= 1 {
            prepared
                .fallback_revisions
                .insert(source_id.to_owned(), current);
        }
    }

    let mapped_target_ids = prepared.ids.values().cloned().collect::<BTreeSet<_>>();
    if let Some(templates) = tables.get_mut("templates") {
        templates.retain(|row| {
            row.get("id")
                .and_then(Value::as_str)
                .is_none_or(|id| !prepared.ids.contains_key(id) && !mapped_target_ids.contains(id))
        });
    }
    if let Some(revisions) = tables.get_mut("template_revisions") {
        revisions.retain(|row| {
            row.get("template_id")
                .and_then(Value::as_str)
                .is_none_or(|id| !prepared.ids.contains_key(id) && !mapped_target_ids.contains(id))
        });
    }
    for rows in tables.values_mut() {
        for row in rows {
            let mut value = Value::Object(std::mem::take(row));
            rewrite_template_bindings(
                &mut value,
                &prepared.ids,
                &prepared.revisions,
                &prepared.fallback_revisions,
                false,
            );
            *row = value
                .as_object_mut()
                .map(std::mem::take)
                .unwrap_or_default();
        }
    }
    if let Some(revisions) = tables.get_mut("template_revisions") {
        revisions.extend(rows_to_append);
    }
    Ok(prepared)
}

pub(super) fn capture(
    transaction: &Transaction<'_>,
    id: EntityId,
    blob_root: &Path,
) -> Result<ProjectPackage, ProjectArchiveError> {
    let root = id.to_string();
    let mut tables = BTreeMap::new();
    for (table, condition) in owned_tables() {
        let rows = dump_rows(
            transaction,
            table,
            &progress_condition(table, condition),
            &root,
        )?;
        if table == "projects" && rows.is_empty() {
            return Err(ProjectArchiveError::MissingProject(id));
        }
        tables.insert(table.to_owned(), rows);
    }
    if sql(transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM wizard_sources WHERE project_id = ?1)",
        [&root],
        |row| row.get::<_, bool>(0),
    ))? {
        return Err(ProjectArchiveError::MissingProject(id));
    }
    let templates = template_ids(&tables);
    let mut template_rows = dump_rows_by_ids(transaction, "templates", "id", &templates)?;
    for template in &mut template_rows {
        template.insert("external_id".into(), Value::Null);
    }
    tables.insert("templates".into(), template_rows);
    let mut revisions =
        dump_rows_by_ids(transaction, "template_revisions", "template_id", &templates)?;
    drop_unavailable_template_history(&tables, &mut revisions, blob_root);
    tables.insert("template_revisions".into(), revisions);
    let (source_hash, split_revision, chapter_count) = sql(transaction.query_row(
        "SELECT sr.blob_hash, s.current_split_revision, COALESCE((SELECT chapter_count FROM split_revisions sp WHERE sp.source_id=s.id AND sp.revision=s.current_split_revision),0)
         FROM sources s LEFT JOIN source_revisions sr ON sr.source_id=s.id AND sr.revision=s.current_revision WHERE s.project_id=?1",
        [&root], |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?)),
    ).optional())?.unwrap_or((None, 0, 0));
    let rewritten_chapter_count = table_rows(&tables, "rewrite_current").len() as i64;
    prepare_rows(&mut tables, &BTreeMap::new(), None)?;
    Ok(ProjectPackage {
        package_version: VERSION,
        schema_version: PROJECT_SCHEMA,
        project_id: root,
        source_hash,
        split_revision: Some(split_revision),
        chapter_count,
        rewritten_chapter_count,
        sync_key: String::new(),
        blobs: BTreeMap::new(),
        tables,
    })
}

pub(super) fn blob_hashes(tables: &Tables) -> Result<BTreeSet<String>, ProjectArchiveError> {
    let mut hashes = BTreeSet::new();
    for row in tables.values().flatten() {
        for (key, value) in row {
            if is_blob_reference_column(key) && !value.is_null() {
                let hash = value
                    .as_str()
                    .filter(|hash| valid_hash(hash))
                    .ok_or_else(|| invalid("项目包包含无效的内容文件标识。"))?;
                hashes.insert(hash.to_owned());
            }
        }
    }
    Ok(hashes)
}

pub(super) fn copy_id(namespace: EntityId, input: &str) -> EntityId {
    let mut hash = Sha256::new();
    hash.update(b"renovel-project-archive-v1");
    hash.update(namespace.as_bytes());
    hash.update(input.as_bytes());
    let hash = hash.finalize();
    uuid::Builder::from_custom_bytes(hash[..16].try_into().expect("UUID seed length")).into_uuid()
}

pub(super) fn installed_name(
    connection: &Connection,
    id: EntityId,
) -> Result<Option<String>, ProjectArchiveError> {
    sql(connection
        .query_row(
            "SELECT name FROM projects WHERE id = ?1",
            [id.to_string()],
            |row| row.get(0),
        )
        .optional())
}

pub(super) fn needs_models(
    connection: &Connection,
    project: &ProjectPackage,
) -> Result<bool, ProjectArchiveError> {
    let dependency_mapping = existing_dependency_mapping(connection, &project.tables)?;
    let mut check = sql(connection
        .prepare("SELECT EXISTS(SELECT 1 FROM models WHERE id = ?1 AND deleted_at IS NULL)"))?;
    for id in model_ids(&project.tables) {
        if !sql(check.query_row([&id], |row| row.get::<_, bool>(0)))?
            && !dependency_mapping.contains_key(&id)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

struct ArchiveTable {
    name: &'static str,
    condition: String,
    key: Option<String>,
    foreign_keys: Vec<(String, String, String)>,
}

pub(super) struct ArchiveTables {
    owned: Vec<ArchiveTable>,
}

impl ArchiveTables {
    pub(super) fn new(connection: &Connection) -> Result<Self, ProjectArchiveError> {
        let mut owned = Vec::new();
        for (name, condition) in owned_tables() {
            let mut keys =
                sql(connection.prepare("SELECT name FROM pragma_table_info(?1) WHERE pk > 0"))?;
            let keys = sql(keys.query_map([name], |row| row.get::<_, String>(0)))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(StorageError::from)?;
            let mut foreign = sql(connection
                .prepare(r#"SELECT "table","from","to" FROM pragma_foreign_key_list(?1)"#))?;
            let foreign_keys =
                sql(foreign.query_map([name], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))))?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(StorageError::from)?;
            owned.push(ArchiveTable {
                name,
                condition,
                key: (keys.len() == 1).then(|| keys[0].clone()),
                foreign_keys,
            });
        }
        Ok(Self { owned })
    }

    pub(super) fn validate(
        &self,
        package: &ProjectPackage,
        id: EntityId,
        blobs: &BlobFiles,
    ) -> Result<(), ProjectArchiveError> {
        if package.package_version != VERSION
            || package.schema_version != PROJECT_SCHEMA
            || package.project_id != id.to_string()
            || !package.sync_key.is_empty()
            || !package.blobs.is_empty()
            || package.tables.len() != self.owned.len() + 2
            || !["templates", "template_revisions"]
                .iter()
                .all(|name| package.tables.contains_key(*name))
            || self
                .owned
                .iter()
                .any(|table| !package.tables.contains_key(table.name))
        {
            return Err(invalid("项目包的项目结构或版本无效。"));
        }
        let templates = template_ids(&package.tables);
        let archive_templates: HashSet<&str> = table_rows(&package.tables, "templates")
            .iter()
            .filter_map(|row| value(row, "id"))
            .collect();
        if archive_templates.iter().any(|id| !templates.contains(*id))
            || table_rows(&package.tables, "template_revisions")
                .iter()
                .any(|row| {
                    value(row, "template_id").is_none_or(|id| !archive_templates.contains(id))
                })
        {
            return Err(invalid("项目包包含未关联的提示词模板。"));
        }
        name(package)?;
        let roots = table_rows(&package.tables, "projects");
        if roots.len() != 1 || value(&roots[0], "id") != Some(package.project_id.as_str()) {
            return Err(invalid("项目包缺少对应的项目记录。"));
        }
        for hash in blob_hashes(&package.tables)? {
            if blobs.byte_len(&hash).is_none() {
                return Err(invalid("项目包缺少内容文件。"));
            }
        }
        for (table, column) in [
            ("video_frames", "mime_type"),
            ("video_jobs", "frame_mime_type"),
        ] {
            if table_rows(&package.tables, table).iter().any(|row| {
                value(row, column)
                    .is_some_and(|mime| !matches!(mime, "image/png" | "image/jpeg" | "image/webp"))
            }) {
                return Err(invalid("项目包的首帧图像类型无效。"));
            }
        }
        self.validate_references(package)?;
        if package.source_hash.is_some() {
            validate_package_integrity(package, id, blobs)?;
        } else {
            let sources = table_rows(&package.tables, "sources");
            if sources.len() > 1
                || sources.first().is_some_and(|row| {
                    row.get("current_revision").and_then(Value::as_i64) != Some(0)
                        || row.get("current_split_revision").and_then(Value::as_i64) != Some(0)
                })
                || [
                    "source_revisions",
                    "split_revisions",
                    "project_snapshots",
                    "rewrite_current",
                ]
                .iter()
                .any(|table| !table_rows(&package.tables, table).is_empty())
                || package.chapter_count != 0
                || package.rewritten_chapter_count != 0
                || package.split_revision != Some(0)
            {
                return Err(invalid("项目包的原文和拆章记录不完整。"));
            }
            validate_illustration_package(package)?;
        }
        Ok(())
    }

    fn validate_references(&self, package: &ProjectPackage) -> Result<(), ProjectArchiveError> {
        let mut targets = HashMap::<(&str, &str), HashSet<&str>>::new();
        for table in &self.owned {
            let rows = table_rows(&package.tables, table.name);
            if rows.iter().any(|row| {
                row.contains_key("project_id")
                    && value(row, "project_id") != Some(&package.project_id)
            }) {
                return Err(invalid("项目包包含属于其他项目的记录。"));
            }
            for (parent, from, to) in &table.foreign_keys {
                if !self.owned.iter().any(|candidate| candidate.name == parent) {
                    continue;
                }
                let ids = targets
                    .entry((parent.as_str(), to.as_str()))
                    .or_insert_with(|| {
                        table_rows(&package.tables, parent)
                            .iter()
                            .filter_map(|row| value(row, to))
                            .collect()
                    });
                if rows
                    .iter()
                    .any(|row| value(row, from).is_some_and(|id| !ids.contains(id)))
                {
                    return Err(invalid(format!(
                        "项目包中有指向其他项目的记录（{}）。",
                        table.name
                    )));
                }
            }
        }
        Ok(())
    }

    pub(super) fn restore(
        &self,
        transaction: &Transaction<'_>,
        package: &mut ProjectPackage,
        archive: EntityId,
        target: EntityId,
        blobs: &BlobFiles,
    ) -> Result<(), ProjectArchiveError> {
        ensure_dependency_placeholders(transaction, &mut package.tables)?;
        let dependency_mapping = existing_dependency_mapping(transaction, &package.tables)?;
        let template_mapping = dependency_mapping
            .iter()
            .filter(|(source, _)| {
                table_rows(&package.tables, "templates")
                    .iter()
                    .any(|row| value(row, "id") == Some(source.as_str()))
            })
            .map(|(source, target)| (source.clone(), target.clone()))
            .collect::<BTreeMap<_, _>>();
        let prepared_templates =
            prepare_template_dependencies(transaction, &mut package.tables, &template_mapping)?;
        let mut mapping = BTreeMap::new();
        for table in &self.owned {
            if let Some(key) = &table.key {
                for id in table_rows(&package.tables, table.name)
                    .iter()
                    .filter_map(|row| value(row, key))
                {
                    mapping
                        .entry(id.to_owned())
                        .or_insert_with(|| copy_id(target, id).to_string());
                }
            }
        }
        mapping.insert(package.project_id.clone(), target.to_string());
        for table in ["templates", "template_revisions"] {
            for id in table_rows(&package.tables, table)
                .iter()
                .filter_map(|row| value(row, "id"))
            {
                mapping.insert(
                    id.to_owned(),
                    dependency_mapping
                        .get(id)
                        .cloned()
                        .unwrap_or_else(|| copy_id(archive, id).to_string()),
                );
            }
        }
        for id in table_rows(&package.tables, "models")
            .iter()
            .filter_map(|row| value(row, "id"))
        {
            if let Some(existing) = dependency_mapping.get(id) {
                mapping.insert(id.to_owned(), existing.clone());
            }
        }
        for row in package.tables.get_mut("projects").into_iter().flatten() {
            let title = value(row, "name").unwrap_or_default();
            row.insert(
                "name".into(),
                json!(available_name(transaction, "projects", title)?),
            );
            row.insert("updated_at".into(), json!(super::super::super::now()));
        }
        prepare_rows(&mut package.tables, &mapping, Some(target))?;
        if let Some(models) = package.tables.get_mut("models") {
            models.retain(|row| {
                row.get("id")
                    .and_then(Value::as_str)
                    .is_none_or(|id| !mapping.contains_key(id))
            });
        }
        restore_model_connections(transaction, &mut package.tables)?;
        for row in table_rows(&package.tables, "templates") {
            if !sql(transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM templates WHERE id = ?1)",
                [value(row, "id")],
                |row| row.get::<_, bool>(0),
            ))? {
                let mut row = row.clone();
                let title = available_name(
                    transaction,
                    "templates",
                    value(&row, "name").unwrap_or("导入的模板"),
                )?;
                row.insert("name".into(), json!(title));
                row.insert("external_id".into(), Value::Null);
                insert_rows(transaction, "templates", &[row], false)?;
            }
        }
        for table in ["models", "template_revisions"] {
            insert_rows(transaction, table, table_rows(&package.tables, table), true)?;
        }
        for (template_id, current_revision) in &prepared_templates.current_updates {
            sql(transaction.execute(
                "UPDATE templates SET current_revision = ?1, current_revision_id = (SELECT id FROM template_revisions WHERE template_id = ?2 AND revision = ?1) WHERE id = ?2",
                params![current_revision, template_id],
            ))?;
        }
        for table in &self.owned {
            let rows = table_rows(&package.tables, table.name);
            insert_rows(transaction, table.name, rows, false)?;
            let transferred: i64 = sql(transaction.query_row(
                &format!(
                    "SELECT COUNT(*) FROM {} WHERE {}",
                    table.name, table.condition
                ),
                [target.to_string()],
                |row| row.get(0),
            ))?;
            if transferred != rows.len() as i64 {
                return Err(invalid(format!("项目包关联记录不完整（{}）。", table.name)));
            }
        }
        let _ = prepared_templates;
        if package.source_hash.is_some() {
            validate_imported_workspace(transaction, target, blobs)?;
        }
        Ok(())
    }
}

fn available_name(
    connection: &Connection,
    table: &str,
    name: &str,
) -> Result<String, ProjectArchiveError> {
    let mut exists = sql(connection.prepare(&format!(
        "SELECT EXISTS(SELECT 1 FROM {table} WHERE lower(trim(name)) = lower(trim(?1)))"
    )))?;
    let mut candidate = name.to_owned();
    for index in 1.. {
        if !sql(exists.query_row([&candidate], |row| row.get::<_, bool>(0)))? {
            return Ok(candidate);
        }
        candidate = if index == 1 {
            format!("{name}（导入）")
        } else {
            format!("{name}（导入 {index}）")
        };
    }
    unreachable!()
}

fn portable_key(key: &str) -> String {
    key.chars()
        .filter(|character| *character != '_' && *character != '-')
        .flat_map(char::to_lowercase)
        .collect()
}

fn device_field(key: &str) -> bool {
    matches!(
        key,
        "apikey"
            | "apikeymasked"
            | "credentialref"
            | "credentialrefs"
            | "credentialrefsjson"
            | "authorization"
            | "accesstoken"
            | "refreshtoken"
            | "token"
            | "secret"
            | "password"
            | "cookie"
            | "cookies"
            | "baseurl"
            | "completionroute"
            | "modelsroute"
            | "allowinsecurehttp"
            | "promptcachescopeid"
            | "sourcepath"
            | "bookpath"
            | "outputdir"
            | "exportdir"
            | "proxyurl"
    )
}

fn rewrite_value(
    value: &mut Value,
    key: &str,
    mapping: &BTreeMap<String, String>,
) -> Result<(), ProjectArchiveError> {
    match value {
        Value::Object(object) => {
            let before = std::mem::take(object);
            for (name, mut value) in before {
                let key = portable_key(&name);
                if !device_field(&key) {
                    rewrite_value(&mut value, &key, mapping)?;
                    object.insert(mapping.get(&name).cloned().unwrap_or(name), value);
                }
            }
        }
        Value::Array(values) => {
            for value in values {
                rewrite_value(value, key, mapping)?;
            }
        }
        Value::String(text) => {
            if let Some(new) = mapping.get(text) {
                *text = new.clone();
            } else if (key.ends_with("json") || key == "structuralfingerprint")
                && (text.starts_with('{') || text.starts_with('['))
            {
                let mut parsed = serde_json::from_str(text)?;
                rewrite_value(&mut parsed, key, mapping)?;
                *text = serde_json::to_string(&parsed)?;
            } else if matches!(key, "draftkey" | "requestid" | "planid" | "variantkey") {
                *text = text
                    .split(':')
                    .map(|part| mapping.get(part).map_or(part, String::as_str))
                    .collect::<Vec<_>>()
                    .join(":");
            }
        }
        _ => {}
    }
    Ok(())
}

fn imported_status(table: &str, status: &str) -> Option<&'static str> {
    match (table, status) {
        ("pipeline_runs", "queued" | "running" | "stopping") => Some("interrupted"),
        ("pipeline_jobs", "leased" | "running") => Some("retry_wait"),
        ("pipeline_attempts", "leased" | "running") => Some("fenced"),
        ("summary_runs", "queued" | "running" | "stopping") => Some("paused"),
        ("summary_chapters", "processing" | "running") => Some("queued"),
        ("rewrite_checkpoints", "queued" | "processing" | "running") => Some("pending"),
        ("illustration_prompt_tasks", "queued" | "running") => Some("interrupted"),
        ("image_generation_jobs", "queued" | "sent" | "running" | "unknown") => Some("abandoned"),
        ("video_jobs", status) if !matches!(status, "succeeded" | "failed" | "cancelled") => {
            Some("cancelled")
        }
        ("illustration_batches", "queued" | "running" | "cancelling") => Some("cancelled"),
        (
            "illustration_batch_scenes" | "illustration_batch_characters",
            "queued" | "prompting" | "generating" | "placing" | "placement_pending" | "unknown",
        ) => Some("cancelled"),
        ("character_merge_analyses", "running") => Some("paused"),
        _ => None,
    }
}

fn prepare_rows(
    tables: &mut Tables,
    mapping: &BTreeMap<String, String>,
    target: Option<EntityId>,
) -> Result<(), ProjectArchiveError> {
    for (table, rows) in tables {
        // Models created during restore are local placeholders.
        if table == "models" {
            continue;
        }
        for row in rows {
            let row_id = value(row, "id").unwrap_or_default().to_owned();
            for (key, value) in row.iter_mut() {
                rewrite_value(value, &portable_key(key), mapping)?;
                if matches!(
                    key.as_str(),
                    "idempotency_key" | "publication_key" | "lease_token"
                ) && let (Some(target), Some(id)) = (target, value.as_str())
                {
                    *value = json!(copy_id(target, id));
                } else if target.is_none() && key == "lease_token" {
                    *value = json!(row_id);
                } else if key == "lease_owner" {
                    *value = json!("project_archive");
                }
            }
            if table == "summary_chapters" {
                for key in ["summary_status", "identification_status"] {
                    if matches!(value(row, key), Some("processing" | "running")) {
                        row.insert(key.into(), json!("queued"));
                    }
                }
            }
            if let Some(status) =
                value(row, "status").and_then(|status| imported_status(table, status))
            {
                row.insert("status".into(), json!(status));
                if row.contains_key("stop_requested") {
                    row.insert("stop_requested".into(), json!(0));
                }
                if table == "video_jobs" {
                    row.insert("error".into(), json!("打包时任务尚未完成，可以重新提交。"));
                }
                if let Some(payload) = value(row, "payload_json") {
                    let mut payload: Value = serde_json::from_str(payload)?;
                    payload["status"] = json!(status);
                    if table == "illustration_prompt_tasks" {
                        payload["errorCode"] = json!("project_archive");
                        payload["errorMessage"] = json!("打包时任务尚未完成，可以重新提交。");
                    } else if table == "image_generation_jobs" {
                        payload["error"] = json!("打包时任务尚未完成，可以重新提交。");
                    }
                    row.insert(
                        "payload_json".into(),
                        json!(serde_json::to_string(&payload)?),
                    );
                }
            }
        }
    }
    Ok(())
}

fn restore_model_connections(
    connection: &Connection,
    tables: &mut Tables,
) -> Result<(), ProjectArchiveError> {
    fn restore(
        connection: &Connection,
        id: Option<&str>,
        config: &mut Value,
    ) -> Result<(), ProjectArchiveError> {
        let (Some(id), Some(config)) = (id, config.as_object_mut()) else {
            return Ok(());
        };
        let local = sql(connection
            .query_row(
                "SELECT config_json FROM models WHERE id = ?1 AND deleted_at IS NULL",
                [id],
                |row| row.get::<_, String>(0),
            )
            .optional())?;
        let Some(local) = local else {
            return Ok(());
        };
        let local: Value = serde_json::from_str(&local)?;
        for key in [
            "baseUrl",
            "base_url",
            "allowInsecureHttp",
            "allow_insecure_http",
            "completionRoute",
            "completion_route",
            "modelsRoute",
            "models_route",
        ] {
            if let Some(value) = local.get(key) {
                config.insert(key.to_owned(), value.clone());
            }
        }
        Ok(())
    }

    for row in tables.get_mut("project_snapshots").into_iter().flatten() {
        let id = value(row, "model_id").map(str::to_owned);
        let mut config: Value =
            serde_json::from_str(value(row, "model_config_json").unwrap_or("{}"))?;
        restore(connection, id.as_deref(), &mut config)?;
        row.insert(
            "model_config_json".into(),
            json!(serde_json::to_string(&config)?),
        );
        let mut config: Value = serde_json::from_str(value(row, "config_json").unwrap_or("{}"))?;
        for (keys, configs) in [
            (
                ["summaryModelId", "summary_model_id"],
                ["summaryModelConfig", "summary_model_config"],
            ),
            (
                ["rewriteModelId", "rewrite_model_id"],
                ["rewriteModelConfig", "rewrite_model_config"],
            ),
        ] {
            let id = keys
                .iter()
                .find_map(|key| config[*key].as_str())
                .map(str::to_owned);
            for key in configs {
                if let Some(value) = config.get_mut(key) {
                    restore(connection, id.as_deref(), value)?;
                }
            }
        }
        row.insert("config_json".into(), json!(serde_json::to_string(&config)?));
    }
    Ok(())
}
