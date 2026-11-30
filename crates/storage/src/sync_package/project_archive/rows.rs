use std::collections::{HashMap, HashSet};

use super::*;
use rusqlite::Transaction;

type Row = Map<String, Value>;
type Tables = BTreeMap<String, Vec<Row>>;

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
    let mut check = sql(connection
        .prepare("SELECT EXISTS(SELECT 1 FROM models WHERE id = ?1 AND deleted_at IS NULL)"))?;
    for id in model_ids(&project.tables) {
        if !sql(check.query_row([id], |row| row.get::<_, bool>(0)))? {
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
                mapping.insert(id.to_owned(), copy_id(archive, id).to_string());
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
                // The imported copy has its own identity even when this device
                // already has the template through configuration sync.
                row.insert("external_id".into(), Value::Null);
                insert_rows(transaction, "templates", &[row], false)?;
            }
        }
        for table in ["models", "template_revisions"] {
            insert_rows(transaction, table, table_rows(&package.tables, table), true)?;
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
        repair_imported_template_revisions(transaction, target)?;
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
