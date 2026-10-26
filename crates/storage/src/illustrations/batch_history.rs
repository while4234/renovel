use super::*;
use rusqlite::Connection;
use std::collections::HashSet;

/// A reviewed image attempt or deleted terminal batch no longer owns its scene.
/// Update the indexed status as well as the receipt, so a new batch can acquire
/// the scene. An actual in-flight image request must retain its reservation.
pub(crate) fn reconcile_reviewed_batch_scenes(
    connection: &Connection,
    project: Option<EntityId>,
) -> Result<(), StorageError> {
    for table in ["illustration_batch_scenes", "illustration_batch_characters"] {
        let payloads = {
            let mut statement = connection.prepare(
            &format!("SELECT s.payload_json FROM {table} s
             WHERE (?1 IS NULL OR s.project_id=?1)
               AND s.status IN ('queued','prompting','generating','placing','unknown','placement_pending')
               AND NOT EXISTS (
                 SELECT 1 FROM image_generation_jobs j WHERE j.project_id=s.project_id
                   AND j.id=json_extract(s.payload_json,'$.imageJobId')
                   AND j.status IN ('queued','sent','running'))
               AND (
                 EXISTS (SELECT 1 FROM illustration_batches b
                   JOIN illustration_deleted_batches d ON d.project_id=b.project_id AND d.batch_id=b.id
                   WHERE b.id=s.batch_id AND b.project_id=s.project_id
                     AND b.status IN ('completed','completed_with_failures','cancelled'))
                 OR EXISTS (SELECT 1 FROM image_generation_jobs j
                   WHERE j.project_id=s.project_id AND j.id=json_extract(s.payload_json,'$.imageJobId')
                     AND (j.status='abandoned' OR (s.status IN ('unknown','placement_pending') AND EXISTS (
                       SELECT 1 FROM illustration_deleted_image_jobs d
                       WHERE d.project_id=j.project_id AND d.job_id=j.id)))))"),
        )?;
            statement
                .query_map([project.map(|id| id.to_string())], |row| {
                    row.get::<_, String>(0)
                })?
                .collect::<Result<Vec<_>, _>>()?
        };
        let mut batches = HashSet::new();
        for payload in payloads {
            let mut scene: IllustrationBatchProgress = decode(&payload)?;
            scene.status = "cancelled".into();
            scene.error = Some("已核查或清理记录，已结束此任务的批次占用".into());
            scene.updated_at = now();
            let mut value: serde_json::Value = decode(&payload)?;
            value["status"] = serde_json::json!(scene.status);
            value["error"] = serde_json::json!(scene.error);
            value["updatedAt"] = serde_json::json!(scene.updated_at);
            connection.execute(
                &format!("UPDATE {table} SET status=?1,payload_json=?2,updated_at=?3 WHERE id=?4"),
                params![
                    scene.status,
                    encode(&value)?,
                    scene.updated_at,
                    scene.id.to_string()
                ],
            )?;
            batches.insert(scene.batch_id);
        }
        for batch_id in batches {
            let payload: String = connection.query_row(
                "SELECT payload_json FROM illustration_batches WHERE id=?1",
                [batch_id.to_string()],
                |row| row.get(0),
            )?;
            let mut batch: IllustrationBatch = decode(&payload)?;
            let (failed, cancelled): (i64, i64) = connection.query_row(
                &format!(
                    "SELECT COALESCE(SUM(status IN ('failed','unknown','placement_pending')),0),
                    COALESCE(SUM(status='cancelled'),0)
             FROM {table} WHERE batch_id=?1"
                ),
                [batch_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            batch.failed = failed as usize;
            batch.cancelled = cancelled as usize;
            batch.updated_at = now();
            connection.execute(
                "UPDATE illustration_batches SET payload_json=?1,updated_at=?2 WHERE id=?3",
                params![encode(&batch)?, batch.updated_at, batch_id.to_string()],
            )?;
        }
    }
    Ok(())
}
