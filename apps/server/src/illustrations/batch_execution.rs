use super::*;
use std::ops::DerefMut;

/// Shared prompt/image stages, with target-specific input and durable receipts.
pub(super) trait BatchWorkItem:
    DerefMut<Target = IllustrationBatchProgress> + Clone + Send + Sync
{
    fn save(&self, store: &Storage) -> Result<Self, String>;
    fn input(&self, batch: &IllustrationBatch, context_hash: Option<String>) -> IllustrationInput;
    fn ready(&mut self, _batch: &IllustrationBatch, _store: &Storage) -> Result<bool, String> {
        Ok(true)
    }
}

impl BatchWorkItem for IllustrationBatchScene {
    fn save(&self, store: &Storage) -> Result<Self, String> {
        store
            .update_illustration_batch_scene(self)
            .map_err(|error| error.to_string())
    }
    fn input(&self, batch: &IllustrationBatch, context_hash: Option<String>) -> IllustrationInput {
        IllustrationInput {
            project_id: batch.project_id,
            purpose: "scene".into(),
            target_id: Some(self.scene_id.clone()),
            mode: batch.config.mode.clone(),
            style_id: batch.config.style_id.clone(),
            user_instructions: String::new(),
            reference_asset_ids: self.reference_asset_ids.clone(),
            participant_character_ids: self.participant_character_ids.clone(),
            unknown_style_confirmed: batch.config.mode == "image_to_image",
            requested_size: batch.config.requested_size.clone(),
            resolution: batch.config.resolution.clone(),
            context_revision: context_hash,
        }
    }
}

impl BatchWorkItem for IllustrationBatchCharacter {
    fn save(&self, store: &Storage) -> Result<Self, String> {
        store
            .update_illustration_batch_character(self)
            .map_err(|error| error.to_string())
    }
    fn input(&self, batch: &IllustrationBatch, context_hash: Option<String>) -> IllustrationInput {
        IllustrationInput {
            project_id: batch.project_id,
            purpose: "character".into(),
            target_id: Some(self.character_id.to_string()),
            mode: batch.config.mode.clone(),
            style_id: self.style_id.clone(),
            user_instructions: String::new(),
            reference_asset_ids: self.reference_asset_ids.clone(),
            participant_character_ids: Vec::new(),
            unknown_style_confirmed: batch.config.mode == "image_to_image",
            requested_size: batch.config.requested_size.clone(),
            resolution: batch.config.resolution.clone(),
            context_revision: context_hash,
        }
    }
    fn ready(&mut self, batch: &IllustrationBatch, store: &Storage) -> Result<bool, String> {
        let character = store
            .list_illustration_characters(batch.project_id)
            .map_err(|error| error.to_string())?
            .into_iter()
            .find(|character| character.id == self.character_id)
            .ok_or("角色已删除或合并，请刷新后重新选择")?;
        if character.revision != self.character_revision {
            return Err("角色资料已变化，请刷新后重新生成".into());
        }
        for id in &self.reference_asset_ids {
            let asset = store
                .get_image_asset(batch.project_id, *id)
                .map_err(|_| "参考立绘已删除".to_owned())?;
            if asset.purpose != "character"
                || asset.target_id.as_deref() != Some(self.character_id.to_string().as_str())
                || store.read_blob(&asset.blob_hash).is_err()
            {
                return Err("参考立绘已失效或不属于当前角色".into());
            }
        }
        if batch.config.skip_existing_portraits
            && let Some(style) = self.style_id.as_deref()
            && let Some(asset) = store
                .existing_character_style(batch.project_id, self.character_id, style)
                .map_err(|error| error.to_string())?
        {
            self.matched_asset_id = Some(asset.id);
            batch_scene_update(
                store,
                self,
                "skipped",
                Some("已有对应风格的角色立绘".into()),
            )?;
            return Ok(false);
        }
        Ok(true)
    }
}

pub(super) enum BatchTask {
    Scene(IllustrationBatchScene),
    Character(IllustrationBatchCharacter),
}

impl BatchTask {
    pub fn runnable(&self) -> bool {
        let status = match self {
            Self::Scene(item) => &item.status,
            Self::Character(item) => &item.status,
        };
        matches!(
            status.as_str(),
            "queued" | "prompting" | "generating" | "placing"
        )
    }
    pub async fn run(mut self, state: &AppState, token: &CancellationToken) -> Result<(), String> {
        let result = match &self {
            Self::Scene(item) => run_batch_scene(state, item, token).await,
            Self::Character(item) => character_batches::run_item(state, item, token).await,
        };
        if let Err(message) = &result {
            let store = batch_storage(state)?;
            match &mut self {
                Self::Scene(item) => {
                    batch_scene_update(&store, item, "failed", Some(message.clone()))?;
                }
                Self::Character(item) => {
                    // Reload so a late failure cannot erase the recorded image attempt.
                    let batch = store
                        .get_illustration_batch(item.batch_id)
                        .map_err(|error| error.to_string())?;
                    if let Some(current) = batch
                        .character_items
                        .into_iter()
                        .find(|current| current.id == item.id)
                    {
                        *item = current;
                    }
                    if !matches!(
                        item.status.as_str(),
                        "succeeded" | "skipped" | "cancelled" | "unknown"
                    ) {
                        batch_scene_update(&store, item, "failed", Some(message.clone()))?;
                    }
                }
            }
        }
        result
    }
}
