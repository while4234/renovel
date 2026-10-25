//! Durable prompt drafting attempts. Recovery never replays a provider request.
use std::io;

use renovel_domain::{EntityId, IllustrationInput, IllustrationPromptContext, ImagePromptDraft};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use super::{Storage, StorageError, now};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IllustrationPromptTask {
    pub id: EntityId,
    pub project_id: EntityId,
    pub request_id: String,
    pub input_hash: String,
    pub input: IllustrationInput,
    pub status: String,
    pub context: Option<IllustrationPromptContext>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    /// The host began provider dispatch; this does not claim upstream completion.
    pub provider_request_sent: bool,
    pub draft_id: Option<EntityId>,
    pub created_at: i64,
    pub updated_at: i64,
}

pub(crate) fn ensure_schema(connection: &Connection) -> Result<(), rusqlite::Error> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS illustration_prompt_tasks (
            id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
            request_id TEXT NOT NULL,
            input_hash TEXT NOT NULL,
            status TEXT NOT NULL CHECK(status IN ('queued','running','succeeded','failed','cancelled','interrupted')),
            payload_json TEXT NOT NULL,
            draft_id TEXT REFERENCES image_prompt_drafts(id) ON DELETE SET NULL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            UNIQUE(project_id,request_id)
        );
        CREATE INDEX IF NOT EXISTS illustration_prompt_tasks_project
            ON illustration_prompt_tasks(project_id,created_at,id);
        CREATE TRIGGER IF NOT EXISTS illustration_prompt_task_deleted_draft
            AFTER UPDATE OF draft_id ON illustration_prompt_tasks
            WHEN NEW.draft_id IS NULL AND OLD.draft_id IS NOT NULL
            BEGIN
                UPDATE illustration_prompt_tasks SET payload_json=json_set(payload_json,'$.draftId',NULL)
                    WHERE id=NEW.id;
            END;",
    )
}

fn invalid(message: &str) -> StorageError {
    StorageError::InvalidPipelineConfig(format!("ILLUSTRATION_CONFLICT: {message}"))
}

fn encode(value: &impl Serialize) -> Result<String, StorageError> {
    serde_json::to_string(value).map_err(|error| StorageError::Io(io::Error::other(error)))
}

fn decode<T: serde::de::DeserializeOwned>(value: &str) -> Result<T, StorageError> {
    serde_json::from_str(value).map_err(|error| StorageError::Io(io::Error::other(error)))
}

