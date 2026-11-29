//! OpenAI Images transport. A submitted image request is never automatically retried.

use std::{
    collections::HashMap,
    fmt,
    io::Cursor,
    net::IpAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use image::{
    ImageDecoder, ImageFormat, ImageReader, Limits, Rgb, RgbImage, codecs::jpeg::JpegEncoder,
};
use reqwest::{Client, Response, Url, header, multipart};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;
use tokio_util::sync::CancellationToken;

use crate::{
    ImageCapability, ModelInfo, Protocol, ProviderClient, ProviderConfig, ProviderError,
    SecretStore, await_with_deadline, filter_image_models, image_capability, normalize_base_url,
    resolve_url_with_default, validate_route_override,
};

pub const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
pub const MAX_TOTAL_REFERENCE_BYTES: usize = 200 * 1024 * 1024;
const MAX_RESPONSE_BYTES: usize = MAX_IMAGE_BYTES * 4 / 3 + 1024 * 1024;
const MAX_PIXELS: u64 = 32_000_000;

mod jobs;
pub use jobs::{ImageCheckpoint, ImageJobsCapability};
type ResultObserver<'a> = Option<&'a (dyn Fn(&str) -> Result<(), ImageError> + Send + Sync)>;

#[derive(Debug, Error)]
pub enum ImageError {
    #[error("{}", .0.summary)]
    Detailed(Box<crate::ImageFailure>),
    #[error("{0}")]
    Provider(#[from] ProviderError),
    #[error("image is invalid: {0}")]
    InvalidImage(String),
    #[error(
        "the submitted image request has an unknown outcome ({reason}); do not automatically resubmit"
    )]
    UnknownOutcome { reason: &'static str },
    #[error("the provider returned an image result but it could not be saved: {0}")]
    OutputUnavailable(String),
}

impl ImageError {
    pub fn safe_summary(&self) -> String {
        self.detail().summary
    }

    pub fn detail(&self) -> crate::ImageFailure {
        use crate::ImageFailure;
        match self {
            Self::Detailed(detail) => *detail.clone(),
            Self::Provider(error) => crate::image_errors::provider_detail(error),
            Self::InvalidImage(_) => {
                ImageFailure::local("invalid_input", "prepare", "not_started", "fix_input", 0)
            }
            Self::UnknownOutcome { reason } => {
                ImageFailure::local(reason, "wait_response", "unknown", "verify", 0)
            }
            Self::OutputUnavailable(_) => {
                ImageFailure::local("image_response_invalid", "decode", "unknown", "verify", 0)
            }
        }
    }

    pub fn is_unknown_outcome(&self) -> bool {
        self.detail().uncertain()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageGenerationRequest {
    pub model: String,
    pub prompt: String,
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
}

#[derive(Clone)]
pub struct ImageReference {
    pub filename: String,
    pub bytes: Vec<u8>,
}

impl fmt::Debug for ImageReference {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ImageReference")
            .field("byte_len", &self.bytes.len())
            .finish()
    }
}

#[derive(Debug, Clone)]
pub struct ImageEditRequest {
    pub model: String,
    pub prompt: String,
    pub size: Option<String>,
    pub resolution: Option<String>,
    pub references: Vec<ImageReference>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageMetadata {
    pub media_type: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone)]
pub struct GeneratedImage {
    pub bytes: Vec<u8>,
    pub media_type: String,
    pub width: u32,
    pub height: u32,
    pub revised_prompt: Option<String>,
}

impl fmt::Debug for GeneratedImage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GeneratedImage")
            .field("byte_len", &self.bytes.len())
            .field("media_type", &self.media_type)
            .field("width", &self.width)
            .field("height", &self.height)
            .finish()
    }
}

#[derive(Debug, Clone)]
pub struct ImageResult {
    pub images: Vec<GeneratedImage>,
}

/// Decode the actual file with bounded allocations; extensions and MIME claims
/// are never used to infer type or dimensions.
pub fn inspect_image(bytes: &[u8]) -> Result<ImageMetadata, ImageError> {
    decode_image(bytes).map(|(metadata, _)| metadata)
}

/// Produce a bounded preview without changing the stored original. Decoding
/// uses the same file-format and allocation limits as generation output.
pub fn image_thumbnail(bytes: &[u8], max_edge: u32) -> Result<Vec<u8>, ImageError> {
    if !(1..=1024).contains(&max_edge) {
        return Err(ImageError::InvalidImage(
            "thumbnail edge must be from 1 to 1024 pixels".to_owned(),
        ));
    }
    let (metadata, decoded) = decode_image(bytes)?;
    let thumbnail = if metadata.width > max_edge || metadata.height > max_edge {
        decoded.thumbnail(max_edge, max_edge)
    } else {
        decoded
    };
    let mut output = Cursor::new(Vec::new());
    thumbnail
        .write_to(&mut output, ImageFormat::Png)
        .map_err(|_| ImageError::InvalidImage("thumbnail could not be encoded".to_owned()))?;
    Ok(output.into_inner())
}

