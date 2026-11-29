//! Project deletion records candidate hashes transactionally. Reclamation is
//! idempotent and bounded, and each removal rechecks all current references.
use super::*;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS project_blob_cleanup (
    hash TEXT PRIMARY KEY,
    retry_at INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS project_blob_cleanup_due ON project_blob_cleanup(retry_at, hash);
";

pub(super) fn initialize(connection: &Connection) -> Result<(), StorageError> {
    connection.execute_batch(SCHEMA)?;
    for (name, table, column) in [
        ("blob_source_raw", "source_revisions", "blob_hash"),
        (
            "blob_source_working",
            "source_revisions",
            "working_blob_hash",
        ),
        ("blob_split", "split_revisions", "node_blob_hash"),
        ("blob_template_revision", "template_revisions", "blob_hash"),
        ("blob_template_snapshot", "template_snapshots", "blob_hash"),
        ("blob_result", "results", "blob_hash"),
        ("blob_pipeline_result", "pipeline_results", "blob_hash"),
        (
            "blob_rewrite_revision",
            "rewrite_revisions",
            "result_blob_hash",
        ),
        (
            "blob_rewrite_window",
            "rewrite_window_cache",
            "replacement_blob_hash",
        ),
        (
            "blob_rewrite_checkpoint",
            "rewrite_checkpoints",
            "replacement_blob_hash",
        ),
        ("blob_image", "image_assets", "blob_hash"),
        ("blob_image_job_ref", "image_job_references", "blob_hash"),
        (
            "blob_image_asset_ref",
            "image_asset_references",
            "blob_hash",
        ),
        ("blob_export_image", "export_snapshot_images", "blob_hash"),
        ("blob_video_frame", "video_frames", "blob_hash"),
        ("blob_video_result", "video_jobs", "blob_hash"),
        ("blob_video_input", "video_jobs", "frame_blob_hash"),
        ("project_video_frames", "video_frames", "project_id"),
        ("project_pipeline_results", "pipeline_results", "run_id"),
        (
            "project_rewrite_revisions",
            "rewrite_revisions",
            "project_id",
        ),
        (
            "project_rewrite_windows",
            "rewrite_window_cache",
            "project_id",
        ),
    ] {
        if connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name=?2)",
            [table, column],
            |row| row.get::<_, bool>(0),
        )? {
            connection.execute_batch(&format!(
                "CREATE INDEX IF NOT EXISTS {name} ON {table}({column})"
            ))?;
        }
    }
    Ok(())
}

pub(super) fn queue_project_blobs(
    connection: &Connection,
    project: &str,
) -> Result<(), StorageError> {
    connection.execute(
        "INSERT OR IGNORE INTO project_blob_cleanup(hash)
         SELECT hash FROM (
           SELECT blob_hash AS hash FROM source_revisions WHERE project_id = ?1 OR source_id IN (SELECT id FROM sources WHERE project_id = ?1)
           UNION ALL SELECT working_blob_hash FROM source_revisions WHERE project_id = ?1 OR source_id IN (SELECT id FROM sources WHERE project_id = ?1)
           UNION ALL SELECT node_blob_hash FROM split_revisions WHERE source_id IN (SELECT id FROM sources WHERE project_id = ?1)
           UNION ALL SELECT blob_hash FROM template_snapshots WHERE project_id = ?1
           UNION ALL SELECT r.blob_hash FROM results r JOIN jobs j ON j.id = r.job_id JOIN runs n ON n.id = j.run_id WHERE n.project_id = ?1
           UNION ALL SELECT r.blob_hash FROM pipeline_results r JOIN pipeline_runs n ON n.id = r.run_id WHERE n.project_id = ?1
           UNION ALL SELECT result_blob_hash FROM rewrite_revisions WHERE project_id = ?1
           UNION ALL SELECT replacement_blob_hash FROM rewrite_window_cache WHERE project_id = ?1
           UNION ALL SELECT replacement_blob_hash FROM rewrite_checkpoints WHERE project_id = ?1 OR source_id IN (SELECT id FROM sources WHERE project_id = ?1)
           UNION ALL SELECT blob_hash FROM image_assets WHERE project_id = ?1
           UNION ALL SELECT r.blob_hash FROM image_job_references r JOIN image_generation_jobs j ON j.id = r.job_id WHERE j.project_id = ?1
           UNION ALL SELECT r.blob_hash FROM image_asset_references r JOIN image_assets a ON a.id = r.asset_id WHERE a.project_id = ?1
           UNION ALL SELECT i.blob_hash FROM export_snapshot_images i JOIN export_snapshots e ON e.id = i.snapshot_id WHERE e.project_id = ?1
           UNION ALL SELECT blob_hash FROM video_frames WHERE project_id = ?1
           UNION ALL SELECT frame_blob_hash FROM video_jobs WHERE project_id = ?1
           UNION ALL SELECT blob_hash FROM video_jobs WHERE project_id = ?1
         ) WHERE hash IS NOT NULL",
        [project],
    )?;
    Ok(())
}

