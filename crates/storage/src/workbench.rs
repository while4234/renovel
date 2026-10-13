use renovel_domain::{EntityId, WorkbenchCheckpoint};
use rusqlite::{OptionalExtension, params};

use super::{Storage, StorageError, now, parse_id_value};

impl Storage {
    /// Save navigation without changing model settings or discarding results.
    /// The source binding fences stale tabs after a source/split replacement.
    pub fn save_workbench_checkpoint(
        &self,
        project_id: EntityId,
        source_id: EntityId,
        source_revision: i64,
        split_revision: i64,
        stage: i64,
    ) -> Result<WorkbenchCheckpoint, StorageError> {
        if !(0..=5).contains(&stage) {
            return Err(StorageError::InvalidPipelineConfig(
                "workbench stage must be between 0 and 5".to_owned(),
            ));
        }
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        let current: Option<(i64, i64)> = transaction
            .query_row(
                "SELECT current_revision, current_split_revision FROM sources
                 WHERE id = ?1 AND project_id = ?2",
                params![source_id.to_string(), project_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        if current != Some((source_revision, split_revision)) {
            return Err(StorageError::InvalidPipelineConfig(
                "workbench source/split binding is stale".to_owned(),
            ));
        }
        let checkpoint = WorkbenchCheckpoint {
            project_id,
            source_id,
            source_revision,
            split_revision,
            stage,
            updated_at: now(),
        };
        transaction.execute(
            "INSERT INTO workbench_checkpoints
             (project_id, source_id, source_revision, split_revision, stage, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(project_id) DO UPDATE SET
                 source_id = excluded.source_id,
                 source_revision = excluded.source_revision,
                 split_revision = excluded.split_revision,
                 stage = excluded.stage, updated_at = excluded.updated_at",
            params![
                project_id.to_string(),
                source_id.to_string(),
                source_revision,
                split_revision,
                stage,
                checkpoint.updated_at,
            ],
        )?;
        transaction.commit()?;
        Ok(checkpoint)
    }

    pub fn workbench_checkpoint(
        &self,
        project_id: EntityId,
    ) -> Result<Option<WorkbenchCheckpoint>, StorageError> {
        let connection = self.read_lock()?;
        Ok(connection
            .query_row(
                "SELECT c.project_id, c.source_id, c.source_revision,
                        c.split_revision, c.stage, c.updated_at
                 FROM workbench_checkpoints c JOIN sources s ON s.id = c.source_id
                 WHERE c.project_id = ?1 AND s.project_id = c.project_id
                   AND s.current_revision = c.source_revision
                   AND s.current_split_revision = c.split_revision",
                [project_id.to_string()],
                |row| {
                    Ok(WorkbenchCheckpoint {
                        project_id: parse_id_value(row.get::<_, String>(0)?)?,
                        source_id: parse_id_value(row.get::<_, String>(1)?)?,
                        source_revision: row.get(2)?,
                        split_revision: row.get(3)?,
                        stage: row.get(4)?,
                        updated_at: row.get(5)?,
                    })
                },
            )
            .optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn merge_checkpoint_survives_restart_and_can_be_rolled_back() {
        let directory = TempDir::new().expect("storage directory");
        let db = directory.path().join("renovel.db");
        let blobs = directory.path().join("blobs");
        let storage = Storage::open(&db, &blobs).expect("storage");
        let project = storage.create_project("checkpoint").expect("project");
        let source = storage.create_source(project.id).expect("source");
        storage
            .append_source_revision(source.id, 0, b"chapter", "utf-8")
            .expect("source revision");
        storage
            .append_split_revision(source.id, 1, "source", "{}", b"{}", 1, 1)
            .expect("split");
        storage
            .save_workbench_checkpoint(project.id, source.id, 1, 1, 5)
            .expect("merge without export");
        drop(storage);

        let storage = Storage::open(&db, &blobs).expect("reopened storage");
        assert_eq!(
            storage
                .workbench_checkpoint(project.id)
                .expect("checkpoint")
                .expect("saved")
                .stage,
            5
        );
        storage
            .restart_project_execution_state(project.id)
            .expect("recover workers");
        assert_eq!(
            storage
                .workbench_checkpoint(project.id)
                .expect("checkpoint after recovery")
                .expect("saved")
                .stage,
            5
        );
        storage
            .save_workbench_checkpoint(project.id, source.id, 1, 1, 4)
            .expect("rollback to rewrite");
        assert_eq!(
            storage
                .workbench_checkpoint(project.id)
                .expect("rollback")
                .expect("saved")
                .stage,
            4
        );

        storage
            .append_split_revision(source.id, 1, "changed", "{}", b"{\"changed\":true}", 1, 1)
            .expect("new split");
        assert!(
            storage
                .workbench_checkpoint(project.id)
                .expect("stale checkpoint")
                .is_none()
        );
        assert!(
            storage
                .save_workbench_checkpoint(project.id, source.id, 1, 1, 5)
                .is_err()
        );
    }
}