/// Prepare a compatible RGB JPEG for video uploads and vision prompts. The
/// stored asset keeps its original bytes, dimensions and format.
pub fn video_frame_jpeg(bytes: &[u8], max_edge: u32) -> Result<Vec<u8>, ImageError> {
    let (_, mut image) = decode_image(bytes)?;
    if let Ok(mut decoder) = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(image::ImageError::IoError)
        .and_then(ImageReader::into_decoder)
        && let Ok(orientation) = decoder.orientation()
    {
        image.apply_orientation(orientation);
    }
    if image.width().max(image.height()) > max_edge {
        image = image.thumbnail(max_edge, max_edge);
    }
    let rgb = if image.color().has_alpha() {
        let rgba = image.to_rgba8();
        RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
            let [red, green, blue, alpha] = rgba.get_pixel(x, y).0;
            let alpha = u16::from(alpha);
            Rgb([red, green, blue].map(|channel| {
                ((u16::from(channel) * alpha + 255 * (255 - alpha) + 127) / 255) as u8
            }))
        })
    } else {
        image.into_rgb8()
    };
    let mut output = Vec::new();
    JpegEncoder::new_with_quality(&mut output, 88)
        .encode_image(&rgb)
        .map_err(|_| ImageError::InvalidImage("首帧无法转换为 JPEG".into()))?;
    Ok(output)
}

fn decode_image(bytes: &[u8]) -> Result<(ImageMetadata, image::DynamicImage), ImageError> {
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
        return Err(ImageError::InvalidImage(
            "each image must contain 1 byte to 20 MiB".to_owned(),
        ));
    }
    let format = image::guess_format(bytes)
        .map_err(|_| ImageError::InvalidImage("unknown file signature".to_owned()))?;
    let media_type = match format {
        ImageFormat::Png => "image/png",
        ImageFormat::Jpeg => "image/jpeg",
        ImageFormat::WebP => "image/webp",
        _ => {
            return Err(ImageError::InvalidImage(
                "only PNG, JPEG and WebP are accepted".to_owned(),
            ));
        }
    };
    let reader = ImageReader::with_format(Cursor::new(bytes), format);
    let (width, height) = reader
        .into_dimensions()
        .map_err(|_| ImageError::InvalidImage("invalid image dimensions".to_owned()))?;
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(ImageError::InvalidImage(
            "image dimensions exceed the decoding limit".to_owned(),
        ));
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader
        .decode()
        .map_err(|_| ImageError::InvalidImage("image cannot be decoded".to_owned()))?;
    Ok((
        ImageMetadata {
            media_type: media_type.to_owned(),
            width,
            height,
        },
        decoded,
    ))
}

pub struct ImageClient<S> {
    config: ProviderConfig,
    secrets: Arc<S>,
    http: Client,
    edit_route: Option<String>,
    capabilities: HashMap<String, ImageCapability>,
    #[cfg(test)]
    allow_test_jobs: bool,
}

