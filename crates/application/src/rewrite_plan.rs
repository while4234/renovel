//! Deterministic planning for approved local rewrite windows.
//!
//! This module deliberately stops before any provider call.  It turns an
//! immutable [`ApprovedSceneSet`](renovel_domain::ApprovedSceneSet) into a
//! source-bound, replayable budget.  Later generation code can therefore
//! treat every field in a plan as an input contract rather than re-discovering
//! ranges or rules from model output.

use std::collections::{BTreeMap, HashMap};

use renovel_domain::{
    RewriteCategoryRule, RewriteChapter, RewritePlan, RewritePlanRequest, RewriteWindow,
};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// A deterministic local planning error.  The variants distinguish stale
/// source fences and invalid user configuration from an unachievable token or
/// character target, so the UI can ask for a new approval when needed.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum RewritePlanError {
    #[error("rewrite plan source snapshot is stale")]
    StaleSnapshot,
    #[error("rewrite plan source hash is invalid: {0}")]
    SourceHashMismatch(String),
    #[error("rewrite plan has no chapter text for scene {0}")]
    MissingChapter(String),
    #[error("rewrite scene has an invalid byte range: {0}")]
    InvalidRange(String),
    #[error("rewrite scene overlaps a protected title or context range: {0}")]
    ProtectedRange(String),
    #[error("rewrite scene has no editable non-whitespace text: {0}")]
    RangeTooSmall(String),
    #[error("rewrite category is unknown: {0}")]
    UnknownCategory(String),
    #[error("rewrite category is invalid: {0}")]
    InvalidCategory(String),
    #[error("rewrite category rules conflict: {0}")]
    CategoryConflict(String),
    #[error("rewrite target cannot be achieved in the approved ranges: {0}")]
    TargetUnachievable(String),
    #[error("rewrite token budget is insufficient: {0}")]
    TokenBudgetExceeded(String),
    #[error("rewrite plan serialization failed: {0}")]
    Serialization(String),
}

/// Stateless planner facade.  Keeping this as a type gives host adapters a
/// stable use-case boundary while the actual algorithm remains deterministic.
#[derive(Debug, Clone, Copy, Default)]
pub struct RewritePlanService;

impl RewritePlanService {
    pub const fn new() -> Self {
        Self
    }

    pub fn plan(&self, request: RewritePlanRequest) -> Result<RewritePlan, RewritePlanError> {
        build_rewrite_plan(request)
    }

    pub fn build(&self, request: RewritePlanRequest) -> Result<RewritePlan, RewritePlanError> {
        self.plan(request)
    }
}

