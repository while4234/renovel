//! Additive recovery data lives in the existing versioned job JSON. Old rows
//! without it retain the conservative unknown-outcome recovery policy.
use super::*;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

impl Storage {
    pub fn checkpoint_image_job(
        &self,
        id: EntityId,
        changes: &serde_json::Value,
    ) -> Result<ImageGenerationJob, StorageError> {
        let mut connection = self.lock()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let payload: String = transaction.query_row(
            "SELECT payload_json FROM image_generation_jobs WHERE id=?1",
            [id.to_string()],
            |r| r.get(0),
        )?;
        let mut job: ImageGenerationJob = decode(&payload)?;
        if !matches!(
            job.status.as_str(),
            "queued" | "sent" | "running" | "unknown"
        ) {
            return Err(invalid(
                "ILLUSTRATION_CONFLICT: job no longer accepts recovery checkpoints",
            ));
        }
        for (key, value) in changes
            .as_object()
            .ok_or_else(|| invalid("checkpoint must be an object"))?
        {
            if !matches!(
                key.as_str(),
                "recovery" | "providerSnapshot" | "imageError" | "imageErrors" | "imageSave"
            ) {
                return Err(invalid("unsupported image checkpoint field"));
            }
            job.request.parameters[key] = value.clone();
        }
        if let Some(detail) = changes.get("imageError").filter(|value| !value.is_null()) {
            let mut history = job.request.parameters["imageErrors"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            history.push(detail.clone());
            if history.len() > 16 {
                history.drain(..history.len() - 16);
            }
            job.request.parameters["imageErrors"] = serde_json::json!(history);
            job.error = detail["summary"].as_str().map(str::to_owned);
        } else if let Some(recovery) = changes.get("recovery") {
            job.error = recovery["lastError"]["summary"].as_str().map(str::to_owned);
        }
        job.updated_at = now();
        transaction.execute(
            "UPDATE image_generation_jobs SET payload_json=?1,updated_at=?2 WHERE id=?3",
            params![encode(&job)?, job.updated_at, id.to_string()],
        )?;
        transaction.commit()?;
        Ok(job)
    }

    fn image_result_path(&self, id: EntityId) -> PathBuf {
        self.blobs.root.join(".image-results").join(id.to_string())
    }

    /// Deterministic filename survives a crash before any subsequent DB commit.
    /// It is outside ordinary blob GC and is removed only after asset publication.
    pub fn retain_image_job_result(&self, id: EntityId, bytes: &[u8]) -> Result<(), StorageError> {
        if bytes.is_empty() || bytes.len() > 20 * 1024 * 1024 {
            return Err(invalid("invalid retained image size"));
        }
        let path = self.image_result_path(id);
        fs::create_dir_all(path.parent().expect("result directory"))?;
        if path.is_file() {
            if fs::read(&path)? == bytes {
                return Ok(());
            }
            return Err(invalid(
                "ILLUSTRATION_CONFLICT: operation already has different image bytes",
            ));
        }
        let temporary = path.with_extension(format!("{}.tmp", EntityId::new_v4()));
        let result = (|| -> Result<(), StorageError> {
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&temporary)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temporary, &path)?;
            #[cfg(unix)]
            std::fs::File::open(path.parent().expect("result directory"))?.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }

    pub fn retained_image_job_result(&self, id: EntityId) -> Result<Option<Vec<u8>>, StorageError> {
        let path = self.image_result_path(id);
        if !path.is_file() {
            return Ok(None);
        }
        if fs::metadata(&path)?.len() > 20 * 1024 * 1024 {
            return Err(invalid("retained image exceeds limit"));
        }
        Ok(Some(fs::read(path)?))
    }

    pub fn clear_retained_image_job_result(&self, id: EntityId) -> Result<(), StorageError> {
        let path = self.image_result_path(id);
        if path.is_file() {
            fs::remove_file(path)?;
        }
        Ok(())
    }
}