impl<S: SecretStore + 'static> ImageClient<S> {
    pub fn new(config: ProviderConfig, secrets: Arc<S>) -> Result<Self, ProviderError> {
        config.validate()?;
        if config.protocol != Protocol::OpenAiImages {
            return Err(ProviderError::InvalidRequest(
                "ImageClient requires openai_images protocol".to_owned(),
            ));
        }
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| ProviderError::Transport)?;
        Ok(Self {
            config,
            secrets,
            http,
            edit_route: None,
            capabilities: HashMap::new(),
            #[cfg(test)]
            allow_test_jobs: false,
        })
    }

    /// `ProviderConfig.completion_route` is the optional generations override.
    pub fn with_edit_route(mut self, route: Option<String>) -> Result<Self, ProviderError> {
        validate_route_override(route.as_deref())?;
        self.edit_route = route;
        Ok(self)
    }

    /// Explicitly saved/manual capabilities may extend discovery. This must be
    /// supplied by the trusted model configuration, never an arbitrary job body.
    pub fn with_capability(mut self, capability: ImageCapability) -> Self {
        for id in [
            Some(capability.model_id.clone()),
            capability.generation_model_id.clone(),
            capability.edit_model_id.clone(),
        ]
        .into_iter()
        .flatten()
        {
            self.capabilities.insert(id, capability.clone());
        }
        self
    }

    pub async fn list_models(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<Vec<ModelInfo>, ProviderError> {
        let client = ProviderClient::with_http_client(
            self.config.clone(),
            Arc::clone(&self.secrets),
            self.http.clone(),
        )?;
        client
            .list_models_with_cancellation(cancellation)
            .await
            .map(filter_image_models)
    }

    /// A connection probe only lists models. It never invokes a billed image or
    /// text generation endpoint, including when the catalog is empty or invalid.
    pub async fn test_connection(
        &self,
        model: &str,
        cancellation: &CancellationToken,
    ) -> Result<ImageCapability, ProviderError> {
        let models = self.list_models(cancellation).await?;
        let model = models
            .iter()
            .find(|item| item.id == model)
            .ok_or(ProviderError::ModelNotFound)?;
        image_capability(&model.id, model.capabilities.as_ref()).ok_or(ProviderError::ModelNotFound)
    }

    pub async fn generate(
        &self,
        request: ImageGenerationRequest,
        cancellation: &CancellationToken,
    ) -> Result<ImageResult, ImageError> {
        self.generate_observed(request, cancellation, None).await
    }

    async fn generate_observed(
        &self,
        request: ImageGenerationRequest,
        cancellation: &CancellationToken,
        observer: ResultObserver<'_>,
    ) -> Result<ImageResult, ImageError> {
        let capability = self.resolve_capability(&request.model)?;
        validate_prompt_and_size(
            &request.model,
            &request.prompt,
            request.size.as_deref(),
            &capability,
            false,
        )?;
        let fields = image_output_fields(
            &capability,
            request.size.as_deref(),
            request.resolution.as_deref(),
        )?;
        let secret = self.secret(cancellation).await?;
        let url = resolve_url_with_default(
            &self.config.base_url,
            self.config.completion_route.as_deref(),
            "images/generations",
            self.config.allow_insecure_http,
        )?;
        let mut body = json!({"model":request.model,"prompt":request.prompt,"n":1,"response_format":"b64_json"});
        for (field, value) in fields {
            body[field] = Value::String(value);
        }
        let builder = self.http.post(url).bearer_auth(secret.as_str()).json(&body);
        self.submit(builder, cancellation, observer).await
    }

    pub async fn edit(
        &self,
        request: ImageEditRequest,
        cancellation: &CancellationToken,
    ) -> Result<ImageResult, ImageError> {
        self.edit_observed(request, cancellation, None).await
    }

    async fn edit_observed(
        &self,
        request: ImageEditRequest,
        cancellation: &CancellationToken,
        observer: ResultObserver<'_>,
    ) -> Result<ImageResult, ImageError> {
        let capability = self.resolve_capability(&request.model)?;
        validate_prompt_and_size(
            &request.model,
            &request.prompt,
            request.size.as_deref(),
            &capability,
            true,
        )?;
        if request.references.is_empty()
            || request.references.len() > capability.max_references.min(16)
        {
            return Err(ProviderError::InvalidRequest(format!(
                "this model requires 1 to {} reference images",
                capability.max_references.min(16)
            ))
            .into());
        }
        let total = request
            .references
            .iter()
            .try_fold(0usize, |total, image| total.checked_add(image.bytes.len()));
        if total.is_none_or(|total| total > MAX_TOTAL_REFERENCE_BYTES) {
            return Err(ImageError::InvalidImage(
                "reference images exceed the 200 MiB total limit".to_owned(),
            ));
        }
        let mut form = multipart::Form::new()
            .text("model", request.model)
            .text("prompt", request.prompt)
            .text("n", "1")
            .text("response_format", "b64_json");
        for (field, value) in image_output_fields(
            &capability,
            request.size.as_deref(),
            request.resolution.as_deref(),
        )? {
            form = form.text(field, value);
        }
        for (index, reference) in request.references.into_iter().enumerate() {
            let metadata = inspect_image(&reference.bytes)?;
            if !capability
                .accepted_media_types
                .contains(&metadata.media_type)
            {
                return Err(ImageError::InvalidImage(
                    "reference format is unsupported by this model".to_owned(),
                ));
            }
            let extension = match metadata.media_type.as_str() {
                "image/jpeg" => "jpg",
                "image/webp" => "webp",
                _ => "png",
            };
            let part = multipart::Part::bytes(reference.bytes)
                .file_name(format!("reference-{}.{}", index + 1, extension))
                .mime_str(&metadata.media_type)
                .map_err(|_| ImageError::InvalidImage("unsupported MIME type".to_owned()))?;
            form = form.part("image[]", part);
        }
        let secret = self.secret(cancellation).await?;
        let url = resolve_url_with_default(
            &self.config.base_url,
            self.edit_route.as_deref(),
            "images/edits",
            self.config.allow_insecure_http,
        )?;
        self.submit(
            self.http
                .post(url)
                .bearer_auth(secret.as_str())
                .multipart(form),
            cancellation,
            observer,
        )
        .await
    }

    fn resolve_capability(&self, model: &str) -> Result<ImageCapability, ProviderError> {
        self.capabilities
            .get(model)
            .cloned()
            .or_else(|| image_capability(model, None))
            .ok_or_else(|| {
                ProviderError::InvalidRequest(
                    "image model capabilities must be explicitly configured".to_owned(),
                )
            })
    }

    async fn secret(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<crate::SecretValue, ProviderError> {
        if cancellation.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        self.secrets
            .get(&self.config.credential_ref)
            .await
            .map_err(|_| ProviderError::SecretStore)?
            .ok_or(ProviderError::MissingCredential)
    }

    async fn submit(
        &self,
        builder: reqwest::RequestBuilder,
        cancellation: &CancellationToken,
        observer: ResultObserver<'_>,
    ) -> Result<ImageResult, ImageError> {
        if cancellation.is_cancelled() {
            return Err(ProviderError::Cancelled.into());
        }
        // From this point onward even a broken connection cannot prove that the
        // provider did not accept the task. There is deliberately no retry loop.
        let deadline = Instant::now() + self.config.timeout();
        let response = await_with_deadline(builder.send(), deadline, cancellation)
            .await
            .map_err(submitted_error)?;
        if !response.status().is_success() {
            return Err(crate::image_errors::response_error(
                response,
                "wait_response",
                self.config.timeout_seconds,
                cancellation,
            )
            .await);
        }
        let bytes = read_limited(response, MAX_RESPONSE_BYTES, deadline, cancellation).await?;
        let payload: Value = serde_json::from_slice(&bytes)
            .map_err(|_| ImageError::OutputUnavailable("response was not valid JSON".to_owned()))?;
        let data = payload
            .get("data")
            .and_then(Value::as_array)
            .filter(|data| data.len() == 1)
            .ok_or_else(|| {
                ImageError::OutputUnavailable("expected exactly one image result".to_owned())
            })?;
        let item = &data[0];
        let bytes = match (
            item.get("b64_json").and_then(Value::as_str),
            item.get("url").and_then(Value::as_str),
        ) {
            (Some(encoded), _) => STANDARD
                .decode(encoded)
                .map_err(|_| ImageError::OutputUnavailable("invalid base64 image".to_owned()))?,
            (None, Some(url)) => {
                if let Some(observer) = observer {
                    observer(url)?;
                }
                self.download(url, deadline, cancellation).await?
            }
            _ => {
                return Err(ImageError::OutputUnavailable(
                    "response contained no image".to_owned(),
                ));
            }
        };
        if cancellation.is_cancelled() {
            return Err(ImageError::UnknownOutcome {
                reason: "cancelled_after_send",
            });
        }
        let metadata = inspect_image(&bytes)
            .map_err(|error| ImageError::OutputUnavailable(error.safe_summary()))?;
        Ok(ImageResult {
            images: vec![GeneratedImage {
                bytes,
                media_type: metadata.media_type,
                width: metadata.width,
                height: metadata.height,
                revised_prompt: item
                    .get("revised_prompt")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            }],
        })
    }

    async fn download(
        &self,
        raw_url: &str,
        deadline: Instant,
        cancellation: &CancellationToken,
    ) -> Result<Vec<u8>, ImageError> {
        let mut url = Url::parse(raw_url).map_err(|_| output_error("invalid result URL"))?;
        let base = normalize_base_url(&self.config.base_url, self.config.allow_insecure_http)?;
        for redirect in 0..=3 {
            let client = download_client(&url, &base, deadline, cancellation).await?;
            // Never forward the API credential to output or redirect URLs.
            let response =
                await_with_deadline(client.get(url.clone()).send(), deadline, cancellation)
                    .await
                    .map_err(submitted_error)?;
            if response.status().is_redirection() {
                if redirect == 3 {
                    return Err(output_error("too many image redirects"));
                }
                let location = response
                    .headers()
                    .get(header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or_else(|| output_error("image redirect has no location"))?;
                url = url
                    .join(location)
                    .map_err(|_| output_error("invalid image redirect"))?;
                continue;
            }
            if !response.status().is_success() {
                return Err(crate::image_errors::response_error(
                    response,
                    "result_download",
                    self.config.timeout_seconds,
                    cancellation,
                )
                .await);
            }
            return read_limited(response, MAX_IMAGE_BYTES, deadline, cancellation).await;
        }
        Err(output_error("image download did not finish"))
    }
}

/// Resolve both JSON and multipart fields before submitting. Native-pixel tiers
/// also select an explicit preset when callers omit size, so upstream defaults
/// cannot silently override the selected tier.
fn image_output_fields(
    capability: &ImageCapability,
    size: Option<&str>,
    resolution: Option<&str>,
) -> Result<Vec<(&'static str, String)>, ProviderError> {
    let option = capability
        .selected_resolution(size, resolution)
        .map_err(ProviderError::InvalidRequest)?;
    let mut fields = Vec::new();
    if let Some(option) = option
        && let Some(parameter) = capability
            .resolution
            .as_ref()
            .and_then(|r| r.parameter.wire_name())
    {
        fields.push((parameter, option.value.clone()));
    }
    if let Some(size) =
        size.or_else(|| option.and_then(|o| o.sizes.as_ref()?.first().map(String::as_str)))
    {
        fields.push((
            "size",
            size_within_resolution_tier(capability, size, option.map(|o| o.value.as_str())),
        ));
    }
    Ok(fields)
}

fn size_within_resolution_tier(
    capability: &ImageCapability,
    size: &str,
    resolution: Option<&str>,
) -> String {
    // A2E bills the higher of the requested tier and that inferred from the
    // short edge. A ratio preset must not silently raise the selected tier.
    let capped = capability
        .profile
        .as_ref()
        .is_some_and(|profile| matches!(profile.model.as_str(), "a2e" | "z-image-turbo"));
    let dimensions = size
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)));
    if capped
        && let Some(limit) = resolution.and_then(renovel_capabilities::images::resolution_rank)
        && let Some((width, height)) = dimensions
    {
        let short = width.min(height);
        if short > limit {
            return format!(
                "{}x{}",
                u64::from(width) * u64::from(limit) / u64::from(short),
                u64::from(height) * u64::from(limit) / u64::from(short)
            );
        }
    }
    size.to_owned()
}