/// Build a rewrite plan without storage or model access.
pub fn build_rewrite_plan(request: RewritePlanRequest) -> Result<RewritePlan, RewritePlanError> {
    validate_snapshot(&request)?;
    let rules = resolve_rules(&request)?;
    let chapters = chapter_map(&request.chapters)?;
    let input_hash = request_input_hash(&request)?;

    let mut candidates = Vec::new();
    let mut candidate_fingerprints = HashMap::<String, String>::new();
    for scene in request
        .approved_scene_set
        .scenes
        .iter()
        .filter(|scene| scene.decision.eq_ignore_ascii_case("approved"))
    {
        let chapter = chapters
            .get(scene.chapter_id.as_str())
            .ok_or_else(|| RewritePlanError::MissingChapter(scene.chapter_id.clone()))?;
        // PR-12 binds each scene to its chapter text hash, while the approved
        // set binds the whole run to the source revision hash.  Check both
        // fences independently so a multi-chapter plan cannot compare a
        // chapter hash with the whole-source hash.
        if scene.source_hash != digest(chapter.text.as_bytes()) {
            return Err(RewritePlanError::StaleSnapshot);
        }
        let (start, end) = scene_range(scene.start_byte, scene.end_byte, &scene.candidate_id)?;
        if end > chapter.text.len()
            || !chapter.text.is_char_boundary(start)
            || !chapter.text.is_char_boundary(end)
        {
            return Err(RewritePlanError::InvalidRange(format!(
                "{} [{start}, {end}) is outside UTF-8 text",
                scene.candidate_id
            )));
        }
        if chapter
            .protected_ranges
            .iter()
            .any(|protected| ranges_overlap(start, end, protected.start_byte, protected.end_byte))
        {
            return Err(RewritePlanError::ProtectedRange(scene.candidate_id.clone()));
        }

        let category_ids = category_ids(scene)?;
        validate_category_membership(&category_ids, &rules, &scene.candidate_id)?;
        validate_category_conflicts(&category_ids, &rules, &scene.candidate_id)?;
        let fingerprint = format!(
            "{}|{}|{}|{}|{}",
            scene.candidate_id,
            scene.chapter_id,
            start,
            end,
            category_ids.join(",")
        );
        if let Some(previous) =
            candidate_fingerprints.insert(scene.candidate_id.clone(), fingerprint.clone())
        {
            if previous != fingerprint {
                return Err(RewritePlanError::InvalidRange(format!(
                    "duplicate candidate {} has different evidence",
                    scene.candidate_id
                )));
            }
            // Replayed review payloads can contain an identical record.  It is
            // safe to discard that duplicate before unioning ranges.
            continue;
        }
        candidates.push(Candidate {
            candidate_id: scene.candidate_id.clone(),
            chapter_id: scene.chapter_id.clone(),
            start,
            end,
            category_ids,
            approved_evidence: scene.evidence.trim().to_owned(),
        });
    }

    if candidates.is_empty() {
        return skipped_plan(&request, input_hash);
    }

    candidates.sort_by(|left, right| {
        left.chapter_id
            .cmp(&right.chapter_id)
            .then(left.start.cmp(&right.start))
            .then(left.end.cmp(&right.end))
            .then(left.candidate_id.cmp(&right.candidate_id))
    });
    let merged = merge_candidates(candidates);
    let mut drafts = merged
        .into_iter()
        .map(|merged| make_window_draft(merged, &chapters, &rules, &request))
        .collect::<Result<Vec<_>, _>>()?;
    let weights = drafts.iter().map(|draft| draft.weight).collect::<Vec<_>>();
    let allocations = allocate_target(request.target_delta, &weights)?;
    for (draft, allocation) in drafts.iter_mut().zip(allocations) {
        draft.target_delta = allocation;
        check_token_budget(draft, &request)?;
    }

    let windows = drafts.into_iter().map(finish_window).collect::<Vec<_>>();
    let total_target_delta = windows.iter().map(|window| window.target_delta).sum();
    if total_target_delta != request.target_delta {
        return Err(RewritePlanError::TargetUnachievable(format!(
            "allocated {total_target_delta}, requested {}",
            request.target_delta
        )));
    }
    let plan_id = digest(format!(
        "{}|{}|{}|{}",
        input_hash,
        request.source_revision,
        request.split_revision,
        windows
            .iter()
            .map(|window| format!("{}:{}", window.window_id, window.target_delta))
            .collect::<Vec<_>>()
            .join("|")
    ));
    Ok(RewritePlan {
        budget: None,
        plan_id,
        source_revision: request.source_revision,
        split_revision: request.split_revision,
        source_hash: request.source_hash,
        target_delta: request.target_delta,
        total_target_delta,
        input_hash,
        skipped: false,
        skip_reason: None,
        fixed_facts: request.fixed_facts,
        windows,
    })
}

#[derive(Debug, Clone)]
struct Candidate {
    candidate_id: String,
    chapter_id: String,
    start: usize,
    end: usize,
    category_ids: Vec<String>,
    approved_evidence: String,
}

#[derive(Debug, Clone)]
struct MergedCandidate {
    chapter_id: String,
    start: usize,
    end: usize,
    category_ids: Vec<String>,
    approved_evidence: String,
}

#[derive(Debug, Clone)]
struct WindowDraft {
    window_id: String,
    chapter_id: String,
    start_byte: usize,
    end_byte: usize,
    category_ids: Vec<String>,
    category_rules: Vec<RewriteCategoryRule>,
    original_text: String,
    preceding_context: String,
    following_context: String,
    approved_evidence: String,
    fixed_facts: BTreeMap<String, String>,
    target_delta: usize,
    weight: usize,
    estimated_input_tokens: usize,
    required_output_tokens: usize,
    expected_original_hash: String,
    input_hash: String,
}

fn validate_snapshot(request: &RewritePlanRequest) -> Result<(), RewritePlanError> {
    if request.source_hash.trim().is_empty()
        || request.approved_scene_set.source_hash != request.source_hash
        || request.approved_scene_set.source_revision != request.source_revision
        || request.approved_scene_set.split_revision != request.split_revision
        || request.approved_scene_set.status != "current"
    {
        return Err(RewritePlanError::StaleSnapshot);
    }
    Ok(())
}

