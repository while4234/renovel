//! Quality measurement and retry selection for rewrite candidates.
//!
//! The rewrite planner allocates a target to windows, but only the complete
//! chapter candidate can answer whether that target was met.  This module is
//! the single Rust implementation of the character metric used by runtime
//! responses, the UI contract, and later export code.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use unicode_segmentation::UnicodeSegmentation;

pub const QUALITY_METRIC_VERSION: &str = "GraphemeNonWhitespaceV1";
pub const MIN_TARGET_DELTA: usize = 300;
pub const MAX_TARGET_DELTA: usize = 20_000;
/// A candidate is only considered short when it misses at least thirty percent
/// of the requested net growth. The default lower bound is therefore 70% of
/// the requested net delta. Over-generation remains valid prose output.
pub const DEFAULT_TOLERANCE_PERCENT: u8 = 30;
pub const MAX_QUALITY_REPAIR_ROUNDS: u8 = 2;

/// The quality status is deliberately separate from request/transport state.
/// A candidate can be structurally valid while carrying a quality warning
/// because its measured net delta is outside the configured range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityStatus {
    Unchecked,
    Passed,
    TooShort,
    TooLong,
    StructuralInvalid,
    ReviewRequired,
    PolicyBlocked,
    NoSceneSkipped,
}

impl QualityStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unchecked => "unchecked",
            Self::Passed => "passed",
            Self::TooShort => "too_short",
            Self::TooLong => "too_long",
            Self::StructuralInvalid => "structural_invalid",
            Self::ReviewRequired => "review_required",
            Self::PolicyBlocked => "policy_blocked",
            Self::NoSceneSkipped => "skipped_no_scene",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "unchecked" => Some(Self::Unchecked),
            "passed" => Some(Self::Passed),
            "too_short" => Some(Self::TooShort),
            "too_long" => Some(Self::TooLong),
            "structural_invalid" => Some(Self::StructuralInvalid),
            "review_required" => Some(Self::ReviewRequired),
            "policy_blocked" => Some(Self::PolicyBlocked),
            "no_scene_skipped" | "skipped_no_scene" => Some(Self::NoSceneSkipped),
            _ => None,
        }
    }

    pub const fn is_quality_retryable(self) -> bool {
        matches!(self, Self::TooShort)
    }

    pub const fn is_exportable_by_default(self) -> bool {
        // A structurally valid body is a usable rewrite checkpoint even when
        // it misses the requested growth target. `TooShort` remains visible
        // as a quality warning and can be repaired explicitly, but it must
        // not fall back to the original text or block automatic completion.
        matches!(
            self,
            Self::Passed | Self::TooShort | Self::TooLong | Self::NoSceneSkipped
        )
    }
}

/// A user-configurable shortfall tolerance. The lower bound is the target
/// minus this percentage (rounded up). The historical upper-bound field stays
/// in the DTO for compatibility, but it is informational only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityTolerance {
    #[serde(default = "default_tolerance_percent")]
    pub upper_percent: u8,
}

const fn default_tolerance_percent() -> u8 {
    DEFAULT_TOLERANCE_PERCENT
}

impl Default for QualityTolerance {
    fn default() -> Self {
        Self {
            upper_percent: DEFAULT_TOLERANCE_PERCENT,
        }
    }
}

impl QualityTolerance {
    pub fn validate(self) -> Result<Self, QualityError> {
        if self.upper_percent > 100 {
            return Err(QualityError::InvalidTolerance(self.upper_percent));
        }
        Ok(self)
    }

    pub fn upper_bound(self, target_delta: usize) -> Result<usize, QualityError> {
        self.validate()?;
        let extra = (target_delta as u128)
            .saturating_mul(self.upper_percent as u128)
            .saturating_add(99)
            / 100;
        let upper = (target_delta as u128).saturating_add(extra);
        usize::try_from(upper).map_err(|_| QualityError::TargetOverflow(target_delta))
    }