fn read_task(
    connection: &Connection,
    id: EntityId,
) -> Result<IllustrationPromptTask, StorageError> {
    let payload: Option<String> = connection
        .query_row(
            "SELECT payload_json FROM illustration_prompt_tasks WHERE id=?1",
            [id.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    payload
        .ok_or_else(|| StorageError::NotFound {
            entity: "illustration prompt task",
            id: id.to_string(),
        })
        .and_then(|payload| decode(&payload))
}

fn write_task(connection: &Connection, task: &IllustrationPromptTask) -> Result<(), StorageError> {
    let changed=connection.execute(
        "UPDATE illustration_prompt_tasks SET status=?1,payload_json=?2,draft_id=?3,updated_at=?4 WHERE id=?5 AND project_id=?6",
        params![task.status,encode(task)?,task.draft_id.map(|id|id.to_string()),task.updated_at,task.id.to_string(),task.project_id.to_string()],
    )?;
    if changed != 1 {
        return Err(invalid("prompt task disappeared"));
    }
    Ok(())
}

fn active(task: &IllustrationPromptTask) -> bool {
    matches!(task.status.as_str(), "queued" | "running")
}

fn compatible_draft(task: &IllustrationPromptTask, draft: &ImagePromptDraft) -> bool {
    task.project_id == draft.project_id
        && task.request_id == draft.draft_key
        && task.input.purpose == draft.purpose
        && task.input.mode == draft.mode
        && task.input.style_id == draft.style_id
        && task.input.target_id == draft.target_id
        && task
            .context
            .as_ref()
            .is_some_and(|context| context.context_hash == draft.context.context_hash)
}

impl Storage {
    /// Same request ID and intent return the existing attempt, including failures.
    /// A new provider attempt always requires a new request ID.
    pub fn begin_illustration_prompt_task(
        &self,
        project_id: EntityId,
        request_id: &str,
        input_hash: &str,
        input: &IllustrationInput,
    ) -> Result<IllustrationPromptTask, StorageError> {
        if input.project_id != project_id
            || request_id.trim().is_empty()
            || request_id.chars().count() > 160
            || input_hash.trim().is_empty()
            || input_hash.len() > 256
        {
            return Err(invalid("invalid prompt task identity"));
        }
        self.get_project(project_id)?;
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing:Option<String>=transaction.query_row(
            "SELECT payload_json FROM illustration_prompt_tasks WHERE project_id=?1 AND request_id=?2",
            params![project_id.to_string(),request_id],|row|row.get(0),
        ).optional()?;
        if let Some(payload) = existing {
            let existing: IllustrationPromptTask = decode(&payload)?;
            if let Some(id) = existing.draft_id {
                super::illustrations::require_prompt_draft_visible(&transaction, project_id, id)?;
            }
            if existing.input_hash != input_hash || encode(&existing.input)? != encode(input)? {
                return Err(invalid("requestId reused with different prompt input"));
            }
            return Ok(existing);
        }
        let timestamp = now();
        let task = IllustrationPromptTask {
            id: EntityId::new_v4(),
            project_id,
            request_id: request_id.to_owned(),
            input_hash: input_hash.to_owned(),
            input: input.clone(),
            status: "queued".to_owned(),
            context: None,
            error_code: None,
            error_message: None,
            provider_request_sent: false,
            draft_id: None,
            created_at: timestamp,
            updated_at: timestamp,
        };
        transaction.execute(
            "INSERT INTO illustration_prompt_tasks(id,project_id,request_id,input_hash,status,payload_json,draft_id,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,NULL,?7,?7)",
            params![task.id.to_string(),project_id.to_string(),request_id,input_hash,task.status,encode(&task)?,timestamp],
        )?;
        transaction.commit()?;
        Ok(task)
    }

    pub fn get_illustration_prompt_task(
        &self,
        task_id: EntityId,
    ) -> Result<IllustrationPromptTask, StorageError> {
        let connection = self.read_lock()?;
        read_task(&connection, task_id)
    }

    pub fn illustration_prompt_task_for_request(
        &self,
        project_id: EntityId,
        request_id: &str,
    ) -> Result<Option<IllustrationPromptTask>, StorageError> {
        let connection = self.read_lock()?;
        let payload:Option<String>=connection.query_row(
            "SELECT payload_json FROM illustration_prompt_tasks WHERE project_id=?1 AND request_id=?2",
            params![project_id.to_string(),request_id],|row|row.get(0),
        ).optional()?;
        payload.map(|value| decode(&value)).transpose()
    }

    pub fn list_illustration_prompt_tasks(
        &self,
        project_id: EntityId,
    ) -> Result<Vec<IllustrationPromptTask>, StorageError> {
        self.get_project(project_id)?;
        let connection = self.read_lock()?;
        let mut statement=connection.prepare("SELECT payload_json FROM illustration_prompt_tasks WHERE project_id=?1 ORDER BY created_at DESC,id DESC")?;
        let rows = statement.query_map([project_id.to_string()], |row| row.get::<_, String>(0))?;
        rows.map(|row| decode(&row?)).collect()
    }

    /// Freeze the actual summary-model binding before dispatch. Repeated calls
    /// may only make provider_request_sent true; they cannot replace provenance.
    pub fn freeze_illustration_prompt_task(
        &self,
        task_id: EntityId,
        context: &IllustrationPromptContext,
        provider_request_sent: bool,
    ) -> Result<IllustrationPromptTask, StorageError> {
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut task = read_task(&transaction, task_id)?;
        if !active(&task) {
            return Err(invalid("prompt task is already terminal"));
        }
        if context.project_id != task.project_id
            || context.purpose != task.input.purpose
            || context.mode != task.input.mode
            || context.style_id != task.input.style_id
        {
            return Err(invalid("prompt context does not belong to this task"));
        }
        if let Some(previous) = &task.context {
            if encode(previous)? != encode(context)? {
                return Err(invalid("prompt context is already frozen"));
            }
        }
        task.context = Some(context.clone());
        task.provider_request_sent |= provider_request_sent;
        task.status = "running".to_owned();
        task.updated_at = now();
        write_task(&transaction, &task)?;
        transaction.commit()?;
        Ok(task)
    }

    /// Complete an attempt after its immutable draft has been published. Recovery
    /// reconciles a crash between draft publication and this pointer update.
    pub fn finish_illustration_prompt_task(
        &self,
        task_id: EntityId,
        status: &str,
        draft_id: Option<EntityId>,
        error_code: Option<&str>,
        error_message: Option<&str>,
    ) -> Result<IllustrationPromptTask, StorageError> {
        if !matches!(status, "succeeded" | "failed" | "cancelled" | "interrupted") {
            return Err(invalid("invalid terminal prompt task status"));
        }
        if (status == "succeeded") != draft_id.is_some() {
            return Err(invalid("only successful prompt tasks must link a draft"));
        }
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut task = read_task(&transaction, task_id)?;
        if !active(&task) {
            return if task.status == status && task.draft_id == draft_id {
                Ok(task)
            } else {
                Err(invalid("terminal prompt task cannot be replaced"))
            };
        }
        if let Some(draft_id) = draft_id {
            let payload: Option<String> = transaction
                .query_row(
                    "SELECT payload_json FROM image_prompt_drafts WHERE id=?1",
                    [draft_id.to_string()],
                    |row| row.get(0),
                )
                .optional()?;
            let draft: ImagePromptDraft =
                decode(&payload.ok_or_else(|| invalid("successful prompt draft is missing"))?)?;
            if !compatible_draft(&task, &draft) {
                return Err(invalid("prompt draft does not match the frozen task"));
            }
        }
        task.status = status.to_owned();
        task.draft_id = draft_id;
        task.error_code = error_code.map(|value| value.chars().take(100).collect());
        // Callers pass safe, public error messages; never raw upstream bodies.
        task.error_message = error_message.map(|value| value.chars().take(2000).collect());
        task.updated_at = now();
        write_task(&transaction, &task)?;
        transaction.commit()?;
        Ok(task)
    }

    /// Terminal recovery is local. Neither queued nor running tasks are resent.
    pub fn recover_illustration_prompt_tasks(&self) -> Result<usize, StorageError> {
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut statement=transaction.prepare("SELECT payload_json FROM illustration_prompt_tasks WHERE status IN ('queued','running')")?;
        let pending = statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(statement);
        for payload in &pending {
            let mut task: IllustrationPromptTask = decode(payload)?;
            let published:Option<String>=transaction.query_row(
                "SELECT payload_json FROM image_prompt_drafts WHERE project_id=?1 AND draft_key=?2 ORDER BY revision DESC LIMIT 1",
                params![task.project_id.to_string(),task.request_id],|row|row.get(0),
            ).optional()?;
            let draft = published
                .map(|value| decode::<ImagePromptDraft>(&value))
                .transpose()?;
            if let Some(draft) = draft.filter(|draft| compatible_draft(&task, draft)) {
                task.status = "succeeded".to_owned();
                task.draft_id = Some(draft.id);
                task.error_code = None;
                task.error_message = None;
            } else {
                task.status = "interrupted".to_owned();
                task.error_code = Some("host_restarted".to_owned());
                task.error_message =
                    Some("提示词生成被应用重启中断；没有自动重新请求模型".to_owned());
            }
            task.updated_at = now();
            write_task(&transaction, &task)?;
        }
        transaction.commit()?;
        Ok(pending.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (tempfile::TempDir, Storage, IllustrationInput) {
        let directory = tempfile::TempDir::new().unwrap();
        let storage = Storage::open_in_memory(directory.path().join("blobs")).unwrap();
        let project = storage.create_project("prompt task fixture").unwrap();
        let input = IllustrationInput {
            project_id: project.id,
            purpose: "cover".into(),
            mode: "text_to_image".into(),
            target_id: None,
            style_id: Some("photorealistic".into()),
            user_instructions: "A traveler studies a map".into(),
            reference_asset_ids: vec![],
            participant_character_ids: vec![],
            unknown_style_confirmed: false,
            requested_size: "1536x1024".into(),
            resolution: None,
            context_revision: None,
        };
        (directory, storage, input)
    }

    fn context(input: &IllustrationInput) -> IllustrationPromptContext {
        IllustrationPromptContext {
            project_id: input.project_id,
            purpose: input.purpose.clone(),
            mode: input.mode.clone(),
            style_id: input.style_id.clone(),
            model_scope: "global_summary".into(),
            model_id: Some(EntityId::new_v4()),
            model_revision: Some(1),
            settings_revision: 1,
            source_id: EntityId::new_v4(),
            source_revision: 1,
            split_revision: 0,
            material: "A traveler".into(),
            source_references: vec![],
            references: vec![],
            available_chapters: 0,
            included_chapters: 0,
            context_hash: "frozen-context".into(),
            template_version: "illustration-draft-v1".into(),
            prompt_template: None,
            material_budget: None,
            material_coverage: None,
        }
    }

    fn draft(task: &IllustrationPromptTask) -> ImagePromptDraft {
        ImagePromptDraft {
            id: EntityId::new_v4(),
            project_id: task.project_id,
            target_id: task.input.target_id.clone(),
            draft_key: task.request_id.clone(),
            revision: 1,
            purpose: task.input.purpose.clone(),
            mode: task.input.mode.clone(),
            style_id: task.input.style_id.clone(),
            generated_prompt: "Draft output".into(),
            effective_prompt: "Draft output".into(),
            effective_prompt_hash: "draft-output-hash".into(),
            context: task.context.clone().unwrap(),
            created_at: now(),
        }
    }

    #[test]
    fn prompt_task_idempotency_and_frozen_context_prevent_duplicate_dispatch() {
        let (_directory, storage, input) = fixture();
        let task = storage
            .begin_illustration_prompt_task(input.project_id, "request-1", "hash", &input)
            .unwrap();
        let same = storage
            .begin_illustration_prompt_task(input.project_id, "request-1", "hash", &input)
            .unwrap();
        assert_eq!(task.id, same.id);
        let mut different = input.clone();
        different.user_instructions.push('!');
        assert!(
            storage
                .begin_illustration_prompt_task(input.project_id, "request-1", "hash", &different)
                .is_err()
        );
        assert!(
            storage
                .begin_illustration_prompt_task(input.project_id, "request-1", "new-hash", &input)
                .is_err()
        );
        let context = context(&input);
        let task = storage
            .freeze_illustration_prompt_task(task.id, &context, false)
            .unwrap();
        assert_eq!(task.status, "running");
        assert!(!task.provider_request_sent);
        let task = storage
            .freeze_illustration_prompt_task(task.id, &context, true)
            .unwrap();
        assert!(task.provider_request_sent);
        let mut changed = context.clone();
        changed.material.push('!');
        assert!(
            storage
                .freeze_illustration_prompt_task(task.id, &changed, true)
                .is_err()
        );
        let cancelled = storage
            .finish_illustration_prompt_task(
                task.id,
                "cancelled",
                None,
                Some("user_cancelled"),
                Some("Cancelled by user"),
            )
            .unwrap();
        assert_eq!(cancelled.status, "cancelled");
        assert!(
            storage
                .freeze_illustration_prompt_task(task.id, &context, true)
                .is_err()
        );
        assert!(
            storage
                .finish_illustration_prompt_task(task.id, "failed", None, None, None)
                .is_err()
        );
        assert_eq!(
            storage
                .begin_illustration_prompt_task(input.project_id, "request-1", "hash", &input)
                .unwrap()
                .status,
            "cancelled"
        );
        assert_eq!(
            storage
                .list_illustration_prompt_tasks(input.project_id)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn restart_interrupts_pending_tasks_and_reconciles_already_published_drafts() {
        let (_directory, storage, input) = fixture();
        let queued = storage
            .begin_illustration_prompt_task(input.project_id, "queued", "queued-hash", &input)
            .unwrap();
        let running = storage
            .begin_illustration_prompt_task(input.project_id, "published", "published-hash", &input)
            .unwrap();
        let running = storage
            .freeze_illustration_prompt_task(running.id, &context(&input), true)
            .unwrap();
        let published = draft(&running);
        storage.append_image_prompt_draft(&published, 0).unwrap();
        assert_eq!(storage.recover_illustration_prompt_tasks().unwrap(), 2);
        let interrupted = storage.get_illustration_prompt_task(queued.id).unwrap();
        assert_eq!(interrupted.status, "interrupted");
        assert!(!interrupted.provider_request_sent);
        assert_eq!(interrupted.error_code.as_deref(), Some("host_restarted"));
        let recovered = storage.get_illustration_prompt_task(running.id).unwrap();
        assert_eq!(recovered.status, "succeeded");
        assert_eq!(recovered.draft_id, Some(published.id));
        assert_eq!(storage.recover_illustration_prompt_tasks().unwrap(), 0);
    }

    #[test]
    fn success_requires_a_matching_draft_and_keeps_payload_columns_consistent() {
        let (_directory, storage, input) = fixture();
        let task = storage
            .begin_illustration_prompt_task(input.project_id, "success", "hash", &input)
            .unwrap();
        let task = storage
            .freeze_illustration_prompt_task(task.id, &context(&input), true)
            .unwrap();
        assert!(
            storage
                .finish_illustration_prompt_task(task.id, "succeeded", None, None, None)
                .is_err()
        );
        let mut wrong = draft(&task);
        wrong.draft_key = "different-request".into();
        storage.append_image_prompt_draft(&wrong, 0).unwrap();
        assert!(
            storage
                .finish_illustration_prompt_task(task.id, "succeeded", Some(wrong.id), None, None)
                .is_err()
        );
        let published = draft(&task);
        storage.append_image_prompt_draft(&published, 0).unwrap();
        storage
            .finish_illustration_prompt_task(task.id, "succeeded", Some(published.id), None, None)
            .unwrap();
        let connection = storage.lock().unwrap();
        let consistent:bool=connection.query_row(
            "SELECT status=json_extract(payload_json,'$.status') AND draft_id=json_extract(payload_json,'$.draftId') AND input_hash=json_extract(payload_json,'$.inputHash') FROM illustration_prompt_tasks WHERE id=?1",
            [task.id.to_string()],|row|row.get(0),
        ).unwrap();
        assert!(consistent);
        connection
            .execute(
                "DELETE FROM image_prompt_drafts WHERE id=?1",
                [published.id.to_string()],
            )
            .unwrap();
        drop(connection);
        assert!(
            storage
                .get_illustration_prompt_task(task.id)
                .unwrap()
                .draft_id
                .is_none()
        );
    }
}
