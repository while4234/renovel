//! Versioned model capability profiles and conservative parameter validation.
//!
//! A profile is evidence-backed metadata, not a claim that a provider endpoint
//! is reachable.  Connection-test records are kept separately from drafts and
//! from the bundled registry so a registry update cannot change an in-flight
//! run or turn an untested model into a verified one.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

pub mod images;

pub const REGISTRY_VERSION: &str = "capabilities.v1";
pub const REGISTRY_REVISION: u64 = 4;
pub const DEFAULT_TIMEOUT_SECONDS: u64 = 300;
pub const MIN_TIMEOUT_SECONDS: u64 = 10;
pub const MAX_TIMEOUT_SECONDS: u64 = 1_800;
pub const MAX_REQUEST_TOKENS: u32 = 1_000_000;
const CHECKED_AT: &str = "2026-11-08";

/// The protocol dialect is part of a profile lookup.  A model name alone is
/// not enough to decide which wire fields may be sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dialect {
    OpenAiChatCompletions,
    OpenAiResponses,
    AnthropicMessages,
    GeminiGateway,
}

/// Explicit reasoning choices. `Default` is an omitted parameter and is not
/// the same thing as the explicit `None` value supported by some profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningSelection {
    #[default]
    Default,
    None,
    Minimal,
    Low,
    Medium,
    High,
    Xhigh,
    Max,
    Ultra,
}

impl ReasoningSelection {
    pub const fn is_default(self) -> bool {
        matches!(self, Self::Default)
    }

    pub const fn is_none(self) -> bool {
        matches!(self, Self::None)
    }
}

fn is_default_reasoning(value: &ReasoningSelection) -> bool {
    value.is_default()
}

/// Thinking is represented separately from effort.  In particular, Claude's
/// adaptive thinking and effort are not interchangeable wire fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThinkingMode {
    LockedDefault,
    Optional,
    AlwaysOn,
    Adaptive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceLevel {
    Documented,
    ProviderReported,
    RequestAccepted,
    ManuallyDeclared,
    Unknown,
}