    pub fn lower_bound(self, target_delta: usize) -> Result<usize, QualityError> {
        self.validate()?;
        let retained_percent = 100u128.saturating_sub(self.upper_percent as u128);
        let lower = (target_delta as u128)
            .saturating_mul(retained_percent)
            .saturating_add(99)
            / 100;
        usize::try_from(lower).map_err(|_| QualityError::TargetOverflow(target_delta))
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum QualityError {
    #[error("target delta must be between {MIN_TARGET_DELTA} and {MAX_TARGET_DELTA}, got {0}")]
    TargetOutOfRange(usize),
    #[error("quality tolerance must be between 0 and 100 percent, got {0}")]
    InvalidTolerance(u8),
    #[error("quality target arithmetic overflow for {0}")]
    TargetOverflow(usize),
    #[error("quality repair round {round} exceeds the maximum of {MAX_QUALITY_REPAIR_ROUNDS}")]
    RepairRoundExceeded { round: u8 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityBounds {
    pub metric_version: String,
    pub target_delta: usize,
    pub lower_bound: usize,
    pub upper_bound: usize,
    pub tolerance_percent: u8,
}

pub fn quality_bounds(target_delta: usize) -> Result<QualityBounds, QualityError> {
    quality_bounds_with_tolerance(target_delta, QualityTolerance::default())
}

pub fn quality_bounds_with_tolerance(
    target_delta: usize,
    tolerance: QualityTolerance,
) -> Result<QualityBounds, QualityError> {
    validate_target_delta(target_delta)?;
    effective_quality_bounds(target_delta, tolerance)
}

/// A finalized chapter budget may exceed the configurable per-chapter input limit.
pub fn effective_quality_bounds(
    target_delta: usize,
    tolerance: QualityTolerance,
) -> Result<QualityBounds, QualityError> {
    if target_delta == 0 || target_delta > i64::MAX as usize {
        return Err(QualityError::TargetOutOfRange(target_delta));
    }
    let tolerance = tolerance.validate()?;
    Ok(QualityBounds {
        metric_version: QUALITY_METRIC_VERSION.to_owned(),
        target_delta,
        lower_bound: tolerance.lower_bound(target_delta)?,
        upper_bound: tolerance.upper_bound(target_delta)?,
        tolerance_percent: tolerance.upper_percent,
    })
}

pub fn validate_target_delta(target_delta: usize) -> Result<(), QualityError> {
    if !(MIN_TARGET_DELTA..=MAX_TARGET_DELTA).contains(&target_delta) {
        return Err(QualityError::TargetOutOfRange(target_delta));
    }
    Ok(())
}

/// Count extended grapheme clusters while dropping clusters made entirely of
/// Unicode whitespace.  `graphemes(true)` keeps combining marks and joined
/// emoji together, so the result never depends on UTF-8 byte length, Rust
/// scalar count, or provider output tokens.
pub fn count_graphemes_non_whitespace(text: &str) -> usize {
    text.graphemes(true)
        .filter(|grapheme| !grapheme.chars().all(char::is_whitespace))
        .count()
}

/// Short alias used by callers that already know the metric version from the
/// response contract.
pub fn count_characters(text: &str) -> usize {
    count_graphemes_non_whitespace(text)
}

pub fn net_grapheme_delta(original: &str, candidate: &str) -> i64 {
    count_graphemes_non_whitespace(candidate) as i64
        - count_graphemes_non_whitespace(original) as i64
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityEvaluation {
    pub metric_version: String,
    pub original_count: usize,
    pub result_count: usize,
    pub actual_delta: i64,
    pub target_delta: usize,
    pub lower_bound: usize,
    pub upper_bound: usize,
    pub status: QualityStatus,
    pub export_allowed: bool,
    pub reason: Option<String>,
}

impl QualityEvaluation {
    pub fn deficit(&self) -> usize {
        self.target_delta
            .saturating_sub(self.actual_delta.max(0) as usize)
    }

    pub fn excess(&self) -> usize {
        self.actual_delta
            .checked_sub(self.upper_bound as i64)
            .filter(|excess| *excess > 0)
            .map_or(0, |excess| excess as usize)
    }

    pub fn quality_retryable(&self) -> bool {
        self.status.is_quality_retryable()
    }
}

pub fn evaluate_quality(
    original: &str,
    candidate: &str,
    target_delta: usize,
) -> Result<QualityEvaluation, QualityError> {
    evaluate_quality_with_tolerance(
        original,
        candidate,
        target_delta,
        QualityTolerance::default(),
    )
}

pub fn evaluate_quality_with_tolerance(
    original: &str,
    candidate: &str,
    target_delta: usize,
    tolerance: QualityTolerance,
) -> Result<QualityEvaluation, QualityError> {
    let bounds = effective_quality_bounds(target_delta, tolerance)?;
    let original_count = count_graphemes_non_whitespace(original);
    let result_count = count_graphemes_non_whitespace(candidate);
    let actual_delta = result_count as i64 - original_count as i64;
    let (status, reason) = if actual_delta < bounds.lower_bound as i64 {
        (
            QualityStatus::TooShort,
            Some(format!(
                "net delta {actual_delta} is below target {}",
                bounds.lower_bound
            )),
        )
    } else {
        (QualityStatus::Passed, None)
    };
    Ok(QualityEvaluation {
        metric_version: bounds.metric_version,
        original_count,
        result_count,
        actual_delta,
        target_delta: bounds.target_delta,
        lower_bound: bounds.lower_bound,
        upper_bound: bounds.upper_bound,
        export_allowed: status.is_exportable_by_default(),
        status,
        reason,
    })
}

pub fn evaluate_no_scene(original: &str) -> QualityEvaluation {
    let count = count_graphemes_non_whitespace(original);
    QualityEvaluation {
        metric_version: QUALITY_METRIC_VERSION.to_owned(),
        original_count: count,
        result_count: count,
        actual_delta: 0,
        target_delta: 0,
        lower_bound: 0,
        upper_bound: 0,
        status: QualityStatus::NoSceneSkipped,
        export_allowed: true,
        reason: Some("chapter has no approved executable scene".to_owned()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RetryKind {
    #[default]
    Initial,
    TechnicalFailure,
    QualityRepair,
    UserRegenerate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetryFailureKind {
    Technical,
    PolicyBlocked,
    SnapshotStale,
    Cancelled,
    Duplicate,
}

impl RetryFailureKind {
    pub const fn technical_retryable(self) -> bool {
        matches!(self, Self::Technical)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChapterExecutionStatus {
    Pending,
    Running,
    Succeeded,
    TechnicalFailed,
    PolicyBlocked,
    SkippedNoScene,
    SkippedByUser,
    Stale,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterRetryState {
    pub chapter_id: String,
    pub execution_status: ChapterExecutionStatus,
    pub quality_status: QualityStatus,
    pub has_approved_scenes: bool,
    pub quality_repair_round: u8,
    pub current_revision_valid: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetrySets {
    pub technical_failure_chapter_ids: Vec<String>,
    pub quality_chapter_ids: Vec<String>,
}

/// Build the two button sets independently.  A technical failure never leaks
/// into the quality button, and an out-of-range quality result never appears
/// in the technical retry list.
pub fn select_retry_sets(
    states: &[ChapterRetryState],
    _repair_too_long: &HashSet<String>,
) -> RetrySets {
    let mut technical = BTreeSet::new();
    let mut quality = BTreeSet::new();
    for state in states {
        if state.chapter_id.trim().is_empty() || !state.has_approved_scenes {
            continue;
        }
        if matches!(
            state.execution_status,
            ChapterExecutionStatus::TechnicalFailed
        ) {
            technical.insert(state.chapter_id.clone());
            continue;
        }
        if state.current_revision_valid
            && state.quality_repair_round < MAX_QUALITY_REPAIR_ROUNDS
            && state.quality_status == QualityStatus::TooShort
        {
            quality.insert(state.chapter_id.clone());
        }
    }
    RetrySets {
        technical_failure_chapter_ids: technical.into_iter().collect(),
        quality_chapter_ids: quality.into_iter().collect(),
    }
}

pub fn select_technical_retry_chapters(states: &[ChapterRetryState]) -> Vec<String> {
    select_retry_sets(states, &HashSet::new()).technical_failure_chapter_ids
}

pub fn select_quality_retry_chapters(
    states: &[ChapterRetryState],
    repair_too_long: &HashSet<String>,
) -> Vec<String> {
    select_retry_sets(states, repair_too_long).quality_chapter_ids
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QualityAdjustment {
    Add { deficit: usize },
    Trim { excess: usize },
}

pub fn quality_adjustment(evaluation: &QualityEvaluation) -> Option<QualityAdjustment> {
    match evaluation.status {
        QualityStatus::TooShort => Some(QualityAdjustment::Add {
            deficit: evaluation.deficit(),
        }),
        QualityStatus::TooLong => Some(QualityAdjustment::Trim {
            excess: evaluation.excess(),
        }),
        _ => None,
    }
}

/// Allocate only the measured deficit/excess for a quality repair.  The
/// original plan's target is never added again, which prevents repeated
/// retries from accumulating T on top of the previous candidate.
pub fn allocate_adjustment(
    adjustment: &QualityAdjustment,
    weighted_windows: &[(String, usize)],
) -> BTreeMap<String, usize> {
    let amount = match adjustment {
        QualityAdjustment::Add { deficit } => *deficit,
        QualityAdjustment::Trim { excess } => *excess,
    };
    if amount == 0 || weighted_windows.is_empty() {
        return BTreeMap::new();
    }
    let total_weight: u128 = weighted_windows
        .iter()
        .map(|(_, weight)| *weight as u128)
        .sum();
    let fallback_weight = if total_weight == 0 { 1 } else { total_weight };
    let mut allocations = weighted_windows
        .iter()
        .enumerate()
        .map(|(index, (id, weight))| {
            let numerator = amount as u128
                * if total_weight == 0 {
                    1
                } else {
                    *weight as u128
                };
            let base = numerator / fallback_weight;
            let remainder = numerator % fallback_weight;
            (id.clone(), index, base as usize, remainder)
        })
        .collect::<Vec<_>>();
    let assigned = allocations
        .iter()
        .map(|(_, _, base, _)| *base)
        .sum::<usize>();
    let mut remaining = amount.saturating_sub(assigned);
    allocations.sort_by(|left, right| {
        right
            .3
            .cmp(&left.3)
            .then_with(|| left.1.cmp(&right.1))
            .then_with(|| left.0.cmp(&right.0))
    });
    for allocation in allocations.iter_mut() {
        if remaining == 0 {
            break;
        }
        allocation.2 = allocation.2.saturating_add(1);
        remaining -= 1;
    }
    allocations.sort_by_key(|allocation| allocation.1);
    allocations
        .into_iter()
        .map(|(id, _, amount, _)| (id, amount))
        .filter(|(_, amount)| *amount > 0)
        .collect()
}

#[derive(Debug, Clone, Default)]
pub struct QualityRepairBudget {
    rounds: BTreeMap<String, u8>,
}

impl QualityRepairBudget {
    pub fn rounds_for(&self, chapter_id: &str) -> u8 {
        self.rounds.get(chapter_id).copied().unwrap_or(0)
    }

    pub fn claim(&mut self, chapter_id: &str) -> Result<u8, QualityError> {
        let next = self.rounds_for(chapter_id).saturating_add(1);
        if next > MAX_QUALITY_REPAIR_ROUNDS {
            return Err(QualityError::RepairRoundExceeded { round: next });
        }
        self.rounds.insert(chapter_id.to_owned(), next);
        Ok(next)
    }

    pub fn clear(&mut self, chapter_id: &str) {
        self.rounds.remove(chapter_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grapheme_metric_matches_neutral_golden_cases() {
        let cases = [
            ("汉字，ABC 123\r\n", 9),
            ("Á 👩‍🔬\r\n汉字，123", 8),
            ("\t\r\n　", 0),
            ("👨‍👩‍👧‍👦", 1),
            ("第一章　雨夜", 5),
        ];
        for (text, expected) in cases {
            assert_eq!(count_graphemes_non_whitespace(text), expected, "{text:?}");
        }
    }

    #[test]
    fn replacement_delta_counts_deletions_and_whitespace_correctly() {
        assert_eq!(
            net_grapheme_delta(&"甲".repeat(1000), &"乙".repeat(1500)),
            500
        );
        assert_eq!(net_grapheme_delta("甲乙", "甲"), -1);
        assert_eq!(net_grapheme_delta("a b", "a  b"), 0);
    }

    #[test]
    fn target_and_tolerance_boundaries_are_explicit() {
        assert!(quality_bounds(MIN_TARGET_DELTA).is_ok());
        assert!(quality_bounds(MAX_TARGET_DELTA).is_ok());
        assert!(quality_bounds(MIN_TARGET_DELTA - 1).is_err());
        assert!(quality_bounds(MAX_TARGET_DELTA + 1).is_err());
        let bounds = quality_bounds(MAX_TARGET_DELTA).expect("upper bound");
        assert_eq!(bounds.lower_bound, 14_000);
        assert_eq!(bounds.upper_bound, 26_000);
        assert_eq!(
            quality_bounds(1_500).expect("1500 target").lower_bound,
            1_050
        );
        assert_eq!(
            quality_bounds(20_000).expect("20000 target").lower_bound,
            14_000
        );
    }

    #[test]
    fn evaluation_uses_net_delta_and_marks_only_shortfall() {
        let original = "a".repeat(1000);
        let short = evaluate_quality(&original, &"b".repeat(1349), 500).expect("short");
        assert_eq!(short.actual_delta, 349);
        assert_eq!(short.status, QualityStatus::TooShort);
        let passed = evaluate_quality(&original, &"b".repeat(1350), 500).expect("passed");
        assert_eq!(passed.status, QualityStatus::Passed);
        let over = evaluate_quality(&original, &"b".repeat(2000), 500).expect("over");
        assert_eq!(over.actual_delta, 1000);
        assert_eq!(over.status, QualityStatus::Passed);
    }

    #[test]
    fn over_generation_is_valid_when_target_is_1500() {
        let original = "原".repeat(1000);
        let candidate = format!("{}{}", original, "增".repeat(2000));
        let evaluation = evaluate_quality(&original, &candidate, 1500).expect("quality");
        assert_eq!(evaluation.actual_delta, 2000);
        assert_eq!(evaluation.lower_bound, 1050);
        assert_eq!(evaluation.status, QualityStatus::Passed);
    }

    #[test]
    fn exact_target_boundary_uses_net_delta_for_999_1000_1001() {
        let original = "原".repeat(1200);
        for (added, expected_status) in [
            (699usize, QualityStatus::TooShort),
            (700usize, QualityStatus::Passed),
            (1000usize, QualityStatus::Passed),
            (1001usize, QualityStatus::Passed),
        ] {
            let candidate = format!("{}{}", original, "增".repeat(added));
            let evaluation = evaluate_quality(&original, &candidate, 1000).expect("quality");
            assert_eq!(evaluation.actual_delta, added as i64, "added={added}");
            assert_eq!(evaluation.target_delta, 1000, "added={added}");
            assert_eq!(evaluation.status, expected_status, "added={added}");
            assert_eq!(
                evaluation.export_allowed,
                matches!(
                    expected_status,
                    QualityStatus::Passed | QualityStatus::TooShort
                )
            );
        }
    }

    #[test]
    fn retry_sets_are_disjoint_and_skip_no_scene_or_policy() {
        let states = vec![
            ChapterRetryState {
                chapter_id: "tech".to_owned(),
                execution_status: ChapterExecutionStatus::TechnicalFailed,
                quality_status: QualityStatus::Unchecked,
                has_approved_scenes: true,
                quality_repair_round: 0,
                current_revision_valid: false,
            },
            ChapterRetryState {
                chapter_id: "short".to_owned(),
                execution_status: ChapterExecutionStatus::Succeeded,
                quality_status: QualityStatus::TooShort,
                has_approved_scenes: true,
                quality_repair_round: 0,
                current_revision_valid: true,
            },
            ChapterRetryState {
                chapter_id: "long".to_owned(),
                execution_status: ChapterExecutionStatus::Succeeded,
                quality_status: QualityStatus::TooLong,
                has_approved_scenes: true,
                quality_repair_round: 0,
                current_revision_valid: true,
            },
            ChapterRetryState {
                chapter_id: "none".to_owned(),
                execution_status: ChapterExecutionStatus::SkippedNoScene,
                quality_status: QualityStatus::NoSceneSkipped,
                has_approved_scenes: false,
                quality_repair_round: 0,
                current_revision_valid: true,
            },
            ChapterRetryState {
                chapter_id: "blocked".to_owned(),
                execution_status: ChapterExecutionStatus::PolicyBlocked,
                quality_status: QualityStatus::PolicyBlocked,
                has_approved_scenes: true,
                quality_repair_round: 0,
                current_revision_valid: false,
            },
        ];
        let mut too_long = HashSet::new();
        too_long.insert("long".to_owned());
        let sets = select_retry_sets(&states, &too_long);
        assert_eq!(sets.technical_failure_chapter_ids, vec!["tech"]);
        assert_eq!(sets.quality_chapter_ids, vec!["short"]);
    }

    #[test]
    fn deficit_is_allocated_without_accumulating_original_target() {
        let passed = evaluate_quality("a", &"b".repeat(501), 500).expect("quality");
        assert!(quality_adjustment(&passed).is_none());
        let evaluation = evaluate_quality("a", &"b".repeat(342), 500).expect("quality");
        let adjustment = quality_adjustment(&evaluation).expect("short adjustment");
        let allocation =
            allocate_adjustment(&adjustment, &[("a".to_owned(), 1), ("b".to_owned(), 2)]);
        assert_eq!(allocation.values().sum::<usize>(), 159);
        assert_eq!(allocation["a"] + allocation["b"], 159);
    }

    #[test]
    fn repair_budget_stops_after_two_rounds() {
        let mut budget = QualityRepairBudget::default();
        assert_eq!(budget.claim("chapter"), Ok(1));
        assert_eq!(budget.claim("chapter"), Ok(2));
        assert_eq!(
            budget.claim("chapter"),
            Err(QualityError::RepairRoundExceeded { round: 3 })
        );
    }
}