fn resolve_rules(
    request: &RewritePlanRequest,
) -> Result<BTreeMap<String, RewriteCategoryRule>, RewritePlanError> {
    let mut rules = BTreeMap::new();
    if request.rules.is_empty() {
        for snapshot in &request.approved_scene_set.category_rules {
            let rule = RewriteCategoryRule {
                id: snapshot.id.clone(),
                name: snapshot.name.clone(),
                rule: snapshot.rule.clone(),
                enabled: snapshot.enabled,
                conflicts_with: Vec::new(),
            };
            insert_rule(&mut rules, rule)?;
        }
    } else {
        for rule in &request.rules {
            insert_rule(&mut rules, rule.clone())?;
        }
        let snapshots = request
            .approved_scene_set
            .category_rules
            .iter()
            .map(|snapshot| (snapshot.id.as_str(), snapshot))
            .collect::<HashMap<_, _>>();
        for rule in &request.rules {
            let Some(snapshot) = snapshots.get(rule.id.as_str()) else {
                return Err(RewritePlanError::UnknownCategory(rule.id.clone()));
            };
            if snapshot.name != rule.name
                || snapshot.rule != rule.rule
                || snapshot.enabled != rule.enabled
            {
                return Err(RewritePlanError::StaleSnapshot);
            }
        }
    }
    for rule in rules.values() {
        if rule.id.trim().is_empty() || rule.name.trim().is_empty() {
            return Err(RewritePlanError::InvalidCategory(rule.id.clone()));
        }
        if rule.rule.trim().is_empty() {
            return Err(RewritePlanError::InvalidCategory(format!(
                "category {} has an empty rule",
                rule.id
            )));
        }
        if !rule.enabled {
            return Err(RewritePlanError::InvalidCategory(format!(
                "category {} is disabled",
                rule.id
            )));
        }
        for conflict in &rule.conflicts_with {
            if !rules.contains_key(conflict) {
                return Err(RewritePlanError::UnknownCategory(conflict.clone()));
            }
        }
    }
    Ok(rules)
}

fn insert_rule(
    rules: &mut BTreeMap<String, RewriteCategoryRule>,
    rule: RewriteCategoryRule,
) -> Result<(), RewritePlanError> {
    if let Some(existing) = rules.get(&rule.id) {
        if existing != &rule {
            return Err(RewritePlanError::InvalidCategory(format!(
                "duplicate category {} has different rules",
                rule.id
            )));
        }
        return Err(RewritePlanError::InvalidCategory(format!(
            "duplicate category {}",
            rule.id
        )));
    }
    rules.insert(rule.id.clone(), rule);
    Ok(())
}

fn chapter_map(
    chapters: &[RewriteChapter],
) -> Result<BTreeMap<String, RewriteChapter>, RewritePlanError> {
    let mut map = BTreeMap::new();
    for chapter in chapters {
        if chapter.chapter_id.trim().is_empty() {
            return Err(RewritePlanError::MissingChapter(
                "empty chapter id".to_owned(),
            ));
        }
        if map
            .insert(chapter.chapter_id.clone(), chapter.clone())
            .is_some()
        {
            return Err(RewritePlanError::InvalidRange(format!(
                "duplicate chapter {}",
                chapter.chapter_id
            )));
        }
        for protected in &chapter.protected_ranges {
            if protected.start_byte >= protected.end_byte
                || protected.end_byte > chapter.text.len()
                || !chapter.text.is_char_boundary(protected.start_byte)
                || !chapter.text.is_char_boundary(protected.end_byte)
            {
                return Err(RewritePlanError::InvalidRange(format!(
                    "protected range in chapter {}",
                    chapter.chapter_id
                )));
            }
        }
    }
    Ok(map)
}

fn scene_range(
    start: Option<usize>,
    end: Option<usize>,
    candidate_id: &str,
) -> Result<(usize, usize), RewritePlanError> {
    let (Some(start), Some(end)) = (start, end) else {
        return Err(RewritePlanError::InvalidRange(candidate_id.to_owned()));
    };
    if start >= end {
        return Err(RewritePlanError::RangeTooSmall(candidate_id.to_owned()));
    }
    Ok((start, end))
}

