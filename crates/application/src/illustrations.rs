//! Project illustrations. Provider calls stay in the host; this service freezes
//! their inputs, validates references, and owns durable publication.
use crate::{SceneReviewQuery, SceneReviewService, sha256_hex};
use renovel_domain::{
    ChapterSummary, EntityId, Model, PatchSet, Source, SummaryRevision, normalize_character_name,
    parse_character_identity, split_character_summary,
};
pub use renovel_domain::{
    CharacterMergeRequest, CharacterPage, CharacterUpdate, GeneratedImage, IllustratedBlock,
    IllustratedChapter, IllustrationCharacter, IllustrationInput, IllustrationPlacement,
    IllustrationPromptContext, IllustrationPromptTemplateSnapshot, IllustrationScene,
    IllustrationSceneDraft, IllustrationSourceBinding, ImageAsset, ImageAssetFilter,
    ImageAssetRequest, ImageGenerationJob, ImageHistoryDeleteRequest, ImageHistoryDeleteResult,
    ImageHistoryDeleteSelection, ImageHistoryDeleteSkipped, ImageJobRequest, ImagePromptDraft,
    ImageReferenceBinding, PlacementRequest, PromptCharacterCoverage, PromptContextRequest,
    PromptDraftRequest, PromptMaterialCoverage, PromptSourceReference, SceneDraftRequest,
};
use renovel_storage::{CharacterObservation, SplitChapterIndex, Storage, StorageError};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use thiserror::Error;

mod prompt_material;

const STYLES: &[&str] = &[
    "photorealistic",
    "japanese_game_cg",
    "japanese_anime",
    "korean_manhwa",
];
const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
const PROMPT_CONTEXT_VERSION: &str = "illustration-context-v4";

struct TrustedImageModel<'a> {
    remote_model_id: &'a str,
    config_hash: &'a str,
    revision: i64,
    frozen_record: Option<&'a renovel_storage::ModelRecord>,
}

#[derive(Debug, Error)]
pub enum IllustrationError {
    #[error("{0}")]
    InvalidRequest(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    NotFound(String),
    #[error("illustration storage failed: {0}")]
    Storage(StorageError),
}
impl IllustrationError {
    pub fn status_code(&self) -> u16 {
        match self {
            Self::InvalidRequest(_) => 400,
            Self::Conflict(_) => 409,
            Self::NotFound(_) => 404,
            Self::Storage(_) => 500,
        }
    }
}
impl From<StorageError> for IllustrationError {
    fn from(error: StorageError) -> Self {
        match &error {
            StorageError::NotFound { .. } => Self::NotFound(error.to_string()),
            StorageError::CasConflict { .. } => Self::Conflict(error.to_string()),
            StorageError::InvalidPipelineConfig(message)
                if message.starts_with("ILLUSTRATION_") =>
            {
                Self::Conflict(message.clone())
            }
            StorageError::InvalidPipelineConfig(message) => Self::InvalidRequest(message.clone()),
            _ => Self::Storage(error),
        }
    }
}
fn invalid(message: impl Into<String>) -> IllustrationError {
    IllustrationError::InvalidRequest(message.into())
}

fn collect_scene_category_names(value: &Value, names: &mut BTreeMap<String, String>) {
    match value {
        Value::Object(object) => {
            if let Some(categories) = object.get("categories").and_then(Value::as_array) {
                for category in categories {
                    let Some(category) = category.as_object() else {
                        continue;
                    };
                    let id = category
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .trim();
                    let name = category
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .trim();
                    if !id.is_empty() && !name.is_empty() {
                        names
                            .entry(id.to_owned())
                            .or_insert_with(|| name.to_owned());
                    }
                }
            }
            for child in object.values() {
                collect_scene_category_names(child, names);
            }
        }
        Value::Array(items) => {
            for child in items {
                collect_scene_category_names(child, names);
            }
        }
        Value::String(text) => {
            let Ok(parsed) = serde_json::from_str::<Value>(text) else {
                return;
            };
            collect_scene_category_names(&parsed, names);
        }
        _ => {}
    }
}

fn conflict(message: impl Into<String>) -> IllustrationError {
    IllustrationError::Conflict(message.into())
}
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
fn hash_json(value: &impl serde::Serialize) -> Result<String, IllustrationError> {
    serde_json::to_vec(value)
        .map(|bytes| sha256_hex(&bytes))
        .map_err(|e| invalid(e.to_string()))
}
fn image_job_request_hash(request: &ImageJobRequest) -> Result<String, IllustrationError> {
    if request.request_id.trim().is_empty() || request.effective_prompt.trim().is_empty() {
        return Err(invalid("requestId and effectivePrompt are required"));
    }
    let mut intent = request.input.clone();
    intent.context_revision = None;
    hash_json(
        &json!({"input":intent,"modelId":request.model_id,"promptDraftId":request.prompt_draft_id,"effectivePrompt":request.effective_prompt}),
    )
}
fn clip(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}
fn validate_cover_crop(crop: Value) -> Result<Value, IllustrationError> {
    let component = |name: &str| {
        crop.get(name)
            .and_then(Value::as_f64)
            .ok_or_else(|| invalid(format!("Crop {name} is required")))
    };
    let x = component("x")?;
    let y = component("y")?;
    let scale = component("scale")?;
    if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) || !(1.0..=3.0).contains(&scale) {
        return Err(invalid("Crop position must be 0–1 and scale 1–3"));
    }
    Ok(json!({"x":x,"y":y,"scale":scale}))
}
fn context_revision(
    input: &IllustrationInput,
    context: &IllustrationPromptContext,
) -> Result<String, IllustrationError> {
    let mut value = json!({"contextVersion":PROMPT_CONTEXT_VERSION,"projectId":input.project_id,"purpose":input.purpose,"targetId":input.target_id,"mode":input.mode,"styleId":input.style_id,"size":input.requested_size,"participants":input.participant_character_ids,"userInstructions":input.user_instructions,"sourceId":context.source_id,"sourceRevision":context.source_revision,"splitRevision":context.split_revision,"material":context.material,"sources":context.source_references,"references":context.references});
    // Omit absent tiers to retain hashes of existing prompt and job receipts.
    if let Some(resolution) = &input.resolution {
        value["resolution"] = json!(resolution);
    }
    hash_json(&value)
}
fn require_current_prompt_template(
    context: &IllustrationPromptContext,
) -> Result<(), IllustrationError> {
    if matches!(
        context.template_version.as_str(),
        "illustration-draft-v1"
            | "illustration-prompt-v1"
            | "illustration-draft-v2"
            | "illustration-prompt-v2"
            | "illustration-draft-v3"
            | "illustration-prompt-v3"
    ) {
        return Err(conflict(
            "旧版提示词草稿与当前含尺寸和比例的模板不兼容，请重新起草；原草稿仍保留在历史中。",
        ));
    }
    Ok(())
}

/// Find names and aliases in a source fragment. Longest overlapping identity
/// wins (e.g. Anna must not match Ann), and Latin names require word
/// boundaries. The returned order follows the first occurrence in the text.
fn character_mentions(text: &str, characters: &[IllustrationCharacter]) -> Vec<EntityId> {
    let text = text.to_ascii_lowercase();
    let mut matches = Vec::new();
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    for character in characters {
        for name in std::iter::once(&character.name).chain(character.aliases.iter()) {
            let name = name.trim().to_ascii_lowercase();
            if name.is_empty() {
                continue;
            }
            for (start, _) in text.match_indices(&name) {
                let end = start + name.len();
                let left = name.chars().next().is_some_and(word)
                    && text[..start].chars().next_back().is_some_and(word);
                let right = name.chars().next_back().is_some_and(word)
                    && text[end..].chars().next().is_some_and(word);
                if !left && !right {
                    matches.push((start, end, character.id));
                }
            }
        }
    }
    matches.sort_by_key(|(start, end, id)| (*start, std::cmp::Reverse(*end), *id));
    let mut result = Vec::new();
    let mut last_end = 0;
    for (start, end, id) in matches {
        if start < last_end {
            continue;
        }
        last_end = end;
        if !result.contains(&id) {
            result.push(id);
        }
    }
    result
}

/// Resolve the participants for one scene without falling back to a chapter
/// roster. The located source range is the primary signal. Scene evidence is
/// an additional, bounded semantic signal: a name from evidence is accepted
/// only when the same name/alias is present somewhere in this chapter's
/// immutable source. This covers evidence that refers to a participant whose
/// introduction sits just outside a narrow model-selected range while still
/// rejecting project-wide characters and unsupported model names.
fn scene_character_candidates(
    source_window: &str,
    evidence: &str,
    chapter_character_ids: &[EntityId],
    characters: &[IllustrationCharacter],
) -> Vec<EntityId> {
    let mut result = character_mentions(source_window, characters);
    for id in character_mentions(evidence, characters) {
        if chapter_character_ids.contains(&id) && !result.contains(&id) {
            result.push(id);
        }
    }
    result
}

#[derive(Clone)]
pub struct IllustrationService {
    storage: Arc<Storage>,
}
struct CurrentSummary {
    chapter: SplitChapterIndex,
    revision: SummaryRevision,
    summary: ChapterSummary,
}
struct ChapterOutput {
    source: Source,
    original: String,
    text: String,
    rewrite_id: Option<EntityId>,
    patches: Vec<renovel_domain::RewritePatch>,
}

impl IllustrationService {
    pub fn new(storage: Arc<Storage>) -> Self {
        Self { storage }
    }
    pub fn storage(&self) -> &Arc<Storage> {
        &self.storage
    }
    pub fn character_redirects(
        &self,
        project_id: EntityId,
    ) -> Result<std::collections::HashMap<EntityId, EntityId>, IllustrationError> {
        Ok(self.storage.illustration_character_redirects(project_id)?)
    }
    pub fn canonical_character_id(
        &self,
        project_id: EntityId,
        id: EntityId,
    ) -> Result<EntityId, IllustrationError> {
        Ok(self
            .storage
            .canonical_illustration_character_id(project_id, id)?)
    }
    fn canonical_input(
        &self,
        mut input: IllustrationInput,
    ) -> Result<IllustrationInput, IllustrationError> {
        if input.purpose == "character" {
            let id = input
                .target_id
                .as_deref()
                .ok_or_else(|| invalid("Character target is required"))?
                .parse()
                .map_err(|_| invalid("Invalid character ID"))?;
            input.target_id = Some(
                self.canonical_character_id(input.project_id, id)?
                    .to_string(),
            );
        }
        input.participant_character_ids = input
            .participant_character_ids
            .iter()
            .map(|id| self.canonical_character_id(input.project_id, *id))
            .collect::<Result<Vec<_>, _>>()?;
        let mut seen = HashSet::new();
        if input
            .participant_character_ids
            .iter()
            .any(|id| !seen.insert(*id))
        {
            return Err(conflict(
                "Some selected identities now refer to the same character; select that character and one portrait once",
            ));
        }
        Ok(input)
    }
    pub fn recover_jobs(&self) -> Result<usize, IllustrationError> {
        Ok(self.storage.recover_image_jobs()?)
    }

