//! User-visible history removal preserves immutable provider attempts and asset
//! provenance. Tombstones also prevent a deleted request from being submitted again.
use super::*;
use rusqlite::{Connection, TransactionBehavior};
use std::collections::HashSet;

fn job_deleted(
    connection: &Connection,
    project: EntityId,
    id: EntityId,
) -> Result<bool, StorageError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM illustration_deleted_image_jobs WHERE project_id=?1 AND job_id=?2)",
        params![project.to_string(), id.to_string()], |row| row.get(0),
    )?)
}

fn batch_deleted(
    connection: &Connection,
    project: EntityId,
    id: EntityId,
) -> Result<bool, StorageError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM illustration_deleted_batches WHERE project_id=?1 AND batch_id=?2)",
        params![project.to_string(), id.to_string()],
        |row| row.get(0),
    )?)
}

pub(super) fn require_job_history_visible(
    connection: &Connection,
    project: EntityId,
    id: EntityId,
) -> Result<(), StorageError> {
    if job_deleted(connection, project, id)? {
        return Err(invalid(
            "ILLUSTRATION_HISTORY_DELETED: this generation record was deleted; start a new request explicitly",
        ));
    }
    Ok(())
}

pub(crate) fn require_prompt_draft_visible(
    connection: &Connection,
    project: EntityId,
    id: EntityId,
) -> Result<(), StorageError> {
    let hidden: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM illustration_deleted_prompt_drafts WHERE project_id=?1 AND draft_id=?2)",
        params![project.to_string(), id.to_string()], |row| row.get(0),
    )?;
    if hidden {
        return Err(invalid(
            "ILLUSTRATION_HISTORY_DELETED: this prompt draft is no longer available",
        ));
    }
    Ok(())
}

fn tombstone_job(connection: &Connection, job: &ImageGenerationJob) -> Result<(), StorageError> {
    connection.execute(
        "INSERT OR IGNORE INTO illustration_deleted_image_jobs(project_id,job_id,deleted_at) VALUES(?1,?2,?3)",
        params![job.project_id.to_string(),job.id.to_string(),now()],
    )?;
    Ok(())
}

fn hide_unused_drafts(
    connection: &Connection,
    jobs: &[ImageGenerationJob],
) -> Result<Vec<EntityId>, StorageError> {
    let mut deleted = Vec::new();
    let mut seen = HashSet::new();
    for job in jobs {
        let Some(id) = job.request.prompt_draft_id else {
            continue;
        };
        if !seen.insert(id) {
            continue;
        }
        // A draft can be reused by several jobs. Only this exact revision is
        // removed, and only after every visible consumer has gone. An active
        // prompt attempt may be between draft publication and terminal commit.
        let removable: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM image_prompt_drafts d WHERE d.id=?1 AND d.project_id=?2
             AND NOT EXISTS(SELECT 1 FROM image_generation_jobs j WHERE j.project_id=d.project_id
                 AND json_extract(j.payload_json,'$.request.promptDraftId')=d.id
                 AND NOT EXISTS(SELECT 1 FROM illustration_deleted_image_jobs x WHERE x.job_id=j.id))
             AND NOT EXISTS(SELECT 1 FROM illustration_prompt_tasks t WHERE t.project_id=d.project_id
                 AND t.request_id=d.draft_key AND t.status IN ('queued','running')))",
            params![id.to_string(),job.project_id.to_string()], |row|row.get(0),
        )?;
        if removable {
            connection.execute(
                "INSERT OR IGNORE INTO illustration_deleted_prompt_drafts(project_id,draft_id,deleted_at) VALUES(?1,?2,?3)",
                params![job.project_id.to_string(),id.to_string(),now()],
            )?;
            deleted.push(id);
        }
    }
    Ok(deleted)
}