fn category_ids(
    scene: &renovel_domain::SceneReviewRecord,
) -> Result<Vec<String>, RewritePlanError> {
    let mut ids = if scene.category_ids.is_empty() {
        vec![scene.category_id.clone()]
    } else {
        scene.category_ids.clone()
    };
    if !scene.category_id.is_empty() && !ids.iter().any(|id| id == &scene.category_id) {
        return Err(RewritePlanError::InvalidCategory(format!(
            "scene {} category set omits primary category {}",
            scene.candidate_id, scene.category_id
        )));
    }
    ids.sort();
    ids.dedup();
    if ids.iter().any(|id| id.trim().is_empty()) {
        return Err(RewritePlanError::InvalidCategory(
            scene.candidate_id.clone(),
        ));
    }
    Ok(ids)
}

fn validate_category_membership(
    category_ids: &[String],
    rules: &BTreeMap<String, RewriteCategoryRule>,
    candidate_id: &str,
) -> Result<(), RewritePlanError> {
    for category_id in category_ids {
        if !rules.contains_key(category_id) {
            return Err(RewritePlanError::UnknownCategory(format!(
                "{category_id} in {candidate_id}"
            )));
        }
    }
    Ok(())
}

fn validate_category_conflicts(
    category_ids: &[String],
    rules: &BTreeMap<String, RewriteCategoryRule>,
    candidate_id: &str,
) -> Result<(), RewritePlanError> {
    for left in category_ids {
        for right in category_ids {
            if left >= right {
                continue;
            }
            let left_rule = &rules[left];
            let right_rule = &rules[right];
            if left_rule.conflicts_with.iter().any(|id| id == right)
                || right_rule.conflicts_with.iter().any(|id| id == left)
            {
                return Err(RewritePlanError::CategoryConflict(format!(
                    "{left} conflicts with {right} in {candidate_id}"
                )));
            }
        }
    }
    Ok(())
}

fn append_distinct_evidence(existing: &mut String, incoming: &str) {
    let incoming = incoming.trim();
    if incoming.is_empty() || existing.lines().any(|line| line == incoming) {
        return;
    }
    if !existing.trim().is_empty() {
        existing.push('\n');
    }
    existing.push_str(incoming);
}

fn merge_candidates(candidates: Vec<Candidate>) -> Vec<MergedCandidate> {
    let mut merged = Vec::new();
    for candidate in candidates {
        let Some(last) = merged.last_mut() else {
            merged.push(MergedCandidate {
                chapter_id: candidate.chapter_id,
                start: candidate.start,
                end: candidate.end,
                category_ids: candidate.category_ids,
                approved_evidence: candidate.approved_evidence,
            });
            continue;
        };
        if last.chapter_id == candidate.chapter_id && candidate.start < last.end {
            last.end = last.end.max(candidate.end);
            last.category_ids.extend(candidate.category_ids);
            last.category_ids.sort();
            last.category_ids.dedup();
            append_distinct_evidence(&mut last.approved_evidence, &candidate.approved_evidence);
        } else {
            merged.push(MergedCandidate {
                chapter_id: candidate.chapter_id,
                start: candidate.start,
                end: candidate.end,
                category_ids: candidate.category_ids,
                approved_evidence: candidate.approved_evidence,
            });
        }
    }
    merged
}