fn validate_prompt_and_size(
    model: &str,
    prompt: &str,
    size: Option<&str>,
    capability: &ImageCapability,
    editing: bool,
) -> Result<(), ProviderError> {
    let expected = if editing {
        &capability.edit_model_id
    } else {
        &capability.generation_model_id
    };
    if expected.as_deref() != Some(model) {
        return Err(ProviderError::InvalidRequest(
            "selected model is not bound to this image operation".to_owned(),
        ));
    }
    if prompt.trim().is_empty() || prompt.chars().count() > 64_000 {
        return Err(ProviderError::InvalidRequest(
            "image prompt must contain 1 to 64000 characters".to_owned(),
        ));
    }
    if let Some(size) = size {
        if !capability.sizes.iter().any(|preset| preset.size == size) {
            return Err(ProviderError::InvalidRequest(
                "selected size is unsupported by this model".to_owned(),
            ));
        }
    }
    Ok(())
}

fn submitted_error(error: ProviderError) -> ImageError {
    match error {
        ProviderError::Timeout => ImageError::UnknownOutcome {
            reason: "timed_out_after_send",
        },
        ProviderError::Cancelled => ImageError::UnknownOutcome {
            reason: "cancelled_after_send",
        },
        ProviderError::Transport | ProviderError::TransportDetail { .. } => {
            ImageError::UnknownOutcome {
                reason: "connection_lost_after_send",
            }
        }
        other => ImageError::Provider(other),
    }
}

