//! Provider protocol adapters and fail-closed credential handling.
//!
//! This crate is deliberately transport-focused. It owns provider-specific
//! wire formats while exposing one request/response model to application
//! services. Credentials are addressed by opaque references and are never
//! serialised by these types.

mod image_capabilities;
mod image_errors;
mod images;
pub mod linseek_video;
pub use image_errors::ImageFailure;
pub mod token_budget;

pub use image_capabilities::{
    ImageCapability, ImageSizePreset, filter_image_models, image_capability,
    image_capability_for_config, supported_image_sizes,
};
pub use images::{
    GeneratedImage, ImageCheckpoint, ImageClient, ImageEditRequest, ImageError,
    ImageGenerationRequest, ImageJobsCapability, ImageMetadata, ImageReference, ImageResult,
    MAX_IMAGE_BYTES, MAX_TOTAL_REFERENCE_BYTES, image_thumbnail, inspect_image, video_frame_jpeg,
};

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt,
    future::Future,
    sync::{Arc, RwLock},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use reqwest::{Client, Method, RequestBuilder, StatusCode, Url, header};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(300);
const DEFAULT_ANTHROPIC_VERSION: &str = "2023-06-01";
const MIN_ANTHROPIC_THINKING_BUDGET: u32 = 1_024;
const MAX_MODEL_PAGES: usize = 128;
const MAX_EMPTY_COMPLETION_RETRIES: usize = 2;
const EMPTY_COMPLETION_RETRY_DELAY: Duration = Duration::from_secs(1);
// A gateway timeout or a broken upstream connection is transient in practice.
// Retry the same completion once before surfacing the failure to the chapter
// worker; hard failures (auth, policy, malformed requests, etc.) still return
// immediately and remain eligible for the existing stage-level recovery.
const MAX_TRANSIENT_COMPLETION_RETRIES: usize = 1;
const TRANSIENT_COMPLETION_RETRY_DELAY: Duration = Duration::from_secs(1);

/// Text and image protocols. Image models cannot execute text completions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Protocol {
    #[serde(rename = "openai_chat_completions")]
    OpenAiChatCompletions,
    #[serde(rename = "openai_responses")]
    OpenAiResponses,
    #[serde(rename = "anthropic_messages")]
    AnthropicMessages,
    #[serde(rename = "openai_images")]
    OpenAiImages,
    #[serde(rename = "linseek_queue")]
    LinSeekQueue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PromptCacheCapability {
    #[default]
    Disabled,
    #[serde(rename = "ai2api_codex")]
    Ai2ApiCodex,
    #[serde(rename = "ai2api_grok_cli")]
    Ai2ApiGrokCli,
    #[serde(rename = "openai_native")]
    OpenAiNative,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PromptCacheLayout {
    #[default]
    Legacy,
    StableSystemV2,
}

impl Protocol {
    pub const fn default_model_route(self) -> &'static str {
        "models"
    }

    pub const fn default_completion_route(self) -> &'static str {
        match self {
            Self::OpenAiChatCompletions => "chat/completions",
            Self::OpenAiResponses => "responses",
            Self::AnthropicMessages => "messages",
            Self::OpenAiImages => "images/generations",
            Self::LinSeekQueue => "queue/minimax-h3",
        }
    }
}

/// Provider configuration stores a credential reference, never a secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub id: Uuid,
    pub display_name: String,
    pub protocol: Protocol,
    pub base_url: String,
    pub credential_ref: String,
    #[serde(default)]
    pub completion_route: Option<String>,
    #[serde(default)]
    pub models_route: Option<String>,
    #[serde(default)]
    pub allow_insecure_http: bool,
    #[serde(default = "default_timeout_seconds")]
    pub timeout_seconds: u64,
    #[serde(default)]
    pub prompt_cache_capability: PromptCacheCapability,
    #[serde(default)]
    pub prompt_cache_layout: PromptCacheLayout,
    #[serde(default)]
    pub prompt_cache_scope_id: Option<String>,
    pub revision: i64,
}

fn default_timeout_seconds() -> u64 {
    DEFAULT_TIMEOUT.as_secs()
}

impl ProviderConfig {
    pub fn validate(&self) -> Result<(), ProviderError> {
        if self.display_name.trim().is_empty() {
            return Err(ProviderError::InvalidRequest(
                "provider display name cannot be empty".to_owned(),
            ));
        }
        if self.credential_ref.trim().is_empty() {
            return Err(ProviderError::InvalidRequest(
                "credential reference cannot be empty".to_owned(),
            ));
        }
        if self.timeout_seconds == 0 {
            return Err(ProviderError::InvalidRequest(
                "timeout must be greater than zero".to_owned(),
            ));
        }
        normalize_base_url(&self.base_url, self.allow_insecure_http)?;
        validate_route_override(self.completion_route.as_deref())?;
        validate_route_override(self.models_route.as_deref())?;
        Ok(())
    }

