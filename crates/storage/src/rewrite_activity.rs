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
            "SELECT chapter_id, window_id, kind, status, retry_count, error_json, updated_at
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
                Ok(RewriteActivity {
                    chapter_id: row.get(0)?,
                    window_id: row.get(1)?,
                    kind: row.get(2)?,
                    status: row.get(3)?,
                    retry_count: row.get(4)?,
                    error: error.and_then(|value| serde_json::from_str(&value).ok()),
                    updated_at: row.get(6)?,
                })
            },
        )?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }
}
