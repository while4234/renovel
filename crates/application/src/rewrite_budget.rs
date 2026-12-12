//! Finalize a chapter's model allocation before any scene is generated.

use std::collections::BTreeMap;

use renovel_domain::{
    RewriteAllocationMode, RewriteBudgetSnapshot, RewritePlan, RewriteWindowBudget,
};
use sha2::{Digest, Sha256};

pub const REWRITE_BUDGET_VERSION: u8 = 3;

pub fn rewrite_allocation_mode(config_json: &str) -> Result<RewriteAllocationMode, String> {
    let config: serde_json::Value = serde_json::from_str(config_json)
        .map_err(|error| format!("invalid project configuration: {error}"))?;
    let Some(value) = config
        .get("rewriteAllocationMode")
        .or_else(|| config.get("rewrite_allocation_mode"))
    else {
        return Ok(RewriteAllocationMode::Proportional);
    };
    serde_json::from_value(value.clone())
        .map_err(|_| "字数分配模式必须为 proportional 或 model".to_owned())
}

pub fn proportional_rewrite_allocations(
    plan: &RewritePlan,
) -> Result<BTreeMap<String, usize>, String> {
    let requested = plan
        .budget
        .as_ref()
        .map_or(plan.target_delta, |budget| budget.requested_target_delta);
    if plan.windows.is_empty() {
        return Ok(BTreeMap::new());
    }
    let total_weight = plan
        .windows
        .iter()
        .try_fold(0u128, |total, window| {
            total.checked_add(window.weight as u128)
        })
        .ok_or_else(|| "proportional allocation weight overflow".to_owned())?;
    if total_weight == 0 {
        return Err("approved ranges contain no non-whitespace text".to_owned());
    }

    let minimum = usize::from(requested >= plan.windows.len());
    let distributable = requested - minimum * plan.windows.len();
    let mut allocated = 0usize;
    let mut values = Vec::with_capacity(plan.windows.len());
    let mut remainders = Vec::with_capacity(plan.windows.len());
    for (index, window) in plan.windows.iter().enumerate() {
        let numerator = (distributable as u128)
            .checked_mul(window.weight as u128)
            .ok_or_else(|| "proportional allocation total overflow".to_owned())?;
        let proportional = (numerator / total_weight) as usize;
        allocated = allocated
            .checked_add(proportional)
            .ok_or_else(|| "proportional allocation total overflow".to_owned())?;
        values.push(proportional + minimum);
        remainders.push((numerator % total_weight, index));
    }
    let remaining = distributable
        .checked_sub(allocated)
        .ok_or_else(|| "proportional allocation total overflow".to_owned())?;
    remainders.sort_by(|left, right| right.0.cmp(&left.0).then(left.1.cmp(&right.1)));
    for (_, index) in remainders.into_iter().take(remaining) {
        values[index] += 1;
    }
    if values.iter().sum::<usize>() != requested {
        return Err("proportional allocation total overflow".to_owned());
    }
    Ok(plan
        .windows
        .iter()
        .zip(values)
        .map(|(window, target)| (window.window_id.clone(), target))
        .collect())
}

pub fn max_scene_expansion_characters(config_json: &str) -> Result<usize, String> {
    let config: serde_json::Value = serde_json::from_str(config_json)
        .map_err(|error| format!("invalid project configuration: {error}"))?;
    match config.get("maxSceneExpansionCharacters") {
        None => Ok(0),
        Some(value) => value
            .as_u64()
            .filter(|value| *value <= 20_000)
            .map(|value| value as usize)
            .ok_or_else(|| "每场景最高加料字数必须为 0～20000 的整数".to_owned()),
    }
}

pub fn validate_scene_expansion_limits(minimum: usize, maximum: usize) -> Result<(), String> {
    if minimum > 20_000 || maximum > 20_000 {
        return Err("场景加料字数上下限必须为 0～20000 的整数".to_owned());
    }
    if maximum != 0 && maximum < minimum {
        return Err("每场景最高加料字数不能低于最低加料字数；0 表示不限制上限".to_owned());
    }
    Ok(())
}