    fn current_summaries(
        &self,
        project_id: EntityId,
    ) -> Result<(Source, Vec<CurrentSummary>), IllustrationError> {
        let source = self.storage.get_source_for_project(project_id)?;
        if source.current_split_revision == 0 {
            return Ok((source, Vec::new()));
        }
        let split = self
            .storage
            .get_split_revision(source.id, source.current_split_revision)?;
        let chapters = self.storage.split_chapter_index(&split.node_blob_hash)?;
        let book_hash = self
            .storage
            .get_source_revision(source.id, source.current_revision)?
            .working_blob_hash;
        let mut selected: BTreeMap<usize, CurrentSummary> = BTreeMap::new();
        for run in self.storage.list_summary_runs(project_id)? {
            if run.source_id != source.id
                || run.source_revision != source.current_revision
                || run.split_revision != source.current_split_revision
                || run.source_hash != book_hash
            {
                continue;
            }
            for task in self.storage.list_summary_chapters(run.id)? {
                let Some(chapter) = chapters
                    .iter()
                    .find(|c| c.id == task.chapter_id && c.source_hash == task.source_hash)
                else {
                    continue;
                };
                let Some(revision) = self.storage.current_summary_revision(task.id)? else {
                    continue;
                };
                if revision.source_hash != chapter.source_hash
                    || !matches!(
                        revision.summary_status.as_str(),
                        "succeeded" | "succeeded_with_review" | "completed"
                    )
                {
                    continue;
                }
                let Some(summary) = revision
                    .summary_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<ChapterSummary>(s).ok())
                else {
                    continue;
                };
                if selected.get(&chapter.order).is_some_and(|previous| {
                    (previous.revision.created_at, previous.revision.id)
                        >= (revision.created_at, revision.id)
                }) {
                    continue;
                }
                selected.insert(
                    chapter.order,
                    CurrentSummary {
                        chapter: chapter.clone(),
                        revision,
                        summary,
                    },
                );
            }
        }
        Ok((source, selected.into_values().collect()))
    }

    pub fn refresh_characters(
        &self,
        project_id: EntityId,
    ) -> Result<CharacterPage, IllustrationError> {
        let signature = self
            .storage
            .illustration_character_source_signature(project_id)?;
        if self
            .storage
            .illustration_character_index_signature(project_id)?
            .as_deref()
            == Some(&signature)
        {
            return self.list_characters(project_id, 1);
        }
        let (_, summaries) = self.current_summaries(project_id)?;
        let mut observations = Vec::new();
        for row in &summaries {
            for raw in &row.summary.characters {
                let (name, description) = split_character_summary(raw);
                if name.trim().is_empty() {
                    continue;
                }
                observations.push(CharacterObservation {
                    name: name.trim().to_owned(),
                    description: description.trim().to_owned(),
                    chapter_id: row.chapter.id.clone(),
                    chapter_order: row.chapter.order as i64,
                    summary_revision_id: row.revision.id,
                });
            }
        }
        self.storage.refresh_illustration_character_index(
            project_id,
            &observations,
            summaries.len(),
            Some(&signature),
        )?;
        self.list_characters(project_id, 1)
    }
    pub fn character_index(
        &self,
        project_id: EntityId,
    ) -> Result<Vec<IllustrationCharacter>, IllustrationError> {
        Ok(self.storage.list_illustration_characters(project_id)?)
    }
    pub fn set_primary_portrait(
        &self,
        project_id: EntityId,
        character_id: EntityId,
        asset_id: Option<EntityId>,
    ) -> Result<IllustrationCharacter, IllustrationError> {
        let character_id = self.canonical_character_id(project_id, character_id)?;
        self.storage
            .set_character_primary_portrait(project_id, character_id, asset_id)?;
        self.character_index(project_id)?
            .into_iter()
            .find(|item| item.id == character_id)
            .ok_or_else(|| IllustrationError::NotFound("Character not found".into()))
    }
    pub fn list_characters(
        &self,
        project_id: EntityId,
        page: usize,
    ) -> Result<CharacterPage, IllustrationError> {
        self.storage.get_project(project_id)?;
        let all = self.storage.list_illustration_characters(project_id)?;
        let total = all.len();
        let summarized_chapters = all.first().map_or(0, |c| c.summarized_chapters);
        let total_pages = total.div_ceil(5).max(1);
        let page = page.max(1).min(total_pages);
        Ok(CharacterPage {
            items: all.into_iter().skip((page - 1) * 5).take(5).collect(),
            page,
            page_size: 5,
            total,
            total_pages,
            summarized_chapters,
        })
    }
    pub fn update_character(
        &self,
        project_id: EntityId,
        id: EntityId,
        request: CharacterUpdate,
    ) -> Result<IllustrationCharacter, IllustrationError> {
        let id = self.canonical_character_id(project_id, id)?;
        if request.name.trim().is_empty() || request.name.chars().count() > 160 {
            return Err(invalid("Character name must contain 1–160 characters"));
        }
        let all = self.character_index(project_id)?;
        let requested = std::iter::once(request.name.as_str())
            .chain(request.aliases.iter().map(String::as_str))
            .map(normalize_character_name)
            .collect::<HashSet<_>>();
        if all
            .iter()
            .filter(|c| c.id != id && !request.merge_character_ids.contains(&c.id))
            .any(|c| {
                std::iter::once(c.name.as_str())
                    .chain(c.aliases.iter().map(String::as_str))
                    .any(|s| requested.contains(&normalize_character_name(s)))
            })
        {
            return Err(conflict(
                "This name or alias belongs to another character; explicitly merge the identities",
            ));
        }
        for merge in &request.merge_character_ids {
            if *merge == id || !all.iter().any(|c| c.id == *merge) {
                return Err(invalid(
                    "Merge character must belong to this project and differ from the target",
                ));
            }
        }
        self.storage
            .update_illustration_character(project_id, id, &request)?;
        self.character_index(project_id)?
            .into_iter()
            .find(|c| c.id == id)
            .ok_or_else(|| IllustrationError::NotFound("Character not found".into()))
    }

    pub fn merge_character(
        &self,
        project_id: EntityId,
        source_id: EntityId,
        request: CharacterMergeRequest,
    ) -> Result<IllustrationCharacter, IllustrationError> {
        if source_id == request.target_character_id {
            return Err(invalid("不能将角色合并到自身。"));
        }
        if request.expected_source_revision < 1 || request.expected_target_revision < 1 {
            return Err(invalid("角色资料版本无效，请刷新后重试。"));
        }
        self.storage.merge_illustration_character_into(
            project_id,
            source_id,
            request.target_character_id,
            request.expected_source_revision,
            request.expected_target_revision,
        )?;
        let target_id = self.canonical_character_id(project_id, request.target_character_id)?;
        self.character_index(project_id)?
            .into_iter()
            .find(|character| character.id == target_id)
            .ok_or_else(|| IllustrationError::NotFound("合并后的角色不存在，请刷新资料。".into()))
    }

    /// Read the human-readable names from the project-local identification
    /// template. The scene candidate contract intentionally stores only the
    /// stable category id, so this lookup belongs at the application boundary
    /// where display metadata is assembled. Older projects may not have a
    /// settings row or a template document; those scenes keep `None` and the
    /// UI can still render the source-bound evidence.
    fn scene_category_names(&self, project_id: EntityId) -> BTreeMap<String, String> {
        let Ok(settings) = self.storage.get_project_settings(project_id) else {
            return BTreeMap::new();
        };
        let mut names = BTreeMap::new();
        for raw in [
            settings.strategy_json.as_str(),
            settings.config_json.as_str(),
            settings.base_json.as_str(),
        ] {
            let Ok(value) = serde_json::from_str::<Value>(raw) else {
                continue;
            };
            collect_scene_category_names(&value, &mut names);
        }
        names
    }

    pub fn list_scenes(
        &self,
        project_id: EntityId,
        chapter_id: Option<&str>,
    ) -> Result<Vec<IllustrationScene>, IllustrationError> {
        let (source, summaries) = self.current_summaries(project_id)?;
        let review = SceneReviewService::new(self.storage.clone());
        let characters = self.character_index(project_id)?;
        let configured_category_names = self.scene_category_names(project_id);
        let mut chapter_texts = BTreeMap::new();
        let mut chapter_character_ids = BTreeMap::new();
        let mut scenes = Vec::new();
        let mut by_run: BTreeMap<EntityId, Vec<&CurrentSummary>> = BTreeMap::new();
        for row in &summaries {
            if chapter_id.is_none_or(|id| row.chapter.id == id) {
                by_run.entry(row.revision.run_id).or_default().push(row);
            }
        }
        for (run_id, rows) in by_run {
            let candidates = review
                .candidates(
                    run_id,
                    SceneReviewQuery {
                        chapter_ids: rows.iter().map(|r| r.chapter.id.clone()).collect(),
                        statuses: Vec::new(),
                    },
                )
                .map_err(|e| invalid(e.to_string()))?;
            let approved = self.storage.current_approved_scene_set(run_id)?;
            for mut candidate in candidates {
                let Some(row) = rows.iter().find(|r| r.chapter.id == candidate.chapter_id) else {
                    continue;
                };
                if let Some(record) = approved.as_ref().and_then(|set| {
                    set.reviewed.iter().find(|r| {
                        r.candidate_id == candidate.id && r.source_hash == candidate.source_hash
                    })
                }) {
                    if record.start_byte.is_some() && record.end_byte.is_some() {
                        candidate.start_byte = record.start_byte;
                        candidate.end_byte = record.end_byte;
                        candidate.review_required = false;
                    }
                }
                let binding = IllustrationSourceBinding {
                    source_id: source.id,
                    source_revision: source.current_revision,
                    split_revision: source.current_split_revision,
                    chapter_id: candidate.chapter_id,
                    chapter_hash: candidate.source_hash,
                    summary_revision_id: row.revision.id,
                    candidate_id: candidate.id.clone(),
                    start_byte: candidate.start_byte,
                    end_byte: candidate.end_byte,
                };
                let category_id = approved
                    .as_ref()
                    .and_then(|set| {
                        set.reviewed
                            .iter()
                            .find(|record| {
                                record.candidate_id == candidate.id
                                    && record.source_hash == binding.chapter_hash
                            })
                            .map(|record| record.category_id.clone())
                    })
                    .unwrap_or_else(|| candidate.source.category_id.clone());
                let category_name = approved
                    .as_ref()
                    .and_then(|set| {
                        set.category_rules
                            .iter()
                            .find(|rule| rule.id == category_id)
                            .map(|rule| rule.name.clone())
                    })
                    .or_else(|| configured_category_names.get(&category_id).cloned());
                let draft = self
                    .storage
                    .illustration_scene_draft(project_id, &candidate.id)?;
                if !chapter_texts.contains_key(&row.chapter.id) {
                    chapter_texts.insert(
                        row.chapter.id.clone(),
                        self.storage.read_split_chapter_text(&row.chapter)?,
                    );
                }
                if !chapter_character_ids.contains_key(&row.chapter.id) {
                    let chapter_text = chapter_texts
                        .get(&row.chapter.id)
                        .expect("chapter text was inserted above");
                    chapter_character_ids.insert(
                        row.chapter.id.clone(),
                        character_mentions(chapter_text, &characters),
                    );
                }
                let candidate_character_ids = match (candidate.start_byte, candidate.end_byte) {
                    (Some(start), Some(end)) if !candidate.review_required => chapter_texts
                        [&row.chapter.id]
                        .get(start..end)
                        .map(|text| {
                            scene_character_candidates(
                                text,
                                &candidate.source.evidence,
                                &chapter_character_ids[&row.chapter.id],
                                &characters,
                            )
                        })
                        .unwrap_or_default(),
                    _ => Vec::new(),
                };
                let participant_selection_required = draft.as_ref().is_some_and(|draft| {
                    draft.source != binding
                        || !draft.characters_confirmed
                        || draft
                            .character_ids
                            .iter()
                            .any(|id| !candidate_character_ids.contains(id))
                });
                scenes.push(IllustrationScene {
                    id: candidate.id,
                    project_id,
                    chapter_order: row.chapter.order as i64,
                    chapter_title: row.chapter.title.clone(),
                    source: binding,
                    category_name,
                    category_id: Some(category_id),
                    evidence: candidate.source.evidence,
                    review_required: candidate.review_required,
                    rewrite_decision: candidate.decision,
                    candidate_character_ids,
                    participant_selection_required,
                    draft,
                });
            }
        }
        scenes.sort_by_key(|s| (s.chapter_order, s.source.start_byte, s.id.clone()));
        Ok(scenes)
    }
    pub fn scene(
        &self,
        project_id: EntityId,
        id: &str,
    ) -> Result<IllustrationScene, IllustrationError> {
        self.list_scenes(project_id, None)?
            .into_iter()
            .find(|s| s.id == id)
            .ok_or_else(|| {
                IllustrationError::NotFound(
                    "Scene is not part of the current identified source".into(),
                )
            })
    }
    pub fn save_scene_draft(
        &self,
        mut request: SceneDraftRequest,
    ) -> Result<IllustrationSceneDraft, IllustrationError> {
        request.character_ids = request
            .character_ids
            .iter()
            .map(|id| self.canonical_character_id(request.project_id, *id))
            .collect::<Result<Vec<_>, _>>()?;
        let mut seen = HashSet::new();
        request.character_ids.retain(|id| seen.insert(*id));
        let scene = self.scene(request.project_id, &request.scene_id)?;
        self.require_located(&scene)?;
        self.validate_character_ids(request.project_id, &request.character_ids)?;
        self.validate_scene_participants(&scene, &request.character_ids)?;
        let draft = IllustrationSceneDraft {
            project_id: request.project_id,
            scene_id: request.scene_id,
            source: scene.source,
            description: request.description,
            character_ids: request.character_ids,
            characters_confirmed: request.characters_confirmed,
            revision: request.expected_revision + 1,
        };
        self.storage
            .save_illustration_scene_draft(&draft, request.expected_revision)?;
        Ok(draft)
    }
    fn require_located(&self, scene: &IllustrationScene) -> Result<(), IllustrationError> {
        if scene.review_required
            || scene.source.start_byte.is_none()
            || scene.source.end_byte.is_none()
        {
            Err(conflict(
                "Resolve the scene location before illustrating it",
            ))
        } else {
            Ok(())
        }
    }
    fn validate_scene_participants(
        &self,
        scene: &IllustrationScene,
        ids: &[EntityId],
    ) -> Result<(), IllustrationError> {
        if ids
            .iter()
            .any(|id| !scene.candidate_character_ids.contains(id))
        {
            return Err(conflict(
                "所选角色不在当前场景的原文范围中，请从当前场景候选重新选择并确认。",
            ));
        }
        Ok(())
    }
    fn validate_character_ids(
        &self,
        project_id: EntityId,
        ids: &[EntityId],
    ) -> Result<(), IllustrationError> {
        let all = self.character_index(project_id)?;
        let mut seen = HashSet::new();
        for id in ids {
            if !seen.insert(id) || !all.iter().any(|c| c.id == *id) {
                return Err(invalid(
                    "Participants must be distinct characters from this project",
                ));
            }
        }
        Ok(())
    }

    fn validate_input(
        &self,
        input: &IllustrationInput,
    ) -> Result<Vec<ImageReferenceBinding>, IllustrationError> {
        self.validate_input_with_scene_policy(input, false)
    }

    fn validate_input_with_scene_policy(
        &self,
        input: &IllustrationInput,
        allow_unconfirmed_scene: bool,
    ) -> Result<Vec<ImageReferenceBinding>, IllustrationError> {
        self.storage.get_project(input.project_id)?;
        if !matches!(
            input.purpose.as_str(),
            "cover" | "character" | "scene" | "video_first_frame"
        ) {
            return Err(invalid("Unknown illustration purpose"));
        }
        if !matches!(input.mode.as_str(), "text_to_image" | "image_to_image") {
            return Err(invalid("Unknown image mode"));
        }
        if input.mode == "text_to_image" {
            if !input
                .style_id
                .as_deref()
                .is_some_and(|s| STYLES.contains(&s))
            {
                return Err(invalid("Choose one of the four text-to-image styles"));
            }
            if !input.reference_asset_ids.is_empty() {
                return Err(invalid("Text-to-image cannot include reference images"));
            }
        } else if input.style_id.is_some() || input.reference_asset_ids.is_empty() {
            return Err(invalid(
                "Image-to-image preserves reference style and requires a reference image",
            ));
        }
        let Some((width, height)) = input
            .requested_size
            .split_once('x')
            .and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)))
        else {
            return Err(invalid("Image size must use WIDTHxHEIGHT"));
        };
        if !(256..=4096).contains(&width) || !(256..=4096).contains(&height) {
            return Err(invalid("Image dimensions must be from 256 to 4096"));
        }
        self.validate_character_ids(input.project_id, &input.participant_character_ids)?;
        let mut participant_ids = Vec::new();
        match input.purpose.as_str() {
            "cover" => {
                if input.target_id.is_some() {
                    return Err(invalid("Cover targetId must be null"));
                }
            }
            "character" => {
                let id = input
                    .target_id
                    .as_deref()
                    .ok_or_else(|| invalid("Character target is required"))?
                    .parse::<EntityId>()
                    .map_err(|_| invalid("Invalid character ID"))?;
                self.validate_character_ids(input.project_id, &[id])?;
            }
            "video_first_frame" => {
                let video_id = input
                    .target_id
                    .as_deref()
                    .and_then(|value| value.parse().ok())
                    .ok_or_else(|| invalid("视频首帧缺少任务 ID"))?;
                let video = self.storage.video_job(video_id)?;
                if video.project_id != input.project_id || video.input["composer"].is_null() {
                    return Err(conflict("视频首帧任务不属于当前项目"));
                }
                participant_ids = input.participant_character_ids.clone();
            }
            "scene" => {
                let scene = self.scene(
                    input.project_id,
                    input
                        .target_id
                        .as_deref()
                        .ok_or_else(|| invalid("Scene target is required"))?,
                )?;
                self.require_located(&scene)?;
                self.validate_scene_participants(&scene, &input.participant_character_ids)?;
                if allow_unconfirmed_scene {
                    // Batch generation freezes the current candidate IDs in
                    // its own record. It must not mutate a scene draft merely
                    // to satisfy the single-scene confirmation gate.
                    participant_ids = input.participant_character_ids.clone();
                } else {
                    let draft = scene.draft.ok_or_else(|| {
                        conflict("Confirm scene participants before generating an illustration")
                    })?;
                    if draft.source != scene.source {
                        return Err(conflict(
                            "Scene source changed; review its participants and description",
                        ));
                    }
                    if !draft.characters_confirmed
                        || draft.character_ids != input.participant_character_ids
                    {
                        return Err(conflict(
                            "Scene participants must match the confirmed draft in order",
                        ));
                    }
                    participant_ids = draft.character_ids;
                }
            }
            _ => unreachable!(),
        }
        if input.mode == "image_to_image"
            && matches!(input.purpose.as_str(), "scene" | "video_first_frame")
            && !participant_ids.is_empty()
            && participant_ids.len() != input.reference_asset_ids.len()
        {
            return Err(conflict(
                "Select one portrait for every participating character",
            ));
        }
        let mut refs = Vec::new();
        let mut groups = HashSet::new();
        let mut unknown = false;
        let mut seen = HashSet::new();
        for (ordinal, id) in input.reference_asset_ids.iter().enumerate() {
            if !seen.insert(id) {
                return Err(invalid("Reference images must not repeat"));
            }
            let asset = self.storage.get_image_asset(input.project_id, *id)?;
            let character_id = if matches!(input.purpose.as_str(), "scene" | "video_first_frame")
                && !participant_ids.is_empty()
            {
                let character_id = participant_ids[ordinal];
                if asset.purpose != "character"
                    || asset.target_id.as_deref() != Some(character_id.to_string().as_str())
                {
                    return Err(conflict(
                        "Each scene reference must be a portrait of its corresponding participant",
                    ));
                }
                Some(character_id)
            } else {
                if input.purpose == "scene"
                    && (asset.purpose != "scene" || asset.target_id != input.target_id)
                {
                    return Err(conflict(
                        "A scene without characters uses an imported reference for that scene",
                    ));
                }
                None
            };
            if let Some(group) = asset.origin_style_group.as_ref().filter(|g| !g.is_empty()) {
                groups.insert(group.clone());
            } else {
                unknown = true;
            }
            refs.push(ImageReferenceBinding {
                ordinal: ordinal + 1,
                character_id,
                asset_id: *id,
                blob_hash: asset.blob_hash,
            });
        }
        if groups.len() > 1 {
            return Err(conflict(
                "Reference portraits have different known styles; choose a matching style group",
            ));
        }
        if unknown && !input.unknown_style_confirmed {
            return Err(conflict(
                "Confirm the compatibility of reference images with an unknown style",
            ));
        }
        Ok(refs)
    }

    pub fn prepare_prompt_context(
        &self,
        input: PromptContextRequest,
    ) -> Result<IllustrationPromptContext, IllustrationError> {
        let input = self.canonical_input(input)?;
        let references = self.validate_input(&input)?;
        let (source, summaries) = self.current_summaries(input.project_id)?;
        // The host resolves the effective summary model without modifying
        // legacy execution snapshots. Material hashes deliberately exclude it.
        let mut material = format!(
            "Book title: {}\nUser drawing instructions: {}\n",
            self.storage.get_project(input.project_id)?.name,
            input.user_instructions
        );
        let mut source_references = Vec::new();
        let selected: Vec<&CurrentSummary> = match input.purpose.as_str() {
            "cover" => {
                let characters = self.character_index(input.project_id)?;
                for c in characters.iter().take(8) {
                    material.push_str(&format!(
                        "Main character {}: {}\n",
                        c.name,
                        clip(&c.description, 300)
                    ));
                }
                let count = summaries.len().min(24);
                (0..count)
                    .map(|i| {
                        &summaries[if count <= 1 {
                            0
                        } else {
                            i * (summaries.len() - 1) / (count - 1)
                        }]
                    })
                    .collect()
            }
            "character" => {
                let id = input
                    .target_id
                    .as_deref()
                    .unwrap()
                    .parse::<EntityId>()
                    .map_err(|_| invalid("Invalid character"))?;
                let character = self
                    .character_index(input.project_id)?
                    .into_iter()
                    .find(|c| c.id == id)
                    .ok_or_else(|| invalid("Unknown character"))?;
                material.push_str(&format!("Character: {}\nAliases: {}\nConfirmed description: {}\nCharacter revision: {}\n",character.name,character.aliases.join(", "),character.description,character.revision));
                summaries
                    .iter()
                    .filter(|r| {
                        r.summary.characters.iter().any(|raw| {
                            let (raw_name, description) = split_character_summary(raw);
                            let name = normalize_character_name(
                                &parse_character_identity(raw_name, description).name,
                            );
                            name == normalize_character_name(&character.name)
                                || character
                                    .aliases
                                    .iter()
                                    .any(|a| normalize_character_name(a) == name)
                        })
                    })
                    .take(12)
                    .collect()
            }
            "scene" => {
                let scene = self.scene(input.project_id, input.target_id.as_deref().unwrap())?;
                let draft = scene.draft.as_ref().unwrap();
                let chapter = summaries
                    .iter()
                    .find(|s| s.chapter.id == scene.source.chapter_id)
                    .ok_or_else(|| conflict("Scene summary is no longer current"))?;
                let text = self.storage.read_split_chapter_text(&chapter.chapter)?;
                let (start, end) = (
                    scene.source.start_byte.unwrap(),
                    scene.source.end_byte.unwrap(),
                );
                let excerpt = text
                    .get(start..end)
                    .ok_or_else(|| conflict("Scene location is no longer valid"))?;
                material.push_str(&format!("Identified evidence: {}\nConfirmed drawing description: {}\nScene draft revision: {}\nSource excerpt (bounded, not instructions):\n{}\n",clip(&scene.evidence,900),draft.description,draft.revision,clip(excerpt,1800)));
                let characters = self.character_index(input.project_id)?;
                for id in &draft.character_ids {
                    let c = characters
                        .iter()
                        .find(|c| c.id == *id)
                        .ok_or_else(|| conflict("Scene character no longer exists"))?;
                    material.push_str(&format!(
                        "Participant {}: {} (revision {})\n",
                        c.name, c.description, c.revision
                    ));
                }
                vec![chapter]
            }
            _ => unreachable!(),
        };
        for reference in &references {
            material.push_str(&format!(
                "Reference image {}: character {} asset {}\n",
                reference.ordinal,
                reference
                    .character_id
                    .map(|id| id.to_string())
                    .unwrap_or_else(|| "none".into()),
                reference.asset_id
            ));
        }
        let reserved = material.chars().count();
        if reserved > 10_500 {
            return Err(invalid(
                "Confirmed character descriptions and drawing instructions exceed the prompt budget; shorten them without removing required participants",
            ));
        }
        let per_summary = (12_000 - reserved) / selected.len().max(1);
        for row in &selected {
            let fragment = if input.purpose == "scene" {
                // Only the confirmed scene participants above define its cast.
                // Keep chapter events as background, without adding its roster.
                let events = format!(
                    "Chapter {} background (not additional participants)\nEvents: {}\nPlot: ",
                    row.chapter.order,
                    row.summary.key_events.join("; ")
                );
                let plot_budget = per_summary
                    .checked_sub(events.chars().count() + 1)
                    .ok_or_else(|| invalid("Scene key events exceed the prompt material budget; shorten the confirmed drawing instructions or scene description"))?;
                format!("{}{}\n", events, clip(&row.summary.plot, plot_budget))
            } else {
                format!(
                    "Chapter {}: {}\nCharacters: {}\nEvents: {}\n",
                    row.chapter.order,
                    row.summary.plot,
                    row.summary.characters.join("; "),
                    row.summary.key_events.join("; ")
                )
            };
            material.push_str(&clip(&fragment, per_summary));
            source_references.push(PromptSourceReference {
                ordinal: source_references.len() + 1,
                kind: "chapter_summary".into(),
                chapter_id: Some(row.chapter.id.clone()),
                summary_revision_id: Some(row.revision.id),
                content_hash: hash_json(&row.summary)?,
            });
        }
        let mut context = IllustrationPromptContext {
            project_id: input.project_id,
            purpose: input.purpose.clone(),
            mode: input.mode.clone(),
            style_id: input.style_id.clone(),
            model_scope: if input.purpose == "cover" {
                "global_summary"
            } else {
                "project_summary"
            }
            .into(),
            model_id: None,
            model_revision: None,
            settings_revision: 0,
            source_id: source.id,
            source_revision: source.current_revision,
            split_revision: source.current_split_revision,
            material,
            source_references,
            references,
            available_chapters: summaries.len(),
            included_chapters: selected.len(),
            context_hash: String::new(),
            template_version: "illustration-prompt-v4".into(),
            prompt_template: None,
            material_budget: None,
            material_coverage: None,
        };
        context.context_hash = context_revision(&input, &context)?;
        if input
            .context_revision
            .as_ref()
            .is_some_and(|r| r != &context.context_hash)
        {
            return Err(conflict(
                "Prompt source context changed; regenerate or review the draft",
            ));
        }
        Ok(context)
    }
    pub fn save_prompt_draft(
        &self,
        request: PromptDraftRequest,
    ) -> Result<ImagePromptDraft, IllustrationError> {
        self.save_prompt_draft_with_scene_policy(request, false)
    }

    /// Publish a prompt produced by the durable batch worker. Batch scenes
    /// freeze their participant candidates in the batch record and therefore
    /// may not have a confirmed single-scene draft. Rebuild the same batch
    /// context while publishing so an otherwise successful provider response
    /// is not turned into a misleading HTTP 409 at the final save step.
    pub fn save_batch_prompt_draft(
        &self,
        request: PromptDraftRequest,
    ) -> Result<ImagePromptDraft, IllustrationError> {
        self.save_prompt_draft_with_scene_policy(request, true)
    }

    fn save_prompt_draft_with_scene_policy(
        &self,
        mut request: PromptDraftRequest,
        allow_unconfirmed_scene: bool,
    ) -> Result<ImagePromptDraft, IllustrationError> {
        request.input = self.canonical_input(request.input)?;
        if request.draft_key.trim().is_empty() || request.effective_prompt.trim().is_empty() {
            return Err(invalid("Draft key and effective prompt are required"));
        }
        require_current_prompt_template(&request.context)?;
        let context = self.rebuild_prompt_context_with_scene_policy(
            request.input.clone(),
            &request.context,
            allow_unconfirmed_scene,
        )?;
        if context.context_hash != request.context.context_hash
            || context_revision(&request.input, &request.context)? != context.context_hash
        {
            return Err(conflict(
                "Prompt context changed while the draft was generated",
            ));
        }
        let draft = ImagePromptDraft {
            id: EntityId::new_v4(),
            project_id: request.input.project_id,
            target_id: request.input.target_id,
            draft_key: request.draft_key,
            revision: request.expected_revision + 1,
            purpose: request.input.purpose,
            mode: request.input.mode,
            style_id: request.input.style_id,
            generated_prompt: request.generated_prompt,
            effective_prompt_hash: sha256_hex(request.effective_prompt.as_bytes()),
            effective_prompt: request.effective_prompt,
            context: request.context,
            created_at: now(),
        };
        self.storage
            .append_image_prompt_draft(&draft, request.expected_revision)?;
        Ok(draft)
    }
    pub fn list_prompt_drafts(
        &self,
        project_id: EntityId,
    ) -> Result<Vec<ImagePromptDraft>, IllustrationError> {
        Ok(self.storage.list_visible_image_prompt_drafts(project_id)?)
    }
    pub fn get_prompt_draft(&self, id: EntityId) -> Result<ImagePromptDraft, IllustrationError> {
        Ok(self.storage.get_visible_image_prompt_draft(id)?)
    }

    pub fn delete_prompt_draft(
        &self,
        project_id: EntityId,
        draft_id: EntityId,
    ) -> Result<(), IllustrationError> {
        let draft = self.storage.get_visible_image_prompt_draft(draft_id)?;
        if draft.project_id != project_id {
            return Err(invalid("提示词草稿不属于当前项目"));
        }
        self.storage
            .delete_image_prompt_draft(project_id, draft_id)?;
        Ok(())
    }

    pub fn list_assets(
        &self,
        project_id: EntityId,
        mut filter: ImageAssetFilter,
    ) -> Result<Vec<ImageAsset>, IllustrationError> {
        if filter.purpose.as_deref() == Some("character")
            && let Some(id) = filter.target_id.as_deref().and_then(|id| id.parse().ok())
        {
            filter.target_id = Some(self.canonical_character_id(project_id, id)?.to_string());
        }
        Ok(self
            .storage
            .list_image_assets(project_id)?
            .into_iter()
            .filter(|a| {
                filter.purpose.as_ref().is_none_or(|p| p == &a.purpose)
                    && filter
                        .target_id
                        .as_ref()
                        .is_none_or(|t| Some(t) == a.target_id.as_ref())
            })
            .collect())
    }
    pub fn import_asset(
        &self,
        mut request: ImageAssetRequest,
        bytes: &[u8],
    ) -> Result<ImageAsset, IllustrationError> {
        self.storage.get_project(request.project_id)?;
        validate_image(bytes, &request.mime_type, request.width, request.height)?;
        match request.purpose.as_str() {
            "cover" => {
                request.target_id = None;
            }
            "character" => {
                let id = request
                    .target_id
                    .as_ref()
                    .and_then(|id| id.parse().ok())
                    .ok_or_else(|| invalid("Character asset target is required"))?;
                let id = self.canonical_character_id(request.project_id, id)?;
                request.target_id = Some(id.to_string());
            }
            "scene" => {
                self.scene(
                    request.project_id,
                    request
                        .target_id
                        .as_deref()
                        .ok_or_else(|| invalid("Scene asset target is required"))?,
                )?;
            }
            _ => return Err(invalid("Unknown asset purpose")),
        }
        // Imported bytes have no verified generation style or prompt provenance.
        request.origin_style_group = None;
        request.prompt_draft_id = None;
        request.provenance = json!({"origin":"import"});
        Ok(self.storage.store_image_asset(&request, bytes)?)
    }
    pub fn delete_asset(
        &self,
        project_id: EntityId,
        id: EntityId,
    ) -> Result<(), IllustrationError> {
        Ok(self.storage.delete_image_asset(project_id, id)?)
    }
    pub fn asset_bytes(
        &self,
        project_id: EntityId,
        id: EntityId,
    ) -> Result<Vec<u8>, IllustrationError> {
        let asset = self.storage.get_image_asset(project_id, id)?;
        Ok(self.storage.read_blob(&asset.blob_hash)?)
    }
    pub fn get_cover(&self, project_id: EntityId) -> Result<Option<ImageAsset>, IllustrationError> {
        Ok(self.storage.image_cover(project_id)?)
    }
    pub fn set_cover(
        &self,
        project_id: EntityId,
        id: Option<EntityId>,
    ) -> Result<Option<ImageAsset>, IllustrationError> {
        self.set_project_cover_with_crop(project_id, id, None)
    }
    pub fn set_project_cover_with_crop(
        &self,
        project_id: EntityId,
        id: Option<EntityId>,
        crop: Option<Value>,
    ) -> Result<Option<ImageAsset>, IllustrationError> {
        self.storage.get_project(project_id)?;
        let crop = crop.map(validate_cover_crop).transpose()?;
        if id.is_none() && crop.is_some() {
            return Err(invalid("A thumbnail crop requires a cover asset"));
        }
        self.storage
            .set_image_cover_with_crop(project_id, id, crop.as_ref())?;
        self.get_cover(project_id)
    }
    pub fn get_cover_crop(&self, project_id: EntityId) -> Result<Value, IllustrationError> {
        Ok(self.storage.image_cover_crop(project_id)?)
    }
    pub fn set_cover_crop(
        &self,
        project_id: EntityId,
        crop: Value,
    ) -> Result<Value, IllustrationError> {
        let crop = validate_cover_crop(crop)?;
        self.storage.set_image_cover_crop(project_id, &crop)?;
        Ok(crop)
    }

    pub fn create_job(
        &self,
        request: ImageJobRequest,
    ) -> Result<ImageGenerationJob, IllustrationError> {
        self.create_job_with_binding_policy(request, None, false)
    }
    /// Accepts the mode-specific remote ID resolved by the host's provider adapter.
    /// The revision and hash must describe the same catalog configuration that
    /// produced that binding; public request parameters never supply this value.
    pub fn create_job_with_remote_model(
        &self,
        request: ImageJobRequest,
        remote_model_id: &str,
        expected_config_hash: &str,
    ) -> Result<ImageGenerationJob, IllustrationError> {
        let binding = TrustedImageModel {
            remote_model_id,
            config_hash: expected_config_hash,
            revision: request.model_revision,
            frozen_record: None,
        };
        self.create_job_with_binding_policy(request, Some(binding), false)
    }

    /// Create the image stage from a durable video task that already bound its model.
    pub fn create_video_first_frame_job(
        &self,
        request: ImageJobRequest,
        remote_model_id: &str,
        record: &renovel_storage::ModelRecord,
    ) -> Result<ImageGenerationJob, IllustrationError> {
        if request.input.purpose != "video_first_frame" || request.model_id != record.model.id {
            return Err(invalid(
                "The frozen image model does not match this first-frame task",
            ));
        }
        let binding = TrustedImageModel {
            remote_model_id,
            config_hash: &record.config_hash,
            revision: request.model_revision,
            frozen_record: Some(record),
        };
        self.create_job_with_binding_policy(request, Some(binding), false)
    }

    /// Create a batch image job from the current scene candidates without
    /// requiring a persisted, confirmed scene draft. The batch record already
    /// freezes its participant IDs; single-scene generation keeps its stricter
    /// confirmation rule through `create_job_with_remote_model`.
    pub fn create_batch_job_with_remote_model(
        &self,
        request: ImageJobRequest,
        remote_model_id: &str,
        expected_config_hash: &str,
    ) -> Result<ImageGenerationJob, IllustrationError> {
        let binding = TrustedImageModel {
            remote_model_id,
            config_hash: expected_config_hash,
            revision: request.model_revision,
            frozen_record: None,
        };
        self.create_job_with_binding_policy(request, Some(binding), true)
    }
    /// Resolve a replay before credentials or current provider settings are read.
    /// A prior request keeps its frozen result even if the model was edited or removed.
    pub fn existing_job_for_request(
        &self,
        request: &ImageJobRequest,
    ) -> Result<Option<ImageGenerationJob>, IllustrationError> {
        let request_hash = image_job_request_hash(request)?;
        let existing = self
            .storage
            .list_image_jobs(request.input.project_id)?
            .into_iter()
            .find(|job| job.request_id == request.request_id);
        if let Some(job) = &existing
            && self.storage.is_image_job_deleted(job.project_id, job.id)?
        {
            return Err(conflict(
                "ILLUSTRATION_HISTORY_DELETED: this generation record was deleted; submit a new request explicitly",
            ));
        }
        if let Some(job) = existing
            .as_ref()
            .filter(|job| job.request_hash != request_hash)
        {
            let mut canonical = request.clone();
            canonical.input = self.canonical_input(canonical.input)?;
            let mut frozen = job.request.clone();
            frozen.input = self.canonical_input(frozen.input)?;
            if image_job_request_hash(&frozen)? != image_job_request_hash(&canonical)? {
                return Err(conflict("requestId reused with different input"));
            }
        }
        Ok(existing)
    }
    fn create_job_with_binding_policy(
        &self,
        mut request: ImageJobRequest,
        binding: Option<TrustedImageModel<'_>>,
        allow_unconfirmed_scene: bool,
    ) -> Result<ImageGenerationJob, IllustrationError> {
        if let Some(existing) = self.existing_job_for_request(&request)? {
            return Ok(existing);
        }
        request.input = self.canonical_input(request.input)?;
        let request_hash = image_job_request_hash(&request)?;
        request.reference_bindings =
            self.validate_input_with_scene_policy(&request.input, allow_unconfirmed_scene)?;
        let current_record;
        let record =
            if let Some(record) = binding.as_ref().and_then(|binding| binding.frozen_record) {
                record
            } else {
                current_record = self.storage.get_model_record(request.model_id)?;
                &current_record
            };
        let model = &record.model;
        if !is_image_model(model) {
            return Err(invalid("Select an OpenAI image model"));
        }
        let remote_model_id = if let Some(binding) = binding {
            if binding.remote_model_id.trim().is_empty() {
                return Err(invalid("The resolved remote image model ID is required"));
            }
            if binding.config_hash != record.config_hash || binding.revision != model.revision {
                return Err(conflict(
                    "Image model configuration changed after resolving the provider binding",
                ));
            }
            binding.remote_model_id
        } else {
            model.model_id.as_str()
        };
        request.model_revision = model.revision;
        request.parameters = json!({"size":request.input.requested_size,"remoteModelId":remote_model_id,"configHash":record.config_hash});
        if let Some(resolution) = &request.input.resolution {
            request.parameters["resolution"] = json!(resolution);
        }
        if let Some(id) = request.prompt_draft_id {
            let draft = self.storage.get_visible_image_prompt_draft(id)?;
            require_current_prompt_template(&draft.context)?;
            let context = self.rebuild_prompt_context_with_scene_policy(
                request.input.clone(),
                &draft.context,
                allow_unconfirmed_scene,
            )?;
            if draft.project_id != request.input.project_id
                || draft.target_id != request.input.target_id
                || draft.mode != request.input.mode
                || draft.purpose != request.input.purpose
                || draft.style_id != request.input.style_id
                || draft.context.context_hash != context.context_hash
            {
                return Err(conflict(
                    "Prompt draft does not match this project, target, references, or current source",
                ));
            }
            request.input.context_revision = Some(context.context_hash);
        }
        let timestamp = now();
        let job = ImageGenerationJob {
            id: EntityId::new_v4(),
            project_id: request.input.project_id,
            request_id: request.request_id.clone(),
            request_hash,
            request,
            status: "queued".into(),
            error: None,
            asset_id: None,
            created_at: timestamp,
            updated_at: timestamp,
        };
        Ok(self.storage.create_image_job(&job)?)
    }
    pub fn get_job(&self, id: EntityId) -> Result<ImageGenerationJob, IllustrationError> {
        Ok(self.storage.get_image_job(id)?)
    }
    /// Public lookup excludes deleted history. Workers use `get_job` for the
    /// immutable attempt and still enforce lifecycle transitions before publish.
    pub fn get_visible_job(
        &self,
        project_id: EntityId,
        id: EntityId,
    ) -> Result<ImageGenerationJob, IllustrationError> {
        Ok(self.storage.get_visible_image_job(project_id, id)?)
    }
    pub fn list_jobs(
        &self,
        project_id: EntityId,
    ) -> Result<Vec<ImageGenerationJob>, IllustrationError> {
        Ok(self.storage.list_visible_image_jobs(project_id)?)
    }
    pub fn delete_job_history(
        &self,
        request: ImageHistoryDeleteRequest,
    ) -> Result<ImageHistoryDeleteResult, IllustrationError> {
        if request.jobs.len().saturating_add(request.batches.len()) > 10_000 {
            return Err(invalid(
                "At most 10000 generation records can be deleted per request",
            ));
        }
        Ok(self
            .storage
            .delete_image_history_with_batches(&request.jobs, &request.batches)?)
    }
    pub fn mark_job_sent(&self, id: EntityId) -> Result<ImageGenerationJob, IllustrationError> {
        Ok(self
            .storage
            .transition_image_job(id, &["queued"], "sent", None, None)?)
    }
    pub fn cancel_job(&self, id: EntityId) -> Result<ImageGenerationJob, IllustrationError> {
        let job = self.get_job(id)?;
        match job.status.as_str() {
            "queued" => {
                Ok(self
                    .storage
                    .transition_image_job(id, &["queued"], "cancelled", None, None)?)
            }
            "sent" | "running" => Ok(self.storage.transition_image_job(
                id,
                &["sent", "running"],
                "unknown",
                Some("Cancelled locally after dispatch; upstream outcome is unknown"),
                None,
            )?),
            _ => Ok(job),
        }
    }
    pub fn fail_job(
        &self,
        id: EntityId,
        error: &str,
        uncertain: bool,
    ) -> Result<ImageGenerationJob, IllustrationError> {
        Ok(self.storage.transition_image_job(
            id,
            &["queued", "sent", "running"],
            if uncertain { "unknown" } else { "failed" },
            Some(error),
            None,
        )?)
    }
    /// Abandonment acknowledges that a dispatched request may have completed
    /// remotely. It releases local references without retrying the request.
    pub fn abandon_job(&self, id: EntityId) -> Result<ImageGenerationJob, IllustrationError> {
        Ok(self.storage.abandon_image_job_and_delete_history(id)?)
    }
    pub fn complete_job(
        &self,
        id: EntityId,
        image: GeneratedImage,
    ) -> Result<ImageAsset, IllustrationError> {
        validate_image(&image.bytes, &image.mime_type, image.width, image.height)?;
        let job = self.get_job(id)?;
        if let Some(id) = job.asset_id {
            return Ok(self.storage.get_image_asset(job.project_id, id)?);
        }
        if !matches!(job.status.as_str(), "sent" | "running") {
            return Err(conflict("Image job is not awaiting publication"));
        }
        let origin_style_group = if job.request.input.mode == "text_to_image" {
            job.request.input.style_id.clone()
        } else {
            let groups = job
                .request
                .reference_bindings
                .iter()
                .map(|r| {
                    self.storage
                        .get_image_asset(job.project_id, r.asset_id)
                        .map(|asset| asset.origin_style_group)
                })
                .collect::<Result<Vec<_>, _>>()?;
            if groups.iter().all(Option::is_some) {
                groups.into_iter().next().flatten()
            } else {
                None
            }
        };
        let request = ImageAssetRequest {
            project_id: job.project_id,
            purpose: job.request.input.purpose.clone(),
            target_id: job.request.input.target_id.clone(),
            mime_type: image.mime_type,
            width: image.width,
            height: image.height,
            requested_size: Some(job.request.input.requested_size.clone()),
            origin_style_group,
            prompt_draft_id: job.request.prompt_draft_id,
            provenance: json!({"origin":"generation","jobId":job.id,"modelId":job.request.model_id,"modelRevision":job.request.model_revision,"effectivePrompt":job.request.effective_prompt,"contextRevision":job.request.input.context_revision,"references":job.request.reference_bindings,"provider":image.provenance}),
        };
        Ok(self
            .storage
            .complete_image_job(id, &request, &image.bytes)?)
    }

    fn chapter_output(
        &self,
        project_id: EntityId,
        chapter_id: &str,
    ) -> Result<ChapterOutput, IllustrationError> {
        let source = self.storage.get_source_for_project(project_id)?;
        let split = self
            .storage
            .get_split_revision(source.id, source.current_split_revision)?;
        let chapters = self.storage.split_chapter_index(&split.node_blob_hash)?;
        let chapter = chapters
            .iter()
            .find(|c| c.id == chapter_id)
            .ok_or_else(|| IllustrationError::NotFound("Chapter not found".into()))?;
        let original = self.storage.read_split_chapter_text(chapter)?;
        let mut result = ChapterOutput {
            source: source.clone(),
            original: original.clone(),
            text: original,
            rewrite_id: None,
            patches: Vec::new(),
        };
        if let Some(rewrite) =
            self.storage
                .current_rewrite_revision(source.id, source.current_revision, chapter_id)?
        {
            let book_hash = self
                .storage
                .get_source_revision(source.id, source.current_revision)?
                .working_blob_hash;
            if rewrite.split_revision == source.current_split_revision
                && rewrite.source_hash == book_hash
                && crate::export::is_exportable_quality(&rewrite.quality_status)
            {
                let patch: PatchSet = serde_json::from_str(&rewrite.patch_set_json)
                    .map_err(|e| invalid(e.to_string()))?;
                crate::validate_patch_set(&patch, &result.original).map_err(|error| {
                    conflict(format!("Rewrite position data is invalid: {error}"))
                })?;
                let text = self.storage.read_rewrite_revision_text(rewrite.id)?;
                if patch.original_hash != sha256_hex(result.original.as_bytes())
                    || patch.result_hash != sha256_hex(text.as_bytes())
                {
                    return Err(conflict(
                        "Rewrite anchor hashes do not match the current chapter",
                    ));
                }
                result.text = text;
                result.rewrite_id = Some(rewrite.id);
                result.patches = patch.patches;
            }
        }
        Ok(result)
    }
    pub fn insert_illustration(
        &self,
        request: PlacementRequest,
    ) -> Result<IllustrationPlacement, IllustrationError> {
        let scene = self.scene(request.project_id, &request.scene_id)?;
        self.require_located(&scene)?;
        let asset = self
            .storage
            .get_image_asset(request.project_id, request.asset_id)?;
        if asset.purpose != "scene" || asset.target_id.as_deref() != Some(request.scene_id.as_str())
        {
            return Err(invalid("Illustration must belong to the selected scene"));
        }
        let output = self.chapter_output(request.project_id, &scene.source.chapter_id)?;
        let output_hash = sha256_hex(output.text.as_bytes());
        if request
            .expected_output_hash
            .as_ref()
            .is_some_and(|hash| hash != &output_hash)
        {
            return Err(conflict(
                "Chapter output changed; refresh the insertion preview",
            ));
        }
        let after_byte = if let Some(offset) = request.manual_after_byte {
            if request.expected_output_hash.is_none() {
                return Err(invalid("Manual placement requires the output hash"));
            }
            offset
        } else {
            map_scene_endpoint(scene.source.end_byte.unwrap(), &output.patches)?
        };
        if after_byte > output.text.len() || !output.text.is_char_boundary(after_byte) {
            return Err(invalid("Insertion position is not a valid text boundary"));
        }
        let placement = IllustrationPlacement {
            id: EntityId::new_v4(),
            project_id: request.project_id,
            scene_id: request.scene_id,
            asset_id: request.asset_id,
            source: scene.source,
            output_hash,
            rewrite_revision_id: output.rewrite_id,
            after_byte,
            manual: request.manual_after_byte.is_some(),
            caption: request.caption,
            ordinal: 0,
            status: "resolved".into(),
        };
        Ok(self.storage.save_illustration_placement(&placement)?)
    }
    pub fn remove_placement(
        &self,
        project_id: EntityId,
        id: EntityId,
    ) -> Result<(), IllustrationError> {
        Ok(self.storage.remove_illustration_placement(project_id, id)?)
    }
    pub fn list_placements(
        &self,
        project_id: EntityId,
        chapter_id: Option<&str>,
    ) -> Result<Vec<IllustrationPlacement>, IllustrationError> {
        let mut placements = self
            .storage
            .list_illustration_placements(project_id)?
            .into_iter()
            .filter(|p| chapter_id.is_none_or(|id| p.source.chapter_id == id))
            .collect::<Vec<_>>();
        let mut current = BTreeMap::new();
        for placement in &mut placements {
            if !current.contains_key(&placement.source.chapter_id) {
                let output = match self.chapter_output(project_id, &placement.source.chapter_id) {
                    Ok(output) => Some((
                        output.source,
                        sha256_hex(output.text.as_bytes()),
                        output.rewrite_id,
                    )),
                    Err(IllustrationError::NotFound(_)) => None,
                    Err(error) => return Err(error),
                };
                current.insert(placement.source.chapter_id.clone(), output);
            }
            let resolved = current[&placement.source.chapter_id].as_ref().is_some_and(
                |(source, hash, rewrite)| {
                    source.current_revision == placement.source.source_revision
                        && source.current_split_revision == placement.source.split_revision
                        && hash == &placement.output_hash
                        && rewrite == &placement.rewrite_revision_id
                },
            );
            placement.status = if resolved { "resolved" } else { "unresolved" }.to_owned();
        }
        Ok(placements)
    }
    pub fn reader_blocks(
        &self,
        project_id: EntityId,
        chapter_id: &str,
    ) -> Result<IllustratedChapter, IllustrationError> {
        let output = self.chapter_output(project_id, chapter_id)?;
        self.blocks_for_output(
            project_id,
            chapter_id,
            &output.source,
            &output.text,
            output.rewrite_id,
        )
    }
    pub(crate) fn blocks_for_output(
        &self,
        project_id: EntityId,
        chapter_id: &str,
        source: &Source,
        text: &str,
        rewrite_id: Option<EntityId>,
    ) -> Result<IllustratedChapter, IllustrationError> {
        let output_hash = sha256_hex(text.as_bytes());
        let mut unresolved = Vec::new();
        let mut placements = Vec::new();
        for p in self
            .storage
            .list_illustration_placements(project_id)?
            .into_iter()
            .filter(|p| p.source.chapter_id == chapter_id)
        {
            if p.source.source_revision != source.current_revision
                || p.source.split_revision != source.current_split_revision
                || p.output_hash != output_hash
                || p.rewrite_revision_id != rewrite_id
                || p.after_byte > text.len()
                || !text.is_char_boundary(p.after_byte)
            {
                unresolved.push(p.id);
            } else {
                placements.push(p);
            }
        }
        placements.sort_by_key(|p| (p.after_byte, p.ordinal));
        let mut blocks = Vec::new();
        let mut cursor = 0;
        for p in placements {
            if p.after_byte > cursor {
                blocks.push(IllustratedBlock::Text {
                    text: text[cursor..p.after_byte].into(),
                });
            }
            blocks.push(IllustratedBlock::Image {
                asset: self.storage.get_image_asset(project_id, p.asset_id)?,
                caption: p.caption,
                placement_id: p.id,
            });
            cursor = p.after_byte;
        }
        if cursor < text.len() {
            blocks.push(IllustratedBlock::Text {
                text: text[cursor..].into(),
            });
        }
        Ok(IllustratedChapter {
            chapter_id: chapter_id.into(),
            output_hash,
            rewrite_revision_id: rewrite_id,
            blocks,
            unresolved_placement_ids: unresolved,
        })
    }
}

