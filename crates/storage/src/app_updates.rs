use crate::{Storage, StorageError};

impl Storage {
    /// Refuse installation while durable work is active. A cancelled provider
    /// request may still be unwinding; the database is the final authority.
    pub fn prepare_application_update(&self) -> Result<(), StorageError> {
        let connection = self.lock()?;
        let active: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM project_operation_locks)
             OR EXISTS(SELECT 1 FROM pipeline_project_locks)
             OR EXISTS(SELECT 1 FROM summary_runs WHERE status IN ('queued','running','stopping'))
             OR EXISTS(SELECT 1 FROM image_generation_jobs WHERE status IN ('queued','sent','running'))
             OR EXISTS(SELECT 1 FROM video_jobs WHERE status IN ('queued','generating_frame','uploading','waiting_slot','submitting','polling','downloading'))
             OR EXISTS(SELECT 1 FROM illustration_prompt_tasks WHERE status IN ('queued','running'))",
            [], |row| row.get(0),
        )?;
        if active {
            return Err(StorageError::InvalidPipelineConfig(
                "仍有任务正在执行或保存，请暂停任务并等待结束后再安装更新".into(),
            ));
        }
        connection.execute_batch("PRAGMA wal_checkpoint(FULL);")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_database_can_checkpoint_but_running_work_blocks_installation() {
        let root = tempfile::tempdir().unwrap();
        let storage = Storage::open(root.path().join("app.db"), root.path().join("blobs")).unwrap();
        assert!(storage.prepare_application_update().is_ok());
        let project = storage.create_project("update fixture").unwrap();
        storage
            .acquire_project_operation_lock(project.id, "update-fixture", "owner", 0)
            .unwrap();
        assert!(storage.prepare_application_update().is_err());
    }
}
