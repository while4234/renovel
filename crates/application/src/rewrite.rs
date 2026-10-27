//! Source-bound rewrite generation, patch validation and atomic publication.
//!
//! The model is allowed to provide replacement text only.  Coordinates,
//! hashes, chapter identity and publication are owned by this module and the
//! storage transaction below it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};

use renovel_domain::{
    EntityId, PatchSet, RewriteChapter, RewritePatch, RewritePlan, RewriteRevision,
};
use renovel_storage::{Storage, StorageError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::rewrite_quality::{
    MAX_QUALITY_REPAIR_ROUNDS, QualityEvaluation, QualityStatus, QualityTolerance,
    RetryFailureKind, RetryKind, evaluate_no_scene, evaluate_quality_with_tolerance,
};

const MAX_REPLACEMENTS: usize = 500;
const MAX_REPLACEMENT_CHARS: usize = 200_000;
const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const MAX_RESPONSE_CHARS: usize = 2_000_000;

/// The only JSON shape accepted from a rewrite model.  Unknown fields are
/// rejected so a model cannot smuggle coordinates or an alternate chapter into
/// the application contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelWindowReplacements {
    pub replacements: Vec<WindowReplacement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WindowReplacement {
    pub window_id: String,
    pub replacement: String,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum RewriteError {
    #[error("rewrite response JSON is invalid: {0}")]
    InvalidResponse(String),
    #[error("rewrite response must contain at least one replacement")]
    EmptyResponse,
    #[error("rewrite response has too many replacements: {0}")]
    TooManyReplacements(usize),
    #[error("rewrite response contains duplicate window: {0}")]
    DuplicateWindow(String),
    #[error("rewrite response contains unknown window: {0}")]
    UnknownWindow(String),
    #[error("rewrite response is missing window: {0}")]
    MissingWindow(String),
    #[error("rewrite window has an invalid range: {0}")]
    InvalidRange(String),
    #[error("rewrite window range overlaps another window: {0}")]
    OverlappingRange(String),
    #[error("rewrite window original text does not match the source: {0}")]
    OriginalTextMismatch(String),
    #[error("rewrite window original hash does not match the source: {0}")]
    OriginalHashMismatch(String),
    #[error("rewrite response replacement is invalid for {window_id}: {reason}")]
    InvalidReplacement { window_id: String, reason: String },
    #[error("rewrite response was refused: {0}")]
    Refused(String),
    #[error("rewrite source snapshot is invalid: {0}")]
    SourceSnapshot(String),
    #[error("rewrite chapter is missing: {0}")]
    MissingChapter(String),
    #[error("rewrite plan contains duplicate chapter: {0}")]
    DuplicateChapter(String),
    #[error("rewrite candidate failed structural validation: {0}")]
    StructuralInvalid(String),
    #[error("rewrite plan serialization failed: {0}")]
    Serialization(String),
    #[error("rewrite publication was cancelled")]
    Cancelled,
    #[error("rewrite response is from an older generation")]
    LateResponse,
    #[error("rewrite response was already committed")]
    DuplicateResponse,
    #[error("rewrite publication already exists: {0}")]
    DuplicatePublication(String),
    #[error("rewrite storage failed: {0}")]
    Storage(String),
    #[error("rewrite operation is locked: {0}")]
    OperationLocked(String),
    #[error("rewrite quality evaluation failed: {0}")]
    Quality(String),
    #[error("rewrite quality repair reached the maximum of {MAX_QUALITY_REPAIR_ROUNDS} rounds")]
    QualityRepairLimit,
    #[error("rewrite retry kind is invalid for this operation")]
    InvalidRetryKind,
}

/// Map a failed attempt to the retry lane that may handle it.  Policy
/// refusals, stale snapshots, cancellations, and duplicate callbacks are
/// intentionally excluded from the automatic technical retry set.
pub fn classify_retry_failure(error: &RewriteError) -> RetryFailureKind {
    match error {
        RewriteError::Refused(_) => RetryFailureKind::PolicyBlocked,
        RewriteError::SourceSnapshot(_) | RewriteError::MissingChapter(_) => {
            RetryFailureKind::SnapshotStale
        }
        RewriteError::Cancelled => RetryFailureKind::Cancelled,
        RewriteError::LateResponse
        | RewriteError::DuplicateResponse
        | RewriteError::DuplicatePublication(_) => RetryFailureKind::Duplicate,
        _ => RetryFailureKind::Technical,
    }
}

impl From<StorageError> for RewriteError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::DuplicatePublication(key) => Self::DuplicatePublication(key),
            StorageError::RewriteSourceStale { .. }
            | StorageError::RewriteSourceHashMismatch { .. }
            | StorageError::CasConflict {
                entity: "rewrite split",
                ..
            } => Self::SourceSnapshot(
                "rewrite source changed before candidate publication".to_owned(),
            ),
            locked @ (StorageError::ProjectOperationLocked { .. }
            | StorageError::ProjectRunLocked { .. }) => Self::OperationLocked(locked.to_string()),
            other => Self::Storage(other.to_string()),
        }
    }
}

/// Parse and validate the strict model response contract.  A truncated JSON
/// document, refusal prose, partial object, duplicate window or unknown field
/// is rejected before any source text or cache is touched.
pub fn parse_model_response(response: &str) -> Result<ModelWindowReplacements, RewriteError> {
    if response.len() > MAX_RESPONSE_BYTES {
        return Err(RewriteError::InvalidResponse(format!(
            "rewrite response exceeds the {MAX_RESPONSE_BYTES}-byte limit"
        )));
    }
    let parsed = parse_embedded_response(response)
        .map_err(|error| RewriteError::InvalidResponse(error.to_string()))?;
    validate_response_shape(&parsed)?;
    Ok(parsed)
}