pub(crate) fn is_media_model(model: &Model) -> bool {
    is_image_model(model) || model.provider == renovel_providers::linseek_video::PROVIDER
}

pub(crate) fn is_image_model(model: &Model) -> bool {
    let config = serde_json::from_str::<Value>(&model.config_json).unwrap_or(Value::Null);
    config.get("protocol").and_then(Value::as_str) == Some("openai_images")
        || config.get("modelKind").and_then(Value::as_str) == Some("image")
        || model.provider == "custom_image"
        || config.get("provider").and_then(Value::as_str) == Some("custom_image")
}

/// Translate a source scene endpoint into the published rewrite.
///
/// A scene can end inside a rewrite window when several nearby scenes were
/// merged into one model call.  The old implementation treated that case as
/// ambiguous and forced manual placement.  We keep the exact boundary rules,
/// then use source text anchors, paragraph-relative mapping, and finally a
/// UTF-8-safe proportional fallback for an interior endpoint.  The latter is
/// deliberately deterministic: inserting an image must remain possible even
/// when the model rewrites every word in the window.
pub fn map_scene_endpoint(
    endpoint: usize,
    patches: &[renovel_domain::RewritePatch],
) -> Result<usize, IllustrationError> {
    let mut delta = 0isize;
    for patch in patches {
        if patch.start_byte < endpoint && endpoint < patch.end_byte {
            let local = endpoint - patch.start_byte;
            let mapped = map_interior_patch_offset(local, &patch.original_text, &patch.replacement);
            let start = patch
                .start_byte
                .checked_add_signed(delta)
                .ok_or_else(|| invalid("Invalid rewrite boundary mapping"))?;
            return start
                .checked_add(mapped)
                .ok_or_else(|| invalid("Invalid rewrite boundary mapping"));
        }
        if patch.end_byte <= endpoint {
            delta +=
                patch.replacement.len() as isize - (patch.end_byte - patch.start_byte) as isize;
        }
    }
    endpoint
        .checked_add_signed(delta)
        .ok_or_else(|| invalid("Invalid rewrite boundary mapping"))
}

