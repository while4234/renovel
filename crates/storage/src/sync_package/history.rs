//! Merge deletion intent only; all other project data retains the existing
//! project replacement semantics. Frozen attempts remain the idempotency record.
use super::*;

fn conflict() -> StorageError {
    invalid_package_code(
        "SYNC_IMAGE_HISTORY_RESURRECTION",
        "incoming package cannot preserve the internal identity of locally deleted generation history",
    )
}

fn verify_local_attempts(
    connection: &Connection,
    package: &ProjectPackage,
    jobs: &[Map<String, Value>],
    drafts: &[Map<String, Value>],
) -> Result<(), StorageError> {
    for row in jobs {
        let id = required_string(row, "job_id", "SYNC_IMAGE_HISTORY_REFERENCE")?;
        let original: (String, String) = connection.query_row(
            "SELECT request_id,request_hash FROM image_generation_jobs WHERE id=?1",
            [id.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let incoming = package
            .tables
            .get("image_generation_jobs")
            .into_iter()
            .flatten()
            .find(|job| job.get("id").and_then(Value::as_str) == Some(id.as_str()))
            .ok_or_else(conflict)?;
        if incoming.get("request_id").and_then(Value::as_str) != Some(original.0.as_str())
            || incoming.get("request_hash").and_then(Value::as_str) != Some(original.1.as_str())
        {
            return Err(conflict());
        }
    }
    for row in drafts {
        let id = required_string(row, "draft_id", "SYNC_IMAGE_HISTORY_REFERENCE")?;
        let original: String = connection.query_row(
            "SELECT payload_json FROM image_prompt_drafts WHERE id=?1",
            [id.as_str()],
            |row| row.get(0),
        )?;
        let original: Value = serde_json::from_str(&original).map_err(invalid_package)?;
        let incoming = package
            .tables
            .get("image_prompt_drafts")
            .into_iter()
            .flatten()
            .find(|draft| draft.get("id").and_then(Value::as_str) == Some(id.as_str()))
            .ok_or_else(conflict)?;
        let incoming: Value = serde_json::from_str(
            incoming
                .get("payload_json")
                .and_then(Value::as_str)
                .ok_or_else(conflict)?,
        )
        .map_err(invalid_package)?;
        for key in [
            "id",
            "projectId",
            "draftKey",
            "revision",
            "effectivePromptHash",
        ] {
            if original.get(key) != incoming.get(key) {
                return Err(conflict());
            }
        }
        if original["context"]["contextHash"] != incoming["context"]["contextHash"] {
            return Err(conflict());
        }
    }
    Ok(())
}

fn tombstone_union<'a>(
    rows: impl Iterator<Item = &'a Map<String, Value>>,
    key: &str,
) -> Result<BTreeMap<String, Map<String, Value>>, StorageError> {
    let mut union = BTreeMap::new();
    for row in rows {
        let id = required_string(row, key, "SYNC_IMAGE_HISTORY_REFERENCE")?;
        let previous = union.entry(id).or_insert_with(|| row.clone());
        if row.get("deleted_at").and_then(Value::as_i64)
            < previous.get("deleted_at").and_then(Value::as_i64)
        {
            *previous = row.clone();
        }
    }
    Ok(union)
}

fn abandon_hidden_outcomes(
    rows: &mut [Map<String, Value>],
    jobs: &BTreeMap<String, Map<String, Value>>,
    drafts: &mut BTreeMap<String, Map<String, Value>>,
    project: EntityId,
) -> Result<BTreeSet<String>, StorageError> {
    let mut visible_consumers = BTreeSet::new();
    for row in rows {
        let id = required_string(row, "id", "SYNC_IMAGE_HISTORY_REFERENCE")?;
        let mut payload: Value = serde_json::from_str(
            row.get("payload_json")
                .and_then(Value::as_str)
                .ok_or_else(conflict)?,
        )
        .map_err(invalid_package)?;
        if let Some(tombstone) = jobs.get(&id) {
            if row.get("status").and_then(Value::as_str) == Some("unknown") {
                let timestamp =
                    required_i64(tombstone, "deleted_at", "SYNC_IMAGE_HISTORY_REFERENCE")?.max(
                        row.get("updated_at")
                            .and_then(Value::as_i64)
                            .unwrap_or_default(),
                    );
                row.insert("status".into(), json!("abandoned"));
                row.insert("updated_at".into(), json!(timestamp));
                payload["status"] = json!("abandoned");
                payload["updatedAt"] = json!(timestamp);
                payload["error"] = json!(
                    "Unknown upstream outcome explicitly abandoned while synchronizing deleted local history"
                );
                row.insert("payload_json".into(), json!(payload.to_string()));
            }
            if let Some(draft) = payload["request"]["promptDraftId"].as_str() {
                drafts.entry(draft.to_owned()).or_insert_with(||json!({"project_id":project,"draft_id":draft,"deleted_at":tombstone["deleted_at"]}).as_object().unwrap().clone());
            }
        } else if let Some(draft) = payload["request"]["promptDraftId"].as_str() {
            visible_consumers.insert(draft.to_owned());
        }
    }
    Ok(visible_consumers)
}

pub(super) fn merge_local_deletions(
    connection: &Connection,
    package: &mut ProjectPackage,
    project: EntityId,
) -> Result<(), StorageError> {
    let local_jobs = dump_rows(
        connection,
        "illustration_deleted_image_jobs",
        "project_id=?1",
        &project.to_string(),
    )?;
    let local_drafts = dump_rows(
        connection,
        "illustration_deleted_prompt_drafts",
        "project_id=?1",
        &project.to_string(),
    )?;
    if local_jobs.is_empty() && local_drafts.is_empty() {
        return Ok(());
    }
    if package.schema_version < 28 {
        return Err(conflict());
    }
    verify_local_attempts(connection, package, &local_jobs, &local_drafts)?;
    let deleted_jobs = tombstone_union(
        package
            .tables
            .get("illustration_deleted_image_jobs")
            .into_iter()
            .flatten()
            .chain(local_jobs.iter()),
        "job_id",
    )?;
    let mut deleted_drafts = tombstone_union(
        package
            .tables
            .get("illustration_deleted_prompt_drafts")
            .into_iter()
            .flatten()
            .chain(local_drafts.iter()),
        "draft_id",
    )?;
    let visible_consumers = abandon_hidden_outcomes(
        package
            .tables
            .get_mut("image_generation_jobs")
            .ok_or_else(conflict)?,
        &deleted_jobs,
        &mut deleted_drafts,
        project,
    )?;
    if let Some(references) = package.tables.get_mut("image_job_references") {
        references.retain(|row| {
            row.get("job_id")
                .and_then(Value::as_str)
                .is_none_or(|id| !deleted_jobs.contains_key(id))
        });
    }
    let available_drafts = package
        .tables
        .get("image_prompt_drafts")
        .into_iter()
        .flatten()
        .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect::<BTreeSet<_>>();
    // A newly synchronized visible consumer can still use this exact revision.
    // Job deletion is monotonic; draft availability is derived from consumers.
    deleted_drafts.retain(|id, _| available_drafts.contains(id) && !visible_consumers.contains(id));
    package.tables.insert(
        "illustration_deleted_image_jobs".into(),
        deleted_jobs.into_values().collect(),
    );
    package.tables.insert(
        "illustration_deleted_prompt_drafts".into(),
        deleted_drafts.into_values().collect(),
    );
    validate_illustration_package(package)
}

/// A deletion confirmed on the peer may settle this same unknown attempt.
/// Actual queued/dispatched work always continues to block replacement.
pub(super) fn has_blocking_tasks(
    connection: &Connection,
    package: &ProjectPackage,
    project: EntityId,
) -> Result<bool, StorageError> {
    let prompt_active:bool=connection.query_row("SELECT EXISTS(SELECT 1 FROM illustration_prompt_tasks WHERE project_id=?1 AND status IN ('queued','running'))",[project.to_string()],|row|row.get(0))?;
    if prompt_active {
        return Ok(true);
    }
    let mut statement=connection.prepare("SELECT id,status,request_id,request_hash FROM image_generation_jobs WHERE project_id=?1 AND status IN ('queued','sent','running','unknown')")?;
    let pending = statement
        .query_map([project.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (id, status, request_id, request_hash) in pending {
        if status != "unknown" {
            return Ok(true);
        }
        let deleted = package
            .tables
            .get("illustration_deleted_image_jobs")
            .into_iter()
            .flatten()
            .any(|row| row.get("job_id").and_then(Value::as_str) == Some(id.as_str()));
        let same_attempt = package
            .tables
            .get("image_generation_jobs")
            .into_iter()
            .flatten()
            .any(|row| {
                row.get("id").and_then(Value::as_str) == Some(id.as_str())
                    && row.get("request_id").and_then(Value::as_str) == Some(request_id.as_str())
                    && row.get("request_hash").and_then(Value::as_str)
                        == Some(request_hash.as_str())
            });
        if !deleted || !same_attempt {
            return Ok(true);
        }
    }
    Ok(false)
}
