//! Explicit review of model identified scenes.
//!
//! Model responses only carry paragraph IDs and quotes.  This module resolves
//! those references against the immutable chapter text, exposes safe evidence
//! highlights, and persists only user decisions as an append-only
//! `ApprovedSceneSet`.  No review operation accepts model supplied byte
//! offsets.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use renovel_domain::{
    ApprovedSceneSet, EntityId, LocatedScene, LocatedSceneAssessment, SceneCandidate,
    SceneCategoryRuleSnapshot, SceneEvidence, SceneHighlight, SceneReviewRecord,
};
use renovel_storage::{Storage, StorageError};
use renovel_text::SplitDocument;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::summary::locate_scenes;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneCategoryRule {
    pub id: String,
    pub name: String,
    pub rule: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

fn default_enabled() -> bool {
    true
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneReviewQuery {
    #[serde(default)]
    pub chapter_ids: Vec<String>,
    #[serde(default)]
    pub statuses: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneDecision {
    pub candidate_id: String,
    pub action: String,
    #[serde(default)]
    pub category_id: Option<String>,
    #[serde(default)]
    pub start_paragraph_id: Option<String>,
    #[serde(default)]
    pub end_paragraph_id: Option<String>,
    #[serde(default)]
    pub start_quote: Option<String>,
    #[serde(default)]
    pub end_quote: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneReviewRequest {
    pub source_revision: i64,
    pub split_revision: i64,
    #[serde(default)]
    pub chapter_ids: Vec<String>,
    pub categories: Vec<SceneCategoryRule>,
    pub decisions: Vec<SceneDecision>,
}

#[derive(Debug, Error)]
pub enum SceneReviewError {
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error("summary run is not bound to the requested source revision")]
    SourceChanged,
    #[error("scene evidence is invalid: {0}")]
    InvalidEvidence(String),
    #[error("scene category is invalid: {0}")]
    InvalidCategory(String),
    #[error("scene candidate is not present in the current source: {0}")]
    CandidateNotFound(String),
    #[error("scene candidate requires manual review before approval: {0}")]
    ReviewRequired(String),
    #[error("scene range is invalid: {0}")]
    InvalidRange(String),
    #[error("unconfirmed scene candidates block this review: {0}")]
    UnconfirmedScenes(String),
    #[error("scene decision is invalid: {0}")]
    InvalidDecision(String),
    #[error("no reviewable chapters were selected")]
    EmptySelection,
}

#[derive(Clone)]
pub struct SceneReviewService {
    storage: Arc<Storage>,
}

impl SceneReviewService {
    pub fn new(storage: Arc<Storage>) -> Self {
        Self { storage }
    }

    pub fn storage(&self) -> &Arc<Storage> {
        &self.storage
    }

    /// List source evidence for selected chapters.  Candidates remain visible
    /// when an anchor is missing or ambiguous so the user can reject or adjust
    /// them explicitly; such candidates are never executable by default.
    pub fn candidates(
        &self,
        run_id: EntityId,
        query: SceneReviewQuery,
    ) -> Result<Vec<SceneCandidate>, SceneReviewError> {
        let run = self.storage.get_summary_run(run_id)?;
        let chapters = load_chapters(
            &self.storage,
            run.source_id,
            run.source_revision,
            run.split_revision,
        )?;
        let selected: Option<HashSet<&str>> = if query.chapter_ids.is_empty() {
            None
        } else {
            Some(query.chapter_ids.iter().map(String::as_str).collect())
        };
        let previous = self
            .storage
            .current_approved_scene_set(run_id)?
            .filter(|set| {
                set.source_revision == run.source_revision && set.source_hash == run.source_hash
            });
        let previous_decisions = previous
            .as_ref()
            .map(|set| {
                set.reviewed
                    .iter()
                    .map(|record| (record.candidate_id.clone(), record.decision.clone()))
                    .collect::<HashMap<_, _>>()
            })
            .unwrap_or_default();
        let mut result = Vec::new();
        for task in self.storage.list_summary_chapters(run_id)? {
            if selected
                .as_ref()
                .is_some_and(|chapter_ids| !chapter_ids.contains(task.chapter_id.as_str()))
            {
                continue;
            }
            let Some(revision) = self.storage.current_summary_revision(task.id)? else {
                continue;
            };
            let Some(identification_json) = revision.identification_json else {
                continue;
            };
            let Some(chapter) = chapters
                .iter()
                .find(|chapter| chapter.id == task.chapter_id)
            else {
                continue;
            };
            let mut located =
                parse_located_assessment(&identification_json, &chapter.text, &task.source_hash)?;
            if located.source_hash != task.source_hash
                || hash_text(&chapter.text) != task.source_hash
            {
                for scene in &mut located.scenes {
                    scene.review_required = true;
                    scene.start_byte = None;
                    scene.end_byte = None;
                }
            }
            for (index, scene) in located.scenes.into_iter().enumerate() {
                let id = candidate_id(&task.chapter_id, index, &scene);
                let decision = previous_decisions
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| "unreviewed".to_owned());
                if !query.statuses.is_empty()
                    && !query.statuses.iter().any(|status| {
                        status == &decision
                            || (status == "review_required" && scene.review_required)
                    })
                {
                    continue;
                }
                let highlight = match (scene.start_byte, scene.end_byte) {
                    (Some(start), Some(end))
                        if start <= end
                            && end <= chapter.text.len()
                            && chapter.text.is_char_boundary(start)
                            && chapter.text.is_char_boundary(end) =>
                    {
                        Some(SceneHighlight {
                            start_byte: start,
                            end_byte: end,
                            text: chapter.text[start..end].to_owned(),
                        })
                    }
                    _ => None,
                };
                result.push(SceneCandidate {
                    id,
                    chapter_id: task.chapter_id.clone(),
                    source_hash: task.source_hash.clone(),
                    source_revision: run.source_revision,
                    split_revision: run.split_revision,
                    source: scene.source,
                    start_byte: scene.start_byte,
                    end_byte: scene.end_byte,
                    review_required: scene.review_required,
                    decision,
                    highlight,
                });
            }
        }
        Ok(result)
    }

    /// Validate and persist a complete decision for each candidate in the
    /// selected chapters.  A request can select a subset of completed
    /// chapters, but it cannot silently leave one candidate unconfirmed.
    pub fn review(
        &self,
        run_id: EntityId,
        request: SceneReviewRequest,
    ) -> Result<ApprovedSceneSet, SceneReviewError> {
        let run = self.storage.get_summary_run(run_id)?;
        if run.source_revision != request.source_revision
            || run.split_revision != request.split_revision
        {
            return Err(SceneReviewError::SourceChanged);
        }
        let source = self.storage.get_source(run.source_id)?;
        if source.current_revision != run.source_revision
            || source.current_split_revision != run.split_revision
        {
            return Err(SceneReviewError::SourceChanged);
        }
        let source_revision = self
            .storage
            .get_source_revision(run.source_id, run.source_revision)?;
        if source_revision.working_blob_hash != run.source_hash {
            return Err(SceneReviewError::SourceChanged);
        }
        let chapters = load_chapters(
            &self.storage,
            run.source_id,
            run.source_revision,
            run.split_revision,
        )?;
        if let Some(unknown) = request.chapter_ids.iter().find(|chapter_id| {
            !chapters
                .iter()
                .any(|chapter| chapter.id.as_str() == chapter_id.as_str())
        }) {
            return Err(SceneReviewError::CandidateNotFound(unknown.clone()));
        }
        let selected_ids = select_chapters(&request.chapter_ids, &chapters);
        if selected_ids.is_empty() {
            return Err(SceneReviewError::EmptySelection);
        }
        validate_categories(&request.categories)?;
        let previous = self
            .storage
            .current_approved_scene_set(run_id)?
            .filter(|set| {
                set.source_revision == run.source_revision
                    && set.split_revision == run.split_revision
                    && set.source_hash == run.source_hash
            });
        let candidates = self.candidates(
            run_id,
            SceneReviewQuery {
                chapter_ids: selected_ids.clone(),
                statuses: Vec::new(),
            },
        )?;
        let mut decisions = HashMap::new();
        for decision in request.decisions {
            if decisions
                .insert(decision.candidate_id.clone(), decision)
                .is_some()
            {
                return Err(SceneReviewError::InvalidDecision(
                    "duplicate candidate decision".to_owned(),
                ));
            }
        }
        let mut reviewed = Vec::new();
        let category_map = request
            .categories
            .iter()
            .map(|category| (category.id.as_str(), category))
            .collect::<HashMap<_, _>>();
        let chapter_map = chapters
            .iter()
            .map(|chapter| (chapter.id.as_str(), chapter))
            .collect::<HashMap<_, _>>();
        let mut revision_bindings = Vec::new();
        for chapter_id in &selected_ids {
            let task = self.storage.get_summary_chapter_by_id(run_id, chapter_id)?;
            let Some(revision) = self.storage.current_summary_revision(task.id)? else {
                return Err(SceneReviewError::UnconfirmedScenes(chapter_id.clone()));
            };
            if !matches!(
                revision.identification_status.as_str(),
                "succeeded" | "succeeded_with_review"
            ) {
                return Err(SceneReviewError::UnconfirmedScenes(chapter_id.clone()));
            }
            if revision.identification_json.is_none() {
                return Err(SceneReviewError::UnconfirmedScenes(chapter_id.clone()));
            }
            revision_bindings.push((chapter_id.clone(), revision.id));
        }
        // A partial review appends a new revision while retaining decisions
        // from chapters that were already reviewed.  Regeneration or source
        // changes clear the current set before this point, so retained records
        // remain bound to the same summary revisions.
        if let Some(previous) = previous.as_ref() {
            let selected = selected_ids
                .iter()
                .map(String::as_str)
                .collect::<HashSet<_>>();
            for record in &previous.reviewed {
                if selected.contains(record.chapter_id.as_str()) {
                    continue;
                }
                reviewed.push(record.clone());
                let task = self
                    .storage
                    .get_summary_chapter_by_id(run_id, &record.chapter_id)?;
                let Some(revision) = self.storage.current_summary_revision(task.id)? else {
                    return Err(SceneReviewError::UnconfirmedScenes(
                        record.chapter_id.clone(),
                    ));
                };
                if !matches!(
                    revision.identification_status.as_str(),
                    "succeeded" | "succeeded_with_review"
                ) || revision.identification_json.is_none()
                {
                    return Err(SceneReviewError::UnconfirmedScenes(
                        record.chapter_id.clone(),
                    ));
                }
                if !revision_bindings
                    .iter()
                    .any(|(chapter_id, _)| chapter_id == &record.chapter_id)
                {
                    revision_bindings.push((record.chapter_id.clone(), revision.id));
                }
            }
        }
        for candidate in &candidates {
            let Some(decision) = decisions.remove(&candidate.id) else {
                return Err(SceneReviewError::UnconfirmedScenes(candidate.id.clone()));
            };
            let action = decision.action.trim().to_ascii_lowercase();
            if action != "approve" && action != "reject" {
                return Err(SceneReviewError::InvalidDecision(format!(
                    "unknown action {action}"
                )));
            }
            let category_id = decision
                .category_id
                .as_deref()
                .unwrap_or(candidate.source.category_id.as_str());
            if action == "approve" {
                let Some(category) = category_map.get(category_id) else {
                    return Err(SceneReviewError::InvalidCategory(category_id.to_owned()));
                };
                if !category.enabled || category.rule.trim().is_empty() {
                    return Err(SceneReviewError::InvalidCategory(category_id.to_owned()));
                }
            }
            let evidence = adjusted_evidence(candidate, &decision)?;
            let chapter = chapter_map
                .get(candidate.chapter_id.as_str())
                .ok_or_else(|| SceneReviewError::CandidateNotFound(candidate.id.clone()))?;
            if hash_text(&chapter.text) != candidate.source_hash {
                return Err(SceneReviewError::SourceChanged);
            }
            let located = locate_scenes(
                &chapter.text,
                vec![evidence.clone()],
                &candidate.source_hash,
            );
            let located_scene = located
                .scenes
                .into_iter()
                .next()
                .ok_or_else(|| SceneReviewError::InvalidEvidence(candidate.id.clone()))?;
            if action == "approve" {
                if located_scene.review_required {
                    return Err(SceneReviewError::ReviewRequired(candidate.id.clone()));
                }
                let (Some(start_byte), Some(end_byte)) =
                    (located_scene.start_byte, located_scene.end_byte)
                else {
                    return Err(SceneReviewError::InvalidRange(candidate.id.clone()));
                };
                if start_byte >= end_byte || end_byte > chapter.text.len() {
                    return Err(SceneReviewError::InvalidRange(candidate.id.clone()));
                }
                reviewed.push(SceneReviewRecord {
                    candidate_id: candidate.id.clone(),
                    chapter_id: candidate.chapter_id.clone(),
                    category_id: category_id.to_owned(),
                    category_ids: vec![category_id.to_owned()],
                    start_paragraph_id: evidence.start_paragraph_id,
                    end_paragraph_id: evidence.end_paragraph_id,
                    start_quote: evidence.start_quote.clone(),
                    end_quote: evidence.end_quote.clone(),
                    start_byte: Some(start_byte),
                    end_byte: Some(end_byte),
                    source_hash: candidate.source_hash.clone(),
                    evidence: evidence.evidence,
                    decision: "approved".to_owned(),
                    review_required: false,
                });
            } else {
                reviewed.push(SceneReviewRecord {
                    candidate_id: candidate.id.clone(),
                    chapter_id: candidate.chapter_id.clone(),
                    category_id: category_id.to_owned(),
                    category_ids: vec![category_id.to_owned()],
                    start_paragraph_id: evidence.start_paragraph_id,
                    end_paragraph_id: evidence.end_paragraph_id,
                    start_quote: evidence.start_quote.clone(),
                    end_quote: evidence.end_quote.clone(),
                    start_byte: located_scene.start_byte,
                    end_byte: located_scene.end_byte,
                    source_hash: candidate.source_hash.clone(),
                    evidence: evidence.evidence,
                    decision: "rejected".to_owned(),
                    review_required: located_scene.review_required,
                });
            }
        }
        if !decisions.is_empty() {
            return Err(SceneReviewError::CandidateNotFound(
                decisions.keys().next().cloned().unwrap_or_default(),
            ));
        }
        let approved = reviewed
            .iter()
            .filter(|record| record.decision == "approved")
            .cloned()
            .collect::<Vec<_>>();
        let scenes = merge_approved_scenes(approved);
        revision_bindings.sort_by(|left, right| left.0.cmp(&right.0));
        reviewed.sort_by(|left, right| left.candidate_id.cmp(&right.candidate_id));
        let mut category_rules = previous
            .as_ref()
            .map(|set| set.category_rules.clone())
            .unwrap_or_default();
        for category in &request.categories {
            let snapshot = SceneCategoryRuleSnapshot {
                id: category.id.clone(),
                name: category.name.clone(),
                rule: category.rule.clone(),
                enabled: category.enabled,
            };
            if let Some(existing) = category_rules
                .iter_mut()
                .find(|existing| existing.id == snapshot.id)
            {
                *existing = snapshot;
            } else {
                category_rules.push(snapshot);
            }
        }
        category_rules.sort_by(|left, right| left.id.cmp(&right.id));
        let stored = StoredSceneSet {
            scenes,
            reviewed: reviewed.clone(),
            category_rules,
        };
        let scenes_json = serde_json::to_string(&stored)
            .map_err(|error| SceneReviewError::InvalidEvidence(error.to_string()))?;
        let summary_revision_ids = revision_bindings
            .iter()
            .map(|(_, id)| *id)
            .collect::<Vec<_>>();
        let revision_json = serde_json::to_string(&summary_revision_ids)
            .map_err(|error| SceneReviewError::InvalidEvidence(error.to_string()))?;
        Ok(self.storage.append_approved_scene_set(
            run.project_id,
            run.source_id,
            run.source_revision,
            run.split_revision,
            run.id,
            &run.source_hash,
            &scenes_json,
            &revision_json,
            &revision_bindings,
        )?)
    }

    pub fn current_set(
        &self,
        run_id: EntityId,
    ) -> Result<Option<ApprovedSceneSet>, SceneReviewError> {
        Ok(self.storage.current_approved_scene_set(run_id)?)
    }

    pub fn history(&self, run_id: EntityId) -> Result<Vec<ApprovedSceneSet>, SceneReviewError> {
        Ok(self.storage.list_approved_scene_sets(run_id)?)
    }

    /// Return the current set only when it is safe to hand to a later rewrite
    /// planner.  Every candidate in the selected chapters must have an
    /// explicit decision, and the set must still point at the current source
    /// and split revisions.
    pub fn approved_set_for_planning(
        &self,
        run_id: EntityId,
        source_revision: i64,
        split_revision: i64,
        chapter_ids: &[String],
    ) -> Result<ApprovedSceneSet, SceneReviewError> {
        let run = self.storage.get_summary_run(run_id)?;
        if run.source_revision != source_revision || run.split_revision != split_revision {
            return Err(SceneReviewError::SourceChanged);
        }
        let source = self.storage.get_source(run.source_id)?;
        let source_revision_record = self
            .storage
            .get_source_revision(run.source_id, run.source_revision)?;
        if source.current_revision != source_revision
            || source.current_split_revision != split_revision
            || source_revision_record.working_blob_hash != run.source_hash
        {
            return Err(SceneReviewError::SourceChanged);
        }
        let set = self
            .storage
            .current_approved_scene_set(run_id)?
            .ok_or_else(|| {
                SceneReviewError::UnconfirmedScenes("no current approved set".to_owned())
            })?;
        if set.source_revision != source_revision
            || set.split_revision != split_revision
            || set.source_hash != run.source_hash
        {
            return Err(SceneReviewError::SourceChanged);
        }
        let selected = if chapter_ids.is_empty() {
            let chapters = load_chapters(
                &self.storage,
                run.source_id,
                source_revision,
                split_revision,
            )?;
            chapters
                .into_iter()
                .map(|chapter| chapter.id)
                .collect::<Vec<_>>()
        } else {
            let chapters = load_chapters(
                &self.storage,
                run.source_id,
                source_revision,
                split_revision,
            )?;
            if let Some(unknown) = chapter_ids.iter().find(|chapter_id| {
                !chapters
                    .iter()
                    .any(|chapter| chapter.id.as_str() == chapter_id.as_str())
            }) {
                return Err(SceneReviewError::CandidateNotFound(unknown.clone()));
            }
            chapter_ids.to_vec()
        };
        let candidates = self.candidates(
            run_id,
            SceneReviewQuery {
                chapter_ids: selected.clone(),
                statuses: Vec::new(),
            },
        )?;
        let reviewed = set
            .reviewed
            .iter()
            .map(|record| record.candidate_id.as_str())
            .collect::<HashSet<_>>();
        if candidates
            .iter()
            .any(|candidate| !reviewed.contains(candidate.id.as_str()))
        {
            return Err(SceneReviewError::UnconfirmedScenes(
                "one or more scene candidates are not reviewed".to_owned(),
            ));
        }
        Ok(set)
    }
}

#[derive(Debug, Clone)]
struct ChapterData {
    id: String,
    text: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct StoredSceneSet {
    scenes: Vec<SceneReviewRecord>,
    reviewed: Vec<SceneReviewRecord>,
    category_rules: Vec<SceneCategoryRuleSnapshot>,
}

fn load_chapters(
    storage: &Storage,
    source_id: EntityId,
    source_revision: i64,
    split_revision: i64,
) -> Result<Vec<ChapterData>, SceneReviewError> {
    let split = storage.get_split_revision(source_id, split_revision)?;
    if split.source_revision != source_revision {
        return Err(SceneReviewError::SourceChanged);
    }
    let bytes = storage.read_blob(&split.node_blob_hash)?;
    let split: SplitDocument = serde_json::from_slice(&bytes)
        .map_err(|error| SceneReviewError::InvalidEvidence(error.to_string()))?;
    Ok(split
        .nodes
        .iter()
        .filter(|node| node.is_chapter())
        .enumerate()
        .map(|(index, node)| ChapterData {
            id: format!("chapter-{}", node.chapter_index.unwrap_or(index)),
            text: node.text.clone(),
        })
        .collect())
}

fn select_chapters(requested: &[String], chapters: &[ChapterData]) -> Vec<String> {
    if requested.is_empty() {
        return chapters.iter().map(|chapter| chapter.id.clone()).collect();
    }
    let known = chapters
        .iter()
        .map(|chapter| chapter.id.as_str())
        .collect::<HashSet<_>>();
    let mut selected = Vec::new();
    for id in requested {
        if known.contains(id.as_str()) && !selected.contains(id) {
            selected.push(id.clone());
        }
    }
    selected
}

fn validate_categories(categories: &[SceneCategoryRule]) -> Result<(), SceneReviewError> {
    let mut seen = HashSet::new();
    for category in categories {
        if category.id.trim().is_empty() || category.name.trim().is_empty() {
            return Err(SceneReviewError::InvalidCategory(category.id.clone()));
        }
        if !seen.insert(category.id.as_str()) {
            return Err(SceneReviewError::InvalidCategory(format!(
                "duplicate category {}",
                category.id
            )));
        }
    }
    Ok(())
}

fn parse_located_assessment(
    json: &str,
    text: &str,
    source_hash: &str,
) -> Result<LocatedSceneAssessment, SceneReviewError> {
    if let Ok(located) = serde_json::from_str::<LocatedSceneAssessment>(json) {
        // A prior revision may contain byte ranges, but model supplied
        // coordinates are never trusted.  Re-resolve the paragraph/quote
        // anchors against the current immutable chapter text.
        let source_hash_from_record = located.source_hash;
        let evidence = located
            .scenes
            .into_iter()
            .map(|scene| scene.source)
            .collect();
        let mut recalculated = locate_scenes(text, evidence, source_hash);
        recalculated.source_hash = source_hash_from_record;
        return Ok(recalculated);
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct EvidenceAssessment {
        scenes: Vec<SceneEvidence>,
        source_hash: String,
    }
    let evidence: EvidenceAssessment = serde_json::from_str(json)
        .map_err(|error| SceneReviewError::InvalidEvidence(error.to_string()))?;
    let mut located = locate_scenes(text, evidence.scenes, source_hash);
    located.source_hash = evidence.source_hash;
    Ok(located)
}

fn adjusted_evidence(
    candidate: &SceneCandidate,
    decision: &SceneDecision,
) -> Result<SceneEvidence, SceneReviewError> {
    let changed = decision.start_paragraph_id.is_some()
        || decision.end_paragraph_id.is_some()
        || decision.start_quote.is_some()
        || decision.end_quote.is_some();
    if !changed {
        return Ok(candidate.source.clone());
    }
    let evidence = SceneEvidence {
        category_id: decision
            .category_id
            .clone()
            .unwrap_or_else(|| candidate.source.category_id.clone()),
        start_paragraph_id: decision
            .start_paragraph_id
            .clone()
            .ok_or_else(|| SceneReviewError::InvalidRange(candidate.id.clone()))?,
        end_paragraph_id: decision
            .end_paragraph_id
            .clone()
            .ok_or_else(|| SceneReviewError::InvalidRange(candidate.id.clone()))?,
        start_quote: decision
            .start_quote
            .clone()
            .ok_or_else(|| SceneReviewError::InvalidRange(candidate.id.clone()))?,
        end_quote: decision
            .end_quote
            .clone()
            .ok_or_else(|| SceneReviewError::InvalidRange(candidate.id.clone()))?,
        evidence: candidate.source.evidence.clone(),
    };
    if evidence.start_quote.trim().is_empty() || evidence.end_quote.trim().is_empty() {
        return Err(SceneReviewError::InvalidRange(candidate.id.clone()));
    }
    Ok(evidence)
}

fn candidate_id(chapter_id: &str, index: usize, scene: &LocatedScene) -> String {
    let canonical = serde_json::json!({
        "chapterId": chapter_id,
        "index": index,
        "source": &scene.source,
        "startByte": scene.start_byte,
        "endByte": scene.end_byte,
    });
    let mut hasher = Sha256::new();
    hasher.update(canonical.to_string().as_bytes());
    format!("scene-{:x}", hasher.finalize())
}

fn hash_text(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn merge_approved_scenes(mut scenes: Vec<SceneReviewRecord>) -> Vec<SceneReviewRecord> {
    // Scene recognition can emit more than one category for the same plot
    // range. Once the ranges overlap, they describe one editable
    // span, so keep one record and union every category/evidence item.
    // Disjoint ranges stay independent even inside one paragraph or
    // when their half-open byte boundaries touch.
    scenes.sort_by_key(|scene| {
        (
            scene.chapter_id.clone(),
            scene.start_byte.unwrap_or(usize::MAX),
            scene.end_byte.unwrap_or(usize::MAX),
            scene.candidate_id.clone(),
        )
    });
    let mut merged: Vec<SceneReviewRecord> = Vec::new();
    for scene in scenes {
        let Some(previous) = merged.last_mut() else {
            merged.push(scene);
            continue;
        };
        let overlapping = previous.chapter_id == scene.chapter_id
            && previous.start_byte.zip(previous.end_byte).is_some()
            && scene.start_byte.zip(scene.end_byte).is_some()
            && scene.start_byte.unwrap_or(usize::MAX) < previous.end_byte.unwrap_or(0);
        if !overlapping {
            merged.push(scene);
            continue;
        }
        let previous_end = previous.end_byte.unwrap_or(0);
        let scene_end = scene.end_byte.unwrap_or(0);
        previous.end_byte = Some(previous_end.max(scene_end));
        if scene_end > previous_end {
            previous.end_paragraph_id = scene.end_paragraph_id.clone();
            previous.end_quote = scene.end_quote.clone();
        }
        for category_id in scene
            .category_ids
            .iter()
            .chain(std::iter::once(&scene.category_id))
        {
            if !previous.category_ids.contains(category_id) {
                previous.category_ids.push(category_id.clone());
            }
        }
        previous.evidence = format!("{}；{}", previous.evidence, scene.evidence);
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use renovel_text::{DocumentNode, DocumentNodeKind, SplitOptions, SplitPreset};
    use tempfile::TempDir;

    fn category(id: &str) -> SceneCategoryRule {
        SceneCategoryRule {
            id: id.to_owned(),
            name: id.to_owned(),
            rule: "keep factual action".to_owned(),
            enabled: true,
        }
    }

    #[test]
    fn category_rules_require_unique_ids_and_non_empty_identity() {
        assert!(validate_categories(&[category("a"), category("a")]).is_err());
        assert!(
            validate_categories(&[SceneCategoryRule {
                id: "".to_owned(),
                name: "x".to_owned(),
                rule: "x".to_owned(),
                enabled: true
            }])
            .is_err()
        );
    }

    #[test]
    fn touching_ranges_remain_independent_without_swallowing_a_gap() {
        let record = |id: &str, start: usize, end: usize| SceneReviewRecord {
            candidate_id: id.to_owned(),
            chapter_id: "chapter-0".to_owned(),
            category_id: id.to_owned(),
            category_ids: vec![id.to_owned()],
            start_paragraph_id: "p1".to_owned(),
            end_paragraph_id: "p1".to_owned(),
            start_quote: id.to_owned(),
            end_quote: id.to_owned(),
            start_byte: Some(start),
            end_byte: Some(end),
            source_hash: "hash".to_owned(),
            evidence: id.to_owned(),
            decision: "approved".to_owned(),
            review_required: false,
        };
        assert_eq!(
            merge_approved_scenes(vec![record("a", 0, 2), record("b", 2, 4)]).len(),
            2
        );
        assert_eq!(
            merge_approved_scenes(vec![record("a", 0, 2), record("b", 3, 4)]).len(),
            2
        );
    }

    #[test]
    fn overlapping_same_paragraph_scenes_union_categories_and_keep_disjoint_plot_ranges() {
        let record = |id: &str, category: &str, start: usize, end: usize| SceneReviewRecord {
            candidate_id: id.to_owned(),
            chapter_id: "chapter-0".to_owned(),
            category_id: category.to_owned(),
            category_ids: vec![category.to_owned()],
            start_paragraph_id: "p7".to_owned(),
            end_paragraph_id: "p7".to_owned(),
            start_quote: format!("{id}-start"),
            end_quote: format!("{id}-end"),
            start_byte: Some(start),
            end_byte: Some(end),
            source_hash: "hash".to_owned(),
            evidence: format!("evidence-{id}"),
            decision: "approved".to_owned(),
            review_required: false,
        };

        let merged = merge_approved_scenes(vec![
            record("scene-a", "action", 10, 30),
            record("scene-b", "style", 20, 40),
        ]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].start_byte, Some(10));
        assert_eq!(merged[0].end_byte, Some(40));
        assert_eq!(merged[0].category_ids, vec!["action", "style"]);
        assert!(merged[0].evidence.contains("evidence-scene-a"));
        assert!(merged[0].evidence.contains("evidence-scene-b"));

        let disjoint = merge_approved_scenes(vec![
            record("scene-c", "action", 10, 20),
            record("scene-d", "style", 25, 40),
        ]);
        assert_eq!(disjoint.len(), 2);
    }

    fn hash(text: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(text.as_bytes());
        format!("{:x}", hasher.finalize())
    }

    fn fixture(
        text: &str,
        identification: &str,
    ) -> (TempDir, Arc<Storage>, EntityId, EntityId, EntityId) {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let project = storage.create_project("review").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let source_revision = storage
            .append_source_revision(source.id, 0, text.as_bytes(), "UTF-8")
            .expect("source revision");
        let split = renovel_text::SplitDocument {
            input_hash: hash(text),
            input_byte_len: text.len(),
            options: SplitOptions::default(),
            preset: SplitPreset::Auto,
            preset_scores: Vec::new(),
            nodes: vec![DocumentNode {
                kind: DocumentNodeKind::Chapter,
                title: Some("第一章".to_owned()),
                text: text.to_owned(),
                byte_start: 0,
                byte_end: text.len(),
                volume_number: None,
                chapter_number: Some(1),
                volume_index: None,
                chapter_index: Some(0),
                rule: "test".to_owned(),
                score: 100,
            }],
            chapter_count: 1,
            volume_count: 0,
            warnings: Vec::new(),
            requires_confirmation: false,
        };
        let split_json = serde_json::to_vec(&split).expect("split json");
        let split_revision = storage
            .append_split_revision(
                source.id,
                source_revision.revision,
                "review-split",
                "{}",
                &split_json,
                1,
                1,
            )
            .expect("split revision");
        let chapter_hash = hash(text);
        let summary_run = storage
            .start_summary_run(
                project.id,
                source.id,
                source_revision.revision,
                split_revision.revision,
                &source_revision.working_blob_hash,
                "snapshot-hash",
                "{}",
                "review-run",
                &[renovel_storage::SummaryChapterSpec {
                    chapter_id: "chapter-0".to_owned(),
                    chapter_order: 0,
                    source_hash: chapter_hash,
                }],
            )
            .expect("summary run");
        let task = storage
            .list_summary_chapters(summary_run.id)
            .expect("tasks")
            .into_iter()
            .next()
            .expect("task");
        storage
            .append_summary_revision(
                task.id,
                "succeeded",
                "succeeded",
                "succeeded",
                Some(r#"{"characters":[],"keyEvents":[],"plot":""}"#),
                Some(identification),
                None,
                None,
                true,
            )
            .expect("summary revision");
        (directory, storage, project.id, source.id, summary_run.id)
    }

    fn fixture_two_chapters() -> (TempDir, Arc<Storage>, EntityId) {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let project = storage.create_project("review-two").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let first = "第一章🙂\n";
        let second = "第二章\n";
        let text = format!("{first}{second}");
        let source_revision = storage
            .append_source_revision(source.id, 0, text.as_bytes(), "UTF-8")
            .expect("source revision");
        let split = renovel_text::SplitDocument {
            input_hash: hash(&text),
            input_byte_len: text.len(),
            options: SplitOptions::default(),
            preset: SplitPreset::Auto,
            preset_scores: Vec::new(),
            nodes: vec![
                DocumentNode {
                    kind: DocumentNodeKind::Chapter,
                    title: Some("第一章".to_owned()),
                    text: first.to_owned(),
                    byte_start: 0,
                    byte_end: first.len(),
                    volume_number: None,
                    chapter_number: Some(1),
                    volume_index: None,
                    chapter_index: Some(0),
                    rule: "test".to_owned(),
                    score: 100,
                },
                DocumentNode {
                    kind: DocumentNodeKind::Chapter,
                    title: Some("第二章".to_owned()),
                    text: second.to_owned(),
                    byte_start: first.len(),
                    byte_end: text.len(),
                    volume_number: None,
                    chapter_number: Some(2),
                    volume_index: None,
                    chapter_index: Some(1),
                    rule: "test".to_owned(),
                    score: 100,
                },
            ],
            chapter_count: 2,
            volume_count: 0,
            warnings: Vec::new(),
            requires_confirmation: false,
        };
        let split_json = serde_json::to_vec(&split).expect("split json");
        let split_revision = storage
            .append_split_revision(
                source.id,
                source_revision.revision,
                "review-two-split",
                "{}",
                &split_json,
                2,
                1,
            )
            .expect("split revision");
        let summary_run = storage
            .start_summary_run(
                project.id,
                source.id,
                source_revision.revision,
                split_revision.revision,
                &source_revision.working_blob_hash,
                "snapshot-hash",
                "{}",
                "review-two-run",
                &[
                    renovel_storage::SummaryChapterSpec {
                        chapter_id: "chapter-0".to_owned(),
                        chapter_order: 0,
                        source_hash: hash(first),
                    },
                    renovel_storage::SummaryChapterSpec {
                        chapter_id: "chapter-1".to_owned(),
                        chapter_order: 1,
                        source_hash: hash(second),
                    },
                ],
            )
            .expect("summary run");
        for (chapter_id, chapter_text, category) in [
            ("chapter-0", first, "cat-a"),
            ("chapter-1", second, "cat-b"),
        ] {
            let task = storage
                .get_summary_chapter_by_id(summary_run.id, chapter_id)
                .expect("task");
            let identification = format!(
                r#"{{"sourceHash":"{}","scenes":[{{"categoryId":"{}","startParagraphId":"p1","endParagraphId":"p1","startQuote":"{}","endQuote":"{}","evidence":"一段"}}]}}"#,
                hash(chapter_text),
                category,
                chapter_text.trim(),
                chapter_text.trim()
            );
            storage
                .append_summary_revision(
                    task.id,
                    "succeeded",
                    "succeeded",
                    "succeeded",
                    Some(r#"{"characters":[],"keyEvents":[],"plot":""}"#),
                    Some(&identification),
                    None,
                    None,
                    true,
                )
                .expect("summary revision");
        }
        (directory, storage, summary_run.id)
    }

    #[test]
    fn review_resolves_emoji_crlf_cross_paragraph_ranges_and_persists_reproducibly() {
        let text = "第一段🙂\r\n第二段。\r\n";
        let identification = format!(
            r#"{{"sourceHash":"{}","scenes":[{{"categoryId":"cat","startParagraphId":"p1","endParagraphId":"p2","startQuote":"第一段🙂","endQuote":"第二段。","evidence":"两段"}}]}}"#,
            hash(text)
        );
        let (_directory, storage, project_id, _source_id, run_id) = fixture(text, &identification);
        let service = SceneReviewService::new(Arc::clone(&storage));
        let candidates = service
            .candidates(run_id, SceneReviewQuery::default())
            .expect("candidates");
        assert_eq!(candidates.len(), 1);
        let candidate = &candidates[0];
        assert_eq!(
            candidate.highlight.as_ref().expect("highlight").text,
            "第一段🙂\r\n第二段。"
        );
        let set = service
            .review(
                run_id,
                SceneReviewRequest {
                    source_revision: 1,
                    split_revision: 1,
                    chapter_ids: vec!["chapter-0".to_owned()],
                    categories: vec![category("cat")],
                    decisions: vec![SceneDecision {
                        candidate_id: candidate.id.clone(),
                        action: "approve".to_owned(),
                        category_id: None,
                        start_paragraph_id: None,
                        end_paragraph_id: None,
                        start_quote: None,
                        end_quote: None,
                    }],
                },
            )
            .expect("review");
        assert_eq!(set.scenes.len(), 1);
        assert_eq!(set.reviewed[0].decision, "approved");
        let planned = service
            .approved_set_for_planning(run_id, 1, 1, &["chapter-0".to_owned()])
            .expect("planning set");
        assert_eq!(planned.id, set.id);
        assert_eq!(
            storage
                .list_approved_scene_sets(run_id)
                .expect("history")
                .len(),
            1
        );
        assert_eq!(project_id, set.project_id);
    }

    #[test]
    fn prior_coordinates_are_ignored_and_recomputed_from_current_anchors() {
        let text = "锚点🙂\n";
        let identification = serde_json::json!({
            "sourceHash": hash(text),
            "scenes": [{
                "source": {
                    "categoryId": "cat",
                    "startParagraphId": "p1",
                    "endParagraphId": "p1",
                    "startQuote": "锚点🙂",
                    "endQuote": "锚点🙂",
                    "evidence": "锚点"
                },
                "startByte": 9999,
                "endByte": 10000,
                "reviewRequired": false
            }]
        })
        .to_string();
        let (_directory, storage, _project_id, _source_id, run_id) = fixture(text, &identification);
        let candidate = SceneReviewService::new(storage)
            .candidates(run_id, SceneReviewQuery::default())
            .expect("candidate")
            .pop()
            .expect("candidate");
        assert!(!candidate.review_required);
        assert_eq!(
            candidate.highlight.expect("highlight").text,
            text.trim_end()
        );
    }

    #[test]
    fn partial_reviews_accumulate_into_the_next_approved_set_revision() {
        let (_directory, storage, run_id) = fixture_two_chapters();
        let service = SceneReviewService::new(Arc::clone(&storage));
        let first_candidate = service
            .candidates(
                run_id,
                SceneReviewQuery {
                    chapter_ids: vec!["chapter-0".to_owned()],
                    statuses: Vec::new(),
                },
            )
            .expect("first candidates")
            .pop()
            .expect("first candidate");
        let first = service
            .review(
                run_id,
                SceneReviewRequest {
                    source_revision: 1,
                    split_revision: 1,
                    chapter_ids: vec!["chapter-0".to_owned()],
                    categories: vec![category("cat-a")],
                    decisions: vec![SceneDecision {
                        candidate_id: first_candidate.id,
                        action: "approve".to_owned(),
                        category_id: None,
                        start_paragraph_id: None,
                        end_paragraph_id: None,
                        start_quote: None,
                        end_quote: None,
                    }],
                },
            )
            .expect("first review");
        let second_candidate = service
            .candidates(
                run_id,
                SceneReviewQuery {
                    chapter_ids: vec!["chapter-1".to_owned()],
                    statuses: Vec::new(),
                },
            )
            .expect("second candidates")
            .pop()
            .expect("second candidate");
        let second = service
            .review(
                run_id,
                SceneReviewRequest {
                    source_revision: 1,
                    split_revision: 1,
                    chapter_ids: vec!["chapter-1".to_owned()],
                    categories: vec![category("cat-b")],
                    decisions: vec![SceneDecision {
                        candidate_id: second_candidate.id,
                        action: "approve".to_owned(),
                        category_id: None,
                        start_paragraph_id: None,
                        end_paragraph_id: None,
                        start_quote: None,
                        end_quote: None,
                    }],
                },
            )
            .expect("second review");
        assert_eq!(first.revision, 1);
        assert_eq!(second.revision, 2);
        assert_eq!(second.scenes.len(), 2);
        assert_eq!(second.reviewed.len(), 2);
        assert_eq!(
            service
                .approved_set_for_planning(run_id, 1, 1, &[])
                .expect("planning")
                .id,
            second.id
        );
        assert_eq!(
            storage
                .list_approved_scene_sets(run_id)
                .expect("history")
                .iter()
                .filter(|set| set.status == "superseded")
                .count(),
            1
        );
    }

    #[test]
    fn duplicate_or_missing_evidence_cannot_be_approved_and_unknown_categories_are_rejected() {
        let text = "同同\n";
        let identification = format!(
            r#"{{"sourceHash":"{}","scenes":[{{"categoryId":"cat","startParagraphId":"p1","endParagraphId":"p1","startQuote":"同","endQuote":"同","evidence":"重复"}}]}}"#,
            hash(text)
        );
        let (_directory, storage, _project_id, _source_id, run_id) = fixture(text, &identification);
        let service = SceneReviewService::new(Arc::clone(&storage));
        let candidate = service
            .candidates(run_id, SceneReviewQuery::default())
            .expect("candidate")
            .pop()
            .expect("candidate");
        assert!(candidate.review_required);
        let error = service.review(
            run_id,
            SceneReviewRequest {
                source_revision: 1,
                split_revision: 1,
                chapter_ids: vec!["chapter-0".to_owned()],
                categories: vec![category("cat")],
                decisions: vec![SceneDecision {
                    candidate_id: candidate.id.clone(),
                    action: "approve".to_owned(),
                    category_id: None,
                    start_paragraph_id: None,
                    end_paragraph_id: None,
                    start_quote: None,
                    end_quote: None,
                }],
            },
        );
        assert!(matches!(error, Err(SceneReviewError::ReviewRequired(_))));

        let missing = format!(
            r#"{{"sourceHash":"{}","scenes":[{{"categoryId":"cat","startParagraphId":"p9","endParagraphId":"p9","startQuote":"找不到","endQuote":"找不到","evidence":"缺失"}}]}}"#,
            hash(text)
        );
        let (_directory, storage, _project_id, _source_id, run_id) = fixture(text, &missing);
        let service = SceneReviewService::new(storage);
        let candidate = service
            .candidates(run_id, SceneReviewQuery::default())
            .expect("candidate")
            .pop()
            .expect("candidate");
        assert!(candidate.review_required);
        let unknown = service.review(
            run_id,
            SceneReviewRequest {
                source_revision: 1,
                split_revision: 1,
                chapter_ids: vec!["chapter-0".to_owned()],
                categories: vec![category("other")],
                decisions: vec![SceneDecision {
                    candidate_id: candidate.id,
                    action: "reject".to_owned(),
                    category_id: Some("missing".to_owned()),
                    start_paragraph_id: None,
                    end_paragraph_id: None,
                    start_quote: None,
                    end_quote: None,
                }],
            },
        );
        assert!(
            unknown.is_ok(),
            "rejecting a missing candidate remains an explicit review"
        );
        let unknown_category = service.review(
            run_id,
            SceneReviewRequest {
                source_revision: 1,
                split_revision: 1,
                chapter_ids: vec!["chapter-0".to_owned()],
                categories: vec![category("other")],
                decisions: vec![SceneDecision {
                    candidate_id: service
                        .candidates(run_id, SceneReviewQuery::default())
                        .expect("candidate")
                        .pop()
                        .expect("candidate")
                        .id,
                    action: "approve".to_owned(),
                    category_id: Some("missing".to_owned()),
                    start_paragraph_id: None,
                    end_paragraph_id: None,
                    start_quote: None,
                    end_quote: None,
                }],
            },
        );
        assert!(matches!(
            unknown_category,
            Err(SceneReviewError::InvalidCategory(_))
        ));
    }

    #[test]
    fn explicit_anchor_adjustment_resolves_missing_evidence_and_stale_source_invalidates_set() {
        let text = "可见🙂\n";
        let identification = format!(
            r#"{{"sourceHash":"{}","scenes":[{{"categoryId":"cat","startParagraphId":"p9","endParagraphId":"p9","startQuote":"不存在","endQuote":"不存在","evidence":"缺失"}}]}}"#,
            hash(text)
        );
        let (_directory, storage, project_id, source_id, run_id) = fixture(text, &identification);
        let service = SceneReviewService::new(Arc::clone(&storage));
        let candidate = service
            .candidates(run_id, SceneReviewQuery::default())
            .expect("candidate")
            .pop()
            .expect("candidate");
        let set = service
            .review(
                run_id,
                SceneReviewRequest {
                    source_revision: 1,
                    split_revision: 1,
                    chapter_ids: vec!["chapter-0".to_owned()],
                    categories: vec![category("cat")],
                    decisions: vec![SceneDecision {
                        candidate_id: candidate.id,
                        action: "approve".to_owned(),
                        category_id: None,
                        start_paragraph_id: Some("p1".to_owned()),
                        end_paragraph_id: Some("p1".to_owned()),
                        start_quote: Some("可见🙂".to_owned()),
                        end_quote: Some("可见🙂".to_owned()),
                    }],
                },
            )
            .expect("adjusted review");
        assert_eq!(set.scenes.len(), 1);
        assert_eq!(set.category_rules[0].rule, "keep factual action");
        let split = storage
            .get_split_revision(source_id, 1)
            .expect("split revision");
        let split_bytes = storage
            .read_blob(&split.node_blob_hash)
            .expect("split blob");
        storage
            .append_split_revision(
                source_id,
                1,
                "review-split-new",
                "{}",
                &split_bytes,
                split.node_count,
                split.chapter_count,
            )
            .expect("new split");
        assert!(matches!(
            service.approved_set_for_planning(run_id, 1, 1, &["chapter-0".to_owned()]),
            Err(SceneReviewError::SourceChanged)
        ));
        storage
            .append_source_revision(source_id, 1, b"new", "UTF-8")
            .expect("new source");
        assert!(matches!(
            service.approved_set_for_planning(run_id, 1, 1, &["chapter-0".to_owned()]),
            Err(SceneReviewError::SourceChanged)
        ));
        assert_eq!(
            storage
                .get_approved_scene_set(set.id)
                .expect("stale set")
                .status,
            "stale"
        );
        assert_eq!(set.project_id, project_id);
    }

    #[test]
    fn regeneration_invalidates_only_the_current_approval() {
        let text = "第一段\n";
        let identification = format!(
            r#"{{"sourceHash":"{}","scenes":[{{"categoryId":"cat","startParagraphId":"p1","endParagraphId":"p1","startQuote":"第一段","endQuote":"第一段","evidence":"一段"}}]}}"#,
            hash(text)
        );
        let (_directory, storage, _project_id, _source_id, run_id) = fixture(text, &identification);
        let service = SceneReviewService::new(Arc::clone(&storage));
        let candidate = service
            .candidates(run_id, SceneReviewQuery::default())
            .expect("candidate")
            .pop()
            .expect("candidate");
        let set = service
            .review(
                run_id,
                SceneReviewRequest {
                    source_revision: 1,
                    split_revision: 1,
                    chapter_ids: vec!["chapter-0".to_owned()],
                    categories: vec![category("cat")],
                    decisions: vec![SceneDecision {
                        candidate_id: candidate.id,
                        action: "approve".to_owned(),
                        category_id: None,
                        start_paragraph_id: None,
                        end_paragraph_id: None,
                        start_quote: None,
                        end_quote: None,
                    }],
                },
            )
            .expect("review");
        let task = storage
            .list_summary_chapters(run_id)
            .expect("tasks")
            .pop()
            .expect("task");
        storage
            .append_summary_revision(
                task.id,
                "succeeded",
                "succeeded",
                "succeeded",
                Some(r#"{"characters":[],"keyEvents":[],"plot":"new"}"#),
                Some(&identification),
                None,
                None,
                true,
            )
            .expect("regenerated revision");
        storage
            .invalidate_approved_scene_sets_for_chapter(run_id, "chapter-0")
            .expect("invalidate");
        assert!(service.current_set(run_id).expect("current").is_none());
        assert_eq!(
            storage
                .get_approved_scene_set(set.id)
                .expect("history")
                .status,
            "stale"
        );
    }
}