fn parse_embedded_response(response: &str) -> Result<ModelWindowReplacements, serde_json::Error> {
    let trimmed = response.trim();
    if let Ok(value) = serde_json::from_str(trimmed) {
        return Ok(value);
    }
    let bytes = trimmed.as_bytes();
    for start in 0..bytes.len() {
        if bytes[start] != b'{' {
            continue;
        }
        let mut depth = 0usize;
        let mut in_string = false;
        let mut escaped = false;
        for end in start..bytes.len() {
            let byte = bytes[end];
            if in_string {
                if escaped {
                    escaped = false;
                } else if byte == b'\\' {
                    escaped = true;
                } else if byte == b'"' {
                    in_string = false;
                }
                continue;
            }
            match byte {
                b'"' => in_string = true,
                b'{' => depth += 1,
                b'}' => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                    if depth == 0 {
                        if let Ok(value) = serde_json::from_slice(&bytes[start..=end]) {
                            return Ok(value);
                        }
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    serde_json::from_str(trimmed)
}

fn validate_response_shape(response: &ModelWindowReplacements) -> Result<(), RewriteError> {
    if response.replacements.is_empty() {
        return Err(RewriteError::EmptyResponse);
    }
    if response.replacements.len() > MAX_REPLACEMENTS {
        return Err(RewriteError::TooManyReplacements(
            response.replacements.len(),
        ));
    }
    let mut seen = HashSet::with_capacity(response.replacements.len());
    let mut total_chars = 0usize;
    for item in &response.replacements {
        if item.window_id.trim().is_empty() || item.window_id.chars().count() > 128 {
            return Err(RewriteError::InvalidResponse(
                "windowId must contain 1..128 characters".to_owned(),
            ));
        }
        if !seen.insert(item.window_id.clone()) {
            return Err(RewriteError::DuplicateWindow(item.window_id.clone()));
        }
        if item.replacement.chars().count() == 0
            || item.replacement.chars().count() > MAX_REPLACEMENT_CHARS
        {
            return Err(RewriteError::InvalidReplacement {
                window_id: item.window_id.clone(),
                reason: "replacement must contain 1..200000 characters".to_owned(),
            });
        }
        total_chars = total_chars.saturating_add(item.replacement.chars().count());
        if total_chars > MAX_RESPONSE_CHARS {
            return Err(RewriteError::InvalidResponse(format!(
                "rewrite replacements exceed the {MAX_RESPONSE_CHARS}-character limit"
            )));
        }
        validate_replacement(&item.window_id, &item.replacement)?;
    }
    Ok(())
}

/// Validate replacement text independently from a source window.  This keeps
/// refusal text, control characters, decoding sentinels and whitespace-only
/// candidates out of the persisted candidate path.
pub fn validate_replacement(window_id: &str, replacement: &str) -> Result<(), RewriteError> {
    if replacement.trim().is_empty() {
        return Err(RewriteError::InvalidReplacement {
            window_id: window_id.to_owned(),
            reason: "replacement cannot be whitespace-only".to_owned(),
        });
    }
    if replacement.contains('\0') || replacement.contains('\u{FFFD}') {
        return Err(RewriteError::InvalidReplacement {
            window_id: window_id.to_owned(),
            reason: "replacement contains an invalid control or decode sentinel".to_owned(),
        });
    }
    if replacement
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
    {
        return Err(RewriteError::InvalidReplacement {
            window_id: window_id.to_owned(),
            reason: "replacement contains an unsupported control character".to_owned(),
        });
    }
    let lower = replacement.to_lowercase();
    const REFUSALS: [&str; 9] = [
        "i can't",
        "i cannot",
        "i'm unable",
        "i’m unable",
        "i am unable",
        "unable to comply",
        "无法完成",
        "拒绝提供",
        "不能完成",
    ];
    if REFUSALS.iter().any(|marker| lower.contains(marker)) {
        return Err(RewriteError::Refused(window_id.to_owned()));
    }
    Ok(())
}

/// Build one complete chapter patch set from the original chapter and a
/// validated model response.  All coordinates and hashes come from `plan` and
/// the current source text; model supplied coordinates are not accepted.
pub fn build_patch_set(
    plan: &RewritePlan,
    chapter: &RewriteChapter,
    response: &ModelWindowReplacements,
) -> Result<PatchSet, RewriteError> {
    if plan.windows.is_empty() && response.replacements.is_empty() {
        if plan.source_hash.trim().is_empty() {
            return Err(RewriteError::SourceSnapshot(
                "plan source hash is empty".to_owned(),
            ));
        }
        let hash = sha256_hex(chapter.text.as_bytes());
        return Ok(PatchSet {
            budget: plan.budget.clone(),
            plan_id: plan.plan_id.clone(),
            chapter_id: chapter.chapter_id.clone(),
            source_hash: plan.source_hash.clone(),
            original_hash: hash.clone(),
            result_hash: hash,
            quality_status: QualityStatus::NoSceneSkipped.as_str().to_owned(),
            patches: Vec::new(),
        });
    }
    let sets = build_patch_sets(plan, std::slice::from_ref(chapter), response)?;
    sets.into_iter()
        .next()
        .ok_or_else(|| RewriteError::MissingChapter(chapter.chapter_id.clone()))
}

/// Build all chapter patch sets before publication.  Validation is completed
/// for every window first, so one bad response cannot publish a partial
/// chapter candidate.
pub fn build_patch_sets(
    plan: &RewritePlan,
    chapters: &[RewriteChapter],
    response: &ModelWindowReplacements,
) -> Result<Vec<PatchSet>, RewriteError> {
    build_patch_sets_with_tolerance(plan, chapters, response, QualityTolerance::default())
}

pub fn build_patch_sets_with_tolerance(
    plan: &RewritePlan,
    chapters: &[RewriteChapter],
    response: &ModelWindowReplacements,
    tolerance: QualityTolerance,
) -> Result<Vec<PatchSet>, RewriteError> {
    if plan.windows.is_empty() && response.replacements.is_empty() {
        return Ok(Vec::new());
    }
    validate_response_shape(response)?;
    if plan.source_hash.trim().is_empty() {
        return Err(RewriteError::SourceSnapshot(
            "plan source hash is empty".to_owned(),
        ));
    }
    let chapter_map = chapter_map(chapters)?;
    let mut windows_by_id = HashMap::with_capacity(plan.windows.len());
    let mut chapter_windows: BTreeMap<String, Vec<_>> = BTreeMap::new();
    for window in &plan.windows {
        if windows_by_id
            .insert(window.window_id.clone(), window)
            .is_some()
        {
            return Err(RewriteError::DuplicateWindow(window.window_id.clone()));
        }
        let chapter = chapter_map
            .get(&window.chapter_id)
            .ok_or_else(|| RewriteError::MissingChapter(window.chapter_id.clone()))?;
        validate_window(window, chapter)?;
        chapter_windows
            .entry(window.chapter_id.clone())
            .or_default()
            .push(window);
    }

    let mut replacements = HashMap::with_capacity(response.replacements.len());
    for item in &response.replacements {
        if !windows_by_id.contains_key(&item.window_id) {
            return Err(RewriteError::UnknownWindow(item.window_id.clone()));
        }
        if replacements
            .insert(item.window_id.clone(), item.replacement.clone())
            .is_some()
        {
            return Err(RewriteError::DuplicateWindow(item.window_id.clone()));
        }
    }
    for window in &plan.windows {
        if !replacements.contains_key(&window.window_id) {
            return Err(RewriteError::MissingWindow(window.window_id.clone()));
        }
    }
    if plan.windows.is_empty() {
        return Ok(Vec::new());
    }

    let mut patch_sets = Vec::with_capacity(chapter_windows.len());
    for (chapter_id, mut windows) in chapter_windows {
        windows.sort_by_key(|window| window.start_byte);
        let target_delta = windows.iter().map(|window| window.target_delta).sum();
        let chapter = chapter_map
            .get(&chapter_id)
            .ok_or_else(|| RewriteError::MissingChapter(chapter_id.clone()))?;
        let mut patches = Vec::with_capacity(windows.len());
        for window in windows {
            let replacement = replacements
                .remove(&window.window_id)
                .ok_or_else(|| RewriteError::MissingWindow(window.window_id.clone()))?;
            validate_replacement(&window.window_id, &replacement)?;
            patches.push(RewritePatch {
                window_id: window.window_id.clone(),
                chapter_id: chapter_id.clone(),
                start_byte: window.start_byte,
                end_byte: window.end_byte,
                expected_original_hash: window.expected_original_hash.clone(),
                original_text: window.original_text.clone(),
                replacement,
            });
        }
        let result = apply_patch_set(chapter.text.as_str(), &patches)?;
        validate_candidate_structure(chapter.text.as_str(), &result, &patches)?;
        let quality_status = quality_status_for_candidate(
            chapter,
            &result,
            target_delta,
            tolerance,
            plan.budget.is_some(),
        );
        patch_sets.push(PatchSet {
            budget: plan.budget.clone(),
            plan_id: plan.plan_id.clone(),
            chapter_id,
            source_hash: plan.source_hash.clone(),
            original_hash: sha256_hex(chapter.text.as_bytes()),
            result_hash: sha256_hex(result.as_bytes()),
            quality_status,
            patches,
        });
    }
    if !replacements.is_empty() {
        return Err(RewriteError::UnknownWindow(
            replacements.keys().next().cloned().unwrap_or_default(),
        ));
    }
    patch_sets.sort_by(|left, right| left.chapter_id.cmp(&right.chapter_id));
    Ok(patch_sets)
}

fn chapter_map(
    chapters: &[RewriteChapter],
) -> Result<HashMap<String, &RewriteChapter>, RewriteError> {
    let mut map = HashMap::with_capacity(chapters.len());
    for chapter in chapters {
        if chapter.chapter_id.trim().is_empty() {
            return Err(RewriteError::MissingChapter("empty chapter id".to_owned()));
        }
        if map.insert(chapter.chapter_id.clone(), chapter).is_some() {
            return Err(RewriteError::DuplicateChapter(chapter.chapter_id.clone()));
        }
    }
    Ok(map)
}

fn validate_window(
    window: &renovel_domain::RewriteWindow,
    chapter: &RewriteChapter,
) -> Result<(), RewriteError> {
    if window.start_byte >= window.end_byte
        || window.end_byte > chapter.text.len()
        || !chapter.text.is_char_boundary(window.start_byte)
        || !chapter.text.is_char_boundary(window.end_byte)
    {
        return Err(RewriteError::InvalidRange(window.window_id.clone()));
    }
    if chapter.protected_ranges.iter().any(|protected| {
        window.start_byte < protected.end_byte && protected.start_byte < window.end_byte
    }) {
        return Err(RewriteError::InvalidRange(format!(
            "{} overlaps a protected range",
            window.window_id
        )));
    }
    let source_text = &chapter.text[window.start_byte..window.end_byte];
    if source_text != window.original_text {
        return Err(RewriteError::OriginalTextMismatch(window.window_id.clone()));
    }
    if sha256_hex(source_text.as_bytes()) != window.expected_original_hash {
        return Err(RewriteError::OriginalHashMismatch(window.window_id.clone()));
    }
    Ok(())
}

pub trait PatchInput {
    fn patches(&self) -> &[RewritePatch];
}

pub fn validate_patch_set(patch_set: &PatchSet, original: &str) -> Result<(), RewriteError> {
    if patch_set.plan_id.trim().is_empty()
        || patch_set.chapter_id.trim().is_empty()
        || patch_set.source_hash.trim().is_empty()
        || patch_set.quality_status.trim().is_empty()
    {
        return Err(RewriteError::StructuralInvalid(
            "patch set metadata is incomplete".to_owned(),
        ));
    }
    if patch_set
        .patches
        .iter()
        .any(|patch| patch.chapter_id != patch_set.chapter_id)
    {
        return Err(RewriteError::StructuralInvalid(
            "patch set contains a patch for another chapter".to_owned(),
        ));
    }
    if sha256_hex(original.as_bytes()) != patch_set.original_hash {
        return Err(RewriteError::SourceSnapshot(
            "patch set original hash does not match source".to_owned(),
        ));
    }
    let result = apply_patch_set(original, patch_set)?;
    if sha256_hex(result.as_bytes()) != patch_set.result_hash {
        return Err(RewriteError::StructuralInvalid(
            "patch set result hash does not match candidate".to_owned(),
        ));
    }
    Ok(())
}

impl PatchInput for [RewritePatch] {
    fn patches(&self) -> &[RewritePatch] {
        self
    }
}

impl<const N: usize> PatchInput for [RewritePatch; N] {
    fn patches(&self) -> &[RewritePatch] {
        self.as_slice()
    }
}

impl PatchInput for Vec<RewritePatch> {
    fn patches(&self) -> &[RewritePatch] {
        self.as_slice()
    }
}

impl PatchInput for PatchSet {
    fn patches(&self) -> &[RewritePatch] {
        &self.patches
    }
}

/// Apply patches from right to left.  Re-validating every range and source hash
/// here makes this function safe to use independently of patch-set creation.
pub fn apply_patch_set<P: PatchInput + ?Sized>(
    original: &str,
    input: &P,
) -> Result<String, RewriteError> {
    let patches = input.patches();
    validate_patch_list(original, patches)?;
    let mut result = original.to_owned();
    let mut ordered = patches.iter().collect::<Vec<_>>();
    ordered.sort_by(|left, right| {
        right
            .start_byte
            .cmp(&left.start_byte)
            .then(right.end_byte.cmp(&left.end_byte))
            .then(right.window_id.cmp(&left.window_id))
    });
    for patch in ordered {
        result.replace_range(patch.start_byte..patch.end_byte, &patch.replacement);
    }
    Ok(result)
}

/// Apply the same validated patch list by streaming untouched source slices in
/// ascending order.  Keeping both paths gives callers a bounded-memory choice
/// while preserving identical byte semantics.
pub fn apply_patch_set_streaming<P: PatchInput + ?Sized>(
    original: &str,
    input: &P,
) -> Result<String, RewriteError> {
    let patches = input.patches();
    validate_patch_list(original, patches)?;
    let mut ordered = patches.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|patch| patch.start_byte);
    let mut result = String::with_capacity(original.len());
    let mut cursor = 0;
    for patch in ordered {
        result.push_str(&original[cursor..patch.start_byte]);
        result.push_str(&patch.replacement);
        cursor = patch.end_byte;
    }
    result.push_str(&original[cursor..]);
    Ok(result)
}

fn validate_patch_list(original: &str, patches: &[RewritePatch]) -> Result<(), RewriteError> {
    let mut ordered = patches.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|patch| patch.start_byte);
    let mut seen = HashSet::with_capacity(ordered.len());
    let mut previous_end = 0;
    for patch in ordered {
        if patch.window_id.trim().is_empty() || !seen.insert(patch.window_id.clone()) {
            return Err(RewriteError::DuplicateWindow(patch.window_id.clone()));
        }
        if patch.start_byte >= patch.end_byte
            || patch.end_byte > original.len()
            || !original.is_char_boundary(patch.start_byte)
            || !original.is_char_boundary(patch.end_byte)
        {
            return Err(RewriteError::InvalidRange(patch.window_id.clone()));
        }
        if patch.start_byte < previous_end {
            return Err(RewriteError::OverlappingRange(patch.window_id.clone()));
        }
        let source_text = &original[patch.start_byte..patch.end_byte];
        if source_text != patch.original_text {
            return Err(RewriteError::OriginalTextMismatch(patch.window_id.clone()));
        }
        if sha256_hex(source_text.as_bytes()) != patch.expected_original_hash {
            return Err(RewriteError::OriginalHashMismatch(patch.window_id.clone()));
        }
        validate_replacement(&patch.window_id, &patch.replacement)?;
        previous_end = patch.end_byte;
    }
    Ok(())
}

fn validate_candidate_structure(
    original: &str,
    result: &str,
    patches: &[RewritePatch],
) -> Result<(), RewriteError> {
    if result.contains('\0') || result.contains('\u{FFFD}') {
        return Err(RewriteError::StructuralInvalid(
            "candidate contains an invalid control or decode sentinel".to_owned(),
        ));
    }
    let expected = apply_patch_set_streaming(original, patches)?;
    if expected != result {
        return Err(RewriteError::StructuralInvalid(
            "candidate does not match its patch set".to_owned(),
        ));
    }
    Ok(())
}

fn quality_status_for_candidate(
    chapter: &RewriteChapter,
    result: &str,
    target_delta: usize,
    tolerance: QualityTolerance,
    finalized_budget: bool,
) -> String {
    // PR-14 unit fixtures intentionally use tiny synthetic targets.  Keep
    // those plans structurally valid while applying the PR-15 quality gate
    // to product targets, including effective budgets above the input limit.
    if target_delta < crate::rewrite_quality::MIN_TARGET_DELTA && !finalized_budget {
        return QualityStatus::Unchecked.as_str().to_owned();
    }
    evaluate_quality_with_tolerance(chapter.text.as_str(), result, target_delta, tolerance)
        .map(|evaluation| evaluation.status.as_str().to_owned())
        .unwrap_or_else(|_| QualityStatus::Unchecked.as_str().to_owned())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

fn response_hash(response: &str) -> String {
    sha256_hex(response.as_bytes())
}

fn publication_key(plan: &RewritePlan, patch_set: &PatchSet) -> Result<String, RewriteError> {
    let bytes = serde_json::to_vec(patch_set)
        .map_err(|error| RewriteError::Serialization(error.to_string()))?;
    Ok(sha256_hex(
        format!(
            "{}|{}|{}|{}",
            plan.source_hash,
            plan.plan_id,
            patch_set.chapter_id,
            sha256_hex(&bytes)
        )
        .as_bytes(),
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewritePublicationRequest {
    pub project_id: EntityId,
    pub source_id: EntityId,
    pub source_revision: i64,
    pub split_revision: i64,
    pub plan: RewritePlan,
    pub chapters: Vec<RewriteChapter>,
    pub response_json: String,
    #[serde(default)]
    pub cancelled: bool,
    #[serde(default)]
    pub generation: Option<u64>,
    #[serde(default)]
    pub response_id: Option<String>,
    #[serde(default)]
    pub retry_kind: RetryKind,
    #[serde(default)]
    pub quality_repair_round: u8,
    #[serde(default)]
    pub quality_tolerance: QualityTolerance,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewritePublicationResult {
    pub response_hash: String,
    pub patch_sets: Vec<PatchSet>,
    pub revisions: Vec<RewriteRevision>,
    pub quality: Vec<ChapterQualityResult>,
    pub skipped: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterQualityResult {
    pub chapter_id: String,
    pub evaluation: QualityEvaluation,
}

#[derive(Default)]
struct RewriteFenceState {
    cancelled_plans: HashSet<String>,
    latest_generation: HashMap<String, u64>,
    committed_responses: HashSet<String>,
    committed_response_ids: HashSet<String>,
    quality_repair_rounds: HashMap<String, u8>,
}

/// Shared application service for both Tauri and Axum hosts.  Fence state is
/// deliberately held before publication, while append-only candidates and
/// current pointers are durable in `Storage`.
#[derive(Clone)]
pub struct RewriteService {
    storage: Arc<Storage>,
    fences: Arc<Mutex<RewriteFenceState>>,
}

struct OperationLockGuard {
    storage: Arc<Storage>,
    project_id: EntityId,
    lock_id: EntityId,
}

impl OperationLockGuard {
    fn acquire(
        storage: Arc<Storage>,
        project_id: EntityId,
        kind: &str,
        reason: &str,
        affected_chapters: i64,
    ) -> Result<Self, RewriteError> {
        let lock =
            storage.acquire_project_operation_lock(project_id, kind, reason, affected_chapters)?;
        Ok(Self {
            storage,
            project_id,
            lock_id: lock.lock_id,
        })
    }
}

impl Drop for OperationLockGuard {
    fn drop(&mut self) {
        let _ = self
            .storage
            .release_project_operation_lock(self.project_id, self.lock_id);
    }
}

impl RewriteService {
    pub fn new(storage: Arc<Storage>) -> Self {
        Self {
            storage,
            fences: Arc::new(Mutex::new(RewriteFenceState::default())),
        }
    }

    pub fn cancel_plan(&self, plan_id: &str) -> Result<(), RewriteError> {
        let mut fences = self
            .fences
            .lock()
            .map_err(|_| RewriteError::Storage("rewrite fence mutex poisoned".to_owned()))?;
        fences.cancelled_plans.insert(plan_id.to_owned());
        Ok(())
    }

    /// Publish a bounded quality-repair attempt.  The attempt is still built
    /// against the immutable `request.chapters` supplied to `publish`, so a
    /// previous candidate is never used as the next attempt's source.  A
    /// failed attempt consumes its repair round but cannot replace the old
    /// current revision because publication happens only after validation.
    pub fn publish_quality_retry(
        &self,
        request: RewritePublicationRequest,
    ) -> Result<RewritePublicationResult, RewriteError> {
        if request.retry_kind != RetryKind::QualityRepair {
            return Err(RewriteError::InvalidRetryKind);
        }
        if request.plan.skipped || request.plan.windows.is_empty() {
            return Err(RewriteError::InvalidRetryKind);
        }
        if request.quality_repair_round > MAX_QUALITY_REPAIR_ROUNDS {
            return Err(RewriteError::QualityRepairLimit);
        }
        let chapter_ids = request
            .plan
            .windows
            .iter()
            .map(|window| window.chapter_id.clone())
            .collect::<HashSet<_>>();
        let mut fences = self
            .fences
            .lock()
            .map_err(|_| RewriteError::Storage("rewrite fence mutex poisoned".to_owned()))?;
        for chapter_id in &chapter_ids {
            let key = format!("{}:{chapter_id}", request.plan.plan_id);
            let current = fences.quality_repair_rounds.get(&key).copied().unwrap_or(0);
            let requested = request.quality_repair_round.max(current.saturating_add(1));
            if requested == 0 || requested > MAX_QUALITY_REPAIR_ROUNDS {
                return Err(RewriteError::QualityRepairLimit);
            }
            fences.quality_repair_rounds.insert(key, requested);
        }
        drop(fences);
        self.publish(request)
    }

    /// Retry only a technically failed chapter.  The caller selects the
    /// technical-failure set with `select_technical_retry_chapters`; this path
    /// never performs quality repair bookkeeping.
    pub fn publish_technical_retry(
        &self,
        request: RewritePublicationRequest,
    ) -> Result<RewritePublicationResult, RewriteError> {
        if request.retry_kind != RetryKind::TechnicalFailure {
            return Err(RewriteError::InvalidRetryKind);
        }
        if request.plan.skipped || request.plan.windows.is_empty() {
            return Err(RewriteError::InvalidRetryKind);
        }
        self.publish(request)
    }

    /// User initiated regeneration is a separate path from automatic quality
    /// repair.  It does not consume the two-round quality budget.
    pub fn publish_regeneration(
        &self,
        request: RewritePublicationRequest,
    ) -> Result<RewritePublicationResult, RewriteError> {
        if request.retry_kind != RetryKind::UserRegenerate {
            return Err(RewriteError::InvalidRetryKind);
        }
        if request.plan.skipped || request.plan.windows.is_empty() {
            return Err(RewriteError::InvalidRetryKind);
        }
        self.publish(request)
    }

    pub fn publish(
        &self,
        request: RewritePublicationRequest,
    ) -> Result<RewritePublicationResult, RewriteError> {
        if request.cancelled {
            return Err(RewriteError::Cancelled);
        }
        let plan = &request.plan;
        if plan.source_revision != request.source_revision
            || plan.split_revision != request.split_revision
        {
            return Err(RewriteError::SourceSnapshot(
                "publication metadata does not match the source-bound plan".to_owned(),
            ));
        }
        let response_hash = response_hash(&request.response_json);
        let response_id_key = request
            .response_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(|id| format!("{}:{id}", plan.plan_id));
        if request.response_id.is_some() && response_id_key.is_none() {
            return Err(RewriteError::InvalidResponse(
                "responseId must contain at least one non-whitespace character".to_owned(),
            ));
        }
        {
            let mut fences = self
                .fences
                .lock()
                .map_err(|_| RewriteError::Storage("rewrite fence mutex poisoned".to_owned()))?;
            if fences.cancelled_plans.contains(&plan.plan_id) {
                return Err(RewriteError::Cancelled);
            }
            if let Some(generation) = request.generation {
                if let Some(previous) = fences.latest_generation.get(&plan.plan_id)
                    && generation < *previous
                {
                    return Err(RewriteError::LateResponse);
                }
                fences
                    .latest_generation
                    .insert(plan.plan_id.clone(), generation);
            }
            let response_key = format!("{}:{response_hash}", plan.plan_id);
            if fences.committed_responses.contains(&response_key)
                || response_id_key
                    .as_ref()
                    .is_some_and(|key| fences.committed_response_ids.contains(key))
            {
                return Err(RewriteError::DuplicateResponse);
            }
        }

        if plan.windows.is_empty() {
            if !plan.skipped {
                return Err(RewriteError::SourceSnapshot(
                    "an empty rewrite plan must be explicitly marked skipped".to_owned(),
                ));
            }
            if !request.response_json.trim().is_empty() {
                return Err(RewriteError::InvalidResponse(
                    "a skipped plan must not receive a model response".to_owned(),
                ));
            }
            return Ok(RewritePublicationResult {
                response_hash,
                patch_sets: Vec::new(),
                revisions: Vec::new(),
                quality: request
                    .chapters
                    .iter()
                    .map(|chapter| ChapterQualityResult {
                        chapter_id: chapter.chapter_id.clone(),
                        evaluation: evaluate_no_scene(chapter.text.as_str()),
                    })
                    .collect(),
                skipped: true,
            });
        }
        if plan.skipped {
            return Err(RewriteError::SourceSnapshot(
                "a skipped rewrite plan cannot contain executable windows".to_owned(),
            ));
        }
        let affected_chapters = plan
            .windows
            .iter()
            .map(|window| window.chapter_id.as_str())
            .collect::<HashSet<_>>()
            .len() as i64;
        let _operation_lock = OperationLockGuard::acquire(
            Arc::clone(&self.storage),
            request.project_id,
            "rewrite-publication",
            "chapter rewrite publication is running",
            affected_chapters,
        )?;
        self.validate_source_snapshot(&request)?;
        let response = parse_model_response(&request.response_json)?;
        let patch_sets = build_patch_sets_with_tolerance(
            plan,
            &request.chapters,
            &response,
            request.quality_tolerance,
        )?;
        for patch_set in &patch_sets {
            let chapter = request
                .chapters
                .iter()
                .find(|chapter| chapter.chapter_id == patch_set.chapter_id)
                .ok_or_else(|| RewriteError::MissingChapter(patch_set.chapter_id.clone()))?;
            validate_patch_set(patch_set, chapter.text.as_str())?;
        }
        let mut quality = patch_sets
            .iter()
            .map(|patch_set| {
                let chapter = request
                    .chapters
                    .iter()
                    .find(|chapter| chapter.chapter_id == patch_set.chapter_id)
                    .ok_or_else(|| RewriteError::MissingChapter(patch_set.chapter_id.clone()))?;
                let target_delta = plan
                    .windows
                    .iter()
                    .filter(|window| window.chapter_id == patch_set.chapter_id)
                    .map(|window| window.target_delta)
                    .sum::<usize>();
                let result_text = apply_patch_set(chapter.text.as_str(), &patch_set.patches)?;
                let evaluation = if request.plan.budget.is_some()
                    || target_delta >= crate::rewrite_quality::MIN_TARGET_DELTA
                {
                    evaluate_quality_with_tolerance(
                        chapter.text.as_str(),
                        result_text.as_str(),
                        target_delta,
                        request.quality_tolerance,
                    )
                    .map_err(|error| RewriteError::Quality(error.to_string()))?
                } else {
                    QualityEvaluation {
                        metric_version: crate::rewrite_quality::QUALITY_METRIC_VERSION.to_owned(),
                        original_count: crate::rewrite_quality::count_characters(
                            chapter.text.as_str(),
                        ),
                        result_count: crate::rewrite_quality::count_characters(
                            result_text.as_str(),
                        ),
                        actual_delta: crate::rewrite_quality::net_grapheme_delta(
                            chapter.text.as_str(),
                            result_text.as_str(),
                        ),
                        target_delta,
                        lower_bound: target_delta,
                        upper_bound: target_delta,
                        status: QualityStatus::Unchecked,
                        export_allowed: false,
                        reason: Some("quality target is outside the product range".to_owned()),
                    }
                };
                Ok(ChapterQualityResult {
                    chapter_id: patch_set.chapter_id.clone(),
                    evaluation,
                })
            })
            .collect::<Result<Vec<_>, RewriteError>>()?;
        let chapters_with_windows = plan
            .windows
            .iter()
            .map(|window| window.chapter_id.as_str())
            .collect::<HashSet<_>>();
        for chapter in &request.chapters {
            if !chapters_with_windows.contains(chapter.chapter_id.as_str()) {
                quality.push(ChapterQualityResult {
                    chapter_id: chapter.chapter_id.clone(),
                    evaluation: evaluate_no_scene(chapter.text.as_str()),
                });
            }
        }
        quality.sort_by(|left, right| left.chapter_id.cmp(&right.chapter_id));
        let mut revisions = Vec::with_capacity(patch_sets.len());
        for patch_set in &patch_sets {
            for patch in &patch_set.patches {
                let window = plan
                    .windows
                    .iter()
                    .find(|window| window.window_id == patch.window_id)
                    .ok_or_else(|| RewriteError::UnknownWindow(patch.window_id.clone()))?;
                self.storage.cache_rewrite_window(
                    request.project_id,
                    request.source_id,
                    request.source_revision,
                    request.split_revision,
                    &patch_set.chapter_id,
                    &plan.plan_id,
                    &patch.window_id,
                    &patch.expected_original_hash,
                    &window.input_hash,
                    &response_hash,
                    &patch.replacement,
                )?;
            }
            let chapter = request
                .chapters
                .iter()
                .find(|chapter| chapter.chapter_id == patch_set.chapter_id)
                .ok_or_else(|| RewriteError::MissingChapter(patch_set.chapter_id.clone()))?;
            let result_text = apply_patch_set(chapter.text.as_str(), &patch_set.patches)?;
            let revision = self.storage.append_rewrite_revision(
                request.project_id,
                request.source_id,
                request.source_revision,
                request.split_revision,
                &patch_set.chapter_id,
                &plan.source_hash,
                &plan.plan_id,
                &plan.input_hash,
                &publication_key(plan, patch_set)?,
                patch_set,
                &result_text,
                &patch_set.quality_status,
            )?;
            revisions.push(revision);
        }
        let mut fences = self
            .fences
            .lock()
            .map_err(|_| RewriteError::Storage("rewrite fence mutex poisoned".to_owned()))?;
        fences
            .committed_responses
            .insert(format!("{}:{response_hash}", plan.plan_id));
        if let Some(response_id_key) = response_id_key {
            fences.committed_response_ids.insert(response_id_key);
        }
        Ok(RewritePublicationResult {
            response_hash,
            patch_sets,
            revisions,
            quality,
            skipped: false,
        })
    }

    fn validate_source_snapshot(
        &self,
        request: &RewritePublicationRequest,
    ) -> Result<(), RewriteError> {
        let source = self.storage.get_source(request.source_id)?;
        if source.current_revision != request.source_revision
            || source.current_split_revision != request.split_revision
        {
            return Err(RewriteError::SourceSnapshot(
                "rewrite source or split revision is no longer current".to_owned(),
            ));
        }
        let source_revision = self
            .storage
            .get_source_revision(request.source_id, request.source_revision)?;
        if source_revision.working_blob_hash != request.plan.source_hash {
            return Err(RewriteError::SourceSnapshot(
                "rewrite plan source hash does not match the immutable source".to_owned(),
            ));
        }
        let split = self
            .storage
            .get_split_revision(request.source_id, request.split_revision)?;
        if split.source_revision != request.source_revision {
            return Err(RewriteError::SourceSnapshot(
                "rewrite split revision belongs to another source revision".to_owned(),
            ));
        }
        let split_json = self.storage.read_blob(&split.node_blob_hash)?;
        let value: Value = serde_json::from_slice(&split_json).map_err(|error| {
            RewriteError::SourceSnapshot(format!("rewrite split snapshot is invalid: {error}"))
        })?;
        let nodes = value
            .get("nodes")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                RewriteError::SourceSnapshot(
                    "rewrite split snapshot does not contain document nodes".to_owned(),
                )
            })?;
        let mut snapshot_chapters = HashMap::new();
        let mut chapter_order = 0usize;
        for node in nodes {
            let kind = node.get("kind").and_then(Value::as_str).unwrap_or_default();
            if kind != "chapter" {
                continue;
            }
            let text = node.get("text").and_then(Value::as_str).ok_or_else(|| {
                RewriteError::SourceSnapshot("rewrite split chapter has no text".to_owned())
            })?;
            let index = node
                .get("chapterIndex")
                .or_else(|| node.get("chapter_index"))
                .and_then(Value::as_u64)
                .map(|index| index as usize)
                .unwrap_or(chapter_order);
            if snapshot_chapters
                .insert(format!("chapter-{index}"), text)
                .is_some()
            {
                return Err(RewriteError::SourceSnapshot(format!(
                    "rewrite split snapshot contains duplicate chapter index {index}"
                )));
            }
            chapter_order = chapter_order.saturating_add(1);
        }
        for chapter in &request.chapters {
            let snapshot_text = snapshot_chapters
                .get(&chapter.chapter_id)
                .ok_or_else(|| RewriteError::MissingChapter(chapter.chapter_id.clone()))?;
            if *snapshot_text != chapter.text {
                return Err(RewriteError::SourceSnapshot(format!(
                    "chapter {} does not match the immutable split snapshot",
                    chapter.chapter_id
                )));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use renovel_domain::{RewritePlan, RewriteWindow};
    use renovel_storage::Storage;
    use tempfile::TempDir;

    fn plan_and_chapter() -> (RewritePlan, RewriteChapter) {
        let chapter = RewriteChapter {
            chapter_id: "chapter-1".to_owned(),
            text: "前言🙂\n原文一\n原文二\n结尾\n".to_owned(),
            protected_ranges: Vec::new(),
            preceding_context: String::new(),
            following_context: String::new(),
        };
        let start = chapter.text.find("原文一").expect("start");
        let end = chapter.text.find("结尾").expect("end");
        let original = &chapter.text[start..end];
        let window = RewriteWindow {
            window_id: "w1".to_owned(),
            chapter_id: chapter.chapter_id.clone(),
            start_byte: start,
            end_byte: end,
            category_ids: vec!["neutral".to_owned()],
            category_rules: Vec::new(),
            original_text: original.to_owned(),
            preceding_context: String::new(),
            following_context: String::new(),
            approved_evidence: String::new(),
            fixed_facts: BTreeMap::new(),
            target_delta: 3,
            weight: 3,
            estimated_input_tokens: 1,
            required_output_tokens: 3,
            expected_original_hash: sha256_hex(original.as_bytes()),
            input_hash: "input".to_owned(),
        };
        let plan = RewritePlan {
            budget: None,
            plan_id: "plan-1".to_owned(),
            source_revision: 1,
            split_revision: 1,
            source_hash: sha256_hex(chapter.text.as_bytes()),
            target_delta: 3,
            total_target_delta: 3,
            input_hash: "plan-input".to_owned(),
            skipped: false,
            skip_reason: None,
            fixed_facts: BTreeMap::new(),
            windows: vec![window],
        };
        (plan, chapter)
    }

    #[test]
    fn empty_apply_is_identity_and_unicode_outside_window_is_preserved() {
        let original = "🙂组合字符 e\u{301}\n尾";
        assert_eq!(apply_patch_set(original, &[]).expect("identity"), original);
        let (plan, chapter) = plan_and_chapter();
        let response = ModelWindowReplacements {
            replacements: vec![WindowReplacement {
                window_id: "w1".to_owned(),
                replacement: "新内容".to_owned(),
            }],
        };
        let set = build_patch_set(&plan, &chapter, &response).expect("patch set");
        let result = apply_patch_set(&chapter.text, &set.patches).expect("apply");
        validate_patch_set(&set, &chapter.text).expect("patch set validation");
        assert!(result.starts_with("前言🙂\n"));
        assert!(result.ends_with("结尾\n"));
        assert_eq!(
            apply_patch_set_streaming(&chapter.text, &set.patches).expect("stream"),
            result
        );
    }

    #[test]
    fn response_contract_rejects_unknown_duplicate_and_partial_payloads() {
        assert!(parse_model_response("{\"replacements\":[").is_err());
        assert!(parse_model_response(
            "{\"replacements\":[{\"windowId\":\"w\",\"replacement\":\"a\"},{\"windowId\":\"w\",\"replacement\":\"b\"}]}"
        )
        .is_err());
        assert!(
            parse_model_response(
                "{\"replacements\":[{\"windowId\":\"w\",\"replacement\":\"I can't do that\"}]}"
            )
            .is_err()
        );
        assert!(parse_model_response(
            "{\"replacements\":[{\"windowId\":\"w\",\"replacement\":\"a\"}],\"chapterId\":\"other\"}"
        )
        .is_err());
    }

    #[test]
    fn response_contract_accepts_reasoning_prefix_before_json() {
        let parsed = parse_model_response(
            "**planning replacement**\n{\"replacements\":[{\"windowId\":\"w\",\"replacement\":\"a\"}]}",
        )
        .expect("embedded response");
        assert_eq!(parsed.replacements[0].window_id, "w");
    }

    #[test]
    fn retry_failure_classification_keeps_policy_and_stale_out_of_technical_lane() {
        assert_eq!(
            classify_retry_failure(&RewriteError::InvalidResponse("bad json".to_owned())),
            crate::rewrite_quality::RetryFailureKind::Technical
        );
        assert_eq!(
            classify_retry_failure(&RewriteError::Refused("blocked".to_owned())),
            crate::rewrite_quality::RetryFailureKind::PolicyBlocked
        );
        assert_eq!(
            classify_retry_failure(&RewriteError::SourceSnapshot("stale".to_owned())),
            crate::rewrite_quality::RetryFailureKind::SnapshotStale
        );
    }

    #[test]
    fn build_rejects_unknown_missing_overlap_and_hash_mismatch() {
        let (mut plan, chapter) = plan_and_chapter();
        let response = ModelWindowReplacements {
            replacements: vec![WindowReplacement {
                window_id: "unknown".to_owned(),
                replacement: "new".to_owned(),
            }],
        };
        assert!(matches!(
            build_patch_set(&plan, &chapter, &response),
            Err(RewriteError::UnknownWindow(_))
        ));
        let response = ModelWindowReplacements {
            replacements: Vec::new(),
        };
        assert!(matches!(
            build_patch_set(&plan, &chapter, &response),
            Err(RewriteError::EmptyResponse)
        ));
        plan.windows[0].expected_original_hash = "bad".to_owned();
        let response = ModelWindowReplacements {
            replacements: vec![WindowReplacement {
                window_id: "w1".to_owned(),
                replacement: "new".to_owned(),
            }],
        };
        assert!(matches!(
            build_patch_set(&plan, &chapter, &response),
            Err(RewriteError::OriginalHashMismatch(_))
        ));
    }

    #[test]
    fn patch_set_quality_status_uses_measured_net_grapheme_delta() {
        let (mut plan, chapter) = plan_and_chapter();
        plan.target_delta = 500;
        plan.total_target_delta = 500;
        plan.windows[0].target_delta = 500;
        let response = ModelWindowReplacements {
            replacements: vec![WindowReplacement {
                window_id: "w1".to_owned(),
                replacement: "新".to_owned(),
            }],
        };
        let patch_set = build_patch_set(&plan, &chapter, &response).expect("patch set");
        assert_eq!(patch_set.quality_status, QualityStatus::TooShort.as_str());
    }

    #[test]
    fn randomized_unicode_patch_application_preserves_every_outside_byte() {
        let alphabet = ["a", "中", "🙂", "e\u{301}", "\n", "界"];
        let mut seed = 17_u64;
        for iteration in 0..128 {
            let mut original = String::new();
            for _ in 0..24 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                original.push_str(alphabet[(seed as usize) % alphabet.len()]);
            }
            let boundaries = original
                .char_indices()
                .map(|(index, _)| index)
                .chain([original.len()])
                .collect::<Vec<_>>();
            let start_index = (iteration * 3) % (boundaries.len() - 1);
            let end_index = (start_index + 1 + (iteration % 5)).min(boundaries.len() - 1);
            let start = boundaries[start_index];
            let end = boundaries[end_index];
            if start == end {
                continue;
            }
            let source = &original[start..end];
            let patch = RewritePatch {
                window_id: format!("w-{iteration}"),
                chapter_id: "chapter".to_owned(),
                start_byte: start,
                end_byte: end,
                expected_original_hash: sha256_hex(source.as_bytes()),
                original_text: source.to_owned(),
                replacement: "替换🙂\n".to_owned(),
            };
            let reverse =
                apply_patch_set(&original, std::slice::from_ref(&patch)).expect("reverse");
            let stream =
                apply_patch_set_streaming(&original, std::slice::from_ref(&patch)).expect("stream");
            assert_eq!(reverse, stream, "iteration {iteration}");
            assert_eq!(&reverse[..start], &original[..start], "prefix {iteration}");
            let replacement_end = start + "替换🙂\n".len();
            assert_eq!(
                &reverse[replacement_end..],
                &original[end..],
                "suffix {iteration}"
            );
        }
    }

    #[test]
    fn apply_rejects_duplicate_overlap_out_of_bounds_and_hash_mismatch() {
        let original = "甲🙂乙丙";
        let patch = |id: &str, start: usize, end: usize| RewritePatch {
            window_id: id.to_owned(),
            chapter_id: "chapter".to_owned(),
            start_byte: start,
            end_byte: end,
            expected_original_hash: sha256_hex(&original.as_bytes()[start..end]),
            original_text: original[start..end].to_owned(),
            replacement: "新".to_owned(),
        };
        let first = patch("one", 0, "甲🙂".len());
        let mut duplicate = first.clone();
        duplicate.replacement = "另".to_owned();
        assert!(matches!(
            apply_patch_set(original, &[first.clone(), duplicate]),
            Err(RewriteError::DuplicateWindow(_))
        ));
        let overlap = patch("two", "甲".len(), "甲🙂乙".len());
        assert!(matches!(
            apply_patch_set(original, &[first.clone(), overlap]),
            Err(RewriteError::OverlappingRange(_))
        ));
        let mut out_of_bounds = patch("three", 0, original.len());
        out_of_bounds.end_byte += 1;
        assert!(matches!(
            apply_patch_set(original, &[out_of_bounds]),
            Err(RewriteError::InvalidRange(_))
        ));
        let mut stale = first;
        stale.expected_original_hash = "stale".to_owned();
        assert!(matches!(
            apply_patch_set(original, &[stale]),
            Err(RewriteError::OriginalHashMismatch(_))
        ));
    }

    #[test]
    fn publication_fences_duplicate_and_late_responses_and_keeps_old_candidate() {
        let directory = TempDir::new().expect("temporary directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let project = storage.create_project("rewrite service").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let chapter_text = "标题\n原文🙂\n结尾\n";
        let source_revision = storage
            .append_source_revision(source.id, 0, chapter_text.as_bytes(), "utf-8")
            .expect("source revision");
        let split_json = serde_json::json!({
            "nodes": [{
                "kind": "chapter",
                "title": "第一章",
                "text": chapter_text,
                "byte_start": 0,
                "byte_end": 0,
                "volume_number": null,
                "chapter_number": 1,
                "volume_index": null,
                "chapter_index": 1,
                "rule": "test",
                "score": 1
            }]
        })
        .to_string();
        storage
            .append_split_revision(
                source.id,
                source_revision.revision,
                "split",
                "{}",
                split_json.as_bytes(),
                1,
                1,
            )
            .expect("split revision");
        let (mut plan, chapter) = plan_and_chapter();
        plan.source_revision = source_revision.revision;
        plan.source_hash = sha256_hex(chapter_text.as_bytes());
        let start = chapter_text.find("原文").expect("start");
        let end = chapter_text.find("结尾").expect("end");
        plan.windows[0].start_byte = start;
        plan.windows[0].end_byte = end;
        plan.windows[0].original_text = chapter_text[start..end].to_owned();
        plan.windows[0].expected_original_hash =
            sha256_hex(plan.windows[0].original_text.as_bytes());
        let service = RewriteService::new(storage.clone());
        let request = |replacement: &str, generation: u64| RewritePublicationRequest {
            project_id: project.id,
            source_id: source.id,
            source_revision: source_revision.revision,
            split_revision: 1,
            plan: plan.clone(),
            chapters: vec![RewriteChapter {
                chapter_id: "chapter-1".to_owned(),
                text: chapter_text.to_owned(),
                protected_ranges: Vec::new(),
                preceding_context: String::new(),
                following_context: String::new(),
            }],
            response_json: serde_json::json!({
                "replacements": [{ "windowId": "w1", "replacement": replacement }]
            })
            .to_string(),
            cancelled: false,
            generation: Some(generation),
            response_id: Some(format!("response-{generation}-{replacement}")),
            retry_kind: RetryKind::Initial,
            quality_repair_round: 0,
            quality_tolerance: QualityTolerance::default(),
        };
        let first = service.publish(request("扩写🙂\n", 2)).expect("publish");
        assert_eq!(first.revisions.len(), 1);
        assert!(matches!(
            service.publish(request("扩写🙂\n", 2)),
            Err(RewriteError::DuplicateResponse)
        ));
        let mut duplicate_id = request("另一候选\n", 3);
        duplicate_id.response_id = Some("response-2-扩写🙂\n".to_owned());
        assert!(matches!(
            service.publish(duplicate_id),
            Err(RewriteError::DuplicateResponse)
        ));
        assert!(matches!(
            service.publish(request("晚到\n", 1)),
            Err(RewriteError::LateResponse)
        ));
        let second = service
            .publish(request("第二候选🙂\n", 3))
            .expect("second publish");
        assert_ne!(first.revisions[0].id, second.revisions[0].id);
        assert_eq!(
            storage
                .current_rewrite_revision(source.id, source_revision.revision, &chapter.chapter_id)
                .expect("current")
                .expect("revision")
                .id,
            second.revisions[0].id
        );
        let mut quality_round_one = request("质量修复一🙂\n", 4);
        quality_round_one.retry_kind = RetryKind::QualityRepair;
        let repair_one = service
            .publish_quality_retry(quality_round_one)
            .expect("first quality repair");
        assert_ne!(repair_one.revisions[0].id, second.revisions[0].id);
        let mut quality_round_two = request("质量修复二🙂\n", 5);
        quality_round_two.retry_kind = RetryKind::QualityRepair;
        let repair_two = service
            .publish_quality_retry(quality_round_two)
            .expect("second quality repair");
        let mut quality_round_three = request("质量修复三🙂\n", 6);
        quality_round_three.retry_kind = RetryKind::QualityRepair;
        assert!(matches!(
            service.publish_quality_retry(quality_round_three),
            Err(RewriteError::QualityRepairLimit)
        ));
        assert_eq!(
            storage
                .current_rewrite_revision(source.id, source_revision.revision, &chapter.chapter_id)
                .expect("current")
                .expect("revision")
                .id,
            repair_two.revisions[0].id
        );
        storage
            .restore_rewrite_revision(
                source.id,
                source_revision.revision,
                &chapter.chapter_id,
                first.revisions[0].id,
            )
            .expect("restore old candidate");
        service.cancel_plan(&plan.plan_id).expect("cancel");
        assert!(matches!(
            service.publish(request("取消\n", 4)),
            Err(RewriteError::Cancelled)
        ));
        assert_eq!(
            storage
                .current_rewrite_revision(source.id, source_revision.revision, &chapter.chapter_id)
                .expect("current")
                .expect("revision")
                .id,
            first.revisions[0].id
        );
    }

    #[test]
    fn one_invalid_window_publishes_no_chapter_or_cache() {
        let directory = TempDir::new().expect("temporary directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let project = storage.create_project("atomic rewrite").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let chapter_text = "标题\n原文🙂\n结尾\n";
        let source_revision = storage
            .append_source_revision(source.id, 0, chapter_text.as_bytes(), "utf-8")
            .expect("source revision");
        let split_json = serde_json::json!({
            "nodes": [{
                "kind": "chapter",
                "title": "第一章",
                "text": chapter_text,
                "byte_start": 0,
                "byte_end": 0,
                "volume_number": null,
                "chapter_number": 1,
                "volume_index": null,
                "chapter_index": 1,
                "rule": "test",
                "score": 1
            }]
        })
        .to_string();
        storage
            .append_split_revision(
                source.id,
                source_revision.revision,
                "split",
                "{}",
                split_json.as_bytes(),
                1,
                1,
            )
            .expect("split revision");
        let mut plan = plan_and_chapter().0;
        plan.source_revision = source_revision.revision;
        plan.source_hash = sha256_hex(chapter_text.as_bytes());
        let start = chapter_text.find("原文").expect("start");
        let end = chapter_text.find("结尾").expect("end");
        plan.windows[0].start_byte = start;
        plan.windows[0].end_byte = end;
        plan.windows[0].original_text = chapter_text[start..end].to_owned();
        plan.windows[0].expected_original_hash =
            sha256_hex(plan.windows[0].original_text.as_bytes());
        let service = RewriteService::new(storage.clone());
        let request = RewritePublicationRequest {
            project_id: project.id,
            source_id: source.id,
            source_revision: source_revision.revision,
            split_revision: 1,
            plan: plan.clone(),
            chapters: vec![RewriteChapter {
                chapter_id: "chapter-1".to_owned(),
                text: chapter_text.to_owned(),
                protected_ranges: Vec::new(),
                preceding_context: String::new(),
                following_context: String::new(),
            }],
            response_json: serde_json::json!({
                "replacements": [{
                    "windowId": "w1",
                    "replacement": "I can't comply"
                }]
            })
            .to_string(),
            cancelled: false,
            generation: Some(1),
            response_id: Some("invalid-window".to_owned()),
            retry_kind: RetryKind::Initial,
            quality_repair_round: 0,
            quality_tolerance: QualityTolerance::default(),
        };
        assert!(matches!(
            service.publish(request),
            Err(RewriteError::Refused(_))
        ));
        assert!(
            storage
                .current_rewrite_revision(source.id, source_revision.revision, "chapter-1")
                .expect("current")
                .is_none()
        );
        assert!(
            storage
                .list_rewrite_window_cache(
                    source.id,
                    source_revision.revision,
                    "chapter-1",
                    &plan.plan_id
                )
                .expect("cache")
                .is_empty()
        );
    }
}