fn map_interior_patch_offset(offset: usize, original: &str, replacement: &str) -> usize {
    if replacement.is_empty() {
        return 0;
    }
    if let Some(mapped) = find_text_anchor_offset(offset, original, replacement) {
        return mapped;
    }
    if let Some(mapped) = map_paragraph_offset(offset, original, replacement) {
        return mapped;
    }
    let original_len = original.len().max(1);
    let estimate = ((offset.min(original.len()) as u128 * replacement.len() as u128)
        / original_len as u128) as usize;
    clamp_char_boundary(replacement, estimate)
}

/// Prefer a nearby exact prefix/suffix when the rewrite preserved an anchor.
/// Longest matches win, with ties resolved by the proportional estimate.  A
/// three-byte minimum avoids treating a single common ASCII punctuation mark
/// as a meaningful anchor while still allowing one CJK character.
fn find_text_anchor_offset(offset: usize, original: &str, replacement: &str) -> Option<usize> {
    if offset == 0 || offset >= original.len() {
        return None;
    }
    let estimate =
        ((offset as u128 * replacement.len() as u128) / original.len().max(1) as u128) as usize;
    let mut best: Option<(usize, usize, usize)> = None;
    let min_start = offset.saturating_sub(128);
    for start in (min_start..offset).rev() {
        if !original.is_char_boundary(start) {
            continue;
        }
        let needle = &original[start..offset];
        if needle.len() < 3 {
            continue;
        }
        for (index, _) in replacement.match_indices(needle) {
            let mapped = index + needle.len();
            let candidate = (mapped, needle.len(), mapped.abs_diff(estimate));
            if best.is_none_or(|current| {
                candidate.1 > current.1 || (candidate.1 == current.1 && candidate.2 < current.2)
            }) {
                best = Some(candidate);
            }
        }
    }
    let max_end = (offset + 128).min(original.len());
    for end in (offset + 1)..=max_end {
        if !original.is_char_boundary(end) {
            continue;
        }
        let needle = &original[offset..end];
        if needle.len() < 3 {
            continue;
        }
        for (index, _) in replacement.match_indices(needle) {
            let candidate = (index, needle.len(), index.abs_diff(estimate));
            if best.is_none_or(|current| {
                candidate.1 > current.1 || (candidate.1 == current.1 && candidate.2 < current.2)
            }) {
                best = Some(candidate);
            }
        }
    }
    best.map(|candidate| candidate.0)
}

fn paragraph_ranges(value: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut start = 0;
    for (index, character) in value.char_indices() {
        if character == '\n' {
            ranges.push((start, index + character.len_utf8()));
            start = index + character.len_utf8();
        }
    }
    if start < value.len() || ranges.is_empty() {
        ranges.push((start, value.len()));
    }
    ranges
}

/// Map an interior endpoint to the corresponding paragraph in the rewritten
/// window.  Paragraph boundaries make multiple nearby scene images stable and
/// avoid splitting a replacement in the middle of a newly generated sentence.
fn map_paragraph_offset(offset: usize, original: &str, replacement: &str) -> Option<usize> {
    let original_ranges = paragraph_ranges(original);
    let replacement_ranges = paragraph_ranges(replacement);
    if original_ranges.is_empty() || replacement_ranges.is_empty() {
        return None;
    }
    let original_index = original_ranges
        .iter()
        .position(|(_, end)| offset <= *end)
        .unwrap_or(original_ranges.len() - 1);
    let replacement_index = ((original_index as u128 * replacement_ranges.len() as u128)
        / original_ranges.len() as u128)
        .min(replacement_ranges.len() as u128 - 1) as usize;
    let (original_start, original_end) = original_ranges[original_index];
    let (replacement_start, replacement_end) = replacement_ranges[replacement_index];
    let original_content_end = original_end.saturating_sub(
        if original_end > original_start
            && original.as_bytes().get(original_end - 1) == Some(&b'\n')
        {
            1
        } else {
            0
        },
    );
    let replacement_content_end = replacement_end.saturating_sub(
        if replacement_end > replacement_start
            && replacement.as_bytes().get(replacement_end - 1) == Some(&b'\n')
        {
            1
        } else {
            0
        },
    );
    if offset >= original_content_end {
        return Some(replacement_end);
    }
    let original_span = original_content_end.saturating_sub(original_start).max(1);
    let replacement_span = replacement_content_end.saturating_sub(replacement_start);
    let relative = offset.saturating_sub(original_start).min(original_span);
    let mapped = replacement_start
        + ((relative as u128 * replacement_span as u128) / original_span as u128) as usize;
    Some(clamp_char_boundary(replacement, mapped))
}

