use super::*;
use rusqlite::{Connection, TransactionBehavior};

pub(crate) fn ensure_schema(connection: &Connection) -> Result<(), StorageError> {
    connection.execute_batch(
        r#"
CREATE TABLE IF NOT EXISTS illustration_batch_characters (
 id TEXT PRIMARY KEY,
 batch_id TEXT NOT NULL REFERENCES illustration_batches(id) ON DELETE CASCADE,
 project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 character_id TEXT NOT NULL, variant_key TEXT NOT NULL,
 status TEXT NOT NULL, payload_json TEXT NOT NULL, updated_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS illustration_batch_characters_batch
 ON illustration_batch_characters(batch_id,updated_at,id);
CREATE UNIQUE INDEX IF NOT EXISTS illustration_batch_active_character
 ON illustration_batch_characters(project_id,character_id,variant_key)
 WHERE status IN ('queued','prompting','generating','unknown');
CREATE UNIQUE INDEX IF NOT EXISTS illustration_batch_request
 ON illustration_batches(project_id,json_extract(payload_json,'$.requestId'))
 WHERE json_extract(payload_json,'$.requestId') IS NOT NULL;
"#,
    )?;
    Ok(())
}

fn existing_style(
    connection: &Connection,
    project: EntityId,
    character: EntityId,
    style: &str,
) -> Result<Vec<ImageAsset>, StorageError> {
    let mut query = connection.prepare("SELECT payload_json FROM image_assets WHERE project_id=?1 AND purpose='character' AND target_id=?2 AND json_extract(payload_json,'$.originStyleGroup')=?3 ORDER BY created_at DESC,id")?;
    query
        .query_map(
            params![project.to_string(), character.to_string(), style],
            |row| row.get::<_, String>(0),
        )?
        .map(|row| decode(&row?))
        .collect()
}

impl Storage {
    pub fn existing_character_style(
        &self,
        project: EntityId,
        character: EntityId,
        style: &str,
    ) -> Result<Option<ImageAsset>, StorageError> {
        let connection = self.read_lock()?;
        let candidates = existing_style(&connection, project, character, style)?;
        Ok(candidates
            .into_iter()
            .find(|asset| self.blobs.read(&asset.blob_hash).is_ok()))
    }

    pub fn illustration_batch_for_request(
        &self,
        project: EntityId,
        request: &str,
    ) -> Result<Option<IllustrationBatch>, StorageError> {
        let connection = self.read_lock()?;
        let id: Option<String> = connection.query_row("SELECT id FROM illustration_batches WHERE project_id=?1 AND json_extract(payload_json,'$.requestId')=?2", params![project.to_string(),request], |row| row.get(0)).optional()?;
        drop(connection);
        id.map(|id| self.get_illustration_batch(parse_id(&id)?))
            .transpose()
    }

    /// Validate and acquire every role/style atomically. All-skipped requests do not create a batch.
    pub fn create_character_illustration_batch(
        &self,
        proposed: &IllustrationBatch,
    ) -> Result<Option<IllustrationBatch>, StorageError> {
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        reconcile_reviewed_batch_scenes(&transaction, Some(proposed.project_id))?;
        if let Some(request) = proposed.request_id.as_deref() {
            let previous: Option<String> = transaction.query_row("SELECT payload_json FROM illustration_batches WHERE project_id=?1 AND json_extract(payload_json,'$.requestId')=?2",params![proposed.project_id.to_string(),request], |row| row.get(0)).optional()?;
            if let Some(payload) = previous {
                let previous: IllustrationBatch = decode(&payload)?;
                if previous.request_hash != proposed.request_hash {
                    return Err(invalid(
                        "ILLUSTRATION_CONFLICT: 同一请求标识不能用于不同的批次配置",
                    ));
                }
                drop(transaction);
                drop(connection);
                return self.get_illustration_batch(previous.id).map(Some);
            }
        }
        let mut batch = proposed.clone();
        for item in &mut batch.character_items {
            let current: Option<(String,i64)> = transaction.query_row("SELECT name,revision FROM illustration_characters WHERE id=?1 AND project_id=?2",params![item.character_id.to_string(),batch.project_id.to_string()], |row| Ok((row.get(0)?,row.get(1)?))).optional()?;
            if current.as_ref().map(|(_, revision)| *revision) != Some(item.character_revision) {
                return Err(invalid(
                    "ILLUSTRATION_CONFLICT: 角色资料已变化，请刷新后重新选择",
                ));
            }
            if batch.config.skip_existing_portraits
                && let Some(style) = item.style_id.as_deref()
            {
                let matched =
                    existing_style(&transaction, batch.project_id, item.character_id, style)?
                        .into_iter()
                        .find(|asset| self.blobs.read(&asset.blob_hash).is_ok());
                item.matched_asset_id = matched.map(|asset| asset.id);
                item.status = if item.matched_asset_id.is_some() {
                    "skipped"
                } else {
                    "queued"
                }
                .into();
                item.error = item
                    .matched_asset_id
                    .map(|_| "已有对应风格的角色立绘".into());
            }
        }
        batch.skipped = batch
            .character_items
            .iter()
            .filter(|item| item.status == "skipped")
            .count();
        if batch.skipped == batch.character_items.len() {
            return Ok(None);
        }
        transaction.execute("INSERT INTO illustration_batches(id,project_id,status,payload_json,updated_at) VALUES(?1,?2,?3,?4,?5)",params![batch.id.to_string(),batch.project_id.to_string(),batch.status,encode(&batch)?,batch.updated_at])?;
        for item in &batch.character_items {
            transaction.execute("INSERT INTO illustration_batch_characters(id,batch_id,project_id,character_id,variant_key,status,payload_json,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",params![item.id.to_string(),item.batch_id.to_string(),item.project_id.to_string(),item.character_id.to_string(),item.style_id.as_deref().unwrap_or("reference"),item.status,encode(item)?,item.updated_at])?;
        }
        transaction.commit()?;
        Ok(Some(batch))
    }

    pub fn list_illustration_batch_characters(
        &self,
        batch: EntityId,
    ) -> Result<Vec<IllustrationBatchCharacter>, StorageError> {
        self.illustration_payloads("SELECT payload_json FROM illustration_batch_characters WHERE batch_id=?1 ORDER BY CAST(json_extract(payload_json,'$.ordinal') AS INTEGER),id",batch)
    }

    pub fn active_character_batch_items(
        &self,
        project: EntityId,
    ) -> Result<Vec<IllustrationBatchCharacter>, StorageError> {
        self.illustration_payloads("SELECT payload_json FROM illustration_batch_characters WHERE project_id=?1 AND status IN ('queued','prompting','generating','unknown') ORDER BY updated_at,id",project)
    }

    pub fn update_illustration_batch_character(
        &self,
        item: &IllustrationBatchCharacter,
    ) -> Result<IllustrationBatchCharacter, StorageError> {
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous: String = transaction.query_row("SELECT payload_json FROM illustration_batch_characters WHERE id=?1 AND batch_id=?2 AND project_id=?3",params![item.id.to_string(),item.batch_id.to_string(),item.project_id.to_string()], |row| row.get(0))?;
        let previous: IllustrationBatchCharacter = decode(&previous)?;
        // A cancelled, reviewed or already-published item cannot be resurrected by a stale worker.
        if matches!(
            previous.status.as_str(),
            "cancelled" | "skipped" | "succeeded"
        ) {
            return Ok(previous);
        }
        transaction.execute("UPDATE illustration_batch_characters SET status=?1,payload_json=?2,updated_at=?3 WHERE id=?4",params![item.status,encode(item)?,item.updated_at,item.id.to_string()])?;
        reconcile_reviewed_batch_scenes(&transaction, Some(item.project_id))?;
        let payload: String = transaction.query_row(
            "SELECT payload_json FROM illustration_batch_characters WHERE id=?1",
            [item.id.to_string()],
            |row| row.get(0),
        )?;
        transaction.commit()?;
        decode(&payload)
    }
}