/// Sampling controls have an explicit state so the UI cannot show a control
/// which the backend later ignores.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum TemperaturePolicy {
    Editable { min: f32, max: f32 },
    Fixed { value: f32 },
    Unsupported,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StructuredOutputSupport {
    Supported,
    Unsupported,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilitySource {
    pub id: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CapabilityProfile {
    pub profile_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_scope: Option<String>,
    pub exact_model_ids: Vec<String>,
    pub aliases: Vec<String>,
    /// Case-insensitive model fragments used for safe family matching.
    ///
    /// Exact IDs remain the preferred evidence-backed match.  Keywords are
    /// intentionally opt-in per profile so an unknown model never inherits a
    /// nearby model's parameters by accident.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub model_keywords: Vec<String>,
    /// Model fragments that must prevent a keyword profile from matching.
    /// This keeps broad family aliases safe when a provider exposes sibling
    /// models (for example MiMo speech models) under the same prefix.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_model_keywords: Vec<String>,
    pub display_name: String,
    pub dialects: Vec<Dialect>,
    /// `Default` means the provider's own default is used and the field is
    /// omitted.  It is deliberately distinct from an explicit `None` option.
    pub default_reasoning: ReasoningSelection,
    pub reasoning_options: Vec<ReasoningSelection>,
    pub thinking_mode: ThinkingMode,
    pub temperature: TemperaturePolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u32>,
    pub structured_output: StructuredOutputSupport,
    pub temperature_incompatible_with_reasoning: bool,
    pub source_urls: Vec<CapabilitySource>,
    pub checked_at: String,
    pub evidence: EvidenceLevel,
}

impl CapabilityProfile {
    fn supports_reasoning(&self, selection: ReasoningSelection) -> bool {
        selection.is_default() || self.reasoning_options.contains(&selection)
    }

    fn matches(
        &self,
        provider_scope: Option<&str>,
        model_id: &str,
        dialect: Option<Dialect>,
    ) -> bool {
        let scope_matches = match self.provider_scope.as_deref() {
            Some(expected) => provider_scope
                .map(|actual| provider_scope_matches(actual, expected))
                .unwrap_or(false),
            None => true,
        };
        let stable_model = !has_unstable_model_suffix(model_id);
        let exact_match = stable_model
            && (self.exact_model_ids.iter().any(|candidate| {
                candidate.eq_ignore_ascii_case(model_id)
                    || model_contains_keyword(model_id, candidate)
            }) || self
                .aliases
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(model_id)));
        let keyword_match = !exact_match
            && !has_unstable_model_suffix(model_id)
            && self
                .model_keywords
                .iter()
                .any(|keyword| model_contains_keyword(model_id, keyword));
        let excluded_match = self
            .excluded_model_keywords
            .iter()
            .any(|keyword| model_contains_keyword(model_id, keyword));
        let model_matches = !excluded_match && (exact_match || keyword_match);
        let dialect_matches = dialect.is_none_or(|value| self.dialects.contains(&value));
        scope_matches && model_matches && dialect_matches
    }
}

fn provider_scope_matches(actual: &str, expected: &str) -> bool {
    let actual = actual.trim().to_ascii_lowercase();
    let expected = expected.trim().to_ascii_lowercase();
    actual == expected
        || actual
            .strip_prefix(&format!("{expected}-"))
            .is_some_and(|suffix| !suffix.is_empty())
        || actual
            .strip_prefix(&format!("{expected}:"))
            .is_some_and(|suffix| !suffix.is_empty())
}

fn has_unstable_model_suffix(model_id: &str) -> bool {
    let normalized = model_id.trim().to_ascii_lowercase();
    ["-preview", ":preview", "-beta", ":beta", "-experimental"]
        .iter()
        .any(|suffix| normalized.ends_with(suffix))
}

fn model_contains_keyword(model_id: &str, keyword: &str) -> bool {
    let model = model_id.trim().to_ascii_lowercase();
    let keyword = keyword.trim().to_ascii_lowercase();
    if keyword.is_empty() {
        return false;
    }
    let Some(start) = model.find(&keyword) else {
        return false;
    };
    let end = start + keyword.len();
    let boundary = |character: Option<char>| {
        character
            .map(|value| !value.is_ascii_alphanumeric())
            .unwrap_or(true)
    };
    boundary(model[..start].chars().next_back()) && boundary(model[end..].chars().next())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityRef {
    pub registry_version: String,
    pub registry_revision: u64,
    pub profile_id: String,
    pub provider_scope: Option<String>,
    pub model_id: String,
    pub evidence: EvidenceLevel,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParameterDraft {
    #[serde(default, skip_serializing_if = "is_default_reasoning")]
    pub reasoning: ReasoningSelection,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_seconds: Option<u64>,
}

impl Default for ParameterDraft {
    fn default() -> Self {
        Self {
            reasoning: ReasoningSelection::Default,
            temperature: None,
            max_tokens: None,
            timeout_seconds: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EffectiveReasoning {
    OmittedDefault,
    ExplicitNone,
    Level(ReasoningSelection),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectiveParameters {
    pub reasoning: EffectiveReasoning,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    pub timeout_seconds: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OmittedParameter {
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParameterAudit {
    pub requested: ParameterDraft,
    pub effective: EffectiveParameters,
    pub omitted: Vec<OmittedParameter>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidatedParameters {
    pub capability: CapabilityRef,
    pub audit: ParameterAudit,
}

#[derive(Debug, Error, Clone, PartialEq)]
pub enum CapabilityError {
    #[error("model is not in the verified registry; explicit capabilities are unavailable")]
    UnknownModel,
    #[error("model profile does not support dialect {0:?}")]
    UnsupportedDialect(Dialect),
    #[error("reasoning selection {selection:?} is not supported by profile {profile_id}")]
    UnsupportedReasoning {
        selection: ReasoningSelection,
        profile_id: String,
    },
    #[error("temperature is not supported by this model profile")]
    TemperatureUnsupported,
    #[error("temperature is not verified for this model profile")]
    TemperatureUnknown,
    #[error("temperature {value} is outside the profile range {min}..={max}")]
    TemperatureOutOfRange { value: f32, min: f32, max: f32 },
    #[error("temperature is fixed at {expected}; received {actual}")]
    TemperatureFixed { expected: f32, actual: f32 },
    #[error("temperature cannot be combined with explicit reasoning for this profile")]
    TemperatureReasoningConflict,
    #[error("max tokens must be greater than zero")]
    MaxTokensZero,
    #[error("max tokens {value} exceed the profile limit {limit}")]
    MaxTokensExceeded { value: u32, limit: u32 },
    #[error("timeout must be between {min} and {max} seconds")]
    TimeoutOutOfRange { min: u64, max: u64, value: u64 },
    #[error("connection test failed: {0}")]
    ConnectionFailed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum ResolvedCapability {
    Known {
        profile: CapabilityProfile,
        model_id: String,
    },
    Unknown {
        profile: CapabilityProfile,
        reference: CapabilityRef,
    },
}

impl ResolvedCapability {
    pub fn profile(&self) -> &CapabilityProfile {
        match self {
            Self::Known { profile, .. } | Self::Unknown { profile, .. } => profile,
        }
    }

    pub fn reference(&self) -> CapabilityRef {
        match self {
            Self::Known { profile, model_id } => CapabilityRef {
                registry_version: REGISTRY_VERSION.to_owned(),
                registry_revision: REGISTRY_REVISION,
                profile_id: profile.profile_id.clone(),
                provider_scope: profile.provider_scope.clone(),
                model_id: model_id.clone(),
                evidence: profile.evidence,
            },
            Self::Unknown { reference, .. } => reference.clone(),
        }
    }

    pub fn is_verified_profile(&self) -> bool {
        matches!(self, Self::Known { .. })
    }

    pub fn validate(&self, draft: ParameterDraft) -> Result<ValidatedParameters, CapabilityError> {
        let profile = self.profile();
        if !self.is_verified_profile() {
            // Unknown models may be saved as drafts, but only the conservative
            // provider default can be sent until a connection test is recorded.
            if draft.reasoning != ReasoningSelection::Default
                || draft.temperature.is_some()
                || draft.max_tokens.is_some()
            {
                return Err(CapabilityError::UnknownModel);
            }
        }

        if !profile.supports_reasoning(draft.reasoning) {
            return Err(CapabilityError::UnsupportedReasoning {
                selection: draft.reasoning,
                profile_id: profile.profile_id.clone(),
            });
        }

        let timeout_seconds = draft.timeout_seconds.unwrap_or(DEFAULT_TIMEOUT_SECONDS);
        if !(MIN_TIMEOUT_SECONDS..=MAX_TIMEOUT_SECONDS).contains(&timeout_seconds) {
            return Err(CapabilityError::TimeoutOutOfRange {
                min: MIN_TIMEOUT_SECONDS,
                max: MAX_TIMEOUT_SECONDS,
                value: timeout_seconds,
            });
        }

        if let Some(value) = draft.max_tokens {
            if value == 0 {
                return Err(CapabilityError::MaxTokensZero);
            }
            let limit = profile.max_output_tokens.unwrap_or(MAX_REQUEST_TOKENS);
            if value > limit {
                return Err(CapabilityError::MaxTokensExceeded { value, limit });
            }
        }

        let mut omitted = Vec::new();
        if draft.timeout_seconds.is_none() {
            omitted.push(OmittedParameter {
                name: "timeout_seconds".to_owned(),
                reason: "application_default".to_owned(),
            });
        }
        let effective_reasoning = match draft.reasoning {
            ReasoningSelection::Default => {
                omitted.push(OmittedParameter {
                    name: "reasoning".to_owned(),
                    reason: "provider_default".to_owned(),
                });
                EffectiveReasoning::OmittedDefault
            }
            ReasoningSelection::None => EffectiveReasoning::ExplicitNone,
            value => EffectiveReasoning::Level(value),
        };

        let effective_temperature = match (draft.temperature, profile.temperature) {
            (None, TemperaturePolicy::Fixed { value }) => {
                omitted.push(OmittedParameter {
                    name: "temperature".to_owned(),
                    reason: "fixed_provider_default".to_owned(),
                });
                Some(value)
            }
            (None, TemperaturePolicy::Unsupported) => {
                omitted.push(OmittedParameter {
                    name: "temperature".to_owned(),
                    reason: "unsupported".to_owned(),
                });
                None
            }
            (None, TemperaturePolicy::Unknown) => {
                omitted.push(OmittedParameter {
                    name: "temperature".to_owned(),
                    reason: "unverified".to_owned(),
                });
                None
            }
            (None, _) => None,
            (Some(_), TemperaturePolicy::Unsupported) => {
                return Err(CapabilityError::TemperatureUnsupported);
            }
            (Some(_), TemperaturePolicy::Unknown) => {
                return Err(CapabilityError::TemperatureUnknown);
            }
            (Some(value), TemperaturePolicy::Fixed { value: expected }) => {
                if (value - expected).abs() > f32::EPSILON {
                    return Err(CapabilityError::TemperatureFixed {
                        expected,
                        actual: value,
                    });
                }
                Some(expected)
            }
            (Some(value), TemperaturePolicy::Editable { min, max }) => {
                if !(min..=max).contains(&value) {
                    return Err(CapabilityError::TemperatureOutOfRange { value, min, max });
                }
                if profile.temperature_incompatible_with_reasoning
                    && !draft.reasoning.is_default()
                    && !draft.reasoning.is_none()
                {
                    return Err(CapabilityError::TemperatureReasoningConflict);
                }
                Some(value)
            }
        };

        if draft.max_tokens.is_none() {
            omitted.push(OmittedParameter {
                name: "max_tokens".to_owned(),
                reason: "provider_default".to_owned(),
            });
        }
        let effective = EffectiveParameters {
            reasoning: effective_reasoning,
            temperature: effective_temperature,
            max_tokens: draft.max_tokens,
            timeout_seconds,
        };
        Ok(ValidatedParameters {
            capability: self.reference(),
            audit: ParameterAudit {
                requested: draft,
                effective,
                omitted,
            },
        })
    }
}

#[derive(Debug, Clone)]
pub struct CapabilityRegistry {
    profiles: Vec<CapabilityProfile>,
}

impl Default for CapabilityRegistry {
    fn default() -> Self {
        Self::bundled()
    }
}

impl CapabilityRegistry {
    pub fn bundled() -> Self {
        let source = |id: &str, url: &str| CapabilitySource {
            id: id.to_owned(),
            url: url.to_owned(),
        };
        let openai_models =
            |profile_id: &str,
             display_name: &str,
             ids: &[&str],
             aliases: &[&str],
             reasoning: &[ReasoningSelection],
             default_reasoning: ReasoningSelection,
             temperature: TemperaturePolicy,
             source_ids: &[(&str, &str)]| CapabilityProfile {
                profile_id: profile_id.to_owned(),
                provider_scope: Some("openai".to_owned()),
                exact_model_ids: ids.iter().map(|id| (*id).to_owned()).collect(),
                aliases: aliases.iter().map(|id| (*id).to_owned()).collect(),
                model_keywords: Vec::new(),
                excluded_model_keywords: Vec::new(),
                display_name: display_name.to_owned(),
                dialects: vec![Dialect::OpenAiChatCompletions, Dialect::OpenAiResponses],
                default_reasoning,
                reasoning_options: reasoning.to_vec(),
                thinking_mode: ThinkingMode::Optional,
                temperature,
                max_output_tokens: None,
                structured_output: StructuredOutputSupport::Supported,
                temperature_incompatible_with_reasoning: false,
                source_urls: source_ids.iter().map(|(id, url)| source(id, url)).collect(),
                checked_at: CHECKED_AT.to_owned(),
                evidence: EvidenceLevel::Documented,
            };
        let gpt56_reasoning = [
            ReasoningSelection::None,
            ReasoningSelection::Low,
            ReasoningSelection::Medium,
            ReasoningSelection::High,
            ReasoningSelection::Xhigh,
            ReasoningSelection::Max,
        ];
        let gpt6_reasoning = [
            ReasoningSelection::None,
            ReasoningSelection::Low,
            ReasoningSelection::Medium,
            ReasoningSelection::High,
            ReasoningSelection::Xhigh,
            ReasoningSelection::Max,
        ];
        let mut profiles = vec![
            openai_models(
                "openai.gpt-5.6-sol",
                "GPT-5.6 Sol",
                &["gpt-5.6-sol"],
                &["gpt-5.6"],
                &gpt56_reasoning,
                ReasoningSelection::Medium,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
                &[(
                    "S06",
                    "https://developers.openai.com/api/docs/models/gpt-5.6-sol",
                )],
            ),
            openai_models(
                "openai.gpt-5.6-terra",
                "GPT-5.6 Terra",
                &["gpt-5.6-terra"],
                &[],
                &gpt56_reasoning,
                ReasoningSelection::Medium,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
                &[(
                    "S07",
                    "https://developers.openai.com/api/docs/models/gpt-5.6-terra.md",
                )],
            ),
            openai_models(
                "openai.gpt-5.6-luna",
                "GPT-5.6 Luna",
                &["gpt-5.6-luna"],
                &[],
                &gpt56_reasoning,
                ReasoningSelection::Medium,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
                &[(
                    "S08",
                    "https://developers.openai.com/api/docs/models/gpt-5.6-luna",
                )],
            ),
            openai_models(
                "openai.gpt-6-astra",
                "GPT-6 Astra",
                &["gpt-6-astra"],
                &[],
                &[
                    ReasoningSelection::Low,
                    ReasoningSelection::Medium,
                    ReasoningSelection::High,
                    ReasoningSelection::Xhigh,
                    ReasoningSelection::Max,
                ],
                ReasoningSelection::Medium,
                TemperaturePolicy::Unsupported,
                &[
                    (
                        "S09",
                        "https://developers.openai.com/api/docs/models/gpt-6-astra",
                    ),
                    (
                        "S10",
                        "https://developers.openai.com/api/docs/guides/latest-model",
                    ),
                ],
            ),
            openai_models(
                "openai.gpt-6-sol",
                "GPT-6 Sol",
                &["gpt-6-sol"],
                &[],
                &gpt6_reasoning,
                ReasoningSelection::Medium,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
                &[(
                    "S10",
                    "https://developers.openai.com/api/docs/guides/latest-model",
                )],
            ),
            openai_models(
                "openai.gpt-6-luna",
                "GPT-6 Luna",
                &["gpt-6-luna"],
                &[],
                &gpt6_reasoning,
                ReasoningSelection::Medium,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
                &[(
                    "S10",
                    "https://developers.openai.com/api/docs/guides/latest-model",
                )],
            ),
        ];
        // GPT-6 Sol/Luna omit sampling controls whenever explicit reasoning is
        // selected; reject the combination rather than silently dropping it.
        for profile in profiles.iter_mut().filter(|profile| {
            matches!(
                profile.profile_id.as_str(),
                "openai.gpt-6-sol" | "openai.gpt-6-luna"
            )
        }) {
            profile.temperature_incompatible_with_reasoning = true;
        }

        let mimo_reasoning = [
            ReasoningSelection::None,
            ReasoningSelection::Minimal,
            ReasoningSelection::Low,
            ReasoningSelection::Medium,
            ReasoningSelection::High,
            ReasoningSelection::Xhigh,
            ReasoningSelection::Max,
            ReasoningSelection::Ultra,
        ];
        let mimo_sources = vec![
            source("S24", "https://mimo.mi.com/docs/en-US/api/chat/responses"),
            source("S25", "https://mimo.mi.com/docs/en-US/quick-start/model"),
            source("S26", "https://mimo.mi.com/docs/en-US/updates/deprecate"),
        ];
        profiles.push(CapabilityProfile {
            profile_id: "mimo.v2.6-reasoning".to_owned(),
            provider_scope: Some("mimo".to_owned()),
            exact_model_ids: vec![
                "mimo-v2.6-flash".to_owned(),
                "mimo-v2.6-pro".to_owned(),
                "mimo-v2.6-pro-ultraspeed".to_owned(),
                "mimo-v2.6".to_owned(),
            ],
            aliases: vec!["mimo-v2-6".to_owned(), "mimo-v2,6".to_owned()],
            model_keywords: Vec::new(),
            excluded_model_keywords: Vec::new(),
            display_name: "MiMo V2.6 思考模型".to_owned(),
            dialects: vec![
                Dialect::OpenAiChatCompletions,
                Dialect::OpenAiResponses,
                Dialect::AnthropicMessages,
            ],
            default_reasoning: ReasoningSelection::Default,
            reasoning_options: mimo_reasoning.to_vec(),
            thinking_mode: ThinkingMode::Optional,
            temperature: TemperaturePolicy::Editable { min: 0.0, max: 1.5 },
            max_output_tokens: Some(131_072),
            structured_output: StructuredOutputSupport::Supported,
            temperature_incompatible_with_reasoning: true,
            source_urls: mimo_sources.clone(),
            checked_at: CHECKED_AT.to_owned(),
            evidence: EvidenceLevel::Documented,
        });
        // Gateways commonly rename or shorten MiMo model IDs.  Keep a broad
        // family profile for those IDs, including the still-served V2.5
        // compatibility routes, while excluding the V2.5 speech siblings.
        profiles.push(CapabilityProfile {
            profile_id: "family.mimo-v2-reasoning".to_owned(),
            provider_scope: None,
            exact_model_ids: Vec::new(),
            aliases: Vec::new(),
            model_keywords: vec![
                "mimo-v2.6".to_owned(),
                "mimo-v2-6".to_owned(),
                "mimo-v2,6".to_owned(),
                "mimo-v2.5".to_owned(),
                "mimo-v2-5".to_owned(),
                "mimo-v2,5".to_owned(),
            ],
            excluded_model_keywords: vec![
                "mimo-v2.5-asr".to_owned(),
                "mimo-v2.5-tts".to_owned(),
                "mimo-v2-5-asr".to_owned(),
                "mimo-v2-5-tts".to_owned(),
                "mimo-v2,5-asr".to_owned(),
                "mimo-v2,5-tts".to_owned(),
            ],
            display_name: "MiMo V2 系列思考模型（兼容中转）".to_owned(),
            dialects: vec![
                Dialect::OpenAiChatCompletions,
                Dialect::OpenAiResponses,
                Dialect::AnthropicMessages,
            ],
            default_reasoning: ReasoningSelection::Default,
            reasoning_options: mimo_reasoning.to_vec(),
            thinking_mode: ThinkingMode::Optional,
            temperature: TemperaturePolicy::Editable { min: 0.0, max: 1.5 },
            max_output_tokens: Some(131_072),
            structured_output: StructuredOutputSupport::Supported,
            temperature_incompatible_with_reasoning: true,
            source_urls: mimo_sources,
            checked_at: CHECKED_AT.to_owned(),
            evidence: EvidenceLevel::ManuallyDeclared,
        });

        let anthropic_source = vec![
            source(
                "S11",
                "https://platform.claude.com/docs/en/build-with-claude/effort",
            ),
            source(
                "S12",
                "https://platform.claude.com/docs/en/claude_api_primer",
            ),
        ];
        let opus = |id: &str, display: &str, options: &[ReasoningSelection]| CapabilityProfile {
            profile_id: format!("anthropic.{id}"),
            provider_scope: Some("anthropic".to_owned()),
            exact_model_ids: vec![id.to_owned()],
            aliases: Vec::new(),
            model_keywords: Vec::new(),
            excluded_model_keywords: Vec::new(),
            display_name: display.to_owned(),
            dialects: vec![Dialect::AnthropicMessages],
            default_reasoning: ReasoningSelection::Medium,
            reasoning_options: options.to_vec(),
            thinking_mode: ThinkingMode::Adaptive,
            temperature: TemperaturePolicy::Editable { min: 0.0, max: 1.0 },
            max_output_tokens: None,
            structured_output: StructuredOutputSupport::Supported,
            temperature_incompatible_with_reasoning: true,
            source_urls: anthropic_source.clone(),
            checked_at: CHECKED_AT.to_owned(),
            evidence: EvidenceLevel::Documented,
        };
        profiles.extend([
            opus(
                "claude-opus-4-6",
                "Claude Opus 4.6",
                &[
                    ReasoningSelection::Low,
                    ReasoningSelection::Medium,
                    ReasoningSelection::High,
                    ReasoningSelection::Max,
                ],
            ),
            opus(
                "claude-opus-4-7",
                "Claude Opus 4.7",
                &[
                    ReasoningSelection::Low,
                    ReasoningSelection::Medium,
                    ReasoningSelection::High,
                    ReasoningSelection::Xhigh,
                    ReasoningSelection::Max,
                ],
            ),
            opus(
                "claude-opus-4-8",
                "Claude Opus 4.8",
                &[
                    ReasoningSelection::Low,
                    ReasoningSelection::Medium,
                    ReasoningSelection::High,
                    ReasoningSelection::Xhigh,
                    ReasoningSelection::Max,
                ],
            ),
            opus(
                "claude-opus-5",
                "Claude Opus 5",
                &[
                    ReasoningSelection::Low,
                    ReasoningSelection::Medium,
                    ReasoningSelection::High,
                    ReasoningSelection::Xhigh,
                    ReasoningSelection::Max,
                ],
            ),
            opus(
                "claude-opus-5-5",
                "Claude Opus 5.5",
                &[
                    ReasoningSelection::Low,
                    ReasoningSelection::Medium,
                    ReasoningSelection::High,
                    ReasoningSelection::Xhigh,
                    ReasoningSelection::Max,
                ],
            ),
        ]);
        profiles.push(CapabilityProfile {
            profile_id: "kimi.k3".to_owned(),
            provider_scope: Some("kimi".to_owned()),
            exact_model_ids: vec!["kimi-k3".to_owned()],
            aliases: Vec::new(),
            model_keywords: Vec::new(),
            excluded_model_keywords: Vec::new(),
            display_name: "Kimi K3".to_owned(),
            dialects: vec![Dialect::OpenAiChatCompletions],
            default_reasoning: ReasoningSelection::Max,
            reasoning_options: vec![
                ReasoningSelection::Low,
                ReasoningSelection::High,
                ReasoningSelection::Max,
            ],
            thinking_mode: ThinkingMode::AlwaysOn,
            temperature: TemperaturePolicy::Fixed { value: 1.0 },
            max_output_tokens: None,
            structured_output: StructuredOutputSupport::Unknown,
            temperature_incompatible_with_reasoning: false,
            source_urls: vec![
                source(
                    "S13",
                    "https://platform.kimi.com/docs/guide/kimi-k3-quickstart",
                ),
                source("S14", "https://platform.kimi.com/docs/api/models-overview"),
            ],
            checked_at: CHECKED_AT.to_owned(),
            evidence: EvidenceLevel::Documented,
        });
        profiles.push(CapabilityProfile {
            profile_id: "deepseek.flash".to_owned(),
            provider_scope: Some("deepseek".to_owned()),
            exact_model_ids: vec!["deepseek-flash".to_owned()],
            aliases: Vec::new(),
            model_keywords: Vec::new(),
            excluded_model_keywords: Vec::new(),
            display_name: "DeepSeek V4.1 Flash".to_owned(),
            dialects: vec![Dialect::OpenAiChatCompletions],
            default_reasoning: ReasoningSelection::High,
            reasoning_options: vec![
                ReasoningSelection::None,
                ReasoningSelection::Low,
                ReasoningSelection::High,
                ReasoningSelection::Max,
            ],
            thinking_mode: ThinkingMode::Optional,
            temperature: TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
            max_output_tokens: None,
            structured_output: StructuredOutputSupport::Supported,
            temperature_incompatible_with_reasoning: true,
            source_urls: vec![
                source("S21", "https://api-docs.deepseek.com/"),
                source("S22", "https://api-docs.deepseek.com/guides/thinking_mode/"),
            ],
            checked_at: CHECKED_AT.to_owned(),
            evidence: EvidenceLevel::Documented,
        });
        profiles.push(CapabilityProfile {
            profile_id: "deepseek.pro".to_owned(),
            provider_scope: Some("deepseek".to_owned()),
            exact_model_ids: vec!["deepseek-v4-pro".to_owned()],
            aliases: Vec::new(),
            model_keywords: Vec::new(),
            excluded_model_keywords: Vec::new(),
            display_name: "DeepSeek Pro".to_owned(),
            dialects: vec![Dialect::OpenAiChatCompletions],
            default_reasoning: ReasoningSelection::Default,
            reasoning_options: Vec::new(),
            thinking_mode: ThinkingMode::LockedDefault,
            temperature: TemperaturePolicy::Unknown,
            max_output_tokens: None,
            structured_output: StructuredOutputSupport::Unknown,
            temperature_incompatible_with_reasoning: false,
            source_urls: vec![
                source("S21", "https://api-docs.deepseek.com/"),
                source("S22", "https://api-docs.deepseek.com/guides/thinking_mode/"),
            ],
            checked_at: CHECKED_AT.to_owned(),
            evidence: EvidenceLevel::Unknown,
        });
        profiles.push(CapabilityProfile {
            profile_id: "gateway.gemini-v1".to_owned(),
            provider_scope: Some("gateway:gemini".to_owned()),
            exact_model_ids: vec!["gemini".to_owned()],
            aliases: Vec::new(),
            model_keywords: Vec::new(),
            excluded_model_keywords: Vec::new(),
            display_name: "Gemini gateway (V1 locked default)".to_owned(),
            dialects: vec![Dialect::GeminiGateway],
            default_reasoning: ReasoningSelection::Default,
            reasoning_options: Vec::new(),
            thinking_mode: ThinkingMode::LockedDefault,
            temperature: TemperaturePolicy::Unknown,
            max_output_tokens: None,
            structured_output: StructuredOutputSupport::Unknown,
            temperature_incompatible_with_reasoning: false,
            source_urls: vec![source(
                "S23",
                "https://ai.google.dev/gemini-api/docs/generate-content/thinking",
            )],
            checked_at: CHECKED_AT.to_owned(),
            evidence: EvidenceLevel::Documented,
        });

        // User-configured gateways frequently expose the same model families
        // under a vendor-specific provider name (for example AI2API, LOVE or
        // GCLI).  These profiles deliberately use model keywords and no
        // provider scope so the capability follows the model identifier while
        // the exact provider-scoped profiles above remain authoritative.
        let keyword_profile =
            |profile_id: &str,
             display_name: &str,
             keywords: &[&str],
             reasoning: &[ReasoningSelection],
             default_reasoning: ReasoningSelection,
             thinking_mode: ThinkingMode,
             temperature: TemperaturePolicy| CapabilityProfile {
                profile_id: profile_id.to_owned(),
                provider_scope: None,
                exact_model_ids: Vec::new(),
                aliases: Vec::new(),
                model_keywords: keywords.iter().map(|value| (*value).to_owned()).collect(),
                excluded_model_keywords: Vec::new(),
                display_name: display_name.to_owned(),
                dialects: vec![
                    Dialect::OpenAiChatCompletions,
                    Dialect::OpenAiResponses,
                    Dialect::AnthropicMessages,
                ],
                default_reasoning,
                reasoning_options: reasoning.to_vec(),
                thinking_mode,
                temperature,
                max_output_tokens: None,
                structured_output: StructuredOutputSupport::Unknown,
                temperature_incompatible_with_reasoning: false,
                source_urls: Vec::new(),
                checked_at: CHECKED_AT.to_owned(),
                evidence: EvidenceLevel::ManuallyDeclared,
            };
        profiles.extend([
            keyword_profile(
                "family.gpt-reasoning",
                "GPT reasoning family",
                &["gpt-5", "gpt-6", "o1", "o3", "o4", "codex"],
                &[
                    ReasoningSelection::None,
                    ReasoningSelection::Low,
                    ReasoningSelection::Medium,
                    ReasoningSelection::High,
                    ReasoningSelection::Xhigh,
                    ReasoningSelection::Max,
                ],
                ReasoningSelection::Medium,
                ThinkingMode::Optional,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
            ),
            keyword_profile(
                "family.claude-opus-reasoning",
                "Claude Opus reasoning family",
                &["claude-opus"],
                &[
                    ReasoningSelection::Low,
                    ReasoningSelection::Medium,
                    ReasoningSelection::High,
                    ReasoningSelection::Xhigh,
                    ReasoningSelection::Max,
                ],
                ReasoningSelection::Medium,
                ThinkingMode::Adaptive,
                TemperaturePolicy::Editable { min: 0.0, max: 1.0 },
            ),
            keyword_profile(
                "family.gemini-reasoning",
                "Gemini thinking family",
                &["gemini"],
                &[
                    ReasoningSelection::None,
                    ReasoningSelection::Low,
                    ReasoningSelection::Medium,
                    ReasoningSelection::High,
                    ReasoningSelection::Max,
                ],
                ReasoningSelection::Medium,
                ThinkingMode::Optional,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
            ),
            keyword_profile(
                "family.deepseek-reasoning",
                "DeepSeek reasoning family",
                &[
                    "deepseek-v4",
                    "deepseek-flash",
                    "deepseek-reasoner",
                    "deepseek-r1",
                ],
                &[
                    ReasoningSelection::None,
                    ReasoningSelection::Low,
                    ReasoningSelection::High,
                    ReasoningSelection::Max,
                ],
                ReasoningSelection::High,
                ThinkingMode::Optional,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
            ),
            keyword_profile(
                "family.kimi-k3-reasoning",
                "Kimi K3 reasoning family",
                &["kimi-k3"],
                &[
                    ReasoningSelection::Low,
                    ReasoningSelection::High,
                    ReasoningSelection::Max,
                ],
                ReasoningSelection::Max,
                ThinkingMode::AlwaysOn,
                TemperaturePolicy::Fixed { value: 1.0 },
            ),
            keyword_profile(
                "family.glm-reasoning",
                "GLM reasoning family",
                &["glm-4.5", "glm-4.6", "glm-5", "chatglm"],
                &[
                    ReasoningSelection::None,
                    ReasoningSelection::Low,
                    ReasoningSelection::Medium,
                    ReasoningSelection::High,
                    ReasoningSelection::Max,
                ],
                ReasoningSelection::Medium,
                ThinkingMode::Optional,
                TemperaturePolicy::Editable { min: 0.0, max: 1.0 },
            ),
            keyword_profile(
                "family.qwen-reasoning",
                "Qwen reasoning family",
                &[
                    "qwen3",
                    "qwen-3",
                    "qwen-plus-thinking",
                    "qwen-turbo-thinking",
                ],
                &[
                    ReasoningSelection::None,
                    ReasoningSelection::Low,
                    ReasoningSelection::Medium,
                    ReasoningSelection::High,
                    ReasoningSelection::Max,
                ],
                ReasoningSelection::Medium,
                ThinkingMode::Optional,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
            ),
            keyword_profile(
                "family.grok-4.7-build-fast-reasoning",
                "Grok 4.7 Fast 思考模型",
                &["grok-4.7-build-fast", "grok-4.7-fast"],
                &[
                    ReasoningSelection::Low,
                    ReasoningSelection::Medium,
                    ReasoningSelection::High,
                    ReasoningSelection::Xhigh,
                ],
                ReasoningSelection::High,
                ThinkingMode::Optional,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
            ),
            keyword_profile(
                "family.grok-4.7-reasoning",
                "Grok 4.7 思考模型",
                &["grok-4.7"],
                &[
                    ReasoningSelection::Low,
                    ReasoningSelection::Medium,
                    ReasoningSelection::High,
                    ReasoningSelection::Xhigh,
                ],
                ReasoningSelection::High,
                ThinkingMode::Optional,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
            ),
            keyword_profile(
                "family.grok-4.6-reasoning",
                "Grok 4.6 思考模型",
                &["grok-4.6"],
                &[
                    ReasoningSelection::Low,
                    ReasoningSelection::Medium,
                    ReasoningSelection::High,
                    ReasoningSelection::Xhigh,
                ],
                ReasoningSelection::High,
                ThinkingMode::Optional,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
            ),
            keyword_profile(
                "family.grok-4.5-reasoning",
                "Grok 4.5 思考模型",
                &["grok-4.5"],
                &[
                    ReasoningSelection::Low,
                    ReasoningSelection::Medium,
                    ReasoningSelection::High,
                ],
                ReasoningSelection::High,
                ThinkingMode::Optional,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
            ),
            keyword_profile(
                "family.grok-4.3-reasoning",
                "Grok 4.3 思考模型",
                &["grok-4.3"],
                &[
                    ReasoningSelection::None,
                    ReasoningSelection::Low,
                    ReasoningSelection::Medium,
                    ReasoningSelection::High,
                ],
                ReasoningSelection::Low,
                ThinkingMode::Optional,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
            ),
            keyword_profile(
                "family.grok-4.20-multi-agent",
                "Grok 4.20 多智能体",
                &["grok-4.20-multi-agent"],
                &[
                    ReasoningSelection::Low,
                    ReasoningSelection::Medium,
                    ReasoningSelection::High,
                    ReasoningSelection::Xhigh,
                ],
                ReasoningSelection::High,
                ThinkingMode::Optional,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
            ),
            keyword_profile(
                "family.grok-3-mini-reasoning",
                "Grok 3 Mini 思考模型",
                &["grok-3-mini"],
                &[ReasoningSelection::Low, ReasoningSelection::High],
                ReasoningSelection::High,
                ThinkingMode::Optional,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
            ),
            keyword_profile(
                "family.grok-4.20-reasoning-fixed",
                "Grok 4.20 Reasoning（固定思考）",
                &["grok-4.20-0309-reasoning"],
                &[],
                ReasoningSelection::Default,
                ThinkingMode::AlwaysOn,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
            ),
            keyword_profile(
                "family.grok-4.20-non-reasoning",
                "Grok 4.20 Non-Reasoning",
                &["grok-4.20-0309-non-reasoning"],
                &[],
                ReasoningSelection::None,
                ThinkingMode::LockedDefault,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
            ),
            keyword_profile(
                "family.grok-build-fixed",
                "Grok Build 0.1（固定思考）",
                &["grok-build", "grok-code-fast"],
                &[],
                ReasoningSelection::Default,
                ThinkingMode::AlwaysOn,
                TemperaturePolicy::Editable { min: 0.0, max: 2.0 },
            ),
        ]);
        if let Some(profile) = profiles
            .iter_mut()
            .find(|profile| profile.profile_id == "family.gpt-reasoning")
        {
            profile.dialects = vec![Dialect::OpenAiChatCompletions, Dialect::OpenAiResponses];
        }
        if let Some(profile) = profiles
            .iter_mut()
            .find(|profile| profile.profile_id == "family.deepseek-reasoning")
        {
            profile.temperature_incompatible_with_reasoning = true;
        }
        Self { profiles }
    }

    pub fn version(&self) -> &'static str {
        REGISTRY_VERSION
    }

    pub const fn revision(&self) -> u64 {
        REGISTRY_REVISION
    }

    pub fn profiles(&self) -> &[CapabilityProfile] {
        &self.profiles
    }

    pub fn resolve(
        &self,
        provider_scope: Option<&str>,
        model_id: &str,
        dialect: Option<Dialect>,
    ) -> ResolvedCapability {
        if let Some(profile) = self
            .profiles
            .iter()
            .find(|profile| profile.matches(provider_scope, model_id, dialect))
        {
            return ResolvedCapability::Known {
                profile: profile.clone(),
                model_id: model_id.to_owned(),
            };
        }
        ResolvedCapability::Unknown {
            profile: CapabilityProfile {
                profile_id: "unknown.conservative".to_owned(),
                provider_scope: provider_scope.map(str::to_owned),
                exact_model_ids: vec![model_id.to_owned()],
                aliases: Vec::new(),
                model_keywords: Vec::new(),
                excluded_model_keywords: Vec::new(),
                display_name: "Custom model (capabilities unverified)".to_owned(),
                dialects: dialect.into_iter().collect(),
                default_reasoning: ReasoningSelection::Default,
                reasoning_options: Vec::new(),
                thinking_mode: ThinkingMode::LockedDefault,
                temperature: TemperaturePolicy::Unknown,
                max_output_tokens: None,
                structured_output: StructuredOutputSupport::Unknown,
                temperature_incompatible_with_reasoning: false,
                source_urls: Vec::new(),
                checked_at: CHECKED_AT.to_owned(),
                evidence: EvidenceLevel::Unknown,
            },
            reference: CapabilityRef {
                registry_version: REGISTRY_VERSION.to_owned(),
                registry_revision: REGISTRY_REVISION,
                profile_id: "unknown.conservative".to_owned(),
                provider_scope: provider_scope.map(str::to_owned),
                model_id: model_id.to_owned(),
                evidence: EvidenceLevel::Unknown,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelDraft {
    pub id: Uuid,
    pub provider_scope: Option<String>,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialect: Option<Dialect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_alias: Option<String>,
    pub capability: CapabilityRef,
    pub parameters: ParameterDraft,
    pub status: DraftStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum DraftStatus {
    Draft,
    Validated { capability_revision: u64 },
    Invalid { message: String },
}

impl ModelDraft {
    pub fn new(
        registry: &CapabilityRegistry,
        provider_scope: Option<&str>,
        model_id: &str,
        dialect: Option<Dialect>,
    ) -> Self {
        let resolved = registry.resolve(provider_scope, model_id, dialect);
        Self {
            id: Uuid::new_v4(),
            provider_scope: provider_scope.map(str::to_owned),
            model_id: model_id.to_owned(),
            dialect,
            display_alias: None,
            capability: resolved.reference(),
            parameters: ParameterDraft::default(),
            status: DraftStatus::Draft,
        }
    }

    pub fn validate(
        &mut self,
        registry: &CapabilityRegistry,
    ) -> Result<ValidatedParameters, CapabilityError> {
        let resolved =
            registry.resolve(self.provider_scope.as_deref(), &self.model_id, self.dialect);
        match resolved.validate(self.parameters.clone()) {
            Ok(validated) => {
                self.capability = validated.capability.clone();
                self.status = DraftStatus::Validated {
                    capability_revision: validated.capability.registry_revision,
                };
                Ok(validated)
            }
            Err(error) => {
                self.status = DraftStatus::Invalid {
                    message: error.to_string(),
                };
                Err(error)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionTestStatus {
    Passed,
    Failed { error: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnectionTestResult {
    pub id: Uuid,
    pub provider_scope: Option<String>,
    pub model_id: String,
    pub capability: CapabilityRef,
    pub requested: ParameterDraft,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective: Option<EffectiveParameters>,
    pub status: ConnectionTestStatus,
    pub tested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbeOutcome {
    pub accepted: bool,
    #[serde(default)]
    pub rejected_parameters: Vec<String>,
}

impl ProbeOutcome {
    pub const fn accepted() -> Self {
        Self {
            accepted: true,
            rejected_parameters: Vec::new(),
        }
    }

    pub fn rejected(parameters: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            accepted: false,
            rejected_parameters: parameters.into_iter().map(Into::into).collect(),
        }
    }
}

pub fn evaluate_connection_test(
    registry: &CapabilityRegistry,
    provider_scope: Option<&str>,
    model_id: &str,
    dialect: Option<Dialect>,
    requested: ParameterDraft,
    probe: ProbeOutcome,
    tested_at: impl Into<String>,
) -> ConnectionTestResult {
    let resolved = registry.resolve(provider_scope, model_id, dialect);
    let capability = resolved.reference();
    let validation = resolved.validate(requested.clone());
    let (effective, status) = match validation {
        Err(error) => (
            None,
            ConnectionTestStatus::Failed {
                error: error.to_string(),
            },
        ),
        Ok(validated) if !probe.accepted => {
            let details = if probe.rejected_parameters.is_empty() {
                "provider rejected the connection test".to_owned()
            } else {
                format!(
                    "provider rejected parameters: {}",
                    probe.rejected_parameters.join(", ")
                )
            };
            (
                Some(validated.audit.effective),
                ConnectionTestStatus::Failed { error: details },
            )
        }
        Ok(validated) => (
            Some(validated.audit.effective),
            ConnectionTestStatus::Passed,
        ),
    };
    ConnectionTestResult {
        id: Uuid::new_v4(),
        provider_scope: provider_scope.map(str::to_owned),
        model_id: model_id.to_owned(),
        capability,
        requested,
        effective,
        status,
        tested_at: tested_at.into(),
    }
}

/// Only passed connection tests enter this list. Failed tests remain available
/// to the caller as records but never become selectable as verified models.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VerifiedModelList {
    records: BTreeMap<String, ConnectionTestResult>,
}

impl VerifiedModelList {
    pub fn record(&mut self, result: ConnectionTestResult) -> bool {
        if !matches!(result.status, ConnectionTestStatus::Passed) {
            return false;
        }
        let key = format!(
            "{}:{}",
            result.provider_scope.as_deref().unwrap_or_default(),
            result.model_id
        );
        self.records.insert(key, result);
        true
    }

    pub fn records(&self) -> impl Iterator<Item = &ConnectionTestResult> {
        self.records.values()
    }

    pub fn contains(&self, provider_scope: Option<&str>, model_id: &str) -> bool {
        self.records.contains_key(&format!(
            "{}:{}",
            provider_scope.unwrap_or_default(),
            model_id
        ))
    }
}

/// Return the distinct explicit choices in stable order for UI controls.
pub fn stable_reasoning_options(profile: &CapabilityProfile) -> Vec<ReasoningSelection> {
    profile
        .reasoning_options
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn enum_golden_and_default_fields_are_stable() {
        let selections = [
            ReasoningSelection::Default,
            ReasoningSelection::None,
            ReasoningSelection::Minimal,
            ReasoningSelection::Low,
            ReasoningSelection::Medium,
            ReasoningSelection::High,
            ReasoningSelection::Xhigh,
            ReasoningSelection::Max,
            ReasoningSelection::Ultra,
        ];
        let encoded = selections
            .iter()
            .map(|value| serde_json::to_value(value).expect("selection JSON"))
            .collect::<Vec<_>>();
        assert_eq!(
            encoded,
            vec![
                json!("default"),
                json!("none"),
                json!("minimal"),
                json!("low"),
                json!("medium"),
                json!("high"),
                json!("xhigh"),
                json!("max"),
                json!("ultra"),
            ]
        );
        let value = serde_json::to_value(ParameterDraft::default()).expect("draft JSON");
        assert_eq!(value, json!({}));
    }

    #[test]
    fn bundled_profiles_use_exact_ids_and_unknown_does_not_inherit() {
        let registry = CapabilityRegistry::bundled();
        let sol = registry.resolve(
            Some("openai"),
            "gpt-5.6-sol",
            Some(Dialect::OpenAiResponses),
        );
        assert!(sol.is_verified_profile());
        assert_eq!(sol.profile().default_reasoning, ReasoningSelection::Medium);
        let prefixed_sol = registry.resolve(
            Some("openai-codex-oauth"),
            "openai-codex-oauth:gpt-5.6-sol",
            Some(Dialect::OpenAiResponses),
        );
        assert!(prefixed_sol.is_verified_profile());
        assert_eq!(prefixed_sol.profile().profile_id, "openai.gpt-5.6-sol");
        let terra = registry.resolve(
            Some("openai"),
            "gpt-5.6-terra",
            Some(Dialect::OpenAiResponses),
        );
        assert_eq!(terra.profile().profile_id, "openai.gpt-5.6-terra");
        let typo = registry.resolve(
            Some("openai"),
            "gpt-5.6-terra-preview",
            Some(Dialect::OpenAiResponses),
        );
        assert!(!typo.is_verified_profile());
        assert!(matches!(
            typo.profile().temperature,
            TemperaturePolicy::Unknown
        ));
        assert!(
            !registry
                .resolve(
                    Some("openai"),
                    "gpt-5.6-sol",
                    Some(Dialect::AnthropicMessages)
                )
                .is_verified_profile()
        );
    }

    #[test]
    fn keyword_profiles_follow_gateway_model_families_without_preview_guessing() {
        let registry = CapabilityRegistry::bundled();
        for (provider, model, dialect, profile_id) in [
            (
                "ai2api",
                "gpt-5.4",
                Dialect::OpenAiResponses,
                "family.gpt-reasoning",
            ),
            (
                "love",
                "claude-opus-4-9",
                Dialect::OpenAiChatCompletions,
                "family.claude-opus-reasoning",
            ),
            (
                "gcli",
                "gemini-3.1-pro",
                Dialect::OpenAiChatCompletions,
                "family.gemini-reasoning",
            ),
            (
                "custom",
                "deepseek-v4",
                Dialect::OpenAiChatCompletions,
                "family.deepseek-reasoning",
            ),
            (
                "custom",
                "kimi-k3",
                Dialect::OpenAiChatCompletions,
                "family.kimi-k3-reasoning",
            ),
            (
                "custom",
                "glm-4.6",
                Dialect::OpenAiChatCompletions,
                "family.glm-reasoning",
            ),
            (
                "ai2api",
                "grok-4.7",
                Dialect::OpenAiResponses,
                "family.grok-4.7-reasoning",
            ),
            (
                "ai2api",
                "grok-4.6",
                Dialect::OpenAiChatCompletions,
                "family.grok-4.6-reasoning",
            ),
            (
                "ai2api",
                "grok-4.5",
                Dialect::OpenAiChatCompletions,
                "family.grok-4.5-reasoning",
            ),
            (
                "ai2api",
                "grok-4.3",
                Dialect::OpenAiChatCompletions,
                "family.grok-4.3-reasoning",
            ),
            (
                "ai2api",
                "grok-4.20-multi-agent-0309",
                Dialect::OpenAiChatCompletions,
                "family.grok-4.20-multi-agent",
            ),
            (
                "ai2api",
                "grok-build-0.1",
                Dialect::OpenAiChatCompletions,
                "family.grok-build-fixed",
            ),
            (
                "ai2api",
                "grok-4.20-0309-reasoning",
                Dialect::OpenAiChatCompletions,
                "family.grok-4.20-reasoning-fixed",
            ),
        ] {
            let resolved = registry.resolve(Some(provider), model, Some(dialect));
            assert!(resolved.is_verified_profile(), "{provider}/{model}");
            assert_eq!(resolved.profile().profile_id, profile_id);
        }
        assert!(
            !registry
                .resolve(
                    Some("ai2api"),
                    "gpt-5.4-preview",
                    Some(Dialect::OpenAiResponses),
                )
                .is_verified_profile()
        );
        assert!(
            !registry
                .resolve(
                    Some("ai2api"),
                    "grok-4.2",
                    Some(Dialect::OpenAiChatCompletions),
                )
                .is_verified_profile()
        );
    }

    #[test]
    fn grok_reasoning_profiles_keep_model_specific_effort_ranges() {
        let registry = CapabilityRegistry::bundled();
        let profile = registry.resolve(Some("ai2api"), "grok-4.7", None);
        assert_eq!(
            profile.profile().reasoning_options,
            vec![
                ReasoningSelection::Low,
                ReasoningSelection::Medium,
                ReasoningSelection::High,
                ReasoningSelection::Xhigh,
            ]
        );
        assert_eq!(
            profile.profile().default_reasoning,
            ReasoningSelection::High
        );
        let profile = registry.resolve(Some("ai2api"), "grok-4.3", None);
        assert_eq!(
            profile.profile().reasoning_options,
            vec![
                ReasoningSelection::None,
                ReasoningSelection::Low,
                ReasoningSelection::Medium,
                ReasoningSelection::High,
            ]
        );
        let profile = registry.resolve(Some("ai2api"), "grok-4.5", None);
        assert!(
            !profile
                .profile()
                .reasoning_options
                .contains(&ReasoningSelection::Xhigh)
        );
        let profile = registry.resolve(Some("ai2api"), "grok-build-0.1", None);
        assert!(profile.profile().reasoning_options.is_empty());
        assert_eq!(profile.profile().thinking_mode, ThinkingMode::AlwaysOn);
    }

    #[test]
    fn mimo_family_matches_current_and_gateway_aliases_without_speech_models() {
        let registry = CapabilityRegistry::bundled();
        let direct = registry.resolve(Some("mimo"), "mimo-v2.6-pro", None);
        assert_eq!(direct.profile().profile_id, "mimo.v2.6-reasoning");
        assert_eq!(direct.profile().max_output_tokens, Some(131_072));

        for model in ["mimo-v2.6", "proxy/mimo-v2,6-fast", "mimo-v2.5-pro-compat"] {
            let resolved = registry.resolve(Some("custom"), model, None);
            assert_eq!(
                resolved.profile().profile_id,
                "family.mimo-v2-reasoning",
                "{model}"
            );
            assert!(
                resolved
                    .profile()
                    .reasoning_options
                    .contains(&ReasoningSelection::Minimal)
            );
            assert!(
                resolved
                    .profile()
                    .reasoning_options
                    .contains(&ReasoningSelection::Ultra)
            );
        }

        for model in ["mimo-v2.5-asr", "mimo-v2.5-tts-voiceclone"] {
            assert!(
                !registry
                    .resolve(Some("custom"), model, None)
                    .is_verified_profile()
            );
        }
    }

    #[test]
    fn mimo_thinking_rejects_sampling_controls_when_enabled() {
        let registry = CapabilityRegistry::bundled();
        let profile = registry.resolve(Some("mimo"), "mimo-v2.6-flash", None);
        assert!(matches!(
            profile.validate(ParameterDraft {
                reasoning: ReasoningSelection::Minimal,
                temperature: Some(0.4),
                ..ParameterDraft::default()
            }),
            Err(CapabilityError::TemperatureReasoningConflict)
        ));
        assert!(
            profile
                .validate(ParameterDraft {
                    reasoning: ReasoningSelection::None,
                    temperature: Some(0.4),
                    ..ParameterDraft::default()
                })
                .is_ok()
        );
    }

    #[test]
    fn default_and_explicit_none_have_different_wire_semantics() {
        let registry = CapabilityRegistry::bundled();
        let profile = registry.resolve(Some("openai"), "gpt-5.6-sol", None);
        let default = profile
            .validate(ParameterDraft::default())
            .expect("default");
        assert_eq!(
            default.audit.effective.reasoning,
            EffectiveReasoning::OmittedDefault
        );
        assert!(
            default
                .audit
                .omitted
                .iter()
                .any(|item| item.name == "reasoning" && item.reason == "provider_default")
        );
        let explicit_none = profile
            .validate(ParameterDraft {
                reasoning: ReasoningSelection::None,
                ..ParameterDraft::default()
            })
            .expect("explicit none");
        assert_eq!(
            explicit_none.audit.effective.reasoning,
            EffectiveReasoning::ExplicitNone
        );
        assert!(
            !explicit_none
                .audit
                .omitted
                .iter()
                .any(|item| item.name == "reasoning")
        );
    }

    #[test]
    fn invalid_ranges_and_sampling_conflicts_are_rejected() {
        let registry = CapabilityRegistry::bundled();
        let profile = registry.resolve(Some("openai"), "gpt-6-astra", None);
        assert!(matches!(
            profile.validate(ParameterDraft {
                temperature: Some(0.2),
                ..ParameterDraft::default()
            }),
            Err(CapabilityError::TemperatureUnsupported)
        ));
        let profile = registry.resolve(Some("openai"), "gpt-6-sol", None);
        assert!(matches!(
            profile.validate(ParameterDraft {
                reasoning: ReasoningSelection::High,
                temperature: Some(0.2),
                ..ParameterDraft::default()
            }),
            Err(CapabilityError::TemperatureReasoningConflict)
        ));
        assert!(matches!(
            profile.validate(ParameterDraft {
                max_tokens: Some(0),
                ..ParameterDraft::default()
            }),
            Err(CapabilityError::MaxTokensZero)
        ));
        assert!(matches!(
            profile.validate(ParameterDraft {
                timeout_seconds: Some(1),
                ..ParameterDraft::default()
            }),
            Err(CapabilityError::TimeoutOutOfRange { .. })
        ));
        assert!(matches!(
            profile.validate(ParameterDraft {
                max_tokens: Some(MAX_REQUEST_TOKENS + 1),
                ..ParameterDraft::default()
            }),
            Err(CapabilityError::MaxTokensExceeded { .. })
        ));
        assert!(matches!(
            profile.validate(ParameterDraft {
                timeout_seconds: Some(MAX_TIMEOUT_SECONDS + 1),
                ..ParameterDraft::default()
            }),
            Err(CapabilityError::TimeoutOutOfRange { .. })
        ));
    }

    #[test]
    fn fixed_and_unknown_temperature_are_not_silently_editable() {
        let registry = CapabilityRegistry::bundled();
        let kimi = registry.resolve(Some("kimi"), "kimi-k3", None);
        let fixed = kimi
            .validate(ParameterDraft::default())
            .expect("fixed default");
        assert_eq!(fixed.audit.effective.temperature, Some(1.0));
        assert!(
            fixed
                .audit
                .omitted
                .iter()
                .any(|item| item.name == "temperature")
        );
        assert!(matches!(
            kimi.validate(ParameterDraft {
                temperature: Some(0.7),
                ..ParameterDraft::default()
            }),
            Err(CapabilityError::TemperatureFixed { .. })
        ));
        let unknown = registry.resolve(Some("custom"), "model-x", None);
        assert!(matches!(
            unknown.validate(ParameterDraft {
                temperature: Some(0.7),
                ..ParameterDraft::default()
            }),
            Err(CapabilityError::UnknownModel)
        ));
    }

    #[test]
    fn failed_connection_keeps_draft_but_passed_only_enters_verified_list() {
        let registry = CapabilityRegistry::bundled();
        let draft = ParameterDraft {
            reasoning: ReasoningSelection::High,
            ..ParameterDraft::default()
        };
        let failed = evaluate_connection_test(
            &registry,
            Some("openai"),
            "gpt-5.6-sol",
            Some(Dialect::OpenAiResponses),
            draft.clone(),
            ProbeOutcome::rejected(["reasoning_effort"]),
            "2026-09-30T12:00:00Z",
        );
        assert!(matches!(failed.status, ConnectionTestStatus::Failed { .. }));
        assert_eq!(failed.requested, draft);
        assert!(failed.effective.is_some());
        let passed = evaluate_connection_test(
            &registry,
            Some("openai"),
            "gpt-5.6-sol",
            Some(Dialect::OpenAiResponses),
            draft,
            ProbeOutcome::accepted(),
            "2026-09-30T12:01:00Z",
        );
        let mut verified = VerifiedModelList::default();
        assert!(verified.record(passed));
        assert!(verified.contains(Some("openai"), "gpt-5.6-sol"));
        assert!(!verified.record(failed));
    }

    #[test]
    fn model_draft_status_is_separate_from_verified_models() {
        let registry = CapabilityRegistry::bundled();
        let mut draft = ModelDraft::new(&registry, Some("openai"), "gpt-5.6-sol", None);
        assert_eq!(draft.status, DraftStatus::Draft);
        draft.parameters.temperature = Some(9.0);
        assert!(draft.validate(&registry).is_err());
        assert!(matches!(draft.status, DraftStatus::Invalid { .. }));
    }
}