    fn timeout(&self) -> Duration {
        Duration::from_secs(self.timeout_seconds)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageRole {
    User,
    Assistant,
    System,
}

impl MessageRole {
    fn wire_name(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::System => "system",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub role: MessageRole,
    pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReasoningEffort {
    None,
    Minimal,
    Low,
    Medium,
    High,
    Xhigh,
    Max,
    Ultra,
}

impl ReasoningEffort {
    fn wire_name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Minimal => "minimal",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
            Self::Ultra => "ultra",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderRequest {
    pub model: String,
    #[serde(default)]
    pub system: Option<String>,
    pub messages: Vec<Message>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub reasoning_effort: Option<ReasoningEffort>,
    #[serde(default)]
    pub response_format: Option<Value>,
    #[serde(skip, default)]
    pub prompt_cache: Option<PromptCacheRequest>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PromptCacheRequest {
    pub prompt_cache_key: String,
    pub metadata: BTreeMap<String, String>,
    /// Internal observation context. These fields are never serialized into
    /// a provider request or forwarded upstream.
    pub role: Option<String>,
    pub layout_version: Option<String>,
}

impl fmt::Debug for PromptCacheRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PromptCacheRequest")
            .field("cache_key_hash", &self.key_hash())
            .field("metadata_keys", &self.metadata.keys().collect::<Vec<_>>())
            .field("role", &self.role)
            .field("layout_version", &self.layout_version)
            .finish()
    }
}

impl PromptCacheRequest {
    pub fn new(prompt_cache_key: String) -> Self {
        let mut metadata = BTreeMap::new();
        metadata.insert("session_id".to_owned(), prompt_cache_key.clone());
        Self {
            prompt_cache_key,
            metadata,
            role: None,
            layout_version: None,
        }
    }

    pub fn key_hash(&self) -> String {
        let digest = Sha256::digest(self.prompt_cache_key.as_bytes());
        digest
            .iter()
            .take(8)
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    fn metadata_for_wire(&self) -> BTreeMap<&str, &str> {
        self.metadata
            .get("session_id")
            .map(|session_id| BTreeMap::from([("session_id", session_id.as_str())]))
            .unwrap_or_default()
    }
}

impl ProviderRequest {
    fn validate(&self) -> Result<(), ProviderError> {
        if self.model.trim().is_empty() {
            return Err(ProviderError::InvalidRequest(
                "model id cannot be empty".to_owned(),
            ));
        }
        if self.messages.is_empty() {
            return Err(ProviderError::InvalidRequest(
                "at least one message is required".to_owned(),
            ));
        }
        if self
            .messages
            .iter()
            .any(|message| message.content.is_empty())
        {
            return Err(ProviderError::InvalidRequest(
                "message content cannot be empty".to_owned(),
            ));
        }
        if self
            .temperature
            .is_some_and(|value| !(0.0..=2.0).contains(&value))
        {
            return Err(ProviderError::InvalidRequest(
                "temperature must be between 0 and 2".to_owned(),
            ));
        }
        if self.max_tokens.is_some_and(|value| value == 0) {
            return Err(ProviderError::InvalidRequest(
                "max_tokens must be greater than zero".to_owned(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
    #[serde(default)]
    pub cached_input_tokens: Option<u64>,
    #[serde(default)]
    pub cache_ratio_bps: Option<u16>,
    #[serde(default)]
    pub cache_key_hash: Option<String>,
}

impl Usage {
    fn with_cache_context(mut self, cache: Option<&PromptCacheRequest>) -> Self {
        let cache_key_hash = cache.map(PromptCacheRequest::key_hash);
        self.cache_key_hash = cache_key_hash.clone();
        if let (Some(input), Some(cached)) = (self.input_tokens, self.cached_input_tokens) {
            if cached > input {
                tracing::debug!(
                    target: "renovel.prompt_cache",
                    cache_key_hash = cache_key_hash.as_deref().unwrap_or("unknown"),
                    input_tokens = input,
                    cached_input_tokens = cached,
                    anomaly = "cached_exceeds_input",
                    "prompt cache usage anomaly"
                );
            }
            let cached = cached.min(input);
            self.cached_input_tokens = Some(cached);
            self.cache_ratio_bps =
                (input > 0).then(|| ((cached.saturating_mul(10_000)) / input).min(10_000) as u16);
        }
        self
    }
}

fn trace_prompt_cache_event(
    config: &ProviderConfig,
    request: &ProviderRequest,
    attempt: usize,
    outcome: &'static str,
    usage: Option<&Usage>,
) {
    let Some(cache) = request.prompt_cache.as_ref() else {
        return;
    };
    tracing::debug!(
        target: "renovel.prompt_cache",
        role = cache.role.as_deref().unwrap_or("unknown"),
        layout_version = cache.layout_version.as_deref().unwrap_or("unknown"),
        provider_id = %config.id,
        protocol = ?config.protocol,
        model = %request.model,
        cache_key_hash = %cache.key_hash(),
        attempt,
        input_tokens = usage.and_then(|value| value.input_tokens),
        cached_input_tokens = usage.and_then(|value| value.cached_input_tokens),
        cache_ratio_bps = usage.and_then(|value| value.cache_ratio_bps),
        outcome,
        "prompt cache observation"
    );
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnifiedResponse {
    pub id: Option<String>,
    pub model: Option<String>,
    pub text: String,
    pub finish_reason: Option<String>,
    pub usage: Usage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: Option<String>,
    pub owned_by: Option<String>,
    pub capabilities: Option<Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscoveryStatus {
    Listed,
    ManualOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelDiscovery {
    pub status: DiscoveryStatus,
    pub models: Vec<ModelInfo>,
    /// A redacted, stable error summary when the endpoint was unavailable.
    pub list_error: Option<String>,
}

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("provider request is invalid: {0}")]
    InvalidRequest(String),
    #[error("provider URL is invalid: {0}")]
    InvalidUrl(String),
    #[error("credential store error")]
    SecretStore,
    #[error("provider credential is not configured")]
    MissingCredential,
    #[error("provider returned HTTP 401")]
    Unauthorized,
    #[error("provider returned HTTP 403")]
    Forbidden,
    #[error("provider model was not found")]
    ModelNotFound,
    #[error("provider rate limited (retry after {retry_after_seconds:?} seconds)")]
    RateLimited { retry_after_seconds: Option<u64> },
    #[error("provider returned HTTP {status}")]
    Server { status: u16 },
    #[error("provider request timed out")]
    Timeout,
    #[error("provider request cancelled")]
    Cancelled,
    #[error("provider transport failed")]
    Transport,
    #[error("provider transport failed ({reason})")]
    TransportDetail { reason: &'static str },
    #[error("provider response was not valid JSON")]
    Decode,
    #[error("provider returned an empty response (finish reason: {finish_reason:?})")]
    EmptyResponse { finish_reason: Option<String> },
    #[error("provider returned an incomplete response ({reason})")]
    IncompleteResponse { reason: String },
    #[error("provider refused to return content")]
    Refused,
    #[error("provider model pagination cursor repeated")]
    PaginationLoop,
    #[error("provider model pagination indicated more data without a cursor")]
    PaginationIncomplete,
}

impl ProviderError {
    pub fn safe_summary(&self) -> String {
        match self {
            Self::Server { status: 524 } => {
                "上游网关超时（HTTP 524）：提供商未在网关期限内返回响应".to_owned()
            }
            Self::TransportDetail { reason } => format!("提供商连接失败：{reason}"),
            _ => self.to_string(),
        }
    }
}

#[derive(Debug, Error)]
pub enum SecretStoreError {
    #[error("secret reference is invalid")]
    InvalidReference,
    #[error("secret store unavailable")]
    Unavailable,
}

/// A secret wrapper that is not serializable or printable and is zeroed on drop.
pub struct SecretValue(Zeroizing<String>);

impl SecretValue {
    pub fn new(value: impl Into<String>) -> Self {
        Self(Zeroizing::new(value.into()))
    }

    fn expose(&self) -> &str {
        self.0.as_str()
    }

    /// Borrow the secret only at the platform adapter boundary.  Callers must
    /// never serialize or log this value; it exists so the encrypted LAN
    /// session can hand a credential to the peer's secure store.
    pub fn as_str(&self) -> &str {
        self.expose()
    }
}

impl Clone for SecretValue {
    fn clone(&self) -> Self {
        Self::new(self.expose())
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretValue(<redacted>)")
    }
}

#[async_trait]
pub trait SecretStore: Send + Sync {
    async fn put(&self, reference: &str, value: SecretValue) -> Result<(), SecretStoreError>;
    async fn get(&self, reference: &str) -> Result<Option<SecretValue>, SecretStoreError>;
    async fn delete(&self, reference: &str) -> Result<(), SecretStoreError>;
}

type SecretWriter = dyn Fn(&str, &str) -> Result<(), SecretStoreError> + Send + Sync;
type SecretDeleter = dyn Fn(&str) -> Result<(), SecretStoreError> + Send + Sync;

/// Process cache with optional OS secure-store callbacks. Hosts explicitly
/// supply persistent storage; the default never falls back to plaintext files.
#[derive(Clone, Default)]
pub struct PlatformSecretStore {
    values: Arc<RwLock<HashMap<String, Zeroizing<String>>>>,
    writer: Option<Arc<SecretWriter>>,
    deleter: Option<Arc<SecretDeleter>>,
}

impl PlatformSecretStore {
    pub fn with_persistent_storage(
        writer: impl Fn(&str, &str) -> Result<(), SecretStoreError> + Send + Sync + 'static,
        deleter: impl Fn(&str) -> Result<(), SecretStoreError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            deleter: Some(Arc::new(deleter)),
            ..Self::with_persistent_writer(writer)
        }
    }

    pub fn with_persistent_writer(
        writer: impl Fn(&str, &str) -> Result<(), SecretStoreError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            writer: Some(Arc::new(writer)),
            ..Self::default()
        }
    }

    /// Synchronous adapter used during native host bootstrap before an async
    /// runtime is available.  Values remain wrapped in `SecretValue` and are
    /// never included in a serializable model or sync manifest.
    pub fn get_sync_secret(
        &self,
        reference: &str,
    ) -> Result<Option<SecretValue>, SecretStoreError> {
        validate_secret_reference(reference)?;
        let values = self
            .values
            .read()
            .map_err(|_| SecretStoreError::Unavailable)?;
        Ok(values
            .get(reference)
            .map(|value| SecretValue::new(value.as_str())))
    }

    pub fn put_sync_secret(
        &self,
        reference: &str,
        value: SecretValue,
    ) -> Result<(), SecretStoreError> {
        validate_secret_reference(reference)?;
        let mut values = self
            .values
            .write()
            .map_err(|_| SecretStoreError::Unavailable)?;
        values.insert(reference.to_owned(), value.0);
        Ok(())
    }
}

#[async_trait]
impl SecretStore for PlatformSecretStore {
    async fn put(&self, reference: &str, value: SecretValue) -> Result<(), SecretStoreError> {
        validate_secret_reference(reference)?;
        // Incoming LAN model credentials also pass this boundary. Persist before
        // reporting success so a restart cannot silently lose the transferred key.
        if let Some(writer) = &self.writer {
            writer(reference, value.as_str())?;
        }
        let mut values = self
            .values
            .write()
            .map_err(|_| SecretStoreError::Unavailable)?;
        values.insert(reference.to_owned(), value.0);
        Ok(())
    }

    async fn get(&self, reference: &str) -> Result<Option<SecretValue>, SecretStoreError> {
        validate_secret_reference(reference)?;
        let values = self
            .values
            .read()
            .map_err(|_| SecretStoreError::Unavailable)?;
        Ok(values
            .get(reference)
            .map(|value| SecretValue::new(value.as_str())))
    }

    async fn delete(&self, reference: &str) -> Result<(), SecretStoreError> {
        validate_secret_reference(reference)?;
        if let Some(deleter) = &self.deleter {
            deleter(reference)?;
        }
        let mut values = self
            .values
            .write()
            .map_err(|_| SecretStoreError::Unavailable)?;
        values.remove(reference);
        Ok(())
    }
}

fn validate_secret_reference(reference: &str) -> Result<(), SecretStoreError> {
    if reference.trim().is_empty()
        || reference.len() > 256
        || reference.chars().any(char::is_whitespace)
    {
        return Err(SecretStoreError::InvalidReference);
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderStoreError {
    InvalidProvider(String),
    NotFound(Uuid),
    RevisionConflict { expected: i64, current: i64 },
    Unavailable,
}

impl fmt::Display for ProviderStoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidProvider(message) => write!(formatter, "invalid provider: {message}"),
            Self::NotFound(id) => write!(formatter, "provider not found: {id}"),
            Self::RevisionConflict { expected, current } => {
                write!(
                    formatter,
                    "provider revision conflict: expected {expected}, current {current}"
                )
            }
            Self::Unavailable => formatter.write_str("provider store unavailable"),
        }
    }
}

impl std::error::Error for ProviderStoreError {}

#[derive(Debug, Clone)]
pub struct ProviderInput {
    pub display_name: String,
    pub protocol: Protocol,
    pub base_url: String,
    pub credential_ref: String,
    pub completion_route: Option<String>,
    pub models_route: Option<String>,
    pub allow_insecure_http: bool,
    pub timeout_seconds: u64,
    pub prompt_cache_capability: PromptCacheCapability,
    pub prompt_cache_layout: PromptCacheLayout,
    pub prompt_cache_scope_id: Option<String>,
}

#[async_trait]
pub trait ProviderRepository: Send + Sync {
    async fn create(&self, input: ProviderInput) -> Result<ProviderConfig, ProviderStoreError>;
    async fn get(&self, id: Uuid) -> Result<ProviderConfig, ProviderStoreError>;
    async fn update(
        &self,
        id: Uuid,
        expected_revision: i64,
        input: ProviderInput,
    ) -> Result<ProviderConfig, ProviderStoreError>;
    async fn delete(&self, id: Uuid, expected_revision: i64) -> Result<(), ProviderStoreError>;
    async fn list(&self) -> Result<Vec<ProviderConfig>, ProviderStoreError>;
}

/// In-memory repository used by the application boundary in this PR. A later
/// storage migration can implement the same trait without changing adapters.
#[derive(Clone, Default)]
pub struct InMemoryProviderRepository {
    providers: Arc<RwLock<HashMap<Uuid, ProviderConfig>>>,
}

#[async_trait]
impl ProviderRepository for InMemoryProviderRepository {
    async fn create(&self, input: ProviderInput) -> Result<ProviderConfig, ProviderStoreError> {
        validate_provider_input(&input)?;
        let provider = ProviderConfig {
            id: Uuid::new_v4(),
            display_name: input.display_name,
            protocol: input.protocol,
            base_url: input.base_url,
            credential_ref: input.credential_ref,
            completion_route: input.completion_route,
            models_route: input.models_route,
            allow_insecure_http: input.allow_insecure_http,
            timeout_seconds: input.timeout_seconds,
            prompt_cache_capability: input.prompt_cache_capability,
            prompt_cache_layout: input.prompt_cache_layout,
            prompt_cache_scope_id: input.prompt_cache_scope_id,
            revision: 1,
        };
        let mut providers = self
            .providers
            .write()
            .map_err(|_| ProviderStoreError::Unavailable)?;
        providers.insert(provider.id, provider.clone());
        Ok(provider)
    }

    async fn get(&self, id: Uuid) -> Result<ProviderConfig, ProviderStoreError> {
        let providers = self
            .providers
            .read()
            .map_err(|_| ProviderStoreError::Unavailable)?;
        providers
            .get(&id)
            .cloned()
            .ok_or(ProviderStoreError::NotFound(id))
    }

    async fn update(
        &self,
        id: Uuid,
        expected_revision: i64,
        input: ProviderInput,
    ) -> Result<ProviderConfig, ProviderStoreError> {
        validate_provider_input(&input)?;
        let mut providers = self
            .providers
            .write()
            .map_err(|_| ProviderStoreError::Unavailable)?;
        let current = providers.get(&id).ok_or(ProviderStoreError::NotFound(id))?;
        if current.revision != expected_revision {
            return Err(ProviderStoreError::RevisionConflict {
                expected: expected_revision,
                current: current.revision,
            });
        }
        let provider = ProviderConfig {
            id,
            display_name: input.display_name,
            protocol: input.protocol,
            base_url: input.base_url,
            credential_ref: input.credential_ref,
            completion_route: input.completion_route,
            models_route: input.models_route,
            allow_insecure_http: input.allow_insecure_http,
            timeout_seconds: input.timeout_seconds,
            prompt_cache_capability: input.prompt_cache_capability,
            prompt_cache_layout: input.prompt_cache_layout,
            prompt_cache_scope_id: input.prompt_cache_scope_id,
            revision: expected_revision + 1,
        };
        providers.insert(id, provider.clone());
        Ok(provider)
    }

    async fn delete(&self, id: Uuid, expected_revision: i64) -> Result<(), ProviderStoreError> {
        let mut providers = self
            .providers
            .write()
            .map_err(|_| ProviderStoreError::Unavailable)?;
        let current = providers.get(&id).ok_or(ProviderStoreError::NotFound(id))?;
        if current.revision != expected_revision {
            return Err(ProviderStoreError::RevisionConflict {
                expected: expected_revision,
                current: current.revision,
            });
        }
        providers.remove(&id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<ProviderConfig>, ProviderStoreError> {
        let providers = self
            .providers
            .read()
            .map_err(|_| ProviderStoreError::Unavailable)?;
        let mut result: Vec<_> = providers.values().cloned().collect();
        result.sort_by_key(|provider| provider.id);
        Ok(result)
    }
}

fn validate_provider_input(input: &ProviderInput) -> Result<(), ProviderStoreError> {
    let config = ProviderConfig {
        id: Uuid::nil(),
        display_name: input.display_name.clone(),
        protocol: input.protocol,
        base_url: input.base_url.clone(),
        credential_ref: input.credential_ref.clone(),
        completion_route: input.completion_route.clone(),
        models_route: input.models_route.clone(),
        allow_insecure_http: input.allow_insecure_http,
        timeout_seconds: input.timeout_seconds,
        prompt_cache_capability: input.prompt_cache_capability,
        prompt_cache_layout: input.prompt_cache_layout,
        prompt_cache_scope_id: input.prompt_cache_scope_id.clone(),
        revision: 1,
    };
    config
        .validate()
        .map_err(|error| ProviderStoreError::InvalidProvider(error.to_string()))
}

pub struct ProviderClient<S> {
    config: ProviderConfig,
    secrets: Arc<S>,
    http: Client,
}

impl<S: SecretStore + 'static> ProviderClient<S> {
    pub fn new(config: ProviderConfig, secrets: Arc<S>) -> Result<Self, ProviderError> {
        config.validate()?;
        Ok(Self {
            config,
            secrets,
            http: Client::builder()
                .connect_timeout(Duration::from_secs(15))
                .build()
                .map_err(|_| ProviderError::TransportDetail {
                    reason: "客户端初始化失败",
                })?,
        })
    }

    pub fn with_http_client(
        config: ProviderConfig,
        secrets: Arc<S>,
        http: Client,
    ) -> Result<Self, ProviderError> {
        config.validate()?;
        Ok(Self {
            config,
            secrets,
            http,
        })
    }

    pub fn config(&self) -> &ProviderConfig {
        &self.config
    }

    pub fn image_client(&self) -> Result<ImageClient<S>, ProviderError> {
        ImageClient::new(self.config.clone(), Arc::clone(&self.secrets))
    }

    pub fn preview(&self) -> Result<RoutePreview, ProviderError> {
        RoutePreview::for_config(&self.config)
    }

    pub async fn complete(
        &self,
        request: ProviderRequest,
        cancellation: &CancellationToken,
    ) -> Result<UnifiedResponse, ProviderError> {
        self.complete_request(request, None, cancellation).await
    }

    pub async fn complete_with_image(
        &self,
        request: ProviderRequest,
        jpeg: &[u8],
        cancellation: &CancellationToken,
    ) -> Result<UnifiedResponse, ProviderError> {
        if !jpeg.starts_with(b"\xff\xd8\xff") || jpeg.len() > MAX_IMAGE_BYTES {
            return Err(ProviderError::InvalidRequest(
                "首帧必须是有效的 JPEG 图像".into(),
            ));
        }
        let encoded = BASE64.encode(jpeg);
        self.complete_request(request, Some(&encoded), cancellation)
            .await
    }

    async fn complete_request(
        &self,
        request: ProviderRequest,
        image: Option<&str>,
        cancellation: &CancellationToken,
    ) -> Result<UnifiedResponse, ProviderError> {
        if matches!(
            self.config.protocol,
            Protocol::OpenAiImages | Protocol::LinSeekQueue
        ) {
            return Err(ProviderError::InvalidRequest(
                "image models cannot execute text completions".to_owned(),
            ));
        }
        request.validate()?;
        let secret = self
            .secrets
            .get(&self.config.credential_ref)
            .await
            .map_err(|_| {
                trace_prompt_cache_event(&self.config, &request, 0, "error", None);
                ProviderError::SecretStore
            })?
            .ok_or_else(|| {
                trace_prompt_cache_event(&self.config, &request, 0, "error", None);
                ProviderError::MissingCredential
            })?;
        let url = self.completion_url()?;
        let mut transient_attempt = 0;
        for attempt in 0..=MAX_EMPTY_COMPLETION_RETRIES {
            let body = loop {
                let request_builder =
                    self.build_completion_request(url.clone(), &request, image, secret.expose())?;
                match execute_with_deadline(request_builder, self.config.timeout(), cancellation)
                    .await
                {
                    Ok(body) => break body,
                    Err(error)
                        if transient_attempt < MAX_TRANSIENT_COMPLETION_RETRIES
                            && is_transient_completion_error(&error) =>
                    {
                        transient_attempt += 1;
                        trace_prompt_cache_event(&self.config, &request, attempt, "retry", None);
                        tokio::select! {
                            _ = cancellation.cancelled() => {
                                trace_prompt_cache_event(&self.config, &request, attempt, "cancelled", None);
                                return Err(ProviderError::Cancelled);
                            }
                            _ = tokio::time::sleep(TRANSIENT_COMPLETION_RETRY_DELAY) => {}
                        }
                    }
                    Err(error) => {
                        trace_prompt_cache_event(
                            &self.config,
                            &request,
                            attempt,
                            if matches!(&error, ProviderError::Cancelled) {
                                "cancelled"
                            } else {
                                "error"
                            },
                            None,
                        );
                        return Err(error);
                    }
                }
            };
            match parse_completion_response(self.config.protocol, &body) {
                Ok(mut response) => {
                    response.usage = response
                        .usage
                        .with_cache_context(request.prompt_cache.as_ref());
                    trace_prompt_cache_event(
                        &self.config,
                        &request,
                        attempt,
                        "success",
                        Some(&response.usage),
                    );
                    return Ok(response);
                }
                Err(error)
                    if attempt < MAX_EMPTY_COMPLETION_RETRIES
                        && matches!(
                            error,
                            ProviderError::EmptyResponse { .. }
                                | ProviderError::IncompleteResponse { .. }
                                | ProviderError::Decode
                        ) =>
                {
                    trace_prompt_cache_event(&self.config, &request, attempt, "retry", None);
                    tokio::select! {
                        _ = cancellation.cancelled() => {
                            trace_prompt_cache_event(&self.config, &request, attempt, "cancelled", None);
                            return Err(ProviderError::Cancelled);
                        }
                        _ = tokio::time::sleep(EMPTY_COMPLETION_RETRY_DELAY) => {}
                    }
                }
                Err(error) => {
                    trace_prompt_cache_event(
                        &self.config,
                        &request,
                        attempt,
                        if matches!(&error, ProviderError::Cancelled) {
                            "cancelled"
                        } else {
                            "error"
                        },
                        None,
                    );
                    return Err(error);
                }
            }
        }
        trace_prompt_cache_event(
            &self.config,
            &request,
            MAX_EMPTY_COMPLETION_RETRIES,
            "error",
            None,
        );
        Err(ProviderError::EmptyResponse {
            finish_reason: None,
        })
    }

    pub async fn list_models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        self.list_models_with_cancellation(&CancellationToken::new())
            .await
    }

    pub async fn list_models_with_cancellation(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<Vec<ModelInfo>, ProviderError> {
        let secret = self
            .secrets
            .get(&self.config.credential_ref)
            .await
            .map_err(|_| ProviderError::SecretStore)?
            .ok_or(ProviderError::MissingCredential)?;
        let mut models = Vec::new();
        let mut cursor = None;
        let mut seen_cursors = HashSet::new();
        for _page in 0..MAX_MODEL_PAGES {
            let url = self.models_url(cursor.as_deref())?;
            let builder = self.build_auth_request(Method::GET, url, secret.expose())?;
            let body = execute_with_deadline(builder, self.config.timeout(), cancellation).await?;
            let (page_models, next_cursor, has_more) =
                parse_model_page(self.config.protocol, &body)?;
            for model in page_models {
                if !models.iter().any(|known: &ModelInfo| known.id == model.id) {
                    models.push(model);
                }
            }
            let Some(next_cursor) = next_cursor else {
                if has_more {
                    return Err(ProviderError::PaginationIncomplete);
                }
                break;
            };
            if !has_more && cursor.is_none() {
                break;
            }
            if !seen_cursors.insert(next_cursor.clone()) {
                return Err(ProviderError::PaginationLoop);
            }
            cursor = Some(next_cursor);
        }
        if cursor.is_some() && seen_cursors.len() >= MAX_MODEL_PAGES {
            return Err(ProviderError::PaginationLoop);
        }
        Ok(models)
    }

    pub async fn discover_models(
        &self,
        manual_ids: &[String],
    ) -> Result<ModelDiscovery, ProviderError> {
        match self.list_models().await {
            Ok(mut models) => {
                append_manual_models(&mut models, manual_ids);
                Ok(ModelDiscovery {
                    status: DiscoveryStatus::Listed,
                    models,
                    list_error: None,
                })
            }
            Err(error) if !manual_ids.is_empty() => {
                let mut models = Vec::new();
                append_manual_models(&mut models, manual_ids);
                Ok(ModelDiscovery {
                    status: DiscoveryStatus::ManualOnly,
                    models,
                    list_error: Some(error.safe_summary()),
                })
            }
            Err(error) => Err(error),
        }
    }

    fn completion_url(&self) -> Result<Url, ProviderError> {
        resolve_url(
            &self.config.base_url,
            self.config.protocol,
            self.config.completion_route.as_deref(),
            self.config.allow_insecure_http,
        )
    }

    fn models_url(&self, cursor: Option<&str>) -> Result<Url, ProviderError> {
        let mut url = resolve_url_with_default(
            &self.config.base_url,
            self.config.models_route.as_deref(),
            Protocol::default_model_route(self.config.protocol),
            self.config.allow_insecure_http,
        )?;
        if let Some(cursor) = cursor {
            let key = match self.config.protocol {
                Protocol::AnthropicMessages => "after_id",
                Protocol::OpenAiChatCompletions
                | Protocol::OpenAiResponses
                | Protocol::OpenAiImages
                | Protocol::LinSeekQueue => "after",
            };
            url.query_pairs_mut().append_pair(key, cursor);
        }
        Ok(url)
    }

    fn build_completion_request(
        &self,
        url: Url,
        request: &ProviderRequest,
        image: Option<&str>,
        secret: &str,
    ) -> Result<RequestBuilder, ProviderError> {
        let mut body = match self.config.protocol {
            Protocol::OpenAiChatCompletions => {
                chat_body(request, self.config.prompt_cache_capability)
            }
            Protocol::OpenAiResponses => {
                responses_body(request, self.config.prompt_cache_capability)
            }
            Protocol::AnthropicMessages => anthropic_body(request)?,
            Protocol::OpenAiImages | Protocol::LinSeekQueue => {
                return Err(ProviderError::InvalidRequest(
                    "image models cannot execute text completions".to_owned(),
                ));
            }
        };
        if let Some(image) = image {
            attach_completion_image(&mut body, self.config.protocol, &url, image)?;
        }
        Ok(self
            .build_auth_request(Method::POST, url, secret)?
            .json(&body))
    }

    fn build_auth_request(
        &self,
        method: Method,
        url: Url,
        secret: &str,
    ) -> Result<RequestBuilder, ProviderError> {
        let mut builder = self
            .http
            .request(method, url)
            .header(header::ACCEPT, "application/json")
            .header(header::CONTENT_TYPE, "application/json");
        match self.config.protocol {
            Protocol::AnthropicMessages => {
                builder = builder
                    .header("x-api-key", secret)
                    .header("anthropic-version", DEFAULT_ANTHROPIC_VERSION);
            }
            Protocol::OpenAiChatCompletions
            | Protocol::OpenAiResponses
            | Protocol::OpenAiImages
            | Protocol::LinSeekQueue => {
                builder = builder.header(header::AUTHORIZATION, format!("Bearer {secret}"));
            }
        }
        Ok(builder)
    }
}

fn attach_completion_image(
    body: &mut Value,
    protocol: Protocol,
    url: &Url,
    encoded: &str,
) -> Result<(), ProviderError> {
    let (key, text_type, image) = match protocol {
        Protocol::OpenAiChatCompletions => {
            let data_url = format!("data:image/jpeg;base64,{encoded}");
            // AI2API's Grok CLI adapter copies chat image_url verbatim into the
            // upstream Responses input_image field, which requires a string.
            let image_url = if ai2api_grok_chat_route(url, body["model"].as_str().unwrap_or("")) {
                json!(data_url)
            } else {
                json!({"url":data_url})
            };
            (
                "messages",
                "text",
                json!({"type":"image_url","image_url":image_url}),
            )
        }
        Protocol::OpenAiResponses => (
            "input",
            "input_text",
            json!({
                "type":"input_image", "image_url":format!("data:image/jpeg;base64,{encoded}")
            }),
        ),
        Protocol::AnthropicMessages => (
            "messages",
            "text",
            json!({
                "type":"image", "source":{"type":"base64","media_type":"image/jpeg","data":encoded}
            }),
        ),
        _ => {
            return Err(ProviderError::InvalidRequest(
                "此协议不支持图像提示词".into(),
            ));
        }
    };
    let message = body[key]
        .as_array_mut()
        .and_then(|messages| {
            messages
                .iter_mut()
                .rev()
                .find(|message| message["role"] == "user")
        })
        .ok_or_else(|| ProviderError::InvalidRequest("图像提示词缺少用户消息".into()))?;
    let text = std::mem::take(&mut message["content"]);
    message["content"] = json!([image, {"type":text_type,"text":text}]);
    Ok(())
}

fn ai2api_grok_chat_route(url: &Url, model: &str) -> bool {
    let model = model.strip_prefix("grok-cli-oauth:").unwrap_or(model);
    if !model.starts_with("grok-") || model.contains(':') || url.path() != "/v1/chat/completions" {
        return false;
    }
    matches!(
        (url.scheme(), url.host_str(), url.port_or_known_default()),
        (
            "http" | "https",
            Some(
                "localhost"
                    | "127.0.0.1"
                    | "[::1]"
                    | "192.168.1.8"
                    | "192.168.1.6"
                    | "172.29.112.1"
            ),
            Some(8787)
        ) | (
            "https",
            Some(
                "reprise-gorgeous-undocked.ngrok-free.dev" | "stroller-robust-video.ngrok-free.dev"
            ),
            Some(443)
        )
    )
}

#[cfg(test)]
#[test]
fn completion_image_uses_each_protocols_image_content_and_keeps_user_text() {
    let url = Url::parse("https://example.com/v1/chat/completions").unwrap();
    for (protocol, field, image_type, pointer, expected) in [
        (
            Protocol::OpenAiChatCompletions,
            "messages",
            "image_url",
            "/image_url/url",
            "data:image/jpeg;base64,encoded",
        ),
        (
            Protocol::OpenAiResponses,
            "input",
            "input_image",
            "/image_url",
            "data:image/jpeg;base64,encoded",
        ),
        (
            Protocol::AnthropicMessages,
            "messages",
            "image",
            "/source/data",
            "encoded",
        ),
    ] {
        let mut body = json!({ (field): [{"role":"user","content":"Observe the first frame."}] });
        attach_completion_image(&mut body, protocol, &url, "encoded").unwrap();
        let content = &body[field][0]["content"];
        assert_eq!(content[0]["type"], image_type);
        assert_eq!(content[0].pointer(pointer).unwrap(), expected);
        assert_eq!(content[1]["text"], "Observe the first frame.");
    }
}

#[cfg(test)]
#[test]
fn ai2api_grok_image_uses_a_string_only_on_the_verified_chat_route() {
    for (endpoint, model, string_form) in [
        (
            "http://192.168.1.8:8787/v1/chat/completions",
            "grok-4.7",
            true,
        ),
        (
            "http://192.168.1.8:8787/v1/chat/completions",
            "grok-cli-oauth:grok-4.7",
            true,
        ),
        (
            "http://192.168.1.8:8787/v1/chat/completions",
            "gpt-5.6-sol",
            false,
        ),
        ("https://api.x.ai/v1/chat/completions", "grok-4.7", false),
        (
            "http://192.168.1.8:8788/v1/chat/completions",
            "grok-4.7",
            false,
        ),
    ] {
        let mut body = json!({"model":model,"messages":[{"role":"user","content":"Inspect."}]});
        let url = Url::parse(endpoint).unwrap();
        attach_completion_image(&mut body, Protocol::OpenAiChatCompletions, &url, "encoded")
            .unwrap();
        assert_eq!(
            body["messages"][0]["content"][0]["image_url"].is_string(),
            string_form
        );
    }
}

fn chat_body(request: &ProviderRequest, capability: PromptCacheCapability) -> Value {
    let mut messages =
        Vec::with_capacity(request.messages.len() + usize::from(request.system.is_some()));
    if let Some(system) = &request.system {
        messages.push(json!({ "role": "system", "content": system }));
    }
    messages.extend(
        request
            .messages
            .iter()
            .map(|message| json!({ "role": message.role.wire_name(), "content": message.content })),
    );
    let mut body = json!({ "model": request.model, "messages": messages });
    insert_optional(&mut body, "max_tokens", request.max_tokens.map(Value::from));
    insert_optional(
        &mut body,
        "temperature",
        request.temperature.map(Value::from),
    );
    if let Some(effort) = request.reasoning_effort {
        body["reasoning_effort"] = Value::String(effort.wire_name().to_owned());
    }
    insert_optional(
        &mut body,
        "response_format",
        request.response_format.clone(),
    );
    if matches!(
        capability,
        PromptCacheCapability::Ai2ApiCodex | PromptCacheCapability::Ai2ApiGrokCli
    ) {
        if let Some(cache) = &request.prompt_cache {
            let metadata = cache.metadata_for_wire();
            if !metadata.is_empty() {
                body["metadata"] =
                    serde_json::to_value(metadata).expect("cache metadata is serializable");
            }
        }
    }
    body
}

fn responses_body(request: &ProviderRequest, capability: PromptCacheCapability) -> Value {
    let input: Vec<_> = request
        .messages
        .iter()
        .map(|message| json!({ "role": message.role.wire_name(), "content": message.content }))
        .collect();
    let mut body = json!({ "model": request.model, "input": input });
    insert_optional(
        &mut body,
        "instructions",
        request.system.clone().map(Value::String),
    );
    insert_optional(
        &mut body,
        "max_output_tokens",
        request.max_tokens.map(Value::from),
    );
    insert_optional(
        &mut body,
        "temperature",
        request.temperature.map(Value::from),
    );
    if let Some(effort) = request.reasoning_effort {
        body["reasoning"] = json!({ "effort": effort.wire_name() });
    }
    if let Some(format) = &request.response_format {
        body["text"] = json!({ "format": format });
    }
    if let Some(cache) = &request.prompt_cache {
        if matches!(
            capability,
            PromptCacheCapability::Ai2ApiCodex
                | PromptCacheCapability::Ai2ApiGrokCli
                | PromptCacheCapability::OpenAiNative
        ) {
            body["prompt_cache_key"] = Value::String(cache.prompt_cache_key.clone());
        }
        if matches!(
            capability,
            PromptCacheCapability::Ai2ApiCodex | PromptCacheCapability::Ai2ApiGrokCli
        ) {
            let metadata = cache.metadata_for_wire();
            if !metadata.is_empty() {
                body["metadata"] =
                    serde_json::to_value(metadata).expect("cache metadata is serializable");
            }
        }
    }
    body
}

fn anthropic_body(request: &ProviderRequest) -> Result<Value, ProviderError> {
    if request
        .temperature
        .is_some_and(|value| !(0.0..=1.0).contains(&value))
    {
        return Err(ProviderError::InvalidRequest(
            "Anthropic temperature must be between 0 and 1".to_owned(),
        ));
    }
    // Anthropic keeps system instructions at the top level.  Preserve any
    // system messages supplied by callers instead of silently dropping them;
    // the rewrite path supplies the project template here and the chapter,
    // scene windows, and output contract in the user message below.
    let mut system_parts = request
        .system
        .iter()
        .filter(|value| !value.trim().is_empty())
        .cloned()
        .collect::<Vec<_>>();
    let mut messages = Vec::with_capacity(request.messages.len());
    for message in &request.messages {
        if message.role == MessageRole::System {
            if !message.content.trim().is_empty() {
                system_parts.push(message.content.clone());
            }
        } else {
            messages.push(json!({
                "role": message.role.wire_name(),
                "content": message.content
            }));
        }
    }
    if !messages
        .iter()
        .any(|message| message.get("role").and_then(Value::as_str) == Some("user"))
    {
        return Err(ProviderError::InvalidRequest(
            "Anthropic Messages requires at least one user message".to_owned(),
        ));
    }
    let mut body = json!({
        "model": request.model,
        "messages": messages,
        "max_tokens": request.max_tokens.unwrap_or(1024),
    });
    if !system_parts.is_empty() {
        body["system"] = Value::String(system_parts.join("\n\n"));
    }
    if request
        .reasoning_effort
        .is_some_and(|effort| effort != ReasoningEffort::None)
    {
        // Extended thinking requires a budget below max_tokens and cannot be
        // combined with temperature.  Keep the adapter valid for callers
        // that opt into reasoning while leaving ordinary Anthropic requests
        // identical to the documented Messages API shape.
        let max_tokens = request.max_tokens.unwrap_or(1024);
        if max_tokens <= MIN_ANTHROPIC_THINKING_BUDGET {
            return Err(ProviderError::InvalidRequest(
                "max_tokens must exceed 1024 when Anthropic thinking is enabled".to_owned(),
            ));
        }
        let effort = request
            .reasoning_effort
            .expect("reasoning effort checked above");
        let budget_tokens = anthropic_thinking_budget(max_tokens, effort);
        body["thinking"] = json!({ "type": "enabled", "budget_tokens": budget_tokens });
        // Claude Opus exposes the selected depth separately from the thinking
        // toggle.  Keep the budget fallback for older compatible gateways,
        // while sending the standard effort field when the endpoint supports
        // adaptive thinking.
        body["output_config"] = json!({ "effort": effort.wire_name() });
    } else {
        insert_optional(
            &mut body,
            "temperature",
            request.temperature.map(Value::from),
        );
    }
    Ok(body)
}

fn anthropic_thinking_budget(max_tokens: u32, effort: ReasoningEffort) -> u32 {
    let ratio = match effort {
        ReasoningEffort::Minimal => 0.25,
        ReasoningEffort::Low => 0.25,
        ReasoningEffort::Medium => 0.5,
        ReasoningEffort::High => 0.75,
        ReasoningEffort::Xhigh | ReasoningEffort::Max | ReasoningEffort::Ultra => 1.0,
        ReasoningEffort::None => 0.0,
    };
    ((max_tokens as f32 * ratio).round() as u32)
        .max(MIN_ANTHROPIC_THINKING_BUDGET)
        .min(max_tokens - 1)
}

fn insert_optional(body: &mut Value, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        body[key] = value;
    }
}

async fn execute_with_deadline(
    builder: RequestBuilder,
    timeout: Duration,
    cancellation: &CancellationToken,
) -> Result<Vec<u8>, ProviderError> {
    // One deadline covers connection, response headers, and the complete body.
    // `reqwest::Client`'s timeout is deliberately not used here because this
    // cancellation token must be able to interrupt both phases as well.
    let deadline = Instant::now() + timeout;
    let response = await_with_deadline(builder.send(), deadline, cancellation).await?;
    let response = ensure_status(response)?;
    await_with_deadline(response.bytes(), deadline, cancellation)
        .await
        .map(|body| body.to_vec())
}

fn is_transient_completion_error(error: &ProviderError) -> bool {
    match error {
        ProviderError::Timeout
        | ProviderError::Transport
        | ProviderError::TransportDetail { .. }
        | ProviderError::RateLimited { .. } => true,
        ProviderError::Server { status } => {
            matches!(*status, 408 | 425 | 429 | 500..=599)
        }
        _ => false,
    }
}

async fn await_with_deadline<F, T>(
    future: F,
    deadline: Instant,
    cancellation: &CancellationToken,
) -> Result<T, ProviderError>
where
    F: Future<Output = Result<T, reqwest::Error>>,
{
    tokio::pin!(future);
    let remaining = deadline.saturating_duration_since(Instant::now());
    tokio::select! {
        _ = cancellation.cancelled() => Err(ProviderError::Cancelled),
        result = tokio::time::timeout(remaining, &mut future) => match result {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(error)) if error.is_timeout() => Err(ProviderError::Timeout),
            Ok(Err(error)) => Err(ProviderError::TransportDetail {
                reason: transport_error_reason(&error),
            }),
            Err(_) => Err(ProviderError::Timeout),
        },
    }
}

fn transport_error_reason(error: &reqwest::Error) -> &'static str {
    if error.is_connect() {
        "连接建立失败"
    } else if error.is_body() {
        "响应体读取失败"
    } else if error.is_request() {
        "请求连接中断"
    } else {
        "连接中断"
    }
}

fn ensure_status(response: reqwest::Response) -> Result<reqwest::Response, ProviderError> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    if status == StatusCode::UNAUTHORIZED {
        return Err(ProviderError::Unauthorized);
    }
    if status == StatusCode::FORBIDDEN {
        return Err(ProviderError::Forbidden);
    }
    if status == StatusCode::NOT_FOUND {
        return Err(ProviderError::ModelNotFound);
    }
    if status == StatusCode::TOO_MANY_REQUESTS {
        let retry_after_seconds = response
            .headers()
            .get(header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok());
        return Err(ProviderError::RateLimited {
            retry_after_seconds,
        });
    }
    Err(ProviderError::Server {
        status: status.as_u16(),
    })
}

fn parse_completion_response(
    protocol: Protocol,
    body: &[u8],
) -> Result<UnifiedResponse, ProviderError> {
    let payload: Value = serde_json::from_slice(body).map_err(|_| ProviderError::Decode)?;
    match protocol {
        Protocol::OpenAiChatCompletions => parse_chat_response(payload),
        Protocol::OpenAiResponses => parse_responses_response(payload),
        Protocol::AnthropicMessages => parse_anthropic_response(payload),
        Protocol::OpenAiImages | Protocol::LinSeekQueue => Err(ProviderError::InvalidRequest(
            "image responses must be decoded by ImageClient".to_owned(),
        )),
    }
}

fn parse_chat_response(payload: Value) -> Result<UnifiedResponse, ProviderError> {
    let choice = payload["choices"]
        .as_array()
        .and_then(|choices| choices.first())
        .ok_or(ProviderError::Decode)?;
    if choice["message"]["refusal"]
        .as_str()
        .is_some_and(|value| !value.trim().is_empty())
    {
        return Err(ProviderError::Refused);
    }
    let text = content_text(&choice["message"]["content"]);
    let finish_reason = choice["finish_reason"].as_str().map(str::to_owned);
    if text.trim().is_empty() {
        if finish_reason
            .as_deref()
            .is_some_and(|reason| matches!(reason, "length" | "content_filter" | "incomplete"))
        {
            return Err(ProviderError::IncompleteResponse {
                reason: finish_reason
                    .clone()
                    .unwrap_or_else(|| "unknown".to_owned()),
            });
        }
        return Err(ProviderError::EmptyResponse { finish_reason });
    }
    Ok(UnifiedResponse {
        id: payload["id"].as_str().map(str::to_owned),
        model: payload["model"].as_str().map(str::to_owned),
        text,
        finish_reason,
        usage: usage_from_openai(&payload["usage"]),
    })
}

fn parse_responses_response(payload: Value) -> Result<UnifiedResponse, ProviderError> {
    let output = payload["output"].as_array().ok_or(ProviderError::Decode)?;
    let mut text = payload["output_text"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    if text.is_empty() {
        text = output
            .iter()
            .map(|item| content_text(&item["content"]))
            .collect::<Vec<_>>()
            .join("");
    }
    let finish_reason = payload["status"].as_str().map(str::to_owned).or_else(|| {
        payload["incomplete_details"]["reason"]
            .as_str()
            .map(str::to_owned)
    });
    if output.iter().any(|item| {
        item["content"].as_array().is_some_and(|content| {
            content.iter().any(|part| {
                part["type"].as_str() == Some("refusal")
                    || part["refusal"]
                        .as_str()
                        .is_some_and(|value| !value.trim().is_empty())
            })
        })
    }) {
        return Err(ProviderError::Refused);
    }
    if text.trim().is_empty() {
        if let Some(reason) = payload["incomplete_details"]["reason"]
            .as_str()
            .filter(|reason| !reason.trim().is_empty())
        {
            return Err(ProviderError::IncompleteResponse {
                reason: reason.to_owned(),
            });
        }
        return Err(ProviderError::EmptyResponse { finish_reason });
    }
    Ok(UnifiedResponse {
        id: payload["id"].as_str().map(str::to_owned),
        model: payload["model"].as_str().map(str::to_owned),
        text,
        finish_reason,
        usage: usage_from_openai(&payload["usage"]),
    })
}

fn parse_anthropic_response(payload: Value) -> Result<UnifiedResponse, ProviderError> {
    let content = payload["content"].as_array().ok_or(ProviderError::Decode)?;
    if content
        .iter()
        .any(|item| item["type"].as_str() == Some("refusal"))
    {
        return Err(ProviderError::Refused);
    }
    let text = content
        .iter()
        .map(|item| content_text(&item["text"]))
        .collect::<Vec<_>>()
        .join("");
    let finish_reason = payload["stop_reason"].as_str().map(str::to_owned);
    if text.trim().is_empty() {
        if finish_reason
            .as_deref()
            .is_some_and(|reason| matches!(reason, "max_tokens" | "content_filter"))
        {
            return Err(ProviderError::IncompleteResponse {
                reason: finish_reason
                    .clone()
                    .unwrap_or_else(|| "unknown".to_owned()),
            });
        }
        return Err(ProviderError::EmptyResponse { finish_reason });
    }
    let usage = Usage {
        input_tokens: payload["usage"]["input_tokens"].as_u64(),
        output_tokens: payload["usage"]["output_tokens"].as_u64(),
        total_tokens: None,
        cached_input_tokens: payload["usage"]["cache_read_input_tokens"].as_u64(),
        cache_ratio_bps: None,
        cache_key_hash: None,
    };
    Ok(UnifiedResponse {
        id: payload["id"].as_str().map(str::to_owned),
        model: payload["model"].as_str().map(str::to_owned),
        text,
        finish_reason,
        usage,
    })
}

fn content_text(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        return text.to_owned();
    }
    value
        .as_array()
        .map(|parts| {
            parts
                .iter()
                .map(|part| content_text(&part["text"]))
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default()
}

fn usage_from_openai(value: &Value) -> Usage {
    Usage {
        input_tokens: value["prompt_tokens"]
            .as_u64()
            .or_else(|| value["input_tokens"].as_u64()),
        output_tokens: value["completion_tokens"]
            .as_u64()
            .or_else(|| value["output_tokens"].as_u64()),
        total_tokens: value["total_tokens"].as_u64(),
        cached_input_tokens: value["prompt_tokens_details"]["cached_tokens"]
            .as_u64()
            .or_else(|| value["input_tokens_details"]["cached_tokens"].as_u64())
            .or_else(|| value["cached_tokens"].as_u64()),
        cache_ratio_bps: None,
        cache_key_hash: None,
    }
}

fn parse_model_page(
    protocol: Protocol,
    body: &[u8],
) -> Result<(Vec<ModelInfo>, Option<String>, bool), ProviderError> {
    let payload: Value = serde_json::from_slice(body).map_err(|_| ProviderError::Decode)?;
    let data = payload["data"].as_array().ok_or(ProviderError::Decode)?;
    let models = data
        .iter()
        .filter_map(|item| {
            item["id"].as_str().map(|id| ModelInfo {
                id: id.to_owned(),
                display_name: item["display_name"].as_str().map(str::to_owned),
                owned_by: item["owned_by"].as_str().map(str::to_owned),
                capabilities: image_capabilities::model_capability_metadata(item),
            })
        })
        .collect();
    let has_more_field = payload["has_more"].as_bool();
    let next_cursor = payload["next_cursor"]
        .as_str()
        .or_else(|| payload["last_id"].as_str())
        .or_else(|| payload["next_page"].as_str())
        .map(str::to_owned);
    let has_more =
        has_more_field.unwrap_or(protocol == Protocol::AnthropicMessages && next_cursor.is_some());
    Ok((models, next_cursor, has_more))
}

fn append_manual_models(models: &mut Vec<ModelInfo>, manual_ids: &[String]) {
    for id in manual_ids
        .iter()
        .map(|id| id.trim())
        .filter(|id| !id.trim().is_empty())
    {
        if !models.iter().any(|model| model.id == id) {
            models.push(ModelInfo {
                id: id.to_owned(),
                display_name: None,
                owned_by: None,
                capabilities: None,
            });
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutePreview {
    pub base_url: String,
    pub completion_url: String,
    pub models_url: String,
}

impl RoutePreview {
    pub fn for_config(config: &ProviderConfig) -> Result<Self, ProviderError> {
        Ok(Self {
            base_url: normalize_base_url(&config.base_url, config.allow_insecure_http)?.to_string(),
            completion_url: resolve_url(
                &config.base_url,
                config.protocol,
                config.completion_route.as_deref(),
                config.allow_insecure_http,
            )?
            .to_string(),
            models_url: resolve_url_with_default(
                &config.base_url,
                config.models_route.as_deref(),
                Protocol::default_model_route(config.protocol),
                config.allow_insecure_http,
            )?
            .to_string(),
        })
    }
}

pub fn normalize_base_url(raw: &str, allow_insecure_http: bool) -> Result<Url, ProviderError> {
    let raw = raw.trim();
    let mut url = Url::parse(raw)
        .map_err(|_| ProviderError::InvalidUrl("base URL must be absolute".to_owned()))?;
    if !matches!(url.scheme(), "https" | "http") {
        return Err(ProviderError::InvalidUrl(
            "only http and https are supported".to_owned(),
        ));
    }
    if url.username() != ""
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(ProviderError::InvalidUrl(
            "credentials, query, and fragment are not allowed".to_owned(),
        ));
    }
    let host = url
        .host_str()
        .ok_or_else(|| ProviderError::InvalidUrl("base URL host is missing".to_owned()))?;
    if url.scheme() == "http" && !allow_insecure_http && !is_loopback_host(host) {
        return Err(ProviderError::InvalidUrl(
            "plain HTTP is only allowed for loopback or explicit local configuration".to_owned(),
        ));
    }
    let path = url.path().trim_end_matches('/').to_owned();
    url.set_path(&path);
    Ok(url)
}

fn is_loopback_host(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

fn validate_route_override(route: Option<&str>) -> Result<(), ProviderError> {
    let Some(route) = route else { return Ok(()) };
    if route.trim().is_empty()
        || route.contains("://")
        || route.contains('?')
        || route.contains('#')
        || route.contains('\\')
        || route.chars().any(char::is_whitespace)
        || route
            .split('/')
            .any(|segment| matches!(segment, "." | ".."))
        || route.chars().any(char::is_control)
    {
        return Err(ProviderError::InvalidUrl(
            "route override must be a relative path".to_owned(),
        ));
    }
    Ok(())
}

fn resolve_url(
    base: &str,
    protocol: Protocol,
    override_route: Option<&str>,
    allow_insecure_http: bool,
) -> Result<Url, ProviderError> {
    resolve_url_with_default(
        base,
        override_route,
        protocol.default_completion_route(),
        allow_insecure_http,
    )
}

fn resolve_url_with_default(
    base: &str,
    override_route: Option<&str>,
    default_route: &str,
    allow_insecure_http: bool,
) -> Result<Url, ProviderError> {
    let mut url = normalize_base_url(base, allow_insecure_http)?;
    let route = override_route.unwrap_or(default_route);
    let path = if override_route.is_some() {
        join_path(url.path(), route)
    } else {
        let base_path = url.path().trim_end_matches('/');
        let api_prefix = if base_path == "/v1" || base_path.ends_with("/v1") {
            base_path.to_owned()
        } else {
            join_path(base_path, "v1")
        };
        join_path(&api_prefix, route)
    };
    url.set_path(&path);
    Ok(url)
}

fn join_path(base: &str, route: &str) -> String {
    let base = base.trim_matches('/');
    let route = route.trim_matches('/');
    match (base.is_empty(), route.is_empty()) {
        (true, true) => "/".to_owned(),
        (true, false) => format!("/{route}"),
        (false, true) => format!("/{base}"),
        (false, false) => format!("/{base}/{route}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Router,
        body::Body,
        extract::Query,
        http::{HeaderMap, StatusCode},
        response::Response,
        routing::{get, post},
    };
    use std::{
        collections::BTreeMap,
        convert::Infallible,
        sync::atomic::{AtomicUsize, Ordering},
    };
    use tokio_stream::wrappers::ReceiverStream;

    fn config(protocol: Protocol, base_url: &str) -> ProviderConfig {
        ProviderConfig {
            id: Uuid::new_v4(),
            display_name: "test".to_owned(),
            protocol,
            base_url: base_url.to_owned(),
            credential_ref: "provider/test".to_owned(),
            completion_route: None,
            models_route: None,
            allow_insecure_http: true,
            timeout_seconds: 2,
            prompt_cache_capability: PromptCacheCapability::Disabled,
            prompt_cache_layout: PromptCacheLayout::Legacy,
            prompt_cache_scope_id: None,
            revision: 1,
        }
    }

    #[test]
    fn prompt_cache_capabilities_match_saved_model_config_names() {
        assert_eq!(
            serde_json::from_str::<PromptCacheCapability>("\"ai2api_codex\"").unwrap(),
            PromptCacheCapability::Ai2ApiCodex
        );
        assert_eq!(
            serde_json::from_str::<PromptCacheCapability>("\"ai2api_grok_cli\"").unwrap(),
            PromptCacheCapability::Ai2ApiGrokCli
        );
        assert_eq!(
            serde_json::to_string(&PromptCacheCapability::Ai2ApiCodex).unwrap(),
            "\"ai2api_codex\""
        );
        assert_eq!(
            serde_json::to_string(&PromptCacheCapability::Ai2ApiGrokCli).unwrap(),
            "\"ai2api_grok_cli\""
        );
    }

    #[tokio::test]
    async fn native_secret_writer_preserves_received_credentials_across_cache_restart() {
        let persisted = Arc::new(RwLock::new(HashMap::<String, String>::new()));
        let destination = Arc::clone(&persisted);
        let store = PlatformSecretStore::with_persistent_writer(move |reference, secret| {
            destination
                .write()
                .unwrap()
                .insert(reference.to_owned(), secret.to_owned());
            Ok(())
        });
        store
            .put("provider/synced", SecretValue::new("test-only-key"))
            .await
            .unwrap();
        drop(store);
        let restarted = PlatformSecretStore::default();
        let received = persisted
            .read()
            .unwrap()
            .get("provider/synced")
            .cloned()
            .unwrap();
        restarted
            .put_sync_secret("provider/synced", SecretValue::new(received))
            .unwrap();
        assert_eq!(
            restarted
                .get("provider/synced")
                .await
                .unwrap()
                .unwrap()
                .as_str(),
            "test-only-key"
        );
    }

    #[tokio::test]
    async fn native_secret_writer_failure_does_not_replace_the_previous_cached_key() {
        let store =
            PlatformSecretStore::with_persistent_writer(|_, _| Err(SecretStoreError::Unavailable));
        store
            .put_sync_secret("provider/synced", SecretValue::new("previous-test-key"))
            .unwrap();
        assert!(matches!(
            store
                .put("provider/synced", SecretValue::new("new-test-key"))
                .await,
            Err(SecretStoreError::Unavailable)
        ));
        assert_eq!(
            store
                .get("provider/synced")
                .await
                .unwrap()
                .unwrap()
                .as_str(),
            "previous-test-key"
        );
        assert!(
            store
                .put("", SecretValue::new("test-only-key"))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn persistent_deletion_removes_disk_and_cache_but_keeps_cache_on_failure() {
        let removed = Arc::new(RwLock::new(Vec::new()));
        let target = Arc::clone(&removed);
        let store = PlatformSecretStore::with_persistent_storage(
            |_, _| Ok(()),
            move |reference| {
                if reference == "failed" {
                    return Err(SecretStoreError::Unavailable);
                }
                target.write().unwrap().push(reference.to_owned());
                Ok(())
            },
        );
        for reference in ["removed", "failed"] {
            store
                .put(reference, SecretValue::new("fixture-secret"))
                .await
                .unwrap();
        }
        store.delete("removed").await.unwrap();
        assert!(store.get("removed").await.unwrap().is_none());
        assert_eq!(*removed.read().unwrap(), vec!["removed"]);
        assert!(store.delete("failed").await.is_err());
        assert!(store.get("failed").await.unwrap().is_some());
        assert!(store.delete("").await.is_err());
        assert_eq!(removed.read().unwrap().len(), 1);
    }

    fn request() -> ProviderRequest {
        ProviderRequest {
            model: "demo".to_owned(),
            system: Some("system".to_owned()),
            messages: vec![Message {
                role: MessageRole::User,
                content: "hello".to_owned(),
            }],
            max_tokens: Some(64),
            temperature: Some(0.2),
            reasoning_effort: Some(ReasoningEffort::High),
            response_format: Some(json!({"type":"json_object"})),
            prompt_cache: None,
        }
    }

    async fn test_server(router: Router) -> (String, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let address = listener.local_addr().expect("address");
        let handle =
            tokio::spawn(async move { axum::serve(listener, router).await.expect("server") });
        (format!("http://{address}"), handle)
    }

    fn delayed_body(first: &'static str, second: &'static str, delay: Duration) -> Body {
        let (sender, receiver) = tokio::sync::mpsc::channel(2);
        tokio::spawn(async move {
            if sender
                .send(Ok::<_, Infallible>(first.to_owned()))
                .await
                .is_err()
            {
                return;
            }
            tokio::time::sleep(delay).await;
            let _ = sender.send(Ok::<_, Infallible>(second.to_owned())).await;
        });
        Body::from_stream(ReceiverStream::new(receiver))
    }

    #[tokio::test]
    async fn chat_adapter_uses_headers_routes_and_fields() {
        let app = Router::new().route("/v1/chat/completions", post(|headers: HeaderMap, body: axum::body::Bytes| async move {
            assert_eq!(headers.get("authorization").and_then(|v| v.to_str().ok()), Some("Bearer secret-value"));
            let body: Value = serde_json::from_slice(&body).expect("json");
            assert_eq!(body["messages"][0]["role"], "system");
            assert_eq!(body["max_tokens"], 64);
            assert_eq!(body["reasoning_effort"], "high");
            axum::Json(json!({"id":"chat-1","model":"demo","choices":[{"message":{"content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":2,"completion_tokens":3,"total_tokens":5}}))
        }));
        let (base, handle) = test_server(app).await;
        let secrets = Arc::new(PlatformSecretStore::default());
        secrets
            .put("provider/test", SecretValue::new("secret-value"))
            .await
            .expect("secret");
        let client = ProviderClient::new(config(Protocol::OpenAiChatCompletions, &base), secrets)
            .expect("client");
        let result = client
            .complete(request(), &CancellationToken::new())
            .await
            .expect("response");
        assert_eq!(result.text, "ok");
        assert_eq!(result.usage.total_tokens, Some(5));
        handle.abort();
    }

    #[test]
    fn explicit_none_reasoning_is_distinct_from_omitted_effort() {
        let mut request = request();
        request.reasoning_effort = Some(ReasoningEffort::None);
        let chat = chat_body(&request, PromptCacheCapability::Disabled);
        assert_eq!(chat["reasoning_effort"], "none");
        let responses = responses_body(&request, PromptCacheCapability::Disabled);
        assert_eq!(responses["reasoning"]["effort"], "none");
    }

    #[test]
    fn prompt_cache_identity_is_scoped_to_supported_wire_protocols() {
        let mut request = request();
        let cache = PromptCacheRequest::new("renovel-pc-v2-example".to_owned());
        request.prompt_cache = Some(cache.clone());

        let chat = chat_body(&request, PromptCacheCapability::Ai2ApiCodex);
        assert_eq!(chat["metadata"]["session_id"], cache.prompt_cache_key);
        assert!(chat.get("prompt_cache_key").is_none());

        let responses = responses_body(&request, PromptCacheCapability::Ai2ApiCodex);
        assert_eq!(responses["prompt_cache_key"], cache.prompt_cache_key);
        assert_eq!(responses["metadata"]["session_id"], cache.prompt_cache_key);

        let grok_chat = chat_body(&request, PromptCacheCapability::Ai2ApiGrokCli);
        assert_eq!(grok_chat["metadata"]["session_id"], cache.prompt_cache_key);
        let grok_responses = responses_body(&request, PromptCacheCapability::Ai2ApiGrokCli);
        assert_eq!(grok_responses["prompt_cache_key"], cache.prompt_cache_key);
        assert_eq!(
            grok_responses["metadata"]["session_id"],
            cache.prompt_cache_key
        );

        let native_responses = responses_body(&request, PromptCacheCapability::OpenAiNative);
        assert_eq!(native_responses["prompt_cache_key"], cache.prompt_cache_key);
        assert!(native_responses.get("metadata").is_none());

        let disabled = chat_body(&request, PromptCacheCapability::Disabled);
        assert!(disabled.get("metadata").is_none());
        request.max_tokens = Some(4_096);
        let anthropic = anthropic_body(&request).expect("anthropic body");
        assert!(anthropic.get("prompt_cache_key").is_none());
        assert!(anthropic.get("metadata").is_none());

        assert_eq!(cache.key_hash().len(), 16);
        let debug = format!("{cache:?}");
        assert!(!debug.contains(&cache.prompt_cache_key));
        assert!(debug.contains("cache_key_hash"));
    }

    #[test]
    fn usage_keeps_cached_tokens_ratio_and_safe_key_hash() {
        let usage = usage_from_openai(&json!({
            "prompt_tokens": 100,
            "completion_tokens": 20,
            "total_tokens": 120,
            "prompt_tokens_details": {"cached_tokens": 150}
        }))
        .with_cache_context(Some(&PromptCacheRequest::new(
            "renovel-pc-v2-example".to_owned(),
        )));
        assert_eq!(usage.input_tokens, Some(100));
        assert_eq!(usage.cached_input_tokens, Some(100));
        assert_eq!(usage.cache_ratio_bps, Some(10_000));
        assert_eq!(usage.cache_key_hash.as_deref().map(str::len), Some(16));

        let missing = usage_from_openai(&json!({"prompt_tokens": 100})).with_cache_context(None);
        assert_eq!(missing.cached_input_tokens, None);
        assert_eq!(missing.cache_ratio_bps, None);
        assert_eq!(missing.cache_key_hash, None);
    }

    #[tokio::test]
    async fn responses_and_anthropic_adapters_parse_distinct_wire_shapes() {
        let app = Router::new()
            .route("/v1/responses", post(|body: axum::body::Bytes| async move {
                let value: Value = serde_json::from_slice(&body).expect("json");
                assert!(value.get("instructions").is_some());
                assert_eq!(value["max_output_tokens"], 64);
                axum::Json(json!({"id":"resp-1","model":"demo","status":"completed","output":[{"content":[{"text":"response"}]}],"usage":{"input_tokens":4,"output_tokens":5,"total_tokens":9}}))
            }))
            .route("/v1/messages", post(|headers: HeaderMap, body: axum::body::Bytes| async move {
                assert_eq!(headers.get("x-api-key").and_then(|v| v.to_str().ok()), Some("secret-value"));
                assert_eq!(headers.get("anthropic-version").and_then(|v| v.to_str().ok()), Some(DEFAULT_ANTHROPIC_VERSION));
                let value: Value = serde_json::from_slice(&body).expect("json");
                assert_eq!(value["system"], "system");
                assert_eq!(value["messages"][0]["role"], "user");
                assert_eq!(value["messages"][0]["content"], "hello");
                assert!(value.get("thinking").is_some());
                assert_eq!(value["output_config"]["effort"], "high");
                assert!(value.get("temperature").is_none());
                axum::Json(json!({"id":"msg-1","model":"demo","content":[{"type":"text","text":"anthropic"}],"stop_reason":"end_turn","usage":{"input_tokens":6,"output_tokens":7,"cache_read_input_tokens":2}}))
            }));
        let (base, handle) = test_server(app).await;
        let secrets = Arc::new(PlatformSecretStore::default());
        secrets
            .put("provider/test", SecretValue::new("secret-value"))
            .await
            .expect("secret");
        let response_client =
            ProviderClient::new(config(Protocol::OpenAiResponses, &base), secrets.clone())
                .expect("client");
        assert_eq!(
            response_client
                .complete(request(), &CancellationToken::new())
                .await
                .expect("response")
                .text,
            "response"
        );
        let anthropic_client =
            ProviderClient::new(config(Protocol::AnthropicMessages, &base), secrets)
                .expect("client");
        let mut anthropic_request = request();
        anthropic_request.max_tokens = Some(4_096);
        let anthropic_response = anthropic_client
            .complete(anthropic_request, &CancellationToken::new())
            .await
            .expect("response");
        assert_eq!(anthropic_response.text, "anthropic");
        assert_eq!(anthropic_response.usage.cached_input_tokens, Some(2));
        handle.abort();
    }

    #[tokio::test]
    async fn responses_empty_completion_retries_and_reads_output_text() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let route_attempts = Arc::clone(&attempts);
        let app = Router::new().route(
            "/v1/responses",
            post(move || {
                let attempt = route_attempts.fetch_add(1, Ordering::SeqCst);
                async move {
                    if attempt == 0 {
                        axum::Json(json!({"id":"empty-1","status":"completed","output":[]}))
                    } else {
                        axum::Json(json!({"id":"text-1","status":"completed","output":[],"output_text":"ok"}))
                    }
                }
            }),
        );
        let (base, handle) = test_server(app).await;
        let secrets = Arc::new(PlatformSecretStore::default());
        secrets
            .put("provider/test", SecretValue::new("secret-value"))
            .await
            .expect("secret");
        let client =
            ProviderClient::new(config(Protocol::OpenAiResponses, &base), secrets).expect("client");
        let response = client
            .complete(request(), &CancellationToken::new())
            .await
            .expect("response");
        assert_eq!(response.text, "ok");
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        handle.abort();
    }

    #[tokio::test]
    async fn completion_retries_gateway_timeout_before_returning_success() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let route_attempts = Arc::clone(&attempts);
        let app = Router::new().route(
            "/v1/chat/completions",
            post(move || {
                let attempt = route_attempts.fetch_add(1, Ordering::SeqCst);
                async move {
                    let (status, body) = if attempt == 0 {
                        (
                            StatusCode::from_u16(524).expect("gateway timeout"),
                            r#"{"error":"upstream timeout"}"#,
                        )
                    } else {
                        (
                            StatusCode::OK,
                            r#"{"id":"retry-success","model":"demo","choices":[{"message":{"content":"ok"},"finish_reason":"stop"}]}"#,
                        )
                    };
                    Response::builder()
                        .status(status)
                        .header("content-type", "application/json")
                        .body(Body::from(body))
                        .expect("response")
                }
            }),
        );
        let (base, handle) = test_server(app).await;
        let secrets = Arc::new(PlatformSecretStore::default());
        secrets
            .put("provider/test", SecretValue::new("secret-value"))
            .await
            .expect("secret");
        let client = ProviderClient::new(config(Protocol::OpenAiChatCompletions, &base), secrets)
            .expect("client");
        let response = client
            .complete(request(), &CancellationToken::new())
            .await
            .expect("transient gateway timeout should recover");
        assert_eq!(response.text, "ok");
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        handle.abort();
    }

    #[test]
    fn transient_completion_errors_are_limited_to_gateway_and_transport_failures() {
        assert!(is_transient_completion_error(&ProviderError::Server {
            status: 524
        }));
        assert!(is_transient_completion_error(
            &ProviderError::TransportDetail {
                reason: "请求连接中断",
            }
        ));
        assert!(!is_transient_completion_error(&ProviderError::Unauthorized));
        assert!(!is_transient_completion_error(&ProviderError::Server {
            status: 400
        }));
    }

    #[tokio::test]
    async fn model_pagination_deduplicates_and_detects_cursor_loops() {
        let app = Router::new().route(
            "/v1/models",
            get(|query: Query<BTreeMap<String, String>>| async move {
                match query.get("after").map(String::as_str) {
                    None => axum::Json(
                        json!({"data":[{"id":"a"},{"id":"a"}],"has_more":true,"next_cursor":"one"}),
                    ),
                    Some("one") => axum::Json(json!({"data":[{"id":"b"}],"has_more":false})),
                    _ => {
                        axum::Json(json!({"data":[{"id":"a"}],"has_more":true,"next_cursor":"one"}))
                    }
                }
            }),
        );
        let (base, handle) = test_server(app).await;
        let secrets = Arc::new(PlatformSecretStore::default());
        secrets
            .put("provider/test", SecretValue::new("x"))
            .await
            .expect("secret");
        let client =
            ProviderClient::new(config(Protocol::OpenAiResponses, &base), secrets).expect("client");
        let models = client.list_models().await.expect("models");
        assert_eq!(
            models
                .iter()
                .map(|model| model.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b"]
        );
        handle.abort();

        let loop_app = Router::new().route(
            "/v1/models",
            get(|| async {
                axum::Json(json!({"data":[{"id":"a"}],"has_more":true,"next_cursor":"same"}))
            }),
        );
        let (loop_base, loop_handle) = test_server(loop_app).await;
        let secrets = Arc::new(PlatformSecretStore::default());
        secrets
            .put("provider/test", SecretValue::new("x"))
            .await
            .expect("secret");
        let client = ProviderClient::new(config(Protocol::OpenAiResponses, &loop_base), secrets)
            .expect("client");
        assert!(matches!(
            client.list_models().await,
            Err(ProviderError::PaginationLoop)
        ));
        loop_handle.abort();
    }

    #[tokio::test]
    async fn errors_timeout_cancellation_and_manual_fallback_are_safe() {
        let app = Router::new()
            .route(
                "/v1/models",
                get(|| async { (StatusCode::UNAUTHORIZED, Body::from("secret-value")) }),
            )
            .route(
                "/v1/models/forbidden",
                get(|| async { (StatusCode::FORBIDDEN, Body::from("secret-value")) }),
            )
            .route(
                "/v1/models/rate",
                get(|| async {
                    (
                        StatusCode::TOO_MANY_REQUESTS,
                        [("retry-after", "3")],
                        Body::from("secret-value"),
                    )
                }),
            )
            .route(
                "/v1/models/server",
                get(|| async { (StatusCode::SERVICE_UNAVAILABLE, Body::from("secret-value")) }),
            )
            .route(
                "/v1/models/gateway-timeout",
                get(|| async {
                    (
                        StatusCode::from_u16(524).expect("status"),
                        Body::from("secret-value"),
                    )
                }),
            )
            .route(
                "/v1/chat/completions",
                post(|| async {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    Response::new(Body::empty())
                }),
            );
        let (base, handle) = test_server(app).await;
        let secrets = Arc::new(PlatformSecretStore::default());
        secrets
            .put("provider/test", SecretValue::new("secret-value"))
            .await
            .expect("secret");
        let mut cfg = config(Protocol::OpenAiChatCompletions, &base);
        cfg.timeout_seconds = 1;
        let client = ProviderClient::new(cfg, secrets).expect("client");
        assert!(matches!(
            client.list_models().await,
            Err(ProviderError::Unauthorized)
        ));
        let mut forbidden = config(Protocol::OpenAiChatCompletions, &base);
        forbidden.models_route = Some("v1/models/forbidden".to_owned());
        let forbidden_client =
            ProviderClient::new(forbidden, client.secrets.clone()).expect("client");
        assert!(matches!(
            forbidden_client.list_models().await,
            Err(ProviderError::Forbidden)
        ));
        let mut rate = config(Protocol::OpenAiChatCompletions, &base);
        rate.models_route = Some("v1/models/rate".to_owned());
        let rate_client = ProviderClient::new(rate, client.secrets.clone()).expect("client");
        assert!(matches!(
            rate_client.list_models().await,
            Err(ProviderError::RateLimited {
                retry_after_seconds: Some(3)
            })
        ));
        let mut server = config(Protocol::OpenAiChatCompletions, &base);
        server.models_route = Some("v1/models/server".to_owned());
        let server_client = ProviderClient::new(server, client.secrets.clone()).expect("client");
        assert!(matches!(
            server_client.list_models().await,
            Err(ProviderError::Server { status: 503 })
        ));
        let mut gateway_timeout = config(Protocol::OpenAiChatCompletions, &base);
        gateway_timeout.models_route = Some("v1/models/gateway-timeout".to_owned());
        let gateway_timeout_client =
            ProviderClient::new(gateway_timeout, client.secrets.clone()).expect("client");
        let gateway_error = gateway_timeout_client
            .list_models()
            .await
            .expect_err("gateway timeout");
        assert!(matches!(
            gateway_error,
            ProviderError::Server { status: 524 }
        ));
        assert_eq!(
            gateway_error.safe_summary(),
            "上游网关超时（HTTP 524）：提供商未在网关期限内返回响应"
        );
        assert!(!gateway_error.safe_summary().contains("secret-value"));
        assert!(matches!(
            client.complete(request(), &CancellationToken::new()).await,
            Err(ProviderError::Timeout)
        ));
        let cancellation = CancellationToken::new();
        let cancellation_trigger = cancellation.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            cancellation_trigger.cancel();
        });
        assert!(matches!(
            client.complete(request(), &cancellation).await,
            Err(ProviderError::Cancelled)
        ));
        let discovery = client
            .discover_models(&["manual-model".to_owned()])
            .await
            .expect("manual");
        assert_eq!(discovery.status, DiscoveryStatus::ManualOnly);
        assert_eq!(discovery.models[0].id, "manual-model");
        let debug = format!("{:?}", SecretValue::new("secret-value"));
        assert!(!debug.contains("secret-value"));
        handle.abort();
    }

    #[tokio::test]
    async fn response_body_uses_same_deadline_and_cancellation() {
        let app = Router::new()
            .route(
                "/v1/chat/completions/body-timeout",
                post(|| async {
                    Response::new(delayed_body(
                        r#"{"id":"delayed","choices":[{"message":{"content":"partial"}}]}"#,
                        "",
                        Duration::from_millis(1_250),
                    ))
                }),
            )
            .route(
                "/v1/models/body-timeout",
                get(|| async {
                    Response::new(delayed_body(
                        r#"{"data":["#,
                        r#"{"id":"demo"}]}"#,
                        Duration::from_millis(1_250),
                    ))
                }),
            )
            .route(
                "/v1/chat/completions/body-cancel",
                post(|| async {
                    Response::new(delayed_body(
                        r#"{"id":"delayed","choices":[{"message":{"content":"partial"}}]}"#,
                        "",
                        Duration::from_secs(5),
                    ))
                }),
            );
        let (base, handle) = test_server(app).await;
        let secrets = Arc::new(PlatformSecretStore::default());
        secrets
            .put("provider/test", SecretValue::new("secret-value"))
            .await
            .expect("secret");

        let mut completion_config = config(Protocol::OpenAiChatCompletions, &base);
        completion_config.completion_route = Some("v1/chat/completions/body-timeout".to_owned());
        completion_config.timeout_seconds = 1;
        let completion_client =
            ProviderClient::new(completion_config, secrets.clone()).expect("client");
        assert!(matches!(
            completion_client
                .complete(request(), &CancellationToken::new())
                .await,
            Err(ProviderError::Timeout)
        ));

        let mut models_config = config(Protocol::OpenAiChatCompletions, &base);
        models_config.models_route = Some("v1/models/body-timeout".to_owned());
        models_config.timeout_seconds = 1;
        let models_client = ProviderClient::new(models_config, secrets.clone()).expect("client");
        assert!(matches!(
            models_client.list_models().await,
            Err(ProviderError::Timeout)
        ));

        let mut cancellation_config = config(Protocol::OpenAiChatCompletions, &base);
        cancellation_config.completion_route = Some("v1/chat/completions/body-cancel".to_owned());
        cancellation_config.timeout_seconds = 10;
        let cancellation_client =
            ProviderClient::new(cancellation_config, secrets).expect("client");
        let cancellation = CancellationToken::new();
        let cancellation_trigger = cancellation.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(40)).await;
            cancellation_trigger.cancel();
        });
        assert!(matches!(
            cancellation_client.complete(request(), &cancellation).await,
            Err(ProviderError::Cancelled)
        ));
        handle.abort();
    }

    #[test]
    fn model_refusal_is_distinct_from_gateway_timeout() {
        let refusal = parse_chat_response(json!({
            "choices": [{"message": {"refusal": "blocked"}}]
        }))
        .expect_err("refusal");
        assert!(matches!(refusal, ProviderError::Refused));
        assert_eq!(refusal.safe_summary(), "provider refused to return content");
        assert_ne!(
            refusal.safe_summary(),
            "上游网关超时（HTTP 524）：提供商未在网关期限内返回响应"
        );
    }

    #[test]
    fn transport_detail_is_safe_and_distinct_from_refusal() {
        let transport = ProviderError::TransportDetail {
            reason: "响应体读取失败",
        };
        assert_eq!(transport.safe_summary(), "提供商连接失败：响应体读取失败");
        assert!(!transport.safe_summary().contains("http"));
        assert_ne!(
            transport.safe_summary(),
            "provider refused to return content"
        );
    }

    #[test]
    fn url_resolution_normalizes_v1_and_rejects_unsafe_targets() {
        let provider = config(Protocol::OpenAiResponses, "https://api.example.test/");
        let preview = RoutePreview::for_config(&provider).expect("preview");
        assert_eq!(
            preview.completion_url,
            "https://api.example.test/v1/responses"
        );
        assert_eq!(preview.models_url, "https://api.example.test/v1/models");
        let provider = config(
            Protocol::OpenAiResponses,
            "https://gateway.example.test/proxy/v1/",
        );
        let preview = RoutePreview::for_config(&provider).expect("preview");
        assert_eq!(
            preview.completion_url,
            "https://gateway.example.test/proxy/v1/responses"
        );
        assert!(normalize_base_url("https://user:pass@example.test", false).is_err());
        assert!(normalize_base_url("http://example.test", false).is_err());
        assert!(normalize_base_url("http://localhost:8080", false).is_ok());
        assert!(validate_route_override(Some("../private")).is_err());
        assert_eq!(
            serde_json::to_string(&Protocol::OpenAiChatCompletions).expect("protocol JSON"),
            "\"openai_chat_completions\""
        );
    }

    #[tokio::test]
    async fn provider_crud_uses_revisions_and_cas() {
        let repository = InMemoryProviderRepository::default();
        let input = ProviderInput {
            display_name: "Demo".to_owned(),
            protocol: Protocol::OpenAiResponses,
            base_url: "https://example.test".to_owned(),
            credential_ref: "provider/demo".to_owned(),
            completion_route: None,
            models_route: None,
            allow_insecure_http: false,
            timeout_seconds: 300,
            prompt_cache_capability: PromptCacheCapability::Disabled,
            prompt_cache_layout: PromptCacheLayout::Legacy,
            prompt_cache_scope_id: None,
        };
        let provider = repository.create(input.clone()).await.expect("create");
        assert_eq!(provider.revision, 1);
        assert!(matches!(
            repository.update(provider.id, 0, input.clone()).await,
            Err(ProviderStoreError::RevisionConflict { .. })
        ));
        let updated = repository
            .update(provider.id, 1, input)
            .await
            .expect("update");
        assert_eq!(updated.revision, 2);
        repository.delete(provider.id, 2).await.expect("delete");
        assert!(matches!(
            repository.get(provider.id).await,
            Err(ProviderStoreError::NotFound(_))
        ));
    }
}