fn hide_unused_draft_ids(
    connection: &Connection,
    project: EntityId,
    draft_ids: impl IntoIterator<Item = EntityId>,
) -> Result<Vec<EntityId>, StorageError> {
    let mut deleted = Vec::new();
    let mut seen = HashSet::new();
    for id in draft_ids {
        if !seen.insert(id) {
            continue;
        }
        let removable: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM image_prompt_drafts d WHERE d.id=?1 AND d.project_id=?2
             AND NOT EXISTS(SELECT 1 FROM image_generation_jobs j WHERE j.project_id=d.project_id
                 AND json_extract(j.payload_json,'$.request.promptDraftId')=d.id
                 AND NOT EXISTS(SELECT 1 FROM illustration_deleted_image_jobs x WHERE x.job_id=j.id))
             AND NOT EXISTS(SELECT 1 FROM illustration_prompt_tasks t WHERE t.project_id=d.project_id
                 AND t.request_id=d.draft_key AND t.status IN ('queued','running'))) ",
            params![id.to_string(), project.to_string()],
            |row| row.get(0),
        )?;
        if removable {
            connection.execute(
                "INSERT OR IGNORE INTO illustration_deleted_prompt_drafts(project_id,draft_id,deleted_at) VALUES(?1,?2,?3)",
                params![project.to_string(), id.to_string(), now()],
            )?;
            deleted.push(id);
        }
    }
    Ok(deleted)
}

pub(crate) fn backfill_abandoned_history(
    connection: &Connection,
    project: Option<EntityId>,
) -> Result<(), StorageError> {
    let payloads = {
        let mut statement=connection.prepare("SELECT payload_json FROM image_generation_jobs WHERE status='abandoned' AND (?1 IS NULL OR project_id=?1)")?;
        statement
            .query_map([project.map(|id| id.to_string())], |row| {
                row.get::<_, String>(0)
            })?
            .collect::<Result<Vec<_>, _>>()?
    };
    let jobs = payloads
        .iter()
        .map(|value| decode::<ImageGenerationJob>(value))
        .collect::<Result<Vec<_>, _>>()?;
    for job in &jobs {
        tombstone_job(connection, job)?;
        connection.execute(
            "DELETE FROM image_job_references WHERE job_id=?1",
            [job.id.to_string()],
        )?;
    }
    hide_unused_drafts(connection, &jobs)?;
    Ok(())
}

impl Storage {
    pub fn is_image_job_deleted(
        &self,
        project: EntityId,
        id: EntityId,
    ) -> Result<bool, StorageError> {
        let connection = self.read_lock()?;
        job_deleted(&connection, project, id)
    }

    pub fn is_image_prompt_draft_deleted(
        &self,
        project: EntityId,
        id: EntityId,
    ) -> Result<bool, StorageError> {
        let connection = self.read_lock()?;
        Ok(connection.query_row("SELECT EXISTS(SELECT 1 FROM illustration_deleted_prompt_drafts WHERE project_id=?1 AND draft_id=?2)",params![project.to_string(),id.to_string()],|row|row.get(0))?)
    }

    pub fn is_illustration_batch_deleted(
        &self,
        project: EntityId,
        id: EntityId,
    ) -> Result<bool, StorageError> {
        let connection = self.read_lock()?;
        batch_deleted(&connection, project, id)
    }

    pub fn list_visible_image_jobs(
        &self,
        project: EntityId,
    ) -> Result<Vec<ImageGenerationJob>, StorageError> {
        self.illustration_payloads("SELECT j.payload_json FROM image_generation_jobs j WHERE j.project_id=?1 AND json_extract(j.payload_json,'$.request.purpose') IS NOT 'video_first_frame' AND NOT EXISTS(SELECT 1 FROM illustration_deleted_image_jobs d WHERE d.job_id=j.id) ORDER BY j.updated_at DESC,j.id",project)
    }