pub fn min_scene_expansion_characters(config_json: &str) -> Result<usize, String> {
    let config: serde_json::Value = serde_json::from_str(config_json)
        .map_err(|error| format!("invalid project configuration: {error}"))?;
    match config.get("minSceneExpansionCharacters") {
        None => Ok(renovel_domain::default_min_scene_expansion_characters() as usize),
        Some(value) => value
            .as_u64()
            .filter(|value| *value <= 20_000)
            .map(|value| value as usize)
            .ok_or_else(|| "每场景最低加料字数必须为 0～20000 的整数".to_owned()),
    }
}

pub fn finalize_rewrite_budget(
    plan: &RewritePlan,
    allocations: &BTreeMap<String, usize>,
    minimum: usize,
    maximum: usize,
    source: &str,
    max_output_tokens: usize,
) -> Result<RewritePlan, String> {
    finalize_rewrite_budget_with_mode(
        plan,
        allocations,
        minimum,
        maximum,
        source,
        RewriteAllocationMode::Model,
        max_output_tokens,
    )
}

pub fn finalize_rewrite_budget_with_mode(
    plan: &RewritePlan,
    allocations: &BTreeMap<String, usize>,
    minimum: usize,
    maximum: usize,
    source: &str,
    allocation_mode: RewriteAllocationMode,
    max_output_tokens: usize,
) -> Result<RewritePlan, String> {
    validate_scene_expansion_limits(minimum, maximum)?;
    let requested = plan
        .budget
        .as_ref()
        .map_or(plan.target_delta, |budget| budget.requested_target_delta);
    let allocated_total = allocations
        .values()
        .try_fold(0usize, |total, value| total.checked_add(*value))
        .ok_or_else(|| "allocation total overflow".to_owned())?;
    if allocations.len() != plan.windows.len() || allocated_total != requested {
        return Err("allocation must cover all windows and sum to the chapter target".to_owned());
    }
    let mut finalized = plan.clone();
    let mut windows = Vec::with_capacity(plan.windows.len());
    let mut effective = 0usize;
    for window in &mut finalized.windows {
        let allocated = *allocations
            .get(&window.window_id)
            .ok_or_else(|| format!("missing allocation for {}", window.window_id))?;
        let target = allocated.max(minimum);
        let target = if maximum == 0 {
            target
        } else {
            target.min(maximum)
        };
        effective = effective
            .checked_add(target)
            .ok_or_else(|| "effective target overflow".to_owned())?;
        if max_output_tokens > 0 && target > max_output_tokens {
            return Err(format!(
                "场景 {} 的最终新增目标 {target} 超过模型输出容量 {max_output_tokens}",
                window.window_id
            ));
        }
        window.target_delta = target;
        window.required_output_tokens = target;
        window.input_hash = digest(
            format!(
                "{}|budget-v{REWRITE_BUDGET_VERSION}|{target}",
                window.input_hash
            )
            .as_bytes(),
        );
        windows.push(RewriteWindowBudget {
            window_id: window.window_id.clone(),
            allocated_target_delta: allocated,
            target_delta: target,
        });
    }
    let budget = RewriteBudgetSnapshot {
        version: REWRITE_BUDGET_VERSION,
        requested_target_delta: requested,
        min_scene_expansion_characters: minimum,
        max_scene_expansion_characters: maximum,
        allocation_mode,
        effective_target_delta: effective,
        source: source.to_owned(),
        windows,
    };
    let serialized = serde_json::to_string(&budget).map_err(|error| error.to_string())?;
    finalized.input_hash = digest(format!("{}|{serialized}", plan.input_hash).as_bytes());
    finalized.plan_id = format!("{}:budget:{}", plan.plan_id, finalized.input_hash);
    finalized.target_delta = effective;
    finalized.total_target_delta = effective;
    finalized.budget = Some(budget);
    Ok(finalized)
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use renovel_domain::RewriteWindow;

    fn plan(values: &[usize]) -> (RewritePlan, BTreeMap<String, usize>) {
        let allocations = values
            .iter()
            .enumerate()
            .map(|(i, value)| (i.to_string(), *value))
            .collect();
        let windows = values
            .iter()
            .enumerate()
            .map(|(i, value)| RewriteWindow {
                window_id: i.to_string(),
                chapter_id: "chapter".to_owned(),
                start_byte: i,
                end_byte: i + 1,
                category_ids: vec![],
                category_rules: vec![],
                original_text: "文".to_owned(),
                preceding_context: String::new(),
                following_context: String::new(),
                approved_evidence: String::new(),
                fixed_facts: BTreeMap::new(),
                target_delta: *value,
                weight: 1,
                estimated_input_tokens: 1,
                required_output_tokens: *value,
                expected_original_hash: "source".to_owned(),
                input_hash: "input".to_owned(),
            })
            .collect();
        (
            RewritePlan {
                plan_id: "plan".to_owned(),
                source_revision: 1,
                split_revision: 1,
                source_hash: "source".to_owned(),
                target_delta: values.iter().sum(),
                total_target_delta: values.iter().sum(),
                input_hash: "input".to_owned(),
                skipped: false,
                skip_reason: None,
                fixed_facts: BTreeMap::new(),
                windows,
                budget: None,
            },
            allocations,
        )
    }

    #[test]
    fn floor_preserves_larger_allocations_and_can_exceed_the_chapter_target() {
        let (plan, allocations) = plan(&[250, 200, 150, 100, 80, 70, 50, 40, 30, 30]);
        let finalized =
            finalize_rewrite_budget(&plan, &allocations, 150, 0, "model", 12000).unwrap();
        assert_eq!(finalized.total_target_delta, 1650);
        assert_eq!(finalized.windows[0].target_delta, 250);
        assert_eq!(finalized.windows[1].target_delta, 200);
        assert_eq!(
            finalized.budget.as_ref().unwrap().requested_target_delta,
            1000
        );
        assert_ne!(finalized.input_hash, plan.input_hash);
        assert_eq!(
            finalized.windows[0].expected_original_hash,
            plan.windows[0].expected_original_hash
        );
    }

    #[test]
    fn zero_and_boundary_allocations_and_disabled_floor() {
        let (plan, allocations) = plan(&[0, 149, 150, 151]);
        let finalized =
            finalize_rewrite_budget(&plan, &allocations, 150, 0, "model", 12000).unwrap();
        assert_eq!(
            finalized
                .windows
                .iter()
                .map(|w| w.target_delta)
                .collect::<Vec<_>>(),
            vec![150, 150, 150, 151]
        );
        let disabled = finalize_rewrite_budget(&plan, &allocations, 0, 0, "model", 12000).unwrap();
        assert_eq!(disabled.windows[0].target_delta, 0);
        assert_eq!(disabled.total_target_delta, plan.target_delta);
    }

    #[test]
    fn defaults_validation_and_capacity_are_explicit() {
        assert_eq!(min_scene_expansion_characters("{}").unwrap(), 150);
        assert_eq!(
            rewrite_allocation_mode("{}").unwrap(),
            RewriteAllocationMode::Proportional
        );
        assert_eq!(
            rewrite_allocation_mode(r#"{"rewriteAllocationMode":"model"}"#).unwrap(),
            RewriteAllocationMode::Model
        );
        assert!(rewrite_allocation_mode(r#"{"rewriteAllocationMode":"random"}"#).is_err());
        assert_eq!(
            min_scene_expansion_characters(r#"{"minSceneExpansionCharacters":0}"#).unwrap(),
            0
        );
        for value in ["-1", "150.5", "20001", "null", "\"150\""] {
            assert!(
                min_scene_expansion_characters(&format!(
                    "{{\"minSceneExpansionCharacters\":{value}}}"
                ))
                .is_err()
            );
        }
        let (plan, mut allocations) = plan(&[100; 10]);
        assert_eq!(
            finalize_rewrite_budget(&plan, &allocations, 150, 0, "model", 12000)
                .unwrap()
                .total_target_delta,
            1500
        );
        assert!(finalize_rewrite_budget(&plan, &allocations, 150, 0, "model", 100).is_err());
        allocations.insert("0".to_owned(), 101);
        assert!(finalize_rewrite_budget(&plan, &allocations, 150, 0, "model", 12000).is_err());
    }
    #[test]
    fn ceiling_caps_single_scene_and_keeps_quality_for_small_final_budgets() {
        let (plan, allocations) = plan(&[1500]);
        let capped =
            finalize_rewrite_budget(&plan, &allocations, 150, 700, "single_scene", 700).unwrap();
        assert_eq!(capped.windows[0].target_delta, 700);
        assert_eq!(capped.total_target_delta, 700);
        assert_eq!(capped.budget.unwrap().max_scene_expansion_characters, 700);
        let small =
            finalize_rewrite_budget(&plan, &allocations, 0, 100, "single_scene", 700).unwrap();
        let quality = crate::rewrite_quality::evaluate_quality(
            "原文",
            &format!("原文{}", "增".repeat(90)),
            small.target_delta,
        )
        .unwrap();
        assert_eq!(
            quality.status,
            crate::rewrite_quality::QualityStatus::Passed
        );
        assert!(
            finalize_rewrite_budget(&plan, &allocations, 701, 700, "single_scene", 12000).is_err()
        );
        assert_eq!(max_scene_expansion_characters("{}").unwrap(), 0);
        for value in ["-1", "700.5", "20001", "null", "\"700\""] {
            assert!(
                max_scene_expansion_characters(&format!(
                    "{{\"maxSceneExpansionCharacters\":{value}}}"
                ))
                .is_err()
            );
        }
    }

    #[test]
    fn effective_target_above_configuration_limit_remains_measurable() {
        let (plan, allocations) = plan(&[100; 100]);
        let final_plan =
            finalize_rewrite_budget(&plan, &allocations, 250, 0, "model", 12000).unwrap();
        assert_eq!(final_plan.total_target_delta, 25000);
        let quality = crate::rewrite_quality::evaluate_quality(
            "原文",
            &format!("原文{}", "增".repeat(22500)),
            final_plan.total_target_delta,
        )
        .unwrap();
        assert_eq!(
            quality.status,
            crate::rewrite_quality::QualityStatus::Passed
        );
    }

    #[test]
    fn allocation_mode_is_recorded_and_legacy_budget_defaults_to_model() {
        let (plan, allocations) = plan(&[250, 750]);
        let proportional = finalize_rewrite_budget_with_mode(
            &plan,
            &allocations,
            500,
            0,
            "proportional",
            RewriteAllocationMode::Proportional,
            12000,
        )
        .unwrap();
        let budget = proportional.budget.unwrap();
        assert_eq!(budget.allocation_mode, RewriteAllocationMode::Proportional);
        assert_eq!(
            budget
                .windows
                .iter()
                .map(|window| window.target_delta)
                .collect::<Vec<_>>(),
            vec![500, 750]
        );
        let legacy: RewriteBudgetSnapshot = serde_json::from_value(serde_json::json!({
            "version": 2,
            "requestedTargetDelta": 1000,
            "minSceneExpansionCharacters": 150,
            "effectiveTargetDelta": 1000,
            "source": "model",
            "windows": []
        }))
        .unwrap();
        assert_eq!(legacy.allocation_mode, RewriteAllocationMode::Model);
    }

    #[test]
    fn proportional_allocation_uses_window_weights_and_stable_largest_remainders() {
        let (mut plan, _) = plan(&[1, 1, 1]);
        plan.target_delta = 10;
        for (window, weight) in plan.windows.iter_mut().zip([1, 1, 1]) {
            window.weight = weight;
        }
        let allocations = proportional_rewrite_allocations(&plan).unwrap();
        assert_eq!(
            allocations.values().copied().collect::<Vec<_>>(),
            vec![4, 3, 3]
        );

        plan.target_delta = 101;
        for (window, weight) in plan.windows.iter_mut().zip([1, 3, 2]) {
            window.weight = weight;
        }
        let allocations = proportional_rewrite_allocations(&plan).unwrap();
        assert_eq!(
            allocations.values().copied().collect::<Vec<_>>(),
            vec![17, 50, 34]
        );
    }
}