fn output_error(message: &str) -> ImageError {
    ImageError::OutputUnavailable(message.to_owned())
}

async fn read_limited(
    mut response: Response,
    limit: usize,
    deadline: Instant,
    cancellation: &CancellationToken,
) -> Result<Vec<u8>, ImageError> {
    let started = Instant::now();
    let timeout = deadline
        .saturating_duration_since(started)
        .as_secs()
        .saturating_add(1);
    if response
        .content_length()
        .is_some_and(|length| length > limit as u64)
    {
        return Err(output_error("image response exceeds the byte limit"));
    }
    let mut result = Vec::new();
    loop {
        let chunk = match await_with_deadline(response.chunk(), deadline, cancellation).await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(error) => {
                let mut detail = submitted_error(error).detail();
                detail.client_stage = "response_body".into();
                detail.received_bytes = result.len();
                detail.elapsed_millis = started.elapsed().as_millis() as u64;
                detail.timeout_seconds = timeout;
                return Err(ImageError::Detailed(Box::new(detail)));
            }
        };
        if chunk.len() > limit.saturating_sub(result.len()) {
            return Err(output_error("image response exceeds the byte limit"));
        }
        result.extend_from_slice(&chunk);
    }
    Ok(result)
}

async fn download_client(
    url: &Url,
    base: &Url,
    deadline: Instant,
    cancellation: &CancellationToken,
) -> Result<Client, ImageError> {
    let same_origin = url.origin() == base.origin();
    if !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || (url.scheme() != "https" && !(same_origin && url.scheme() == "http"))
    {
        return Err(output_error(
            "image URLs must use HTTPS without embedded credentials",
        ));
    }
    let host = url
        .host_str()
        .ok_or_else(|| output_error("image URL has no host"))?;
    let port = url
        .port_or_known_default()
        .ok_or_else(|| output_error("image URL has no port"))?;
    let remaining = deadline.saturating_duration_since(Instant::now());
    let addresses = tokio::select! {
        _ = cancellation.cancelled() => return Err(ImageError::UnknownOutcome { reason: "cancelled_after_send" }),
        result = tokio::time::timeout(remaining, tokio::net::lookup_host((host, port))) => {
            result.map_err(|_| ImageError::UnknownOutcome { reason: "timed_out_after_send" })?
                .map_err(|_| output_error("image host could not be resolved"))?.collect::<Vec<_>>()
        }
    };
    if addresses.is_empty()
        || (!same_origin
            && addresses
                .iter()
                .any(|address| !public_address(address.ip())))
    {
        return Err(output_error("image URL resolves to a non-public address"));
    }
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .connect_timeout(Duration::from_secs(15))
        .resolve_to_addrs(host, &addresses)
        .build()
        .map_err(|_| output_error("image download client could not be initialized"))
}

