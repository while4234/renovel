//! Count complete text requests before dispatch, including a framing reserve.
use crate::ProviderRequest;

/// Leave 15% for retry instructions and provider accounting differences.
pub fn character_merge_pack_limit(input_token_limit: usize) -> usize {
    input_token_limit / 100 * 85 + input_token_limit % 100 * 85 / 100
}

/// This OAuth route adds a Codex instruction envelope outside our messages.
/// Installed-provider receipts measured 4,185–4,237 extra tokens; reserve 5,000
/// in addition to the packing margin, and verify reported usage at runtime.
pub fn provider_context_reserve(model: &str) -> usize {
    if model
        .to_ascii_lowercase()
        .starts_with("openai-codex-oauth:")
    {
        5_000
    } else {
        0
    }
}

/// Provider prefixes are routing metadata; the final component names the model.
pub fn counter_name(model: &str) -> &'static str {
    let model = model
        .rsplit(':')
        .next()
        .unwrap_or(model)
        .to_ascii_lowercase();
    if [
        "gpt-5", "gpt-4o", "gpt-4.1", "gpt-4.5", "o1", "o3", "o4", "codex",
    ]
    .iter()
    .any(|p| model.starts_with(p))
    {
        "o200k_base"
    } else if model.starts_with("gpt-4") || model.starts_with("gpt-3.5") {
        "cl100k_base"
    } else {
        "utf8_byte_upper_bound"
    }
}

pub fn count_text(model: &str, text: &str) -> usize {
    match counter_name(model) {
        "o200k_base" => tiktoken_rs::o200k_base_singleton()
            .encode_ordinary(text)
            .len(),
        "cl100k_base" => tiktoken_rs::cl100k_base_singleton()
            .encode_ordinary(text)
            .len(),
        // Conservative byte budget for providers without a published tokenizer.
        _ => text.len(),
    }
}

/// Counting the serialized request also budgets JSON keys, roles and schemas.
/// The additional reserve covers transport-specific chat framing, not output.
pub fn count_request(request: &ProviderRequest) -> usize {
    count_text(
        &request.model,
        &serde_json::to_string(request).expect("serializable provider request"),
    ) + 256
        + provider_context_reserve(&request.model)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Message, MessageRole, PromptCacheRequest};

    #[test]
    fn packing_margin_rounds_down_without_overflow() {
        for (limit, expected) in [
            (1, 0),
            (99, 84),
            (10_000, 8_500),
            (50_000, 42_500),
            (100_000, 85_000),
        ] {
            assert_eq!(character_merge_pack_limit(limit), expected);
        }
        assert_eq!(
            character_merge_pack_limit(usize::MAX) as u128,
            usize::MAX as u128 * 85 / 100
        );
    }

    #[test]
    fn routed_model_counts_cjk_and_literal_special_tokens_without_panicking() {
        let model = "openai-codex-oauth:gpt-5.6-sol";
        assert_eq!(counter_name(model), "o200k_base");
        assert!(count_text(model, "罕见姓名𠮷与<|endoftext|>") > 0);
        assert_eq!(count_text("unknown", "中文"), 6);
        assert_eq!(provider_context_reserve(model), 5_000);
        assert_eq!(provider_context_reserve("gpt-5"), 0);
    }

    #[test]
    fn full_request_includes_system_schema_and_framing() {
        let mut request = ProviderRequest {
            model: "gpt-5".into(),
            system: None,
            messages: vec![Message {
                role: MessageRole::User,
                content: "角色".into(),
            }],
            max_tokens: Some(2048),
            temperature: None,
            reasoning_effort: None,
            response_format: None,
            prompt_cache: None,
        };
        let baseline = count_request(&request);
        request.system = Some("判断同一人物。".repeat(100));
        assert!(count_request(&request) > baseline + 100);
        assert!(baseline > count_text(&request.model, "角色"));
    }

    #[test]
    fn cache_metadata_is_not_counted_as_prompt_tokens() {
        let request = ProviderRequest {
            model: "gpt-5".into(),
            system: None,
            messages: vec![Message {
                role: MessageRole::User,
                content: "固定任务".into(),
            }],
            max_tokens: Some(2048),
            temperature: None,
            reasoning_effort: None,
            response_format: None,
            prompt_cache: None,
        };
        let baseline = count_request(&request);
        let mut with_cache = request.clone();
        with_cache.prompt_cache = Some(PromptCacheRequest::new(
            "renovel-pc-v2-a-safe-opaque-key".to_owned(),
        ));
        assert_eq!(count_request(&with_cache), baseline);
    }
}