    pub fn get_visible_image_job(
        &self,
        project: EntityId,
        id: EntityId,
    ) -> Result<ImageGenerationJob, StorageError> {
        let connection = self.read_lock()?;
        let payload:Option<String>=connection.query_row("SELECT j.payload_json FROM image_generation_jobs j WHERE j.project_id=?1 AND j.id=?2 AND NOT EXISTS(SELECT 1 FROM illustration_deleted_image_jobs d WHERE d.job_id=j.id)",params![project.to_string(),id.to_string()],|row|row.get(0)).optional()?;
        decode(&payload.ok_or_else(|| missing("image job", id))?)
    }

    pub fn list_visible_image_prompt_drafts(
        &self,
        project: EntityId,
    ) -> Result<Vec<ImagePromptDraft>, StorageError> {
        self.illustration_payloads("SELECT d.payload_json FROM image_prompt_drafts d WHERE d.project_id=?1 AND NOT EXISTS(SELECT 1 FROM illustration_deleted_prompt_drafts x WHERE x.draft_id=d.id) ORDER BY d.revision DESC,d.id",project)
    }

    pub fn get_visible_image_prompt_draft(
        &self,
        id: EntityId,
    ) -> Result<ImagePromptDraft, StorageError> {
        let connection = self.read_lock()?;
        let payload:Option<String>=connection.query_row("SELECT d.payload_json FROM image_prompt_drafts d WHERE d.id=?1 AND NOT EXISTS(SELECT 1 FROM illustration_deleted_prompt_drafts x WHERE x.draft_id=d.id)",[id.to_string()],|row|row.get(0)).optional()?;
        decode(&payload.ok_or_else(|| missing("image prompt draft", id))?)
    }