fn public_address(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            let [a, b, _, _] = address.octets();
            !(address.is_private()
                || address.is_loopback()
                || address.is_link_local()
                || address.is_multicast()
                || address.is_broadcast()
                || address.is_documentation()
                || address.is_unspecified()
                || a == 0
                || a >= 240
                || (a == 100 && (64..=127).contains(&b))
                || (a == 198 && (b == 18 || b == 19))
                || (a == 192 && b == 0))
        }
        IpAddr::V6(address) => {
            if let Some(mapped) = address.to_ipv4_mapped() {
                return public_address(IpAddr::V4(mapped));
            }
            let segments = address.segments();
            !(address.is_loopback()
                || address.is_unspecified()
                || address.is_multicast()
                || address.is_unique_local()
                || address.is_unicast_link_local()
                || (segments[0] == 0x2001 && segments[1] == 0x0db8)
                || segments[0] < 0x2000
                || segments[0] >= 0x4000)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PlatformSecretStore, SecretValue};
    use axum::{
        Router,
        response::IntoResponse,
        routing::{get, post},
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    use uuid::Uuid;

    fn png() -> Vec<u8> {
        let mut output = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(24, 16)
            .write_to(&mut output, ImageFormat::Png)
            .unwrap();
        output.into_inner()
    }

    async fn serve(router: Router) -> (String, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/v1", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        (base, task)
    }

    async fn client(base: String) -> ImageClient<PlatformSecretStore> {
        let secrets = Arc::new(PlatformSecretStore::default());
        secrets
            .put("image-test", SecretValue::new("test-only-placeholder"))
            .await
            .unwrap();
        ImageClient::new(
            ProviderConfig {
                id: Uuid::new_v4(),
                display_name: "image test".to_owned(),
                protocol: Protocol::OpenAiImages,
                base_url: base,
                credential_ref: "image-test".to_owned(),
                completion_route: None,
                models_route: None,
                allow_insecure_http: true,
                timeout_seconds: 1,
                prompt_cache_capability: crate::PromptCacheCapability::Disabled,
                prompt_cache_layout: crate::PromptCacheLayout::Legacy,
                prompt_cache_scope_id: None,
                revision: 1,
            },
            secrets,
        )
        .unwrap()
    }

    fn request() -> ImageGenerationRequest {
        ImageGenerationRequest {
            model: "gpt-image-2".to_owned(),
            prompt: "a blue circle".to_owned(),
            size: Some("1536x1024".to_owned()),
            resolution: None,
        }
    }

    #[tokio::test]
    async fn resolution_json_uses_explicit_minima_and_model_specific_fields() {
        let encoded = STANDARD.encode(png());
        let (base, task) = serve(Router::new().route(
            "/v1/images/generations",
            post(move |axum::Json(body): axum::Json<Value>| async move {
                match body["model"].as_str().unwrap() {
                    "a2e" | "z-image-turbo" => {
                        assert_eq!(body["resolution"], "1K");
                        assert_eq!(body["size"], "1024x1365");
                    }
                    "seedream-4.5" => assert_eq!(body["resolution"], "2K"),
                    "nano-banana-2-1" => {
                        assert_eq!(body["image_size"], "4K");
                        assert!(body.get("resolution").is_none());
                    }
                    "qwen-image-3.0-pro" => {
                        assert_eq!(body["size"], "2048x2048");
                        assert!(body.get("resolution").is_none());
                        assert!(body.get("image_size").is_none());
                    }
                    "nano-banana-2-lite" => {
                        assert!(body.get("resolution").is_none());
                        assert!(body.get("image_size").is_none());
                    }
                    _ => panic!("unexpected model"),
                }
                axum::Json(json!({"data":[{"b64_json":encoded}]}))
            }),
        ))
        .await;
        let client = client(base).await;
        for (model, size, resolution) in [
            ("a2e", Some("1152x1536"), None),
            ("z-image-turbo", Some("1152x1536"), Some("1K")),
            ("seedream-4.5", Some("1024x1536"), None),
            ("nano-banana-2-1", Some("1024x1536"), Some("4K")),
            ("qwen-image-3.0-pro", None, Some("2K")),
            ("nano-banana-2-lite", Some("1024x1536"), None),
        ] {
            client
                .generate(
                    ImageGenerationRequest {
                        model: model.into(),
                        size: size.map(str::to_owned),
                        resolution: resolution.map(str::to_owned),
                        ..request()
                    },
                    &CancellationToken::new(),
                )
                .await
                .unwrap();
        }
        task.abort();
    }

    #[tokio::test]
    async fn resolution_edit_fields_and_invalid_tiers_are_checked_before_submission() {
        let count = Arc::new(AtomicUsize::new(0));
        let observed = count.clone();
        let encoded = STANDARD.encode(png());
        let (base, task) = serve(Router::new().route(
            "/v1/images/edits",
            post(move |body: axum::body::Bytes| async move {
                observed.fetch_add(1, Ordering::SeqCst);
                let body = String::from_utf8_lossy(&body);
                assert!(body.contains("name=\"image_size\"\r\n\r\n2K"));
                assert!(body.contains("name=\"size\"\r\n\r\n1024x1536"));
                axum::Json(json!({"data":[{"b64_json":encoded}]}))
            }),
        ))
        .await;
        let client = client(base).await;
        let edit = ImageEditRequest {
            model: "nano-banana-2-i2i".into(),
            prompt: "a blue circle".into(),
            size: Some("1024x1536".into()),
            resolution: Some("2K".into()),
            references: vec![ImageReference {
                filename: "circle.png".into(),
                bytes: png(),
            }],
        };
        client
            .edit(edit.clone(), &CancellationToken::new())
            .await
            .unwrap();
        for (model, resolution) in [
            ("nano-banana-2-i2i", "8K"),
            ("nano-banana-2-lite-i2i", "2K"),
        ] {
            let error = client
                .edit(
                    ImageEditRequest {
                        model: model.into(),
                        resolution: Some(resolution.into()),
                        ..edit.clone()
                    },
                    &CancellationToken::new(),
                )
                .await
                .unwrap_err();
            assert!(matches!(
                error,
                ImageError::Provider(ProviderError::InvalidRequest(_))
            ));
        }
        assert_eq!(count.load(Ordering::SeqCst), 1);
        task.abort();
    }

    #[tokio::test]
    async fn generation_decodes_actual_pixels_without_text_parameters() {
        let encoded = STANDARD.encode(png());
        let (base, task) = serve(Router::new().route(
            "/v1/images/generations",
            post(move |axum::Json(body): axum::Json<Value>| async move {
                assert_eq!(body["n"], 1);
                assert_eq!(body["size"], "1536x1024");
                for field in ["messages", "temperature", "max_tokens", "reasoning_effort"] {
                    assert!(body.get(field).is_none());
                }
                axum::Json(json!({"data":[{"b64_json": encoded}]}))
            }),
        ))
        .await;
        let output = client(base)
            .await
            .generate(request(), &CancellationToken::new())
            .await
            .unwrap();
        assert_eq!((output.images[0].width, output.images[0].height), (24, 16));
        assert_eq!(output.images[0].media_type, "image/png");
        task.abort();
    }

    #[tokio::test]
    async fn edits_send_ordered_multipart_and_no_quality_or_style() {
        let encoded = STANDARD.encode(png());
        let (base, task) = serve(Router::new().route(
            "/v1/images/edits",
            post(
                move |headers: axum::http::HeaderMap, body: axum::body::Bytes| async move {
                    assert!(
                        headers[header::CONTENT_TYPE]
                            .to_str()
                            .unwrap()
                            .starts_with("multipart/form-data; boundary=")
                    );
                    let body = String::from_utf8_lossy(&body);
                    assert_eq!(body.matches("name=\"image[]\"").count(), 2);
                    assert!(
                        body.find("reference-1.png").unwrap()
                            < body.find("reference-2.png").unwrap()
                    );
                    assert!(body.contains("gpt-image-2-i2i"));
                    assert!(!body.contains("name=\"quality\""));
                    axum::Json(json!({"data":[{"b64_json": encoded}]}))
                },
            ),
        ))
        .await;
        let result = client(base)
            .await
            .edit(
                ImageEditRequest {
                    model: "gpt-image-2-i2i".to_owned(),
                    prompt: "preserve both characters".to_owned(),
                    size: Some("1024x1536".to_owned()),
                    resolution: None,
                    references: vec![
                        ImageReference {
                            filename: "one.png".to_owned(),
                            bytes: png(),
                        },
                        ImageReference {
                            filename: "two.png".to_owned(),
                            bytes: png(),
                        },
                    ],
                },
                &CancellationToken::new(),
            )
            .await;
        assert!(result.is_ok(), "{result:?}");
        task.abort();
    }

    #[tokio::test]
    async fn one_verbatim_model_id_can_use_both_openai_image_endpoints() {
        let encoded = STANDARD.encode(png());
        let edit_encoded = encoded.clone();
        let calls = Arc::new(AtomicUsize::new(0));
        let generation_calls = Arc::clone(&calls);
        let edit_calls = Arc::clone(&calls);
        let (base, task) = serve(
            Router::new()
                .route(
                    "/v1/images/generations",
                    post(move |axum::Json(body): axum::Json<Value>| {
                        let encoded = encoded.clone();
                        let calls = Arc::clone(&generation_calls);
                        async move {
                            assert_eq!(body["model"], "gpt-image-2");
                            calls.fetch_add(1, Ordering::SeqCst);
                            axum::Json(json!({"data":[{"b64_json":encoded}]}))
                        }
                    }),
                )
                .route(
                    "/v1/images/edits",
                    post(move |body: axum::body::Bytes| {
                        let encoded = edit_encoded.clone();
                        let calls = Arc::clone(&edit_calls);
                        async move {
                            let body = String::from_utf8_lossy(&body);
                            assert!(body.contains("name=\"model\"\r\n\r\ngpt-image-2\r\n"));
                            assert!(!body.contains("gpt-image-2-i2i"));
                            assert!(body.contains("name=\"image[]\""));
                            calls.fetch_add(1, Ordering::SeqCst);
                            axum::Json(json!({"data":[{"b64_json":encoded}]}))
                        }
                    }),
                ),
        )
        .await;
        let binding = crate::image_capability_for_config(
            "gpt-image-2",
            &json!({"generationModelId":"gpt-image-2","editModelId":"gpt-image-2"}),
        )
        .unwrap();
        let client = client(base).await.with_capability(binding);
        client
            .generate(request(), &CancellationToken::new())
            .await
            .unwrap();
        client
            .edit(
                ImageEditRequest {
                    model: "gpt-image-2".to_owned(),
                    prompt: "keep the supplied subject".to_owned(),
                    size: Some("1024x1536".to_owned()),
                    resolution: None,
                    references: vec![ImageReference {
                        filename: "one.png".to_owned(),
                        bytes: png(),
                    }],
                },
                &CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        task.abort();
    }

    #[tokio::test]
    async fn timeout_is_unknown_and_does_not_resubmit() {
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&calls);
        let (base, task) = serve(Router::new().route(
            "/v1/images/generations",
            post(move || {
                let observed = Arc::clone(&observed);
                async move {
                    observed.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    axum::Json(json!({"data":[]}))
                }
            }),
        ))
        .await;
        let result = client(base)
            .await
            .generate(request(), &CancellationToken::new())
            .await;
        assert!(matches!(result, Err(ImageError::UnknownOutcome { .. })));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        task.abort();
    }

    #[tokio::test]
    async fn cancellation_before_send_is_cancelled_and_after_send_is_unknown() {
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&calls);
        let submitted = Arc::new(tokio::sync::Notify::new());
        let notified = Arc::clone(&submitted);
        let (base, task) = serve(Router::new().route(
            "/v1/images/generations",
            post(move || {
                let observed = Arc::clone(&observed);
                let notified = Arc::clone(&notified);
                async move {
                    observed.fetch_add(1, Ordering::SeqCst);
                    notified.notify_one();
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    axum::Json(json!({"data":[]}))
                }
            }),
        ))
        .await;
        let client = client(base).await;
        let before_send = CancellationToken::new();
        before_send.cancel();
        assert!(matches!(
            client.generate(request(), &before_send).await,
            Err(ImageError::Provider(ProviderError::Cancelled))
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        let after_send = CancellationToken::new();
        let (result, ()) = tokio::join!(client.generate(request(), &after_send), async {
            submitted.notified().await;
            after_send.cancel();
        });
        assert!(matches!(
            result,
            Err(ImageError::UnknownOutcome {
                reason: "cancelled_after_send"
            })
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        task.abort();
    }

    #[tokio::test]
    async fn image_rate_limit_and_server_errors_never_trigger_an_automatic_retry() {
        for status in [
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        ] {
            let calls = Arc::new(AtomicUsize::new(0));
            let observed = Arc::clone(&calls);
            let (base, task) = serve(Router::new().route(
                "/v1/images/generations",
                post(move || {
                    let observed = Arc::clone(&observed);
                    async move {
                        observed.fetch_add(1, Ordering::SeqCst);
                        (
                            status,
                            axum::Json(json!({"error":{"message":"test failure"}})),
                        )
                    }
                }),
            ))
            .await;
            assert!(
                client(base)
                    .await
                    .generate(request(), &CancellationToken::new())
                    .await
                    .is_err()
            );
            assert_eq!(calls.load(Ordering::SeqCst), 1);
            task.abort();
        }
    }

    #[tokio::test]
    async fn invalid_operation_size_and_reference_count_fail_before_http() {
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&calls);
        let (base, task) = serve(Router::new().fallback(move || {
            let observed = Arc::clone(&observed);
            async move {
                observed.fetch_add(1, Ordering::SeqCst);
                axum::http::StatusCode::INTERNAL_SERVER_ERROR
            }
        }))
        .await;
        let client = client(base).await;
        let cancellation = CancellationToken::new();
        let mut wrong_operation = request();
        wrong_operation.model = "gpt-image-2-i2i".to_owned();
        assert!(
            client
                .generate(wrong_operation, &cancellation)
                .await
                .is_err()
        );
        let mut unsupported_size = request();
        unsupported_size.size = Some("1x1000000".to_owned());
        assert!(
            client
                .generate(unsupported_size, &cancellation)
                .await
                .is_err()
        );
        let references = (0..17)
            .map(|_| ImageReference {
                filename: "ignored.png".to_owned(),
                bytes: png(),
            })
            .collect();
        assert!(
            client
                .edit(
                    ImageEditRequest {
                        model: "gpt-image-2-i2i".to_owned(),
                        prompt: "preserve the references".to_owned(),
                        size: None,
                        resolution: None,
                        references,
                    },
                    &cancellation
                )
                .await
                .is_err()
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        task.abort();
    }

    #[tokio::test]
    async fn catalog_test_is_get_only_and_text_completion_is_rejected() {
        let (base, task) = serve(Router::new().route(
            "/v1/models",
            get(|| async { axum::Json(json!({"data":[{"id":"gpt-5"},{"id":"gpt-image-2"}]})) }),
        ))
        .await;
        let image_client = client(base).await;
        assert!(
            image_client
                .test_connection("gpt-image-2", &CancellationToken::new())
                .await
                .is_ok()
        );
        let text = ProviderClient::new(
            image_client.config.clone(),
            Arc::clone(&image_client.secrets),
        )
        .unwrap();
        let result = text
            .complete(
                crate::ProviderRequest {
                    model: "gpt-image-2".to_owned(),
                    system: None,
                    messages: vec![],
                    max_tokens: None,
                    temperature: None,
                    reasoning_effort: None,
                    response_format: None,
                    prompt_cache: None,
                },
                &CancellationToken::new(),
            )
            .await;
        assert!(matches!(result, Err(ProviderError::InvalidRequest(_))));
        task.abort();
    }

    #[tokio::test]
    async fn same_origin_url_is_downloaded_without_authentication() {
        let (base, task) = serve(
            Router::new()
                .route(
                    "/v1/images/generations",
                    post(|headers: axum::http::HeaderMap| async move {
                        let host = headers[header::HOST].to_str().unwrap();
                        axum::Json(json!({"data":[{"url":format!("http://{host}/output")}]}))
                    }),
                )
                .route(
                    "/output",
                    get(|headers: axum::http::HeaderMap| async move {
                        assert!(headers.get(header::AUTHORIZATION).is_none());
                        ([(header::CONTENT_TYPE, "image/png")], png()).into_response()
                    }),
                ),
        )
        .await;
        assert!(
            client(base)
                .await
                .generate(request(), &CancellationToken::new())
                .await
                .is_ok()
        );
        task.abort();
    }

    #[test]
    fn bad_images_and_non_public_addresses_are_rejected() {
        assert!(inspect_image(b"not an image").is_err());
        let mut truncated = png();
        truncated.truncate(30);
        assert!(inspect_image(&truncated).is_err());
        for address in [
            "127.0.0.1",
            "10.0.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(!public_address(address.parse().unwrap()));
        }
        assert!(public_address("1.1.1.1".parse().unwrap()));
    }

    #[test]
    fn thumbnails_are_bounded_and_leave_original_dimensions_unchanged() {
        let original = png();
        let thumbnail = image_thumbnail(&original, 8).unwrap();
        let size = inspect_image(&thumbnail).unwrap();
        assert_eq!(size.media_type, "image/png");
        assert!(size.width <= 8 && size.height <= 8);
        assert_eq!(inspect_image(&original).unwrap().width, 24);
        let original_sized = image_thumbnail(&original, 512).unwrap();
        assert_eq!(inspect_image(&original_sized).unwrap().width, 24);
        assert!(image_thumbnail(&original, 0).is_err());
        assert!(image_thumbnail(&original, 1025).is_err());
    }
}