impl Storage {
    /// Process a bounded batch and leave unsuccessful entries eligible for a later pass.
    pub fn collect_pending_project_blobs(&self, limit: usize) -> Result<usize, StorageError> {
        let hashes = {
            let connection = self.read_lock()?;
            let mut statement = connection.prepare(
                "SELECT hash FROM project_blob_cleanup WHERE retry_at <= ?1 ORDER BY retry_at, hash LIMIT ?2",
            )?;
            statement
                .query_map(params![now(), limit.min(32) as i64], |row| {
                    row.get::<_, String>(0)
                })?
                .collect::<Result<Vec<_>, _>>()?
        };
        for hash in &hashes {
            if self.try_cleanup_blob(hash).is_err() {
                self.lock()?.execute(
                    "UPDATE project_blob_cleanup SET retry_at = ?1 WHERE hash = ?2",
                    params![now() + 30, hash],
                )?;
            }
        }
        Ok(hashes.len())
    }

    pub(super) fn cleanup_unreferenced_blob(&self, hash: &str) {
        let _ = self.try_cleanup_blob(hash);
    }

    fn try_cleanup_blob(&self, hash: &str) -> Result<(), StorageError> {
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let referenced: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM source_revisions WHERE blob_hash = ?1 OR working_blob_hash = ?1)
                 OR EXISTS(SELECT 1 FROM split_revisions WHERE node_blob_hash = ?1)
                 OR EXISTS(SELECT 1 FROM template_revisions WHERE blob_hash = ?1)
                 OR EXISTS(SELECT 1 FROM template_snapshots WHERE blob_hash = ?1)
                 OR EXISTS(SELECT 1 FROM results WHERE blob_hash = ?1)
                 OR EXISTS(SELECT 1 FROM pipeline_results WHERE blob_hash = ?1)
                 OR EXISTS(SELECT 1 FROM rewrite_revisions WHERE result_blob_hash = ?1)
                 OR EXISTS(SELECT 1 FROM rewrite_window_cache WHERE replacement_blob_hash = ?1)
                 OR EXISTS(SELECT 1 FROM rewrite_checkpoints WHERE replacement_blob_hash = ?1)
                 OR EXISTS(SELECT 1 FROM image_assets WHERE blob_hash = ?1)
                 OR EXISTS(SELECT 1 FROM image_job_references WHERE blob_hash = ?1)
                 OR EXISTS(SELECT 1 FROM image_asset_references WHERE blob_hash = ?1)
                 OR EXISTS(SELECT 1 FROM export_snapshot_images WHERE blob_hash = ?1)
                 OR EXISTS(SELECT 1 FROM video_frames WHERE blob_hash = ?1)
                 OR EXISTS(SELECT 1 FROM video_jobs WHERE blob_hash = ?1 OR frame_blob_hash = ?1)",
            [hash],
            |row| row.get(0),
        )?;
        if !referenced {
            #[cfg(test)]
            illustrations::concurrency_tests::notify(
                hash,
                illustrations::concurrency_tests::HookPoint::BeforeGcDelete,
            );
            // Keep the write reservation through file removal. A failed FK
            // check must leave the bytes and queue entry intact.
            transaction.execute("DELETE FROM blobs WHERE hash = ?1", [hash])?;
            match fs::remove_file(self.blobs.path_for(hash)) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        transaction.execute("DELETE FROM project_blob_cleanup WHERE hash = ?1", [hash])?;
        transaction.commit()?;
        Ok(())
    }
}