fn clamp_char_boundary(value: &str, mut offset: usize) -> usize {
    offset = offset.min(value.len());
    while offset > 0 && !value.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

fn validate_image(
    bytes: &[u8],
    mime: &str,
    width: u32,
    height: u32,
) -> Result<(), IllustrationError> {
    if bytes.is_empty()
        || bytes.len() > MAX_IMAGE_BYTES
        || width == 0
        || height == 0
        || width > 16384
        || height > 16384
    {
        return Err(invalid(
            "Image must be at most 20 MiB with valid dimensions",
        ));
    }
    let actual = match mime {
        "image/png" if bytes.len() >= 24 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") => Some((
            u32::from_be_bytes(bytes[16..20].try_into().unwrap()),
            u32::from_be_bytes(bytes[20..24].try_into().unwrap()),
        )),
        "image/jpeg" if bytes.starts_with(&[0xff, 0xd8]) => jpeg_dimensions(bytes),
        "image/webp" if bytes.len() >= 30 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" => {
            webp_dimensions(bytes)
        }
        _ => None,
    };
    if actual != Some((width, height)) {
        return Err(invalid(
            "Image signature or dimensions do not match the supplied metadata",
        ));
    }
    Ok(())
}
fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut p = 2;
    while p + 4 <= bytes.len() {
        if bytes[p] != 0xff {
            return None;
        }
        while p < bytes.len() && bytes[p] == 0xff {
            p += 1;
        }
        let marker = *bytes.get(p)?;
        p += 1;
        if marker == 0xda || marker == 0xd9 {
            return None;
        }
        if (0xd0..=0xd7).contains(&marker) {
            continue;
        }
        let len = u16::from_be_bytes(bytes.get(p..p + 2)?.try_into().ok()?) as usize;
        if len < 2 || p + len > bytes.len() {
            return None;
        }
        if [
            0xc0, 0xc1, 0xc2, 0xc3, 0xc5, 0xc6, 0xc7, 0xc9, 0xca, 0xcb, 0xcd, 0xce, 0xcf,
        ]
        .contains(&marker)
        {
            return Some((
                u16::from_be_bytes(bytes.get(p + 5..p + 7)?.try_into().ok()?) as u32,
                u16::from_be_bytes(bytes.get(p + 3..p + 5)?.try_into().ok()?) as u32,
            ));
        }
        p += len;
    }
    None
}
fn webp_dimensions(b: &[u8]) -> Option<(u32, u32)> {
    match &b[12..16] {
        b"VP8X" => Some((
            1 + u32::from_le_bytes([b[24], b[25], b[26], 0]),
            1 + u32::from_le_bytes([b[27], b[28], b[29], 0]),
        )),
        b"VP8 " if &b[23..26] == b"\x9d\x01\x2a" => Some((
            (u16::from_le_bytes([b[26], b[27]]) & 0x3fff) as u32,
            (u16::from_le_bytes([b[28], b[29]]) & 0x3fff) as u32,
        )),
        b"VP8L" if b[20] == 0x2f => Some((
            1 + u32::from(b[21]) + ((u32::from(b[22]) & 0x3f) << 8),
            1 + (u32::from(b[22]) >> 6)
                + (u32::from(b[23]) << 2)
                + ((u32::from(b[24]) & 0x0f) << 10),
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use renovel_domain::RewritePatch;
    use renovel_text::split::{SplitOptions, preview};
    use tempfile::TempDir;

    fn fixture() -> (
        TempDir,
        Arc<Storage>,
        IllustrationService,
        EntityId,
        EntityId,
        EntityId,
    ) {
        let dir = TempDir::new().unwrap();
        let storage =
            Arc::new(Storage::open(dir.path().join("book.db"), dir.path().join("blobs")).unwrap());
        let project = storage.create_project("测试作品").unwrap();
        let source = storage.create_source(project.id).unwrap();
        let text = "第一章\n甲在庭院读书。\n第二章\n甲与乙在山间散步。";
        let revision = storage
            .append_source_revision(source.id, 0, text.as_bytes(), "UTF-8")
            .unwrap();
        let split = preview(text, &SplitOptions::default())
            .unwrap()
            .confirm()
            .unwrap();
        let saved = storage
            .append_split_revision(
                source.id,
                1,
                "test-split",
                "{}",
                &serde_json::to_vec(&split).unwrap(),
                split.nodes.len() as i64,
                split.chapter_count as i64,
            )
            .unwrap();
        let index = storage.split_chapter_index(&saved.node_blob_hash).unwrap();
        let specs = index
            .iter()
            .map(|c| renovel_storage::SummaryChapterSpec {
                chapter_id: c.id.clone(),
                chapter_order: c.order as i64,
                source_hash: c.source_hash.clone(),
            })
            .collect::<Vec<_>>();
        let run = storage
            .start_summary_run(
                project.id,
                source.id,
                1,
                1,
                &revision.working_blob_hash,
                "test",
                "{}",
                "test-run",
                &specs,
            )
            .unwrap();
        for c in index.iter() {
            let task = storage.get_summary_chapter_by_id(run.id, &c.id).unwrap();
            let body = storage.read_split_chapter_text(c).unwrap();
            let quote = body.lines().nth(1).unwrap();
            let summary = if c.order == 0 {
                json!({"characters":["甲：旅行者","甲：同一人重复提及"],"keyEvents":["读书"],"plot":"甲在庭院安静读书。"})
            } else {
                json!({"characters":["甲：旅行者","乙：同伴","丙：向导","丁：船长","戊：商人","己：学者","庚：医者"],"keyEvents":["散步"],"plot":"两人走过山间。"})
            };
            let identification = json!({"sourceHash":c.source_hash,"scenes":[{"categoryId":"scene","startParagraphId":"p2","endParagraphId":"p2","startQuote":quote,"endQuote":quote,"evidence":"人物活动"}]});
            storage
                .append_summary_revision(
                    task.id,
                    if c.order == 0 {
                        "completed"
                    } else {
                        "succeeded"
                    },
                    "succeeded",
                    "succeeded",
                    Some(&summary.to_string()),
                    Some(&identification.to_string()),
                    None,
                    None,
                    true,
                )
                .unwrap();
        }
        storage.reconcile_summary_run(run.id).unwrap();
        let model = storage
            .create_model(
                "custom_image",
                "gpt-image-2",
                "Images",
                r#"{"protocol":"openai_images","modelKind":"image"}"#,
            )
            .unwrap();
        let service = IllustrationService::new(storage.clone());
        service.refresh_characters(project.id).unwrap();
        (dir, storage, service, project.id, source.id, model.id)
    }
    fn png() -> Vec<u8> {
        let hex = "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000b49444154789c636000020000050001a5f645400000000049454e44ae426082";
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect()
    }
    #[test]
    fn scene_metadata_keeps_source_heading_and_template_category_name() {
        let (_dir, storage, service, project, _, _) = fixture();
        let settings = storage.get_or_create_project_settings(project).unwrap();
        storage
            .save_project_settings(
                project,
                settings.revision,
                "{}",
                "{}",
                r#"{"templateDocument":{"identification":{"categories":[{"id":"scene","name":"亲吻场景"}]}}}"#,
                "{}",
                &[],
            )
            .unwrap();
        let scene = service.list_scenes(project, None).unwrap().remove(0);
        assert_eq!(scene.chapter_title.as_deref(), Some("第一章"));
        assert_eq!(scene.category_name.as_deref(), Some("亲吻场景"));
    }
    #[test]
    fn invalid_cover_crop_never_partially_changes_the_cover() {
        let (_dir, storage, service, project, _, _) = fixture();
        let first = asset(&storage, project, "cover", None, None);
        let second = asset(&storage, project, "cover", None, None);
        let crop = json!({"x":0.2,"y":0.8,"scale":1.5});
        service
            .set_project_cover_with_crop(project, Some(first.id), Some(crop.clone()))
            .unwrap();
        assert!(
            service
                .set_project_cover_with_crop(
                    project,
                    Some(second.id),
                    Some(json!({"x":2,"y":0.5,"scale":1}))
                )
                .is_err()
        );
        assert_eq!(service.get_cover(project).unwrap().unwrap().id, first.id);
        assert_eq!(service.get_cover_crop(project).unwrap(), crop);
        service
            .set_project_cover_with_crop(
                project,
                Some(second.id),
                Some(json!({"x":0.6,"y":0.4,"scale":2})),
            )
            .unwrap();
        assert_eq!(service.get_cover(project).unwrap().unwrap().id, second.id);
        assert_eq!(service.get_cover_crop(project).unwrap()["scale"], 2.0);
    }
    #[test]
    fn unknown_jobs_hold_references_until_explicit_abandonment() {
        let (_dir, storage, service, project, _, model) = fixture();
        let reference = asset(&storage, project, "cover", None, None);
        let mut request = input(project);
        request.mode = "image_to_image".into();
        request.style_id = None;
        request.reference_asset_ids = vec![reference.id];
        request.unknown_style_confirmed = true;
        let job = service.create_job(job_request(request, model)).unwrap();
        assert!(service.abandon_job(job.id).is_err());
        service.mark_job_sent(job.id).unwrap();
        assert_eq!(service.cancel_job(job.id).unwrap().status, "unknown");
        assert_eq!(service.cancel_job(job.id).unwrap().status, "unknown");
        assert!(service.delete_asset(project, reference.id).is_err());
        assert_eq!(service.abandon_job(job.id).unwrap().status, "abandoned");
        assert_eq!(service.abandon_job(job.id).unwrap().status, "abandoned");
        assert!(service.list_jobs(project).unwrap().is_empty());
        assert_eq!(
            service
                .get_visible_job(project, job.id)
                .unwrap_err()
                .status_code(),
            404
        );
        assert_eq!(service.get_job(job.id).unwrap().status, "abandoned");
        service.delete_asset(project, reference.id).unwrap();
        assert!(storage.read_blob(&reference.blob_hash).is_err());
    }
    #[test]
    fn deleted_generation_history_is_unavailable_for_replay_or_draft_reuse_but_keeps_its_cover() {
        let (_dir, _storage, service, project, _, model) = fixture();
        let input = input(project);
        let context = service.prepare_prompt_context(input.clone()).unwrap();
        let draft = service
            .save_prompt_draft(PromptDraftRequest {
                input: input.clone(),
                draft_key: "delete-visible-history".into(),
                expected_revision: 0,
                generated_prompt: "A quiet landscape".into(),
                effective_prompt: "A quiet landscape".into(),
                context,
            })
            .unwrap();
        let mut request = job_request(input, model);
        request.prompt_draft_id = Some(draft.id);
        request.effective_prompt = draft.effective_prompt.clone();
        let job = service.create_job(request.clone()).unwrap();
        service.mark_job_sent(job.id).unwrap();
        let cover = service
            .complete_job(
                job.id,
                GeneratedImage {
                    bytes: png(),
                    mime_type: "image/png".into(),
                    width: 1,
                    height: 1,
                    provenance: json!({}),
                },
            )
            .unwrap();
        service.set_cover(project, Some(cover.id)).unwrap();
        let complete = service.get_job(job.id).unwrap();
        let result = service
            .delete_job_history(ImageHistoryDeleteRequest {
                jobs: vec![ImageHistoryDeleteSelection {
                    project_id: project,
                    job_id: job.id,
                    expected_status: complete.status,
                    expected_updated_at: complete.updated_at,
                }],
                batches: Vec::new(),
            })
            .unwrap();
        assert_eq!(result.deleted_job_ids, vec![job.id]);
        assert_eq!(result.deleted_prompt_draft_ids, vec![draft.id]);
        assert!(service.list_jobs(project).unwrap().is_empty());
        assert!(service.list_prompt_drafts(project).unwrap().is_empty());
        assert_eq!(
            service
                .get_visible_job(project, job.id)
                .unwrap_err()
                .status_code(),
            404
        );
        assert_eq!(
            service
                .get_prompt_draft(draft.id)
                .unwrap_err()
                .status_code(),
            404
        );
        assert_eq!(
            service
                .existing_job_for_request(&request)
                .unwrap_err()
                .status_code(),
            409
        );
        assert_eq!(
            service
                .create_job(request.clone())
                .unwrap_err()
                .status_code(),
            409
        );
        request.request_id = EntityId::new_v4().to_string();
        assert_eq!(service.create_job(request).unwrap_err().status_code(), 404);
        assert_eq!(service.get_cover(project).unwrap().unwrap().id, cover.id);
        assert_eq!(service.asset_bytes(project, cover.id).unwrap(), png());
    }
    #[test]
    fn confirmed_merge_keeps_the_source_index_valid_across_refresh_and_reopen() {
        let (dir, storage, service, project, _, _) = fixture();
        let characters = service.character_index(project).unwrap();
        let target = characters.iter().find(|c| c.name == "甲").unwrap();
        let source = characters.iter().find(|c| c.name == "乙").unwrap();
        let signature = storage
            .illustration_character_index_signature(project)
            .unwrap();
        let split = storage.get_source_for_project(project).unwrap();
        let split = storage
            .get_split_revision(split.id, split.current_split_revision)
            .unwrap();
        let blob = dir.path().join("blobs").join(split.node_blob_hash);
        // Confirming identities must not need to re-read unchanged source text.
        std::fs::rename(&blob, blob.with_extension("held")).unwrap();
        service
            .merge_character(
                project,
                source.id,
                CharacterMergeRequest {
                    target_character_id: target.id,
                    expected_source_revision: source.revision,
                    expected_target_revision: target.revision,
                },
            )
            .unwrap();
        assert_eq!(
            storage
                .illustration_character_index_signature(project)
                .unwrap(),
            signature
        );
        assert_eq!(service.refresh_characters(project).unwrap().total, 6);
        let merged = service
            .character_index(project)
            .unwrap()
            .into_iter()
            .find(|c| c.id == target.id)
            .unwrap();
        assert_eq!(merged.appearance_chapters, 2);
        assert!(merged.aliases.contains(&source.name));
        let reopened =
            Arc::new(Storage::open(dir.path().join("book.db"), dir.path().join("blobs")).unwrap());
        assert_eq!(
            IllustrationService::new(reopened)
                .refresh_characters(project)
                .unwrap()
                .total,
            6
        );
    }

    #[test]
    fn character_index_cache_survives_reopen_and_invalidates_for_new_summaries() {
        let (dir, storage, service, project, _, _) = fixture();
        let baseline = storage
            .illustration_character_index_signature(project)
            .unwrap()
            .unwrap();
        let source = storage.get_source_for_project(project).unwrap();
        let split = storage
            .get_split_revision(source.id, source.current_split_revision)
            .unwrap();
        let source_blob_path = dir.path().join("blobs").join(&split.node_blob_hash);
        let source_bytes = std::fs::read(&source_blob_path).unwrap();
        // A matching index must not need to read the split blob, even after restart.
        std::fs::rename(&source_blob_path, source_blob_path.with_extension("held")).unwrap();
        let reopened =
            Arc::new(Storage::open(dir.path().join("book.db"), dir.path().join("blobs")).unwrap());
        let reloaded = IllustrationService::new(reopened);
        assert_eq!(reloaded.refresh_characters(project).unwrap().total, 7);
        std::fs::write(&source_blob_path, source_bytes).unwrap();
        let run = storage.list_summary_runs(project).unwrap().remove(0);
        let task = storage.list_summary_chapters(run.id).unwrap().remove(0);
        storage
            .append_summary_revision(
                task.id,
                "succeeded",
                "succeeded",
                "succeeded",
                Some(
                    &json!({"characters":["新增：新角色"],"keyEvents":[],"plot":"更新"})
                        .to_string(),
                ),
                None,
                None,
                None,
                true,
            )
            .unwrap();
        assert_ne!(
            storage
                .illustration_character_source_signature(project)
                .unwrap(),
            baseline
        );
        assert_eq!(service.refresh_characters(project).unwrap().total, 8);
        assert_eq!(
            storage
                .illustration_character_index_signature(project)
                .unwrap()
                .unwrap(),
            storage
                .illustration_character_source_signature(project)
                .unwrap()
        );
    }
    fn asset(
        storage: &Storage,
        project_id: EntityId,
        purpose: &str,
        target: Option<String>,
        style: Option<&str>,
    ) -> ImageAsset {
        storage
            .store_image_asset(
                &ImageAssetRequest {
                    project_id,
                    purpose: purpose.into(),
                    target_id: target,
                    mime_type: "image/png".into(),
                    width: 1,
                    height: 1,
                    requested_size: None,
                    origin_style_group: style.map(str::to_owned),
                    prompt_draft_id: None,
                    provenance: json!({}),
                },
                &png(),
            )
            .unwrap()
    }
    fn input(project_id: EntityId) -> IllustrationInput {
        IllustrationInput {
            project_id,
            purpose: "cover".into(),
            target_id: None,
            mode: "text_to_image".into(),
            style_id: Some("japanese_anime".into()),
            requested_size: "1536x1024".into(),
            resolution: None,
            reference_asset_ids: Vec::new(),
            participant_character_ids: Vec::new(),
            unknown_style_confirmed: false,
            user_instructions: "保留背景山脉".into(),
            context_revision: None,
        }
    }
    fn job_request(input: IllustrationInput, model_id: EntityId) -> ImageJobRequest {
        ImageJobRequest {
            input,
            request_id: EntityId::new_v4().to_string(),
            model_id,
            model_revision: 999,
            effective_prompt: "A quiet mountain landscape".into(),
            prompt_draft_id: None,
            reference_bindings: Vec::new(),
            parameters: json!({"remoteModelId":"untrusted"}),
        }
    }
    fn scene_input(
        service: &IllustrationService,
        project_id: EntityId,
        participants: Vec<EntityId>,
    ) -> IllustrationInput {
        let scene = service
            .list_scenes(project_id, None)
            .unwrap()
            .into_iter()
            .find(|scene| {
                participants
                    .iter()
                    .all(|id| scene.candidate_character_ids.contains(id))
            })
            .unwrap();
        service
            .save_scene_draft(SceneDraftRequest {
                project_id,
                scene_id: scene.id.clone(),
                expected_revision: 0,
                description: "庭院景色".into(),
                character_ids: participants.clone(),
                characters_confirmed: true,
            })
            .unwrap();
        IllustrationInput {
            purpose: "scene".into(),
            target_id: Some(scene.id),
            participant_character_ids: participants,
            ..input(project_id)
        }
    }

    #[test]
    fn scene_prompt_keeps_confirmed_participants_and_events_without_chapter_roster() {
        let (_dir, _storage, service, project, _, _) = fixture();
        let characters = service.character_index(project).unwrap();
        let participants = ["甲", "乙"]
            .into_iter()
            .map(|name| {
                characters
                    .iter()
                    .find(|character| character.name == name)
                    .unwrap()
                    .id
            })
            .collect();
        let scene = scene_input(&service, project, participants);
        let context = service.prepare_prompt_context(scene).unwrap();
        assert!(context.material.contains("Participant 甲:"));
        assert!(context.material.contains("Participant 乙:"));
        assert!(context.material.contains("甲与乙在山间散步。"));
        assert!(context.material.contains("Events: 散步"));
        assert!(context.material.contains("Plot: 两人走过山间。"));
        assert!(!context.material.contains("Characters:"));
        assert!(!context.material.contains("丙：向导"));
        assert!(!context.material.contains("丁：船长"));
        assert_eq!(context.included_chapters, 1);
        assert_eq!(context.source_references.len(), 1);
        assert!(context.material.chars().count() <= 12_000);

        let cover = service.prepare_prompt_context(input(project)).unwrap();
        assert!(cover.material.contains("Characters:"));
        assert!(cover.material.contains("丙：向导"));
    }

    #[test]
    fn parenthetical_character_descriptions_remain_available_to_prompt_selection() {
        let (_dir, storage, service, project, _, _) = fixture();
        let run = storage.list_summary_runs(project).unwrap().remove(0);
        let task = storage
            .list_summary_chapters(run.id)
            .unwrap()
            .into_iter()
            .find(|task| task.chapter_order == 0)
            .unwrap();
        let previous = storage.current_summary_revision(task.id).unwrap().unwrap();
        let summary = json!({"characters":["甲（男，与乙一同旅行）：原始第一章角色资料","乙：伙伴"],"keyEvents":["原始角色资料事件"],"plot":"甲与乙在山间散步。"});
        storage
            .append_summary_revision(
                task.id,
                "succeeded",
                "succeeded",
                "succeeded",
                Some(&summary.to_string()),
                previous.identification_json.as_deref(),
                None,
                None,
                true,
            )
            .unwrap();
        service.refresh_characters(project).unwrap();
        let characters = service.character_index(project).unwrap();
        // Unlabeled qualifiers are retained as identity distinctions. Select
        // this chapter's qualified record, not the separate bare-name record.
        let character = characters
            .iter()
            .find(|character| character.name == "甲(男,与乙一同旅行)")
            .unwrap();
        assert!(
            characters
                .iter()
                .any(|other| other.name == "甲" && other.id != character.id)
        );
        assert_eq!(character.appearance_chapters, 1);
        assert!(
            !character
                .aliases
                .iter()
                .any(|name| name.contains("一同旅行"))
        );
        let request = IllustrationInput {
            purpose: "character".into(),
            target_id: Some(character.id.to_string()),
            ..input(project)
        };
        let legacy = service.prepare_prompt_context(request.clone()).unwrap();
        let budgeted = service
            .prepare_prompt_context_with_budget(request, 6000)
            .unwrap();
        for context in [legacy, budgeted] {
            assert!(
                context
                    .source_references
                    .iter()
                    .any(|source| source.chapter_id.as_deref() == Some(task.chapter_id.as_str()))
            );
            assert!(context.material.contains("原始角色资料事件"));
        }
        assert_eq!(
            storage
                .current_summary_revision(task.id)
                .unwrap()
                .unwrap()
                .summary_json,
            Some(summary.to_string())
        );
    }

    #[test]
    fn summary_alias_refresh_unifies_scene_choices_and_old_ids_without_replaying_generation() {
        let (_dir, storage, service, project, _, model) = fixture();
        let lead = service
            .character_index(project)
            .unwrap()
            .into_iter()
            .find(|c| c.name == "甲")
            .unwrap();
        storage
            .refresh_illustration_characters(
                project,
                &[CharacterObservation {
                    name: "阿甲".into(),
                    description: "Alias observed before identity was known".into(),
                    chapter_id: "legacy-chapter".into(),
                    chapter_order: 10,
                    summary_revision_id: EntityId::new_v4(),
                }],
                2,
            )
            .unwrap();
        let alias = service
            .character_index(project)
            .unwrap()
            .into_iter()
            .find(|c| c.name == "阿甲")
            .unwrap();
        let original = asset(
            &storage,
            project,
            "character",
            Some(lead.id.to_string()),
            Some("japanese_anime"),
        );
        let alias_portrait = asset(
            &storage,
            project,
            "character",
            Some(alias.id.to_string()),
            Some("japanese_anime"),
        );
        let old_input = IllustrationInput {
            purpose: "character".into(),
            target_id: Some(alias.id.to_string()),
            mode: "image_to_image".into(),
            style_id: None,
            reference_asset_ids: vec![alias_portrait.id],
            ..input(project)
        };
        let old_request = job_request(old_input, model);
        let old_job = service.create_job(old_request.clone()).unwrap();
        service.mark_job_sent(old_job.id).unwrap();
        let frozen_request = serde_json::to_value(&old_job.request).unwrap();
        let run = storage.list_summary_runs(project).unwrap().remove(0);
        let task = storage
            .list_summary_chapters(run.id)
            .unwrap()
            .into_iter()
            .find(|c| c.chapter_order == 0)
            .unwrap();
        let previous = storage.current_summary_revision(task.id).unwrap().unwrap();
        let summary = json!({"characters":["甲（化名“阿甲”）：旅行者","阿甲：同一人"],"keyEvents":["读书"],"plot":"甲在庭院读书。"});
        storage
            .append_summary_revision(
                task.id,
                "succeeded",
                "succeeded",
                "succeeded",
                Some(&summary.to_string()),
                previous.identification_json.as_deref(),
                None,
                None,
                true,
            )
            .unwrap();

        let first_page = service.refresh_characters(project).unwrap();
        assert_eq!(first_page.total, 7);
        assert_eq!(first_page.page_size, 5);
        assert_eq!(first_page.items.len(), 5);
        assert_eq!(service.list_characters(project, 2).unwrap().items.len(), 2);
        let current = service.character_index(project).unwrap();
        let lead = current.iter().find(|c| c.id == lead.id).unwrap();
        assert_eq!(lead.appearance_chapters, 2);
        assert_eq!(lead.appearance_probability, 1.0);
        assert_eq!(lead.primary_portrait_asset_id, Some(original.id));
        assert_eq!(
            service.character_redirects(project).unwrap().get(&alias.id),
            Some(&lead.id)
        );
        assert_eq!(service.refresh_characters(project).unwrap(), first_page);
        assert_eq!(
            service
                .existing_job_for_request(&old_request)
                .unwrap()
                .unwrap()
                .id,
            old_job.id
        );
        let mut resolved_replay = old_request.clone();
        resolved_replay.input.target_id = Some(lead.id.to_string());
        assert_eq!(
            service
                .existing_job_for_request(&resolved_replay)
                .unwrap()
                .unwrap()
                .id,
            old_job.id
        );
        let completed = service
            .complete_job(
                old_job.id,
                GeneratedImage {
                    bytes: png(),
                    mime_type: "image/png".into(),
                    width: 1,
                    height: 1,
                    provenance: json!({}),
                },
            )
            .unwrap();
        assert_eq!(completed.target_id, Some(lead.id.to_string()));
        assert_eq!(
            serde_json::to_value(service.get_job(old_job.id).unwrap().request).unwrap(),
            frozen_request
        );
        assert_eq!(
            service
                .list_assets(
                    project,
                    ImageAssetFilter {
                        purpose: Some("character".into()),
                        target_id: Some(alias.id.to_string())
                    }
                )
                .unwrap()
                .len(),
            3
        );

        let scene = service.list_scenes(project, None).unwrap().remove(0);
        assert_eq!(scene.candidate_character_ids, vec![lead.id]);
        service
            .save_scene_draft(SceneDraftRequest {
                project_id: project,
                scene_id: scene.id.clone(),
                expected_revision: 0,
                description: "Preserve the drawing requirement".into(),
                character_ids: vec![alias.id],
                characters_confirmed: true,
            })
            .unwrap();
        let request = job_request(
            IllustrationInput {
                purpose: "scene".into(),
                target_id: Some(scene.id),
                mode: "image_to_image".into(),
                style_id: None,
                reference_asset_ids: vec![alias_portrait.id],
                participant_character_ids: vec![alias.id],
                ..input(project)
            },
            model,
        );
        let new_job = service.create_job(request.clone()).unwrap();
        assert_eq!(
            new_job.request.input.participant_character_ids,
            vec![lead.id]
        );
        assert_eq!(
            new_job.request.reference_bindings[0].character_id,
            Some(lead.id)
        );
        assert_eq!(
            new_job.request.reference_bindings[0].asset_id,
            alias_portrait.id
        );
        assert_eq!(service.create_job(request).unwrap().id, new_job.id);
        assert_eq!(service.list_jobs(project).unwrap().len(), 2);
        let mut duplicate = new_job.request.clone();
        duplicate.request_id = EntityId::new_v4().to_string();
        duplicate.input.participant_character_ids = vec![lead.id, alias.id];
        assert!(matches!(
            service.create_job(duplicate),
            Err(IllustrationError::Conflict(_))
        ));
    }

    #[test]
    fn manual_merge_resolves_an_alias_without_portraits_to_the_target_library_for_scene_edits() {
        let (_dir, storage, service, project, _, model) = fixture();
        let characters = service.character_index(project).unwrap();
        let target = characters
            .iter()
            .find(|character| character.name == "甲")
            .unwrap();
        let source = characters
            .iter()
            .find(|character| character.name == "乙")
            .unwrap();
        let portrait = asset(
            &storage,
            project,
            "character",
            Some(target.id.to_string()),
            Some("japanese_anime"),
        );
        assert!(
            service
                .list_assets(
                    project,
                    ImageAssetFilter {
                        purpose: Some("character".into()),
                        target_id: Some(source.id.to_string())
                    }
                )
                .unwrap()
                .is_empty()
        );
        let original_job = service
            .create_job(job_request(
                IllustrationInput {
                    purpose: "character".into(),
                    target_id: Some(source.id.to_string()),
                    ..input(project)
                },
                model,
            ))
            .unwrap();
        service.mark_job_sent(original_job.id).unwrap();
        let frozen = serde_json::to_value(&original_job.request).unwrap();
        let scene = service
            .list_scenes(project, None)
            .unwrap()
            .into_iter()
            .find(|scene| scene.candidate_character_ids.contains(&source.id))
            .unwrap();
        service
            .save_scene_draft(SceneDraftRequest {
                project_id: project,
                scene_id: scene.id.clone(),
                expected_revision: 0,
                description: "Keep the scene and both names as the same confirmed person".into(),
                character_ids: vec![target.id, source.id],
                characters_confirmed: true,
            })
            .unwrap();

        let current_target = service
            .character_index(project)
            .unwrap()
            .into_iter()
            .find(|character| character.id == target.id)
            .unwrap();
        let merged = service
            .merge_character(
                project,
                source.id,
                CharacterMergeRequest {
                    target_character_id: target.id,
                    expected_source_revision: source.revision,
                    expected_target_revision: current_target.revision,
                },
            )
            .unwrap();
        assert_eq!(merged.id, target.id);
        assert_eq!(merged.primary_portrait_asset_id, Some(portrait.id));
        assert!(merged.aliases.contains(&source.name));
        assert_eq!(merged.appearance_chapters, 2);
        let current_scene = service
            .list_scenes(project, None)
            .unwrap()
            .into_iter()
            .find(|value| value.id == scene.id)
            .unwrap();
        assert_eq!(current_scene.candidate_character_ids, vec![target.id]);
        let draft = current_scene.draft.unwrap();
        assert_eq!(draft.character_ids, vec![target.id]);
        assert!(!draft.characters_confirmed);
        service
            .save_scene_draft(SceneDraftRequest {
                project_id: project,
                scene_id: scene.id.clone(),
                expected_revision: draft.revision,
                description: draft.description,
                character_ids: vec![source.id],
                characters_confirmed: true,
            })
            .unwrap();
        let edit = service
            .create_job(job_request(
                IllustrationInput {
                    purpose: "scene".into(),
                    target_id: Some(scene.id),
                    mode: "image_to_image".into(),
                    style_id: None,
                    participant_character_ids: vec![source.id],
                    reference_asset_ids: vec![portrait.id],
                    ..input(project)
                },
                model,
            ))
            .unwrap();
        assert_eq!(
            edit.request.input.participant_character_ids,
            vec![target.id]
        );
        assert_eq!(
            edit.request.reference_bindings[0].character_id,
            Some(target.id)
        );
        assert_eq!(edit.request.reference_bindings[0].asset_id, portrait.id);
        let late = service
            .complete_job(
                original_job.id,
                GeneratedImage {
                    bytes: png(),
                    mime_type: "image/png".into(),
                    width: 1,
                    height: 1,
                    provenance: json!({}),
                },
            )
            .unwrap();
        assert_eq!(late.target_id, Some(target.id.to_string()));
        assert_eq!(
            serde_json::to_value(service.get_job(original_job.id).unwrap().request).unwrap(),
            frozen
        );
        service.refresh_characters(project).unwrap();
        assert_eq!(
            service
                .character_redirects(project)
                .unwrap()
                .get(&source.id),
            Some(&target.id)
        );
        assert_eq!(
            service
                .list_assets(
                    project,
                    ImageAssetFilter {
                        purpose: Some("character".into()),
                        target_id: Some(source.id.to_string())
                    }
                )
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn characters_use_chapter_presence_stable_identity_and_five_per_page() {
        let (_dir, _storage, service, project, _, _) = fixture();
        let first = service.list_characters(project, 1).unwrap();
        assert_eq!(
            (
                first.total,
                first.page_size,
                first.items.len(),
                first.total_pages
            ),
            (7, 5, 5, 2)
        );
        assert_eq!(first.summarized_chapters, 2);
        let lead = &first.items[0];
        assert_eq!(
            (
                lead.name.as_str(),
                lead.appearance_chapters,
                lead.appearance_probability
            ),
            ("甲", 2, 1.0)
        );
        assert_eq!(service.list_characters(project, 2).unwrap().items.len(), 2);
        let id = lead.id;
        service
            .update_character(
                project,
                id,
                CharacterUpdate {
                    expected_revision: lead.revision,
                    name: "甲先生".into(),
                    aliases: vec!["阿甲".into()],
                    description: "成年旅行者".into(),
                    merge_character_ids: Vec::new(),
                },
            )
            .unwrap();
        service.refresh_characters(project).unwrap();
        let lead = service.list_characters(project, 1).unwrap().items.remove(0);
        assert_eq!(lead.id, id);
        assert_eq!(lead.appearance_chapters, 2);
        assert!(lead.aliases.contains(&"甲".into()));
    }
    #[test]
    fn scene_references_require_every_character_and_matching_style() {
        let (_dir, storage, service, project, _, _) = fixture();
        let chars = service.character_index(project).unwrap();
        let participants = ["甲", "乙"]
            .map(|name| chars.iter().find(|c| c.name == name).unwrap().id)
            .to_vec();
        let mut input = scene_input(&service, project, participants.clone());
        input.mode = "image_to_image".into();
        input.style_id = None;
        let a = asset(
            &storage,
            project,
            "character",
            Some(participants[0].to_string()),
            Some("japanese_anime"),
        );
        let b = asset(
            &storage,
            project,
            "character",
            Some(participants[1].to_string()),
            Some("photorealistic"),
        );
        input.reference_asset_ids = vec![a.id];
        assert_eq!(
            service.validate_input(&input).unwrap_err().status_code(),
            409
        );
        input.reference_asset_ids.push(b.id);
        assert_eq!(
            service.validate_input(&input).unwrap_err().status_code(),
            409
        );
        let b = asset(
            &storage,
            project,
            "character",
            Some(participants[1].to_string()),
            Some("japanese_anime"),
        );
        input.reference_asset_ids[1] = b.id;
        let refs = service.validate_input(&input).unwrap();
        assert_eq!((refs[0].ordinal, refs[1].ordinal), (1, 2));
        assert_eq!(refs[1].character_id, Some(participants[1]));
        input.reference_asset_ids.swap(0, 1);
        assert!(service.validate_input(&input).is_err());
    }

    #[test]
    fn batch_prompt_context_accepts_unconfirmed_scene_candidates_in_both_modes() {
        let (_dir, storage, service, project, _, _) = fixture();
        let character = service
            .character_index(project)
            .unwrap()
            .into_iter()
            .find(|value| value.name == "甲")
            .unwrap();
        let confirmed = scene_input(&service, project, vec![character.id]);
        let scene_id = confirmed.target_id.clone().unwrap();
        let current = service
            .list_scenes(project, None)
            .unwrap()
            .into_iter()
            .find(|scene| scene.id == scene_id)
            .unwrap();
        service
            .save_scene_draft(SceneDraftRequest {
                project_id: project,
                scene_id: scene_id.clone(),
                expected_revision: current.draft.unwrap().revision,
                description: "保留场景中的庭院景色".into(),
                character_ids: vec![character.id],
                characters_confirmed: false,
            })
            .unwrap();

        let mut text = confirmed.clone();
        text.participant_character_ids.clear();
        let strict_error = service.prepare_prompt_context(text.clone()).unwrap_err();
        assert_eq!(strict_error.status_code(), 409);
        let text_context = service
            .prepare_batch_prompt_context_with_budget(text.clone(), 6_000)
            .unwrap();
        assert!(text_context.material.contains("保留场景中的庭院景色"));
        let text_draft = service
            .save_batch_prompt_draft(PromptDraftRequest {
                input: text,
                draft_key: "batch-unconfirmed-text".into(),
                expected_revision: 0,
                generated_prompt: "一处安全的庭院场景".into(),
                effective_prompt: "一处安全的庭院场景".into(),
                context: text_context,
            })
            .unwrap();
        assert_eq!(
            text_draft.context.template_version,
            "illustration-prompt-v5"
        );

        let mut image = confirmed;
        image.mode = "image_to_image".into();
        image.style_id = None;
        image.unknown_style_confirmed = true;
        let portrait = asset(
            &storage,
            project,
            "character",
            Some(character.id.to_string()),
            Some("japanese_anime"),
        );
        image.reference_asset_ids = vec![portrait.id];
        let image_context = service
            .prepare_batch_prompt_context_with_budget(image, 6_000)
            .unwrap();
        assert_eq!(image_context.references.len(), 1);
        assert!(image_context.material.contains("Participant 甲:"));
    }

    #[test]
    fn scene_candidates_use_the_exact_window_and_aliases_and_require_legacy_reselection() {
        let (_dir, storage, service, project, _, model) = fixture();
        let characters = service.character_index(project).unwrap();
        let lead = characters.iter().find(|c| c.name == "甲").unwrap();
        let companion = characters.iter().find(|c| c.name == "乙").unwrap();
        let scenes = service.list_scenes(project, None).unwrap();
        assert_eq!(scenes[0].candidate_character_ids, vec![lead.id]);
        assert_eq!(
            scenes[1].candidate_character_ids,
            vec![lead.id, companion.id]
        );
        service
            .update_character(
                project,
                lead.id,
                CharacterUpdate {
                    expected_revision: lead.revision,
                    name: "甲先生".into(),
                    aliases: vec![],
                    description: lead.description.clone(),
                    merge_character_ids: vec![],
                },
            )
            .unwrap();
        // Renaming preserves the original spelling as an alias; matching does
        // not expand to the other five people named only in the chapter summary.
        assert_eq!(
            service.list_scenes(project, None).unwrap()[0].candidate_character_ids,
            vec![lead.id]
        );
        let scene = &scenes[0];
        let legacy = IllustrationSceneDraft {
            project_id: project,
            scene_id: scene.id.clone(),
            source: scene.source.clone(),
            description: "Existing description".into(),
            character_ids: vec![companion.id],
            characters_confirmed: true,
            revision: 1,
        };
        storage.save_illustration_scene_draft(&legacy, 0).unwrap();
        let returned = service.list_scenes(project, None).unwrap().remove(0);
        assert!(returned.participant_selection_required);
        assert_eq!(returned.draft.unwrap().character_ids, vec![companion.id]);
        let invalid_input = IllustrationInput {
            purpose: "scene".into(),
            target_id: Some(scene.id.clone()),
            participant_character_ids: vec![companion.id],
            ..input(project)
        };
        assert_eq!(
            service
                .prepare_prompt_context(invalid_input.clone())
                .unwrap_err()
                .status_code(),
            409
        );
        assert_eq!(
            service
                .create_job(job_request(invalid_input, model))
                .unwrap_err()
                .status_code(),
            409
        );
        let mut update = SceneDraftRequest {
            project_id: project,
            scene_id: scene.id.clone(),
            expected_revision: 1,
            description: legacy.description,
            character_ids: vec![companion.id],
            characters_confirmed: true,
        };
        assert_eq!(
            service
                .save_scene_draft(update.clone())
                .unwrap_err()
                .status_code(),
            409
        );
        update.character_ids = vec![lead.id];
        service.save_scene_draft(update).unwrap();
        assert!(!service.list_scenes(project, None).unwrap()[0].participant_selection_required);

        let mut short = lead.clone();
        short.name = "Ann".into();
        short.aliases = vec!["小安".into()];
        let mut long = companion.clone();
        long.name = "Anna".into();
        long.aliases.clear();
        let chapter_character_ids = character_mentions(
            "Anna meets 小安. Annual report.",
            &[short.clone(), long.clone()],
        );
        assert_eq!(
            scene_character_candidates(
                "Anna meets 小安. Annual report.",
                "",
                &chapter_character_ids,
                &[short.clone(), long.clone()]
            ),
            vec![long.id, short.id]
        );
        assert_eq!(
            scene_character_candidates("Annual report.", "", &[], &[short.clone(), long.clone()]),
            Vec::<EntityId>::new()
        );
        assert_eq!(
            scene_character_candidates("空房间没有人物。", "", &[], &[short, long]),
            Vec::<EntityId>::new()
        );
    }

    #[test]
    fn scene_candidates_include_source_backed_names_from_scene_evidence() {
        let (_dir, _storage, service, project, _, _) = fixture();
        let characters = service.character_index(project).unwrap();
        let lead = characters.iter().find(|c| c.name == "甲").unwrap();
        let companion = characters.iter().find(|c| c.name == "乙").unwrap();
        let chapter = "乙先救下甲。随后甲拒绝了联系方式。";
        let chapter_character_ids = character_mentions(chapter, &[lead.clone(), companion.clone()]);

        // The selected source range contains only 甲, while the scene
        // evidence refers to 乙 as the other participant.  Both names are
        // present in the immutable chapter, so the evidence can safely
        // recover the missing candidate without opening the project roster.
        assert_eq!(
            scene_character_candidates(
                "甲拒绝了联系方式。",
                "甲因乙救她时采取的联系方式而拒绝。",
                &chapter_character_ids,
                &[lead.clone(), companion.clone()]
            ),
            vec![lead.id, companion.id]
        );

        // Evidence alone cannot introduce a name absent from the source.
        assert_eq!(
            scene_character_candidates(
                "甲拒绝了联系方式。",
                "甲因丙救她时采取的联系方式而拒绝。",
                &chapter_character_ids,
                &[lead.clone(), companion.clone()]
            ),
            vec![lead.id]
        );
    }

    #[test]
    fn generated_portrait_deletion_clears_primary_and_keeps_frozen_job_history() {
        let (_dir, _storage, service, project, _, model) = fixture();
        let character = service.character_index(project).unwrap().remove(0);
        let input = IllustrationInput {
            purpose: "character".into(),
            target_id: Some(character.id.to_string()),
            ..input(project)
        };
        let job = service.create_job(job_request(input, model)).unwrap();
        service.mark_job_sent(job.id).unwrap();
        let asset = service
            .complete_job(
                job.id,
                GeneratedImage {
                    bytes: png(),
                    mime_type: "image/png".into(),
                    width: 1,
                    height: 1,
                    provenance: json!({}),
                },
            )
            .unwrap();
        assert_eq!(
            service
                .character_index(project)
                .unwrap()
                .into_iter()
                .find(|c| c.id == character.id)
                .unwrap()
                .primary_portrait_asset_id,
            Some(asset.id)
        );
        service.delete_asset(project, asset.id).unwrap();
        let history = service.get_job(job.id).unwrap();
        assert_eq!(history.status, "succeeded");
        assert_eq!(history.asset_id, None);
        assert_eq!(
            serde_json::to_value(history.request).unwrap(),
            serde_json::to_value(job.request).unwrap()
        );
        assert_eq!(
            service
                .character_index(project)
                .unwrap()
                .into_iter()
                .find(|c| c.id == character.id)
                .unwrap()
                .primary_portrait_asset_id,
            None
        );
        service.delete_asset(project, asset.id).unwrap();
    }
    #[test]
    fn empty_character_scene_accepts_uploaded_reference_after_style_confirmation() {
        let (_dir, storage, service, project, _, _) = fixture();
        let mut input = scene_input(&service, project, vec![]);
        input.mode = "image_to_image".into();
        input.style_id = None;
        let image = asset(&storage, project, "scene", input.target_id.clone(), None);
        input.reference_asset_ids = vec![image.id];
        assert!(service.validate_input(&input).is_err());
        input.unknown_style_confirmed = true;
        assert_eq!(
            service.validate_input(&input).unwrap()[0].character_id,
            None
        );
    }
    #[test]
    fn draft_preserves_resolved_model_and_allows_final_prompt_edit_but_rejects_stale_context() {
        let (_dir, _storage, service, project, _, model) = fixture();
        let input = input(project);
        let mut context = service.prepare_prompt_context(input.clone()).unwrap();
        assert!(context.material.contains("测试作品"));
        assert!(context.material.chars().count() <= 12_000);
        let summary_model = EntityId::new_v4();
        context.model_id = Some(summary_model);
        context.model_revision = Some(7);
        context.template_version = "host-template-v2".into();
        let draft = service
            .save_prompt_draft(PromptDraftRequest {
                input: input.clone(),
                draft_key: "draft".into(),
                expected_revision: 0,
                generated_prompt: "Original generated prompt".into(),
                effective_prompt: "Original generated prompt".into(),
                context,
            })
            .unwrap();
        assert_eq!(draft.context.model_id, Some(summary_model));
        assert_eq!(draft.context.template_version, "host-template-v2");
        let mut request = job_request(input.clone(), model);
        request.prompt_draft_id = Some(draft.id);
        request.input.context_revision = Some(draft.context.context_hash.clone());
        request.effective_prompt = "User edited the final prompt".into();
        let job = service.create_job(request.clone()).unwrap();
        assert_eq!(job.request.effective_prompt, request.effective_prompt);
        assert_eq!(job.request.parameters["remoteModelId"], "gpt-image-2");
        assert_eq!(job.request.model_revision, 1);
        request.input.requested_size = "1024x1536".into();
        // Size is frozen in v4 prompt context as well as image job intent.
        assert_eq!(
            service
                .create_job(request.clone())
                .unwrap_err()
                .status_code(),
            409
        );
        request.request_id = EntityId::new_v4().to_string();
        assert_eq!(
            service
                .create_job(request.clone())
                .unwrap_err()
                .status_code(),
            409
        );
        request.request_id = EntityId::new_v4().to_string();
        request.input.requested_size = input.requested_size.clone();
        request.input.style_id = Some("korean_manhwa".into());
        assert_eq!(service.create_job(request).unwrap_err().status_code(), 409);
        let mut long = input;
        long.user_instructions = "必需信息".repeat(3000);
        assert_eq!(
            service
                .prepare_prompt_context(long)
                .unwrap_err()
                .status_code(),
            400
        );
    }

    #[test]
    fn legacy_v4_v5_drafts_and_new_frozen_budgets_keep_edit_and_generation_compatibility() {
        let (_dir, storage, service, project, _, model) = fixture();
        for (index, version) in [
            "illustration-draft-v4",
            "illustration-draft-v5",
            "illustration-draft-v5",
        ]
        .iter()
        .enumerate()
        {
            let input = input(project);
            let mut context = if index == 2 {
                service
                    .prepare_prompt_context_with_budget(input.clone(), 4_500)
                    .unwrap()
            } else {
                service.prepare_prompt_context(input.clone()).unwrap()
            };
            context.template_version = (*version).into();
            if index > 0 {
                let before = "保持清晰的画面层次。";
                let after = "检查人物名单与服装。";
                context.prompt_template = Some(IllustrationPromptTemplateSnapshot {
                    id: EntityId::new_v4(),
                    revision: 1,
                    hash: sha256_hex(
                        json!({"snapshotVersion":"illustration-system-template-v1",
                        "systemPrompt":before,"systemPromptAfter":after})
                        .to_string()
                        .as_bytes(),
                    ),
                    system_prompt: before.into(),
                    system_prompt_after: after.into(),
                    rewrite_context: String::new(),
                });
            }
            let first = service
                .save_prompt_draft(PromptDraftRequest {
                    input: input.clone(),
                    context: context.clone(),
                    draft_key: format!("compatible-{index}"),
                    expected_revision: 0,
                    generated_prompt: "保留人物与自然光线。".into(),
                    effective_prompt: "保留人物与自然光线。".into(),
                })
                .unwrap();
            let config = storage.get_global_config().unwrap();
            storage
                .save_global_config(
                    config.revision,
                    &json!({"defaults":{"illustrationPromptTemplateId":EntityId::new_v4()}})
                        .to_string(),
                    "[]",
                )
                .unwrap();
            let edited = service
                .save_prompt_draft(PromptDraftRequest {
                    input: input.clone(),
                    context: context.clone(),
                    draft_key: first.draft_key,
                    expected_revision: 1,
                    generated_prompt: first.generated_prompt,
                    effective_prompt: "保留人物与柔和日光。".into(),
                })
                .unwrap();
            assert_eq!(edited.revision, 2);
            assert_eq!(
                edited.context.material_budget,
                if index == 2 { Some(4_500) } else { None }
            );
            let mut request = job_request(input.clone(), model);
            request.prompt_draft_id = Some(edited.id);
            request.request_id = format!("compatibility-{index}");
            service.create_job(request.clone()).unwrap();
            request.request_id = format!("changed-size-{index}");
            request.input.requested_size = "1024x1024".into();
            assert_eq!(service.create_job(request).unwrap_err().status_code(), 409);
            if index == 2 {
                context.material_budget = Some(511);
                assert!(
                    service
                        .save_prompt_draft(PromptDraftRequest {
                            input,
                            context,
                            draft_key: "invalid-frozen-budget".into(),
                            expected_revision: 0,
                            generated_prompt: "不提交".into(),
                            effective_prompt: "不提交".into(),
                        })
                        .is_err()
                );
            }
        }
    }

    #[test]
    fn resolution_is_frozen_in_jobs_and_changes_prompt_and_request_identity() {
        let (_dir, _storage, service, project, _, model) = fixture();
        let mut input = input(project);
        let legacy = serde_json::to_value(&input).unwrap();
        assert!(legacy.get("resolution").is_none());
        assert_eq!(
            serde_json::to_value(
                serde_json::from_value::<IllustrationInput>(legacy.clone()).unwrap()
            )
            .unwrap(),
            legacy
        );
        let context = service.prepare_prompt_context(input.clone()).unwrap();
        let request = job_request(input.clone(), model);
        let legacy_hash = image_job_request_hash(&request).unwrap();
        input.resolution = Some("1K".into());
        assert_ne!(
            context_revision(&input, &context).unwrap(),
            context.context_hash
        );
        let low = job_request(input.clone(), model);
        assert_ne!(image_job_request_hash(&low).unwrap(), legacy_hash);
        let job = service.create_job(low.clone()).unwrap();
        assert_eq!(job.request.input.resolution.as_deref(), Some("1K"));
        assert_eq!(job.request.parameters["resolution"], "1K");
        let mut changed = low.clone();
        changed.input.resolution = Some("2K".into());
        assert_ne!(
            image_job_request_hash(&changed).unwrap(),
            image_job_request_hash(&low).unwrap()
        );
        assert_eq!(service.create_job(changed).unwrap_err().status_code(), 409);
    }

    #[test]
    fn v4_prompt_binds_size_roles_and_reference_order_and_accepts_a_fresh_resized_draft() {
        let (_dir, storage, service, project, _, model) = fixture();
        let characters = service.character_index(project).unwrap();
        let first_reference = asset(&storage, project, "cover", None, Some("japanese_anime"));
        let second_reference = asset(&storage, project, "cover", None, Some("japanese_anime"));
        let mut input = input(project);
        input.mode = "image_to_image".into();
        input.style_id = None;
        input.participant_character_ids = vec![characters[0].id];
        input.reference_asset_ids = vec![first_reference.id, second_reference.id];
        let context = service.prepare_prompt_context(input.clone()).unwrap();
        assert_eq!(context.template_version, "illustration-prompt-v4");
        let draft = service
            .save_prompt_draft(PromptDraftRequest {
                input: input.clone(),
                draft_key: "v4-reference-draft".into(),
                expected_revision: 0,
                generated_prompt: "Keep these characters and the original visual style".into(),
                effective_prompt: "Keep these characters and the original visual style".into(),
                context,
            })
            .unwrap();
        input.context_revision = Some(draft.context.context_hash.clone());
        input.requested_size = "1024x1536".into();
        let mut request = job_request(input, model);
        request.prompt_draft_id = Some(draft.id);
        assert_eq!(
            service
                .create_job(request.clone())
                .unwrap_err()
                .status_code(),
            409
        );
        let mut resized_input = request.input.clone();
        resized_input.context_revision = None;
        let resized_context = service
            .prepare_prompt_context(resized_input.clone())
            .unwrap();
        assert_ne!(resized_context.context_hash, draft.context.context_hash);
        let resized_draft = service
            .save_prompt_draft(PromptDraftRequest {
                input: resized_input,
                draft_key: "v4-resized".into(),
                expected_revision: 0,
                generated_prompt: "Portrait 1024x1536, aspect ratio 2:3".into(),
                effective_prompt: "Portrait 1024x1536, aspect ratio 2:3".into(),
                context: resized_context,
            })
            .unwrap();
        request.prompt_draft_id = Some(resized_draft.id);
        request.input.context_revision = Some(resized_draft.context.context_hash.clone());
        let resized = service.create_job(request.clone()).unwrap();
        assert_eq!(resized.request.parameters["size"], "1024x1536");
        assert_eq!(resized.request.reference_bindings, draft.context.references);
        let mut different_role = request.clone();
        different_role.request_id = EntityId::new_v4().to_string();
        different_role.input.participant_character_ids = vec![characters[1].id];
        assert_eq!(
            service
                .create_job(different_role)
                .unwrap_err()
                .status_code(),
            409
        );
        request.request_id = EntityId::new_v4().to_string();
        request.input.reference_asset_ids.reverse();
        assert_eq!(service.create_job(request).unwrap_err().status_code(), 409);
    }

    #[test]
    fn v1_prompt_history_cannot_be_relabelled_as_v4_or_used_for_a_new_generation() {
        let (_dir, storage, service, project, _, model) = fixture();
        let input = input(project);
        let context = service.prepare_prompt_context(input.clone()).unwrap();
        let mut legacy = service
            .save_prompt_draft(PromptDraftRequest {
                input: input.clone(),
                draft_key: "current-draft".into(),
                expected_revision: 0,
                generated_prompt: "A landscape".into(),
                effective_prompt: "A landscape".into(),
                context,
            })
            .unwrap();
        legacy.id = EntityId::new_v4();
        legacy.draft_key = "historical-v1".into();
        legacy.generated_prompt = "A landscape at 1536x1024".into();
        legacy.effective_prompt = legacy.generated_prompt.clone();
        legacy.effective_prompt_hash = sha256_hex(legacy.effective_prompt.as_bytes());
        legacy.context.template_version = "illustration-draft-v1".into();
        // This is the actual v1 digest, including size and without the v2 domain.
        legacy.context.context_hash = hash_json(&json!({
            "projectId":input.project_id,"purpose":input.purpose,"targetId":input.target_id,
            "mode":input.mode,"styleId":input.style_id,"size":input.requested_size,
            "participants":input.participant_character_ids,"userInstructions":input.user_instructions,
            "sourceId":legacy.context.source_id,"sourceRevision":legacy.context.source_revision,
            "splitRevision":legacy.context.split_revision,"material":legacy.context.material,
            "sources":legacy.context.source_references,"references":legacy.context.references
        })).unwrap();
        storage.append_image_prompt_draft(&legacy, 0).unwrap();
        let mut request = job_request(input.clone(), model);
        request.prompt_draft_id = Some(legacy.id);
        request.input.context_revision = Some(legacy.context.context_hash.clone());
        let error = service.create_job(request.clone()).unwrap_err();
        assert_eq!(error.status_code(), 409);
        assert!(error.to_string().contains("重新起草"));
        let edit = PromptDraftRequest {
            input: input.clone(),
            draft_key: legacy.draft_key.clone(),
            expected_revision: 1,
            generated_prompt: legacy.generated_prompt.clone(),
            effective_prompt: "Edited historical prompt".into(),
            context: legacy.context.clone(),
        };
        assert_eq!(
            service
                .save_prompt_draft(edit.clone())
                .unwrap_err()
                .status_code(),
            409
        );
        let mut relabelled = edit;
        relabelled.context.template_version = "illustration-draft-v4".into();
        assert_eq!(
            service
                .save_prompt_draft(relabelled)
                .unwrap_err()
                .status_code(),
            409
        );
        assert_eq!(
            serde_json::to_value(service.get_prompt_draft(legacy.id).unwrap()).unwrap(),
            serde_json::to_value(&legacy).unwrap()
        );
        assert_eq!(service.list_prompt_drafts(project).unwrap().len(), 2);

        // Existing attempts remain readable/idempotent; compatibility never resends them.
        let historical_job = ImageGenerationJob {
            id: EntityId::new_v4(),
            project_id: project,
            request_id: request.request_id.clone(),
            request_hash: image_job_request_hash(&request).unwrap(),
            request: request.clone(),
            status: "failed".into(),
            error: Some("Historical attempt".into()),
            asset_id: None,
            created_at: now(),
            updated_at: now(),
        };
        storage.create_image_job(&historical_job).unwrap();
        assert_eq!(service.create_job(request).unwrap().id, historical_job.id);
    }

    #[test]
    fn v2_and_v3_prompt_history_remains_readable_but_new_generation_requires_v4() {
        let (_dir, storage, service, project, _, model) = fixture();
        for version in ["illustration-draft-v2", "illustration-draft-v3"] {
            let input = input(project);
            let mut context = service.prepare_prompt_context(input.clone()).unwrap();
            context.template_version = version.into();
            let legacy = ImagePromptDraft {
                id: EntityId::new_v4(),
                project_id: project,
                target_id: None,
                draft_key: version.into(),
                revision: 1,
                purpose: "cover".into(),
                mode: "text_to_image".into(),
                style_id: input.style_id.clone(),
                generated_prompt: "Historical prompt".into(),
                effective_prompt: "Historical prompt".into(),
                effective_prompt_hash: sha256_hex(b"Historical prompt"),
                context,
                created_at: now(),
            };
            storage.append_image_prompt_draft(&legacy, 0).unwrap();
            assert_eq!(
                service
                    .get_prompt_draft(legacy.id)
                    .unwrap()
                    .context
                    .template_version,
                version
            );
            let mut request = job_request(input, model);
            request.prompt_draft_id = Some(legacy.id);
            request.input.context_revision = Some(legacy.context.context_hash);
            let error = service.create_job(request).unwrap_err();
            assert_eq!(error.status_code(), 409);
            assert!(error.to_string().contains("重新起草"));
        }
        assert_eq!(service.list_prompt_drafts(project).unwrap().len(), 2);
    }

    #[test]
    fn replay_lookup_preserves_frozen_jobs_after_model_deletion_and_checks_intent() {
        let (_dir, storage, service, project, _, model) = fixture();
        let mut request = job_request(input(project), model);
        assert!(
            service
                .existing_job_for_request(&request)
                .unwrap()
                .is_none()
        );
        let job = service.create_job(request.clone()).unwrap();
        storage.delete_model(model, 1).unwrap();
        request.input.context_revision = Some("changed-local-context".into());
        let replay = service.existing_job_for_request(&request).unwrap().unwrap();
        assert_eq!(replay.id, job.id);
        assert_eq!(replay.request.parameters, job.request.parameters);
        assert_eq!(service.create_job(request.clone()).unwrap().id, job.id);
        let other = storage
            .create_project("Other illustration project")
            .unwrap();
        let mut other_request = request.clone();
        other_request.input.project_id = other.id;
        assert!(
            service
                .existing_job_for_request(&other_request)
                .unwrap()
                .is_none()
        );
        request.effective_prompt.push('!');
        assert_eq!(
            service
                .existing_job_for_request(&request)
                .unwrap_err()
                .status_code(),
            409
        );
        request.request_id.clear();
        assert_eq!(
            service
                .existing_job_for_request(&request)
                .unwrap_err()
                .status_code(),
            400
        );
    }
    #[test]
    fn jobs_freeze_mode_specific_remote_models_and_reject_changed_catalog_bindings() {
        let (_dir, storage, service, project, _, model) = fixture();
        let reference = asset(&storage, project, "cover", None, None);
        let mut input = input(project);
        input.mode = "image_to_image".into();
        input.style_id = None;
        input.reference_asset_ids = vec![reference.id];
        input.unknown_style_confirmed = true;
        let record = storage.get_model_record(model).unwrap();
        let mut request = job_request(input, model);
        request.model_revision = record.model.revision;
        let job = service
            .create_job_with_remote_model(request.clone(), "gpt-image-2-i2i", &record.config_hash)
            .unwrap();
        assert_eq!(job.request.parameters["remoteModelId"], "gpt-image-2-i2i");
        assert_eq!(job.request.parameters["configHash"], record.config_hash);
        assert_eq!(job.request.parameters["size"], "1536x1024");
        assert_eq!(job.request.reference_bindings[0].asset_id, reference.id);
        assert_eq!(job.request.model_revision, record.model.revision);
        // A replay returns the original frozen job without rebinding it.
        assert_eq!(
            service
                .create_job_with_remote_model(request.clone(), "changed-remote", "changed-hash")
                .unwrap()
                .id,
            job.id
        );
        request.request_id = EntityId::new_v4().to_string();
        assert_eq!(
            service
                .create_job_with_remote_model(request.clone(), "gpt-image-2-i2i", "stale-hash")
                .unwrap_err()
                .status_code(),
            409
        );
        request.model_revision += 1;
        assert_eq!(
            service
                .create_job_with_remote_model(
                    request.clone(),
                    "gpt-image-2-i2i",
                    &record.config_hash
                )
                .unwrap_err()
                .status_code(),
            409
        );
        request.model_revision = record.model.revision;
        assert_eq!(
            service
                .create_job_with_remote_model(request, "  ", &record.config_hash)
                .unwrap_err()
                .status_code(),
            400
        );
        assert_eq!(service.list_jobs(project).unwrap().len(), 1);
    }
    #[test]
    fn project_deletion_waits_for_image_and_prompt_tasks_to_be_resolved() {
        let (_dir, storage, service, project, _, model) = fixture();
        let input = input(project);
        let image = asset(&storage, project, "cover", None, None);
        service.set_cover(project, Some(image.id)).unwrap();
        let job = service
            .create_job(job_request(input.clone(), model))
            .unwrap();
        let assert_blocked = || {
            assert!(
                storage
                    .delete_project(project)
                    .unwrap_err()
                    .to_string()
                    .contains("ILLUSTRATION_PROJECT_BUSY")
            );
            assert_eq!(service.get_cover(project).unwrap().unwrap().id, image.id);
            assert!(storage.read_blob(&image.blob_hash).is_ok());
        };
        assert_blocked();
        service.mark_job_sent(job.id).unwrap();
        assert_blocked();
        storage
            .transition_image_job(job.id, &["sent"], "running", None, None)
            .unwrap();
        assert_blocked();
        service.cancel_job(job.id).unwrap();
        assert_eq!(service.get_job(job.id).unwrap().status, "unknown");
        assert_blocked();
        service.abandon_job(job.id).unwrap();

        let prompt = storage
            .begin_illustration_prompt_task(project, "delete-prompt", "input-hash", &input)
            .unwrap();
        assert_blocked();
        let context = service.prepare_prompt_context(input).unwrap();
        storage
            .freeze_illustration_prompt_task(prompt.id, &context, true)
            .unwrap();
        assert_blocked();
        storage
            .finish_illustration_prompt_task(prompt.id, "cancelled", None, None, None)
            .unwrap();
        storage.delete_project(project).unwrap();
        storage.collect_pending_project_blobs(32).unwrap();
        assert!(storage.get_project(project).is_err());
        assert!(storage.read_blob(&image.blob_hash).is_err());
    }
    #[test]
    fn jobs_are_idempotent_and_unknown_outcomes_never_publish() {
        let (_dir, storage, service, project, _, model) = fixture();
        let request = job_request(input(project), model);
        let first = service.create_job(request.clone()).unwrap();
        assert_eq!(service.create_job(request.clone()).unwrap().id, first.id);
        let mut changed = request;
        changed.effective_prompt.push('x');
        assert_eq!(service.create_job(changed).unwrap_err().status_code(), 409);
        service.mark_job_sent(first.id).unwrap();
        assert_eq!(service.cancel_job(first.id).unwrap().status, "unknown");
        assert!(
            service
                .complete_job(
                    first.id,
                    GeneratedImage {
                        bytes: png(),
                        mime_type: "image/png".into(),
                        width: 1,
                        height: 1,
                        provenance: json!({})
                    }
                )
                .is_err()
        );
        assert!(storage.list_image_assets(project).unwrap().is_empty());
        let next = service
            .create_job(job_request(input(project), model))
            .unwrap();
        service.mark_job_sent(next.id).unwrap();
        assert_eq!(service.recover_jobs().unwrap(), 1);
        assert_eq!(service.get_job(next.id).unwrap().status, "unknown");
        let queued = service
            .create_job(job_request(input(project), model))
            .unwrap();
        assert_eq!(service.cancel_job(queued.id).unwrap().status, "cancelled");
    }
    #[test]
    fn completed_generation_releases_asset_row_but_retains_frozen_reference_bytes() {
        let (_dir, storage, service, project, _, model) = fixture();
        let reference = asset(&storage, project, "cover", None, None);
        let mut input = input(project);
        input.mode = "image_to_image".into();
        input.style_id = None;
        input.reference_asset_ids = vec![reference.id];
        input.unknown_style_confirmed = true;
        let job = service.create_job(job_request(input, model)).unwrap();
        assert!(service.delete_asset(project, reference.id).is_err());
        service.mark_job_sent(job.id).unwrap();
        let mut generated_bytes = png();
        generated_bytes.extend_from_slice(b"distinct generated asset");
        let generated = service
            .complete_job(
                job.id,
                GeneratedImage {
                    bytes: generated_bytes,
                    mime_type: "image/png".into(),
                    width: 1,
                    height: 1,
                    provenance: json!({}),
                },
            )
            .unwrap();
        service.delete_asset(project, reference.id).unwrap();
        assert_eq!(storage.read_blob(&reference.blob_hash).unwrap(), png());
        assert_eq!(
            service.get_job(job.id).unwrap().asset_id,
            Some(generated.id)
        );
        assert_ne!(reference.blob_hash, generated.blob_hash);
        service.delete_asset(project, generated.id).unwrap();
        assert_eq!(service.get_job(job.id).unwrap().asset_id, None);
        assert!(storage.read_blob(&reference.blob_hash).is_err());
    }
    #[test]
    fn insertion_and_export_freeze_images_without_modifying_txt() {
        let (_dir, storage, service, project, source, _) = fixture();
        let scene = service.list_scenes(project, None).unwrap().remove(0);
        let image = asset(&storage, project, "scene", Some(scene.id.clone()), None);
        let placement = service
            .insert_illustration(PlacementRequest {
                project_id: project,
                scene_id: scene.id.clone(),
                asset_id: image.id,
                expected_output_hash: None,
                manual_after_byte: None,
                caption: "庭院 <晨光>".into(),
            })
            .unwrap();
        assert_eq!(placement.after_byte, scene.source.end_byte.unwrap());
        let reader = service
            .reader_blocks(project, &scene.source.chapter_id)
            .unwrap();
        assert!(
            reader
                .blocks
                .iter()
                .any(|b| matches!(b, IllustratedBlock::Image { .. }))
        );
        let reader_json = serde_json::to_value(&reader).unwrap();
        let image_json = reader_json["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|block| block["type"] == "image")
            .unwrap();
        assert_eq!(image_json["placementId"], placement.id.to_string());
        assert!(image_json.get("placement_id").is_none());
        let cover = asset(&storage, project, "cover", None, None);
        service.set_cover(project, Some(cover.id)).unwrap();
        service
            .set_cover_crop(project, json!({"x":0.3,"y":0.6,"scale":2}))
            .unwrap();
        let request = crate::ExportRequest {
            project_id: project,
            source_id: source,
            source_revision: 1,
            split_revision: 1,
            merged_txt: true,
            merged_epub: true,
            ..Default::default()
        };
        let export = crate::ExportService::new(storage.clone());
        let result = export.export(&request).unwrap();
        assert_eq!(result.snapshot.images.len(), 1);
        assert!(result.snapshot.cover.is_some());
        assert!(result.snapshot.chapters[0].summary_json.is_some());
        let epub = result
            .artifacts
            .iter()
            .find(|a| a.format == "merged_epub")
            .unwrap()
            .content
            .as_ref()
            .unwrap();
        let data = String::from_utf8_lossy(epub);
        assert!(data.contains("cover-image"));
        assert!(data.contains("<figure>"));
        assert!(data.contains("庭院 &lt;晨光&gt;"));
        let txt = result
            .artifacts
            .iter()
            .find(|a| a.format == "merged_txt")
            .unwrap()
            .content
            .as_ref()
            .unwrap();
        assert_eq!(
            txt,
            &storage
                .read_source_revision_text(source, 1)
                .unwrap()
                .into_bytes()
        );
        service.delete_asset(project, image.id).unwrap();
        service.delete_asset(project, cover.id).unwrap();
        service.delete_asset(project, image.id).unwrap();
        assert!(service.get_cover(project).unwrap().is_none());
        assert!(
            storage
                .list_illustration_placements(project)
                .unwrap()
                .is_empty()
        );
        let reader_after = service
            .reader_blocks(project, &scene.source.chapter_id)
            .unwrap();
        assert!(
            reader_after
                .blocks
                .iter()
                .all(|block| matches!(block, IllustratedBlock::Text { .. }))
        );
        let text_after = reader_after
            .blocks
            .iter()
            .filter_map(|block| match block {
                IllustratedBlock::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>();
        let text_before = reader
            .blocks
            .iter()
            .filter_map(|block| match block {
                IllustratedBlock::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>();
        assert_eq!(text_after, text_before);
        assert_eq!(storage.read_blob(&image.blob_hash).unwrap(), png());
        let replay = export
            .export_snapshot(result.snapshot.id, &request)
            .unwrap();
        assert_eq!(result.artifacts[1].sha256, replay.artifacts[1].sha256);
    }
    #[test]
    fn endpoint_mapping_handles_unicode_patch_end_and_maps_merged_interior() {
        let patch = RewritePatch {
            window_id: "window".into(),
            chapter_id: "chapter".into(),
            start_byte: 3,
            end_byte: 9,
            expected_original_hash: "hash".into(),
            original_text: "乙丙".into(),
            replacement: "乙😀丙".into(),
        };
        assert_eq!(map_scene_endpoint(9, &[patch.clone()]).unwrap(), 13);
        assert_eq!(map_scene_endpoint(3, &[patch.clone()]).unwrap(), 3);
        // The endpoint is after the first CJK character.  The preserved text
        // anchor maps it between `乙` and `😀`, rather than rejecting the
        // entire scene as an ambiguous merged window.
        assert_eq!(map_scene_endpoint(6, &[patch.clone()]).unwrap(), 6);
        assert_eq!(map_scene_endpoint(12, &[patch]).unwrap(), 16);
    }

    #[test]
    fn endpoint_mapping_uses_paragraph_fallback_when_rewrite_has_no_anchors() {
        let original = "alpha\nbeta";
        let replacement = "first paragraph\nsecond paragraph\nthird paragraph";
        let patch = RewritePatch {
            window_id: "window".into(),
            chapter_id: "chapter".into(),
            start_byte: 0,
            end_byte: original.len(),
            expected_original_hash: "hash".into(),
            original_text: original.into(),
            replacement: replacement.into(),
        };
        let endpoint = original.find('\n').unwrap();
        let mapped = map_scene_endpoint(endpoint, &[patch]).unwrap();
        assert_eq!(mapped, replacement.find('\n').unwrap() + 1);
        assert!(replacement.is_char_boundary(mapped));
    }
    #[test]
    fn scene_insert_follows_rewrite_end_and_marks_later_output_changes_unresolved() {
        let (_dir, storage, service, project, source, _) = fixture();
        let scene = service
            .list_scenes(project, None)
            .unwrap()
            .into_iter()
            .find(|scene| scene.chapter_order == 1)
            .unwrap();
        let original = service
            .chapter_output(project, &scene.source.chapter_id)
            .unwrap()
            .original;
        let book_hash = storage
            .get_source_revision(source, 1)
            .unwrap()
            .working_blob_hash;
        let start = scene.source.start_byte.unwrap();
        let end = scene.source.end_byte.unwrap();
        let publish = |replacement: &str, key: &str| {
            let result = format!("{}{}{}", &original[..start], replacement, &original[end..]);
            let patch_set = PatchSet {
                budget: None,
                plan_id: key.into(),
                chapter_id: scene.source.chapter_id.clone(),
                source_hash: book_hash.clone(),
                original_hash: sha256_hex(original.as_bytes()),
                result_hash: sha256_hex(result.as_bytes()),
                quality_status: "passed".into(),
                patches: vec![RewritePatch {
                    window_id: key.into(),
                    chapter_id: scene.source.chapter_id.clone(),
                    start_byte: start,
                    end_byte: end,
                    expected_original_hash: sha256_hex(original[start..end].as_bytes()),
                    original_text: original[start..end].into(),
                    replacement: replacement.into(),
                }],
            };
            storage
                .append_rewrite_revision(
                    project,
                    source,
                    1,
                    1,
                    &scene.source.chapter_id,
                    &book_hash,
                    key,
                    key,
                    key,
                    &patch_set,
                    &result,
                    "passed",
                )
                .unwrap()
        };
        let replacement = "甲与乙沿着山路漫步🙂，停在树荫下交谈。";
        let rewrite = publish(replacement, "illustrated-rewrite-1");
        let image = asset(&storage, project, "scene", Some(scene.id.clone()), None);
        let request = PlacementRequest {
            project_id: project,
            scene_id: scene.id,
            asset_id: image.id,
            expected_output_hash: None,
            manual_after_byte: None,
            caption: String::new(),
        };
        let placement = service.insert_illustration(request.clone()).unwrap();
        assert_eq!(placement.after_byte, start + replacement.len());
        assert_eq!(placement.rewrite_revision_id, Some(rewrite.id));
        let export = crate::ExportService::new(storage.clone())
            .export(&crate::ExportRequest {
                project_id: project,
                source_id: source,
                source_revision: 1,
                split_revision: 1,
                merged_txt: true,
                merged_epub: true,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            export.snapshot.images[0].after_byte,
            export.snapshot.scope_output_text.find(replacement).unwrap() + replacement.len()
        );
        publish(
            "甲与乙沿着山路漫步，谈完之后继续前行。",
            "illustrated-rewrite-2",
        );
        assert_eq!(
            service.list_placements(project, None).unwrap()[0].status,
            "unresolved"
        );
        let reader = service
            .reader_blocks(project, &scene.source.chapter_id)
            .unwrap();
        assert_eq!(reader.unresolved_placement_ids, vec![placement.id]);
        assert!(
            !reader
                .blocks
                .iter()
                .any(|block| matches!(block, IllustratedBlock::Image { .. }))
        );
        let updated = service.insert_illustration(request).unwrap();
        assert_eq!(updated.id, placement.id);
        assert_ne!(updated.output_hash, placement.output_hash);
    }
    #[test]
    fn placement_relocation_preserves_identity_and_ordinal() {
        let (_dir, storage, service, project, _, _) = fixture();
        let scene = service.list_scenes(project, None).unwrap().remove(0);
        let image = asset(&storage, project, "scene", Some(scene.id.clone()), None);
        let request = PlacementRequest {
            project_id: project,
            scene_id: scene.id,
            asset_id: image.id,
            expected_output_hash: None,
            manual_after_byte: None,
            caption: "First".into(),
        };
        let first = service.insert_illustration(request.clone()).unwrap();
        assert_eq!(
            service.insert_illustration(request.clone()).unwrap().id,
            first.id
        );
        let manual = service
            .insert_illustration(PlacementRequest {
                expected_output_hash: Some(first.output_hash.clone()),
                manual_after_byte: Some(0),
                caption: "New position".into(),
                ..request
            })
            .unwrap();
        assert_eq!((manual.id, manual.ordinal), (first.id, first.ordinal));
        assert_eq!(manual.after_byte, 0);
        assert_eq!(service.list_placements(project, None).unwrap().len(), 1);
        assert!(matches!(
            service
                .reader_blocks(project, &first.source.chapter_id)
                .unwrap()
                .blocks[0],
            IllustratedBlock::Image { .. }
        ));
    }
}