fn make_window_draft(
    merged: MergedCandidate,
    chapters: &BTreeMap<String, RewriteChapter>,
    rules: &BTreeMap<String, RewriteCategoryRule>,
    request: &RewritePlanRequest,
) -> Result<WindowDraft, RewritePlanError> {
    validate_category_conflicts(
        &merged.category_ids,
        rules,
        &format!("{}:{}-{}", merged.chapter_id, merged.start, merged.end),
    )?;
    let chapter = chapters
        .get(&merged.chapter_id)
        .ok_or_else(|| RewritePlanError::MissingChapter(merged.chapter_id.clone()))?;
    if chapter.protected_ranges.iter().any(|protected| {
        ranges_overlap(
            merged.start,
            merged.end,
            protected.start_byte,
            protected.end_byte,
        )
    }) {
        return Err(RewritePlanError::ProtectedRange(merged.chapter_id));
    }
    let original_text = chapter.text[merged.start..merged.end].to_owned();
    // Use the same grapheme metric as the chapter-level quality gate. This
    // keeps planning proportions stable for Unicode text and avoids a byte/
    // scalar-count mismatch between the budget and the final measurement.
    let weight = crate::rewrite_quality::count_graphemes_non_whitespace(&original_text);
    if weight == 0 {
        return Err(RewritePlanError::RangeTooSmall(format!(
            "{} [{}, {})",
            merged.chapter_id, merged.start, merged.end
        )));
    }
    let preceding_context = context_before(chapter, merged.start, request.context_chars);
    let following_context = context_after(chapter, merged.end, request.context_chars);
    let rule_text = merged
        .category_ids
        .iter()
        .map(|id| rules[id].rule.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let category_rules = merged
        .category_ids
        .iter()
        .map(|id| rules[id].clone())
        .collect::<Vec<_>>();
    let estimated_input_tokens = estimate_tokens(&format!(
        "{}{}{}{}{}",
        original_text,
        preceding_context,
        following_context,
        rule_text,
        facts_text(&request.fixed_facts)
    ));
    let expected_original_hash = digest(original_text.as_bytes());
    let window_id = format!(
        "window-{}",
        &digest(format!(
            "{}|{}|{}|{}",
            request.source_hash, merged.chapter_id, merged.start, merged.end
        ))[..16]
    );
    let input_hash = digest(format!(
        "{}|{}|{}|{}|{}|{}|{}|{}",
        request.source_hash,
        request.source_revision,
        request.split_revision,
        window_id,
        expected_original_hash,
        merged.category_ids.join(","),
        merged.approved_evidence,
        estimated_input_tokens
    ));
    Ok(WindowDraft {
        window_id,
        chapter_id: merged.chapter_id,
        start_byte: merged.start,
        end_byte: merged.end,
        category_ids: merged.category_ids,
        category_rules,
        original_text,
        preceding_context,
        following_context,
        approved_evidence: merged.approved_evidence,
        fixed_facts: request.fixed_facts.clone(),
        target_delta: 0,
        weight,
        estimated_input_tokens,
        required_output_tokens: 0,
        expected_original_hash,
        input_hash,
    })
}

fn finish_window(mut draft: WindowDraft) -> RewriteWindow {
    draft.required_output_tokens = draft.target_delta;
    RewriteWindow {
        window_id: draft.window_id,
        chapter_id: draft.chapter_id,
        start_byte: draft.start_byte,
        end_byte: draft.end_byte,
        category_ids: draft.category_ids,
        category_rules: draft.category_rules,
        original_text: draft.original_text,
        preceding_context: draft.preceding_context,
        following_context: draft.following_context,
        approved_evidence: draft.approved_evidence,
        fixed_facts: draft.fixed_facts,
        target_delta: draft.target_delta,
        weight: draft.weight,
        estimated_input_tokens: draft.estimated_input_tokens,
        required_output_tokens: draft.required_output_tokens,
        expected_original_hash: draft.expected_original_hash,
        input_hash: draft.input_hash,
    }
}

fn allocate_target(target: usize, weights: &[usize]) -> Result<Vec<usize>, RewritePlanError> {
    if weights.is_empty() {
        return Ok(Vec::new());
    }
    let total_weight: u128 = weights.iter().map(|weight| *weight as u128).sum();
    if total_weight == 0 {
        return Err(RewritePlanError::TargetUnachievable(
            "approved ranges contain no non-whitespace text".to_owned(),
        ));
    }
    // Reserve one character for every executable window. The remaining
    // budget is allocated proportionally and rounded by largest remainder,
    // so every window is actionable and the chapter total stays exact.
    let minimum = usize::from(target >= weights.len());
    let distributable = target - minimum * weights.len();
    let target_u128 = distributable as u128;
    let mut result = Vec::with_capacity(weights.len());
    let mut remainders = Vec::with_capacity(weights.len());
    let mut allocated = 0usize;
    for (index, weight) in weights.iter().enumerate() {
        let numerator = target_u128.saturating_mul(*weight as u128);
        let base = (numerator / total_weight) as usize;
        allocated = allocated.saturating_add(base);
        result.push(base.saturating_add(minimum));
        remainders.push((numerator % total_weight, index));
    }
    let remaining = distributable.saturating_sub(allocated);
    remainders.sort_by(|left, right| right.0.cmp(&left.0).then(left.1.cmp(&right.1)));
    for (_, index) in remainders.into_iter().take(remaining) {
        result[index] = result[index].saturating_add(1);
    }
    if result.iter().sum::<usize>() != target {
        return Err(RewritePlanError::TargetUnachievable(format!(
            "target {target} overflows the integer allocation"
        )));
    }
    Ok(result)
}

fn check_token_budget(
    draft: &WindowDraft,
    request: &RewritePlanRequest,
) -> Result<(), RewritePlanError> {
    let required_output_tokens = draft.target_delta;
    if request.max_input_tokens > 0 && draft.estimated_input_tokens > request.max_input_tokens {
        return Err(RewritePlanError::TokenBudgetExceeded(format!(
            "window {} needs {} input tokens, limit {}",
            draft.window_id, draft.estimated_input_tokens, request.max_input_tokens
        )));
    }
    if request.max_output_tokens > 0 && required_output_tokens > request.max_output_tokens {
        return Err(RewritePlanError::TokenBudgetExceeded(format!(
            "window {} needs {} output tokens, limit {}",
            draft.window_id, required_output_tokens, request.max_output_tokens
        )));
    }
    let total = draft
        .estimated_input_tokens
        .saturating_add(required_output_tokens);
    if request.token_limit > 0 && total > request.token_limit {
        return Err(RewritePlanError::TokenBudgetExceeded(format!(
            "window {} needs {total} tokens, limit {}",
            draft.window_id, request.token_limit
        )));
    }
    Ok(())
}

fn skipped_plan(
    request: &RewritePlanRequest,
    input_hash: String,
) -> Result<RewritePlan, RewritePlanError> {
    let plan_id = digest(format!("{}|skipped|{}", input_hash, request.source_hash));
    Ok(RewritePlan {
        budget: None,
        plan_id,
        source_revision: request.source_revision,
        split_revision: request.split_revision,
        source_hash: request.source_hash.clone(),
        target_delta: 0,
        total_target_delta: 0,
        input_hash,
        skipped: true,
        skip_reason: Some("no approved executable scenes".to_owned()),
        fixed_facts: request.fixed_facts.clone(),
        windows: Vec::new(),
    })
}

fn request_input_hash(request: &RewritePlanRequest) -> Result<String, RewritePlanError> {
    let canonical = serde_json::to_vec(request)
        .map_err(|error| RewritePlanError::Serialization(error.to_string()))?;
    Ok(digest(&canonical))
}

fn context_before(chapter: &RewriteChapter, start: usize, limit: usize) -> String {
    let source = if chapter.preceding_context.is_empty() {
        &chapter.text[..start]
    } else {
        &chapter.preceding_context
    };
    clip_tail(source, limit)
}

fn context_after(chapter: &RewriteChapter, end: usize, limit: usize) -> String {
    let source = if chapter.following_context.is_empty() {
        &chapter.text[end..]
    } else {
        &chapter.following_context
    };
    clip_head(source, limit)
}

fn clip_tail(value: &str, limit: usize) -> String {
    if limit == 0 {
        return value.to_owned();
    }
    let character_count = value.chars().count();
    if character_count <= limit {
        return value.to_owned();
    }
    let start = value
        .char_indices()
        .nth(character_count - limit)
        .map_or(value.len(), |(index, _)| index);
    value[start..].to_owned()
}

fn clip_head(value: &str, limit: usize) -> String {
    if limit == 0 {
        return value.to_owned();
    }
    let end = value
        .char_indices()
        .nth(limit)
        .map_or(value.len(), |(index, _)| index);
    value[..end].to_owned()
}

fn estimate_tokens(value: &str) -> usize {
    // A conservative local estimate: every Unicode scalar consumes one token.
    // Provider-specific tokenizers belong to the provider adapter; planning
    // must never rely on a lower estimate that could silently truncate output.
    value.chars().count()
}

fn facts_text(facts: &BTreeMap<String, String>) -> String {
    facts
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn ranges_overlap(
    left_start: usize,
    left_end: usize,
    right_start: usize,
    right_end: usize,
) -> bool {
    left_start < right_end && right_start < left_end
}

fn digest<T: AsRef<[u8]>>(value: T) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value);
    format!("{:x}", hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use renovel_domain::{
        ApprovedSceneSet, EntityId, RewriteByteRange, SceneCategoryRuleSnapshot, SceneReviewRecord,
    };

    fn setup() -> (RewritePlanRequest, String) {
        let text = "标题\n甲乙丙丁\n戊己庚辛\n结尾".to_owned();
        let source_hash = digest(text.as_bytes());
        let first_start = text.find("甲").expect("first");
        let first_end = text.find("戊").expect("second");
        let second_start = first_end;
        let second_end = text.find("结尾").expect("tail");
        let set = ApprovedSceneSet {
            id: EntityId::new_v4(),
            project_id: EntityId::new_v4(),
            source_id: EntityId::new_v4(),
            source_revision: 2,
            split_revision: 3,
            summary_run_id: EntityId::new_v4(),
            source_hash: source_hash.clone(),
            revision: 1,
            status: "current".to_owned(),
            scenes: vec![
                SceneReviewRecord {
                    candidate_id: "one".to_owned(),
                    chapter_id: "chapter-0".to_owned(),
                    category_id: "plot".to_owned(),
                    category_ids: vec!["plot".to_owned()],
                    start_paragraph_id: "p1".to_owned(),
                    end_paragraph_id: "p1".to_owned(),
                    start_quote: "甲".to_owned(),
                    end_quote: "丁".to_owned(),
                    start_byte: Some(first_start),
                    end_byte: Some(first_end),
                    source_hash: source_hash.clone(),
                    evidence: "fact".to_owned(),
                    decision: "approved".to_owned(),
                    review_required: false,
                },
                SceneReviewRecord {
                    candidate_id: "two".to_owned(),
                    chapter_id: "chapter-0".to_owned(),
                    category_id: "plot".to_owned(),
                    category_ids: vec!["plot".to_owned()],
                    start_paragraph_id: "p2".to_owned(),
                    end_paragraph_id: "p2".to_owned(),
                    start_quote: "戊".to_owned(),
                    end_quote: "辛".to_owned(),
                    start_byte: Some(second_start),
                    end_byte: Some(second_end),
                    source_hash: source_hash.clone(),
                    evidence: "fact".to_owned(),
                    decision: "approved".to_owned(),
                    review_required: false,
                },
            ],
            reviewed: Vec::new(),
            category_rules: vec![SceneCategoryRuleSnapshot {
                id: "plot".to_owned(),
                name: "Plot".to_owned(),
                rule: "keep facts".to_owned(),
                enabled: true,
            }],
            summary_revision_ids: Vec::new(),
            created_at: 0,
        };
        let request = RewritePlanRequest {
            source_revision: 2,
            split_revision: 3,
            source_hash,
            target_delta: 7,
            approved_scene_set: set,
            chapters: vec![RewriteChapter {
                chapter_id: "chapter-0".to_owned(),
                text,
                protected_ranges: vec![RewriteByteRange {
                    start_byte: 0,
                    end_byte: "标题\n".len(),
                }],
                preceding_context: String::new(),
                following_context: String::new(),
            }],
            ..RewritePlanRequest::default()
        };
        (request, "chapter-0".to_owned())
    }

    #[test]
    fn adjacent_plot_ranges_stay_separate_and_allocate_exact_chapter_target() {
        let (request, _) = setup();
        let plan = build_rewrite_plan(request).expect("plan");
        assert_eq!(plan.windows.len(), 2);
        assert_eq!(plan.total_target_delta, 7);
        assert_eq!(
            plan.windows
                .iter()
                .map(|window| window.target_delta)
                .sum::<usize>(),
            7
        );
        assert!(plan.windows.iter().all(|window| window.target_delta > 0));
        assert_eq!(plan.windows[0].category_ids, vec!["plot"]);
        assert_eq!(plan.windows[0].category_rules[0].rule, "keep facts");
        assert_eq!(plan.windows[0].approved_evidence, "fact");
        assert!(!plan.windows[0].expected_original_hash.is_empty());
        assert!(!plan.windows[0].input_hash.is_empty());
    }

    #[test]
    fn window_weights_use_the_quality_grapheme_metric() {
        let (request, _) = setup();
        let plan = build_rewrite_plan(request).expect("plan");
        for window in &plan.windows {
            assert_eq!(
                window.weight,
                crate::rewrite_quality::count_graphemes_non_whitespace(&window.original_text)
            );
        }
    }

    #[test]
    fn small_targets_can_leave_zero_for_the_later_floor() {
        let (mut request, _) = setup();
        request.target_delta = 1;
        let plan = build_rewrite_plan(request).unwrap();
        assert_eq!(
            plan.windows
                .iter()
                .map(|window| window.target_delta)
                .sum::<usize>(),
            1
        );
        assert!(plan.windows.iter().any(|window| window.target_delta == 0));
    }

    #[test]
    fn overlapping_scene_categories_share_one_window_with_union_rules() {
        let (mut request, _) = setup();
        let first_start = request.chapters[0].text.find('甲').expect("first");
        request
            .approved_scene_set
            .category_rules
            .push(SceneCategoryRuleSnapshot {
                id: "style".to_owned(),
                name: "Style".to_owned(),
                rule: "preserve voice".to_owned(),
                enabled: true,
            });
        request.approved_scene_set.scenes[0].category_ids = vec!["plot".to_owned()];
        request.approved_scene_set.scenes[1].category_id = "style".to_owned();
        request.approved_scene_set.scenes[1].category_ids = vec!["style".to_owned()];
        request.approved_scene_set.scenes[1].start_byte = Some(first_start + "甲".len());
        let plan = build_rewrite_plan(request).expect("plan");
        assert_eq!(plan.windows.len(), 1);
        assert_eq!(plan.windows[0].category_ids, vec!["plot", "style"]);
        assert_eq!(plan.windows[0].category_rules.len(), 2);
    }

    #[test]
    fn deterministic_replay_has_identical_hashes() {
        let (request, _) = setup();
        let first = build_rewrite_plan(request.clone()).expect("first");
        let second = build_rewrite_plan(request).expect("second");
        assert_eq!(first, second);
    }

    #[test]
    fn a_gap_is_not_swallowed() {
        let (mut request, _) = setup();
        let gap_start = request.chapters[0].text.find("戊").expect("second");
        request.approved_scene_set.scenes[1].start_byte = Some(gap_start + "戊".len());
        let plan = build_rewrite_plan(request).expect("plan");
        assert_eq!(plan.windows.len(), 2);
    }

    #[test]
    fn no_scene_is_a_valid_zero_delta_skip() {
        let (mut request, _) = setup();
        request.approved_scene_set.scenes.clear();
        request.target_delta = 20_000;
        let plan = build_rewrite_plan(request).expect("skip");
        assert!(plan.skipped);
        assert_eq!(plan.total_target_delta, 0);
        assert!(plan.windows.is_empty());
    }

    #[test]
    fn stale_source_and_token_shortage_are_rejected() {
        let (mut request, _) = setup();
        request.source_hash = "a".repeat(64);
        assert!(matches!(
            build_rewrite_plan(request),
            Err(RewritePlanError::StaleSnapshot)
        ));
        let (mut request, _) = setup();
        request.token_limit = 1;
        assert!(matches!(
            build_rewrite_plan(request),
            Err(RewritePlanError::TokenBudgetExceeded(_))
        ));
    }

    #[test]
    fn conflicting_categories_are_rejected() {
        let (mut request, _) = setup();
        request
            .approved_scene_set
            .category_rules
            .push(SceneCategoryRuleSnapshot {
                id: "style".to_owned(),
                name: "Style".to_owned(),
                rule: "style".to_owned(),
                enabled: true,
            });
        request.rules = vec![
            RewriteCategoryRule {
                id: "plot".to_owned(),
                name: "Plot".to_owned(),
                rule: "keep facts".to_owned(),
                enabled: true,
                conflicts_with: vec!["style".to_owned()],
            },
            RewriteCategoryRule {
                id: "style".to_owned(),
                name: "Style".to_owned(),
                rule: "style".to_owned(),
                enabled: true,
                conflicts_with: Vec::new(),
            },
        ];
        request.approved_scene_set.scenes[0].category_ids =
            vec!["plot".to_owned(), "style".to_owned()];
        assert!(matches!(
            build_rewrite_plan(request),
            Err(RewritePlanError::CategoryConflict(_))
        ));
    }

    #[test]
    fn context_limit_is_read_only_and_unicode_safe() {
        let (mut request, _) = setup();
        request.context_chars = 2;
        let plan = build_rewrite_plan(request).expect("plan");
        assert_eq!(plan.windows[0].preceding_context, "题\n");
        assert_eq!(plan.windows[0].following_context, "戊己");
        assert_eq!(plan.windows[0].original_text, "甲乙丙丁\n");
    }
}