    pub fn delete_image_prompt_draft(
        &self,
        project: EntityId,
        id: EntityId,
    ) -> Result<(), StorageError> {
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM image_prompt_drafts WHERE project_id=?1 AND id=?2)",
            params![project.to_string(), id.to_string()],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(missing("image prompt draft", id));
        }
        transaction.execute(
            "INSERT OR IGNORE INTO illustration_deleted_prompt_drafts(project_id,draft_id,deleted_at) VALUES(?1,?2,?3)",
            params![project.to_string(), id.to_string(), now()],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// Every selection is checked under the same write lock as publication and
    /// cancellation. New/active events are reported, never silently removed.
    pub fn delete_image_history(
        &self,
        selections: &[ImageHistoryDeleteSelection],
    ) -> Result<ImageHistoryDeleteResult, StorageError> {
        self.delete_image_history_with_batches(selections, &[])
    }

    /// Delete terminal image history and terminal one-click batch history in
    /// one transaction. Batch rows remain as immutable receipts behind a
    /// tombstone so repeated cleanup stays idempotent and generated assets are
    /// never removed.
    pub fn delete_image_history_with_batches(
        &self,
        selections: &[ImageHistoryDeleteSelection],
        batch_selections: &[IllustrationBatchHistoryDeleteSelection],
    ) -> Result<ImageHistoryDeleteResult, StorageError> {
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut result = ImageHistoryDeleteResult::default();
        let mut deleted = Vec::new();
        let mut seen = HashSet::new();
        for selection in selections {
            if !seen.insert((selection.project_id, selection.job_id)) {
                continue;
            }
            let payload: Option<String> = transaction
                .query_row(
                    "SELECT payload_json FROM image_generation_jobs WHERE project_id=?1 AND id=?2",
                    params![
                        selection.project_id.to_string(),
                        selection.job_id.to_string()
                    ],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(payload) = payload else {
                result.skipped.push(ImageHistoryDeleteSkipped {
                    job_id: selection.job_id,
                    reason: "missing".into(),
                });
                continue;
            };
            let mut job: ImageGenerationJob = decode(&payload)?;
            if job_deleted(&transaction, job.project_id, job.id)? {
                result.deleted_job_ids.push(job.id);
                deleted.push(job);
                continue;
            }
            let reason = if matches!(job.status.as_str(), "queued" | "sent" | "running") {
                Some("active")
            } else if job.status != selection.expected_status
                || job.updated_at != selection.expected_updated_at
            {
                Some("changed")
            } else if !matches!(
                job.status.as_str(),
                "succeeded" | "failed" | "cancelled" | "unknown" | "abandoned"
            ) {
                Some("active")
            } else {
                None
            };
            if let Some(reason) = reason {
                result.skipped.push(ImageHistoryDeleteSkipped {
                    job_id: job.id,
                    reason: reason.into(),
                });
                continue;
            }
            if job.status == "unknown" {
                job.status = "abandoned".into();
                job.error = Some(
                    "Unknown upstream outcome explicitly abandoned while deleting its local record"
                        .into(),
                );
                job.updated_at = now();
                transaction.execute("UPDATE image_generation_jobs SET status=?1,payload_json=?2,updated_at=?3 WHERE id=?4",params![job.status,encode(&job)?,job.updated_at,job.id.to_string()])?;
            }
            transaction.execute(
                "DELETE FROM image_job_references WHERE job_id=?1",
                [job.id.to_string()],
            )?;
            tombstone_job(&transaction, &job)?;
            result.deleted_job_ids.push(job.id);
            deleted.push(job);
        }
        let mut seen_batches = HashSet::new();
        let mut batch_draft_ids: Vec<(EntityId, EntityId)> = Vec::new();
        for selection in batch_selections {
            if !seen_batches.insert((selection.project_id, selection.batch_id)) {
                continue;
            }
            let payload: Option<String> = transaction
                .query_row(
                    "SELECT b.payload_json FROM illustration_batches b
                     WHERE b.project_id=?1 AND b.id=?2",
                    params![
                        selection.project_id.to_string(),
                        selection.batch_id.to_string()
                    ],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(payload) = payload else {
                result
                    .skipped_batches
                    .push(IllustrationBatchHistoryDeleteSkipped {
                        batch_id: selection.batch_id,
                        reason: "missing".into(),
                    });
                continue;
            };
            if batch_deleted(&transaction, selection.project_id, selection.batch_id)? {
                result.deleted_batch_ids.push(selection.batch_id);
                continue;
            }
            let batch: IllustrationBatch = decode(&payload)?;
            let reason = if matches!(batch.status.as_str(), "queued" | "running" | "cancelling") {
                Some("active")
            } else if batch.status != selection.expected_status
                || batch.updated_at != selection.expected_updated_at
            {
                Some("changed")
            } else if !matches!(
                batch.status.as_str(),
                "completed" | "completed_with_failures" | "cancelled"
            ) {
                Some("active")
            } else {
                None
            };
            if let Some(reason) = reason {
                result
                    .skipped_batches
                    .push(IllustrationBatchHistoryDeleteSkipped {
                        batch_id: batch.id,
                        reason: reason.into(),
                    });
                continue;
            }
            let scene_payloads = {
                let mut statement = transaction.prepare(
                    "SELECT payload_json FROM illustration_batch_scenes WHERE batch_id=?1 UNION ALL SELECT payload_json FROM illustration_batch_characters WHERE batch_id=?1",
                )?;
                statement
                    .query_map([batch.id.to_string()], |row| row.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?
            };
            for scene_payload in scene_payloads {
                let scene: IllustrationBatchProgress = decode(&scene_payload)?;
                if let Some(draft_id) = scene.prompt_draft_id {
                    batch_draft_ids.push((scene.project_id, draft_id));
                }
                let Some(job_id) = scene.image_job_id else {
                    continue;
                };
                let payload: Option<String> = transaction
                    .query_row(
                        "SELECT payload_json FROM image_generation_jobs WHERE project_id=?1 AND id=?2",
                        params![scene.project_id.to_string(), job_id.to_string()],
                        |row| row.get(0),
                    )
                    .optional()?;
                let Some(payload) = payload else {
                    continue;
                };
                let mut job: ImageGenerationJob = decode(&payload)?;
                if job_deleted(&transaction, job.project_id, job.id)? {
                    continue;
                }
                if matches!(job.status.as_str(), "queued" | "sent" | "running") {
                    result.skipped.push(ImageHistoryDeleteSkipped {
                        job_id: job.id,
                        reason: "active".into(),
                    });
                    continue;
                }
                if job.status == "unknown" {
                    job.status = "abandoned".into();
                    job.error = Some(
                        "Unknown upstream outcome explicitly abandoned while deleting its batch record"
                            .into(),
                    );
                    job.updated_at = now();
                    transaction.execute(
                        "UPDATE image_generation_jobs SET status=?1,payload_json=?2,updated_at=?3 WHERE id=?4",
                        params![job.status, encode(&job)?, job.updated_at, job.id.to_string()],
                    )?;
                }
                transaction.execute(
                    "DELETE FROM image_job_references WHERE job_id=?1",
                    [job.id.to_string()],
                )?;
                tombstone_job(&transaction, &job)?;
                result.deleted_job_ids.push(job.id);
                deleted.push(job);
            }
            transaction.execute(
                "INSERT OR IGNORE INTO illustration_deleted_batches(project_id,batch_id,deleted_at) VALUES(?1,?2,?3)",
                params![batch.project_id.to_string(), batch.id.to_string(), now()],
            )?;
            result.deleted_batch_ids.push(batch.id);
        }
        result.deleted_prompt_draft_ids = hide_unused_drafts(&transaction, &deleted)?;
        let mut batch_drafts_by_project = HashSet::new();
        for (project, draft_id) in batch_draft_ids {
            if batch_drafts_by_project.insert((project, draft_id)) {
                result
                    .deleted_prompt_draft_ids
                    .extend(hide_unused_draft_ids(&transaction, project, [draft_id])?);
            }
        }
        result.deleted_prompt_draft_ids.sort_unstable();
        result.deleted_prompt_draft_ids.dedup();
        let projects = selections
            .iter()
            .map(|selection| selection.project_id)
            .chain(
                batch_selections
                    .iter()
                    .map(|selection| selection.project_id),
            )
            .collect::<HashSet<_>>();
        for project in projects {
            reconcile_reviewed_batch_scenes(&transaction, Some(project))?;
        }
        transaction.commit()?;
        Ok(result)
    }

    /// The explicit abandon action removes both visible entries atomically.
    /// Internal rows remain available for idempotency and image provenance.
    pub fn abandon_image_job_and_delete_history(
        &self,
        id: EntityId,
    ) -> Result<ImageGenerationJob, StorageError> {
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let payload: Option<String> = transaction
            .query_row(
                "SELECT payload_json FROM image_generation_jobs WHERE id=?1",
                [id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        let mut job: ImageGenerationJob =
            decode(&payload.ok_or_else(|| missing("image job", id))?)?;
        if !matches!(job.status.as_str(), "unknown" | "abandoned") {
            return Err(invalid(
                "ILLUSTRATION_CONFLICT: only an unknown outcome can be abandoned",
            ));
        }
        if job.status == "unknown" {
            job.status = "abandoned".into();
            job.error = Some("Unknown upstream outcome explicitly abandoned locally".into());
            job.updated_at = now();
            transaction.execute("UPDATE image_generation_jobs SET status=?1,payload_json=?2,updated_at=?3 WHERE id=?4",params![job.status,encode(&job)?,job.updated_at,id.to_string()])?;
        }
        transaction.execute(
            "DELETE FROM image_job_references WHERE job_id=?1",
            [id.to_string()],
        )?;
        tombstone_job(&transaction, &job)?;
        hide_unused_drafts(&transaction, std::slice::from_ref(&job))?;
        reconcile_reviewed_batch_scenes(&transaction, Some(job.project_id))?;
        transaction.commit()?;
        Ok(job)
    }
}
