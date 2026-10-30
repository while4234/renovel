use super::{Storage, StorageError, params};
use renovel_domain::EntityId;
use serde::Serialize;

/// Status projection for the Web observer. Never reads replacement blobs,
/// allocations, provider inputs or model configuration.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RewriteActivity {
    pub chapter_id: String,
    pub window_id: String,
    pub kind: String,
    pub status: String,
    pub retry_count: i64,
    pub error: Option<serde_json::Value>,
    pub updated_at: i64,
    pub window_ids: Vec<String>,
}

impl Storage {
    pub fn rewrite_activity(
        &self,
        project_id: EntityId,
        source_id: EntityId,
        source_revision: i64,
        split_revision: i64,
    ) -> Result<Vec<RewriteActivity>, StorageError> {
        let connection = self.read_lock()?;
        let mut statement = connection.prepare(
            "SELECT chapter_id, window_id, kind, status, retry_count, error_json, updated_at,
                    CASE WHEN kind = 'allocation' THEN json_extract(allocation_json, '$.groups') END
             FROM rewrite_checkpoints
             WHERE project_id = ?1 AND source_id = ?2 AND source_revision = ?3 AND split_revision = ?4
             ORDER BY updated_at DESC, chapter_id, kind, window_id",
        )?;
        let rows = statement.query_map(
            params![
                project_id.to_string(),
                source_id.to_string(),
                source_revision,
                split_revision
            ],
            |row| {
                let error: Option<String> = row.get(5)?;
                let groups: Option<String> = row.get(7)?;
                let groups: serde_json::Value = groups
                    .and_then(|value| serde_json::from_str(&value).ok())
                    .unwrap_or_default();
                let window_ids = groups
                    .as_array()
                    .into_iter()
                    .flatten()
                    .flat_map(|group| group["windowIds"].as_array().into_iter().flatten())
                    .filter_map(|id| id.as_str().map(str::to_owned))
                    .collect();
                Ok(RewriteActivity {
                    chapter_id: row.get(0)?,
                    window_id: row.get(1)?,
                    kind: row.get(2)?,
                    status: row.get(3)?,
                    retry_count: row.get(4)?,
                    error: error.and_then(|value| serde_json::from_str(&value).ok()),
                    updated_at: row.get(6)?,
                    window_ids,
                })
            },
        )?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// A Web Start/Retry resets only failed observation metadata. Successful
    /// allocations and scene products remain available to the shared executor.
    pub fn reset_failed_rewrite_activity(
        &self,
        project_id: EntityId,
        chapter_ids: Option<&[String]>,
    ) -> Result<Vec<String>, StorageError> {
        let snapshot = self.get_project_snapshot(project_id)?;
        let selected = chapter_ids
            .map(serde_json::to_string)
            .transpose()
            .map_err(|error| StorageError::Io(std::io::Error::other(error.to_string())))?;
        let connection = self.lock()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let scope = "project_id = ?1 AND source_id = ?2 AND source_revision = ?3 AND split_revision = ?4
            AND (?5 IS NULL OR chapter_id IN (SELECT value FROM json_each(?5)))
            AND status IN ('failed','error','refused','truncated','empty','json_error','schema_error',
                'context_budget_exceeded','provider_error','timeout','cancelled','stale')";
        let project_key = project_id.to_string();
        let source_key = snapshot.source_id.to_string();
        let values = params![
            project_key,
            source_key,
            snapshot.source_revision,
            snapshot.split_revision,
            selected
        ];
        let chapters = transaction
            .prepare(&format!(
                "SELECT DISTINCT chapter_id FROM rewrite_checkpoints WHERE {scope}"
            ))?
            .query_map(values, |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        transaction.execute(
            &format!(
                "UPDATE rewrite_checkpoints SET status = 'pending', retry_count = 0,
            error_json = NULL, updated_at = unixepoch() WHERE {scope}"
            ),
            values,
        )?;
        transaction.commit()?;
        Ok(chapters)
    }
}
