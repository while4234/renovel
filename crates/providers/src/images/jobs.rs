use super::*;
use crate::ImageFailure;
use sha2::{Digest, Sha256};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageJobsCapability {
    pub protocol_version: u32,
    pub gateway_version: String,
    pub instance_id: String,
    pub idempotency: bool,
    pub idempotency_retention_seconds: u64,
    pub result_retention_seconds: u64,
    pub models: Vec<ImageJobsModel>,
    #[serde(default)]
    pub limits: ImageJobsLimits,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ImageJobsLimits {
    pub upload_timeout_seconds: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageJobsModel {
    pub model: String,
    pub operations: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ImageCheckpoint {
    pub protocol: String,
    pub operation: String,
    pub idempotency_key: String,
    pub instance_id: String,
    pub credential_identity: String,
    pub first_sent_at: Option<u64>,
    pub idempotency_retention_seconds: u64,
    pub job_id: Option<String>,
    pub state: String,
    pub stage: String,
    pub generation_state: String,
    pub create_attempts: u32,
    pub create_attempt_limit: u32,
    pub upload_timeout_seconds: u64,
    pub next_poll_seconds: u64,
    pub legacy_result_url: Option<String>,
    pub last_error: Option<ImageFailure>,
    pub diagnostics: Vec<Value>,
    pub failures: Vec<ImageFailure>,
}

impl ImageCheckpoint {
    /// Explicit user recovery grants another bounded upload budget, preserving
    /// the original operation, total attempt count and idempotency deadline.
    pub fn allow_manual_create_recovery(&mut self) {
        self.create_attempt_limit = self
            .create_attempt_limit
            .max(self.create_attempts.saturating_add(3));
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn is_ai2api_endpoint(base_url: &str) -> bool {
    let Ok(url) = Url::parse(base_url) else {
        return false;
    };
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path().trim_end_matches('/'), "" | "/v1")
    {
        return false;
    }
    if url.scheme() == "https"
        && url.port_or_known_default() == Some(443)
        && matches!(
            url.host_str(),
            Some(
                "reprise-gorgeous-undocked.ngrok-free.dev" | "stroller-robust-video.ngrok-free.dev"
            )
        )
    {
        return true;
    }
    matches!(url.scheme(), "http" | "https")
        && url.port_or_known_default() == Some(8787)
        && matches!(
            url.host_str(),
            Some("localhost" | "127.0.0.1" | "[::1]" | "192.168.1.6" | "172.29.112.1")
        )
}

fn failure(code: &str, stage: &str, state: &str, action: &str, timeout: u64) -> ImageError {
    ImageError::Detailed(Box::new(ImageFailure::local(
        code, stage, state, action, timeout,
    )))
}

impl<S: SecretStore + 'static> ImageClient<S> {
    pub fn config(&self) -> &ProviderConfig {
        &self.config
    }

    pub fn recovery_snapshot(&self, model: &str) -> Result<Value, ImageError> {
        Ok(
            json!({"config": self.config, "capability": self.resolve_capability(model)?,
            "serviceHost":Url::parse(&self.config.base_url).ok().and_then(|url|url.host_str().map(str::to_owned))}),
        )
    }

    pub async fn probe_connection(
        &self,
        model: &str,
        cancellation: &CancellationToken,
    ) -> Result<Vec<ModelInfo>, ImageError> {
        let secret = self.secret(cancellation).await?;
        let provider = ProviderClient::with_http_client(
            self.config.clone(),
            Arc::clone(&self.secrets),
            self.http.clone(),
        )?;
        let mut models = Vec::new();
        let mut cursor = None;
        let mut seen = std::collections::HashSet::new();
        for _ in 0..crate::MAX_MODEL_PAGES {
            let response = self
                .job_request(
                    self.http
                        .get(provider.models_url(cursor.as_deref())?)
                        .bearer_auth(secret.as_str()),
                    "connection_test",
                    self.config.timeout_seconds.min(30),
                    cancellation,
                )
                .await?;
            let bytes = read_limited(
                response,
                1024 * 1024,
                Instant::now() + Duration::from_secs(30),
                cancellation,
            )
            .await?;
            let (page, next, more) = crate::parse_model_page(self.config.protocol, &bytes)?;
            models.extend(page);
            if !more {
                break;
            }
            let next = next.ok_or(ProviderError::PaginationIncomplete)?;
            if !seen.insert(next.clone()) {
                return Err(ProviderError::PaginationLoop.into());
            }
            cursor = Some(next);
        }
        if model != "dummy" && !models.iter().any(|item| item.id == model) {
            return Err(failure(
                "model_not_found",
                "connection_test",
                "not_started",
                "fix_configuration",
                30,
            ));
        }
        if model != "dummy" {
            let _ = self
                .discover_jobs(
                    model,
                    if model.ends_with("-i2i") {
                        "edit"
                    } else {
                        "generate"
                    },
                    cancellation,
                )
                .await?;
        }
        Ok(filter_image_models(models))
    }

    fn jobs_url(&self, route: &str) -> Result<Url, ImageError> {
        Ok(resolve_url_with_default(
            &self.config.base_url,
            None,
            route,
            self.config.allow_insecure_http,
        )?)
    }

    async fn job_request(
        &self,
        builder: reqwest::RequestBuilder,
        stage: &str,
        timeout: u64,
        cancellation: &CancellationToken,
    ) -> Result<Response, ImageError> {
        let response = await_with_deadline(
            builder.send(),
            Instant::now() + Duration::from_secs(timeout),
            cancellation,
        )
        .await
        .map_err(|error| {
            let code = match error {
                ProviderError::Cancelled => "cancelled_after_send",
                ProviderError::Timeout => "timed_out_after_send",
                _ => "image_query_interrupted",
            };
            failure(code, stage, "unknown", "query_original", timeout)
        })?;
        if !response.status().is_success() {
            return Err(crate::image_errors::response_error(
                response,
                stage,
                timeout,
                cancellation,
            )
            .await);
        }
        Ok(response)
    }

    async fn job_json(
        &self,
        builder: reqwest::RequestBuilder,
        stage: &str,
        timeout: u64,
        cancellation: &CancellationToken,
    ) -> Result<Value, ImageError> {
        let response = self
            .job_request(builder, stage, timeout, cancellation)
            .await?;
        let retry = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok());
        let bytes = read_limited(
            response,
            128 * 1024,
            Instant::now() + Duration::from_secs(timeout),
            cancellation,
        )
        .await?;
        let mut body: Value = serde_json::from_slice(&bytes).map_err(|_| {
            failure(
                "image_response_invalid",
                stage,
                "unknown",
                "query_original",
                timeout,
            )
        })?;
        if let Some(seconds) = retry {
            body["next_poll_seconds"] = json!(seconds.clamp(1, 60));
        }
        Ok(body)
    }

    pub async fn discover_jobs(
        &self,
        model: &str,
        operation: &str,
        cancellation: &CancellationToken,
    ) -> Result<Option<ImageJobsCapability>, ImageError> {
        let enabled = is_ai2api_endpoint(&self.config.base_url);
        #[cfg(test)]
        let enabled = enabled || self.allow_test_jobs;
        if !enabled {
            return Ok(None);
        }
        let timeout = self.config.timeout_seconds.min(30);
        let secret = self.secret(cancellation).await?;
        let response = await_with_deadline(
            self.http
                .get(self.jobs_url("image-jobs/capabilities")?)
                .bearer_auth(secret.as_str())
                .send(),
            Instant::now() + Duration::from_secs(timeout),
            cancellation,
        )
        .await
        .map_err(|_| {
            failure(
                "image_query_interrupted",
                "capabilities",
                "not_started",
                "check_connection",
                timeout,
            )
        })?;
        if matches!(response.status().as_u16(), 404 | 405) {
            let content_type = response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_owned();
            let bytes = read_limited(
                response,
                16 * 1024,
                Instant::now() + Duration::from_secs(timeout),
                cancellation,
            )
            .await?;
            if !content_type.contains("html")
                && !String::from_utf8_lossy(&bytes).contains("ERR_NGROK_")
            {
                let models = self.list_models(cancellation).await?;
                if models.iter().any(|entry| entry.id == model) {
                    return Ok(None);
                }
            }
            return Err(failure(
                "image_query_interrupted",
                "capabilities",
                "not_started",
                "check_connection",
                timeout,
            ));
        }
        if !response.status().is_success() {
            return Err(crate::image_errors::response_error(
                response,
                "capabilities",
                timeout,
                cancellation,
            )
            .await);
        }
        let bytes = read_limited(
            response,
            128 * 1024,
            Instant::now() + Duration::from_secs(timeout),
            cancellation,
        )
        .await?;
        let capability: ImageJobsCapability = serde_json::from_slice(&bytes).map_err(|_| {
            failure(
                "image_response_invalid",
                "capabilities",
                "not_started",
                "check_connection",
                timeout,
            )
        })?;
        if capability.protocol_version != 1
            || !capability.idempotency
            || capability.instance_id.is_empty()
            || capability.idempotency_retention_seconds == 0
        {
            return Err(failure(
                "image_response_invalid",
                "capabilities",
                "not_started",
                "check_connection",
                timeout,
            ));
        }
        Ok(capability
            .models
            .iter()
            .any(|item| {
                item.model == model && item.operations.iter().any(|value| value == operation)
            })
            .then_some(capability))
    }

    /// The journal is synchronous/durable: a failed checkpoint stops before the
    /// next network action. Every retry keeps the same immutable input and key.
    pub async fn execute_recoverable<F>(
        &self,
        request: ImageEditRequest,
        checkpoint: &mut ImageCheckpoint,
        persist: F,
        cancellation: &CancellationToken,
    ) -> Result<ImageResult, ImageError>
    where
        F: Fn(&ImageCheckpoint) -> Result<(), ImageError> + Send + Sync,
    {
        let editing = checkpoint.operation == "edit" || !request.references.is_empty();
        let operation = if editing { "edit" } else { "generate" };
        checkpoint.operation = operation.into();
        let capability = self.resolve_capability(&request.model)?;
        if checkpoint.job_id.is_none() && checkpoint.legacy_result_url.is_none() {
            validate_prompt_and_size(
                &request.model,
                &request.prompt,
                request.size.as_deref(),
                &capability,
                editing,
            )?;
            if request.references.len() > capability.max_references
                || request
                    .references
                    .iter()
                    .map(|r| r.bytes.len())
                    .sum::<usize>()
                    > MAX_TOTAL_REFERENCE_BYTES
            {
                return Err(ImageError::InvalidImage("reference limit exceeded".into()));
            }
            for reference in &request.references {
                inspect_image(&reference.bytes)?;
            }
        }
        let secret = self.secret(cancellation).await?;
        let identity = format!(
            "{:x}",
            Sha256::digest(format!("{}\0{}", self.config.id, secret.as_str()))
        );
        if !checkpoint.credential_identity.is_empty() && checkpoint.credential_identity != identity
        {
            return Err(failure(
                "image_recovery_identity_changed",
                "prepare",
                "unknown",
                "verify",
                0,
            ));
        }
        checkpoint.credential_identity = identity;
        if checkpoint.protocol == "legacy" && checkpoint.first_sent_at.is_some() {
            if let Some(url) = &checkpoint.legacy_result_url {
                let bytes = self
                    .download(url, Instant::now() + self.config.timeout(), cancellation)
                    .await?;
                return decoded_result(bytes);
            }
            return Err(failure(
                "image_submit_unknown",
                "prepare",
                "unknown",
                "verify",
                self.config.timeout_seconds,
            ));
        }
        let discovered = self
            .discover_jobs(&request.model, operation, cancellation)
            .await?;
        if checkpoint.protocol == "jobs" && discovered.is_none() {
            return Err(failure(
                "image_recovery_identity_changed",
                "capabilities",
                "unknown",
                "verify",
                30,
            ));
        }
        let Some(discovered) = discovered else {
            checkpoint.protocol = "legacy".into();
            checkpoint.first_sent_at = Some(now());
            checkpoint.generation_state = "unknown".into();
            checkpoint.create_attempts = 1;
            persist(checkpoint)?;
            let saved = Mutex::new(checkpoint.clone());
            let observe = |url: &str| {
                let mut saved = saved.lock().map_err(|_| {
                    failure(
                        "local_image_save_failed",
                        "checkpoint",
                        "submitted",
                        "save_original",
                        0,
                    )
                })?;
                saved.legacy_result_url = Some(url.to_owned());
                saved.generation_state = "submitted".into();
                persist(&saved)
            };
            let started = Instant::now();
            let output = if editing {
                self.edit_observed(request, cancellation, Some(&observe))
                    .await
            } else {
                self.generate_observed(
                    ImageGenerationRequest {
                        model: request.model,
                        prompt: request.prompt,
                        size: request.size,
                        resolution: request.resolution,
                    },
                    cancellation,
                    Some(&observe),
                )
                .await
            };
            *checkpoint = saved.into_inner().map_err(|_| {
                failure(
                    "local_image_save_failed",
                    "checkpoint",
                    "unknown",
                    "verify",
                    0,
                )
            })?;
            checkpoint.diagnostics.push(json!({"stage":"legacy_response","at":now(),"elapsedMillis":started.elapsed().as_millis() as u64,
                "receivedBytes":output.as_ref().ok().map(|result|result.images.iter().map(|image|image.bytes.len()).sum::<usize>()),
                "outcome":if output.is_ok(){"decoded"}else{"interrupted"}}));
            persist(checkpoint)?;
            return output;
        };
        if !checkpoint.instance_id.is_empty() && checkpoint.instance_id != discovered.instance_id {
            return Err(failure(
                "image_recovery_identity_changed",
                "capabilities",
                "unknown",
                "verify",
                30,
            ));
        }
        checkpoint.protocol = "jobs".into();
        checkpoint.instance_id = discovered.instance_id;
        checkpoint.upload_timeout_seconds = discovered
            .limits
            .upload_timeout_seconds
            .unwrap_or(600)
            .clamp(30, 3600);
        if checkpoint.first_sent_at.is_none() {
            checkpoint.idempotency_retention_seconds = discovered.idempotency_retention_seconds;
        }
        persist(checkpoint)?;
        let mut deadline = Instant::now() + self.config.timeout();
        let mut failures = 0u32;
        loop {
            if cancellation.is_cancelled() || Instant::now() >= deadline {
                return Err(failure(
                    if cancellation.is_cancelled() {
                        "cancelled_after_send"
                    } else {
                        "image_wait_expired"
                    },
                    "query",
                    &checkpoint.generation_state,
                    "query_original",
                    self.config.timeout_seconds,
                ));
            }
            let started = Instant::now();
            let had_job = checkpoint.job_id.is_some();
            let response = self
                .job_step(
                    &request,
                    &capability,
                    checkpoint,
                    &persist,
                    secret.as_str(),
                    cancellation,
                )
                .await;
            if !had_job && checkpoint.job_id.is_some() {
                deadline = Instant::now() + self.config.timeout();
            }
            checkpoint.diagnostics.push(json!({"stage":if had_job{"query_or_download"}else{"lookup_or_create"},"at":now(),
                "elapsedMillis":started.elapsed().as_millis() as u64,"state":checkpoint.state,
                "receivedBytes":response.as_ref().ok().and_then(|value|value.as_ref()).map(|result|result.images.iter().map(|image|image.bytes.len()).sum::<usize>())}));
            if checkpoint.diagnostics.len() > 32 {
                checkpoint.diagnostics.remove(0);
            }
            match response {
                Ok(Some(image)) => {
                    persist(checkpoint)?;
                    return Ok(image);
                }
                Ok(None) => {
                    failures = 0;
                    checkpoint.last_error = None;
                }
                Err(error) => {
                    let mut detail = error.detail();
                    detail.operation_id = Some(checkpoint.idempotency_key.clone());
                    detail.job_id = checkpoint.job_id.clone();
                    detail.elapsed_millis = started.elapsed().as_millis() as u64;
                    detail.model_id = Some(request.model.clone());
                    detail.service_host = Url::parse(&self.config.base_url)
                        .ok()
                        .and_then(|url| url.host_str().map(str::to_owned));
                    detail.prepared_bytes = Some(
                        request
                            .references
                            .iter()
                            .map(|reference| reference.bytes.len())
                            .sum(),
                    );
                    if checkpoint.job_id.is_none() && detail.generation_state == "not_started" {
                        checkpoint.generation_state = "not_started".into();
                    }
                    if let Some(seconds) = detail.retry_after_seconds {
                        checkpoint.next_poll_seconds = seconds;
                    }
                    checkpoint.failures.push(detail.clone());
                    if checkpoint.failures.len() > 16 {
                        checkpoint.failures.remove(0);
                    }
                    if matches!(
                        detail.category.as_str(),
                        "authentication"
                            | "permission"
                            | "quota"
                            | "balance"
                            | "configuration"
                            | "rejected"
                            | "generation_failed"
                            | "expired"
                            | "retry_limit"
                    ) || matches!(checkpoint.state.as_str(), "unknown" | "failed" | "expired")
                    {
                        return Err(ImageError::Detailed(Box::new(detail)));
                    }
                    detail.summary = "连接中断，正在恢复原任务".into();
                    detail.recovery_action = "query_original".into();
                    checkpoint.last_error = Some(detail);
                    failures += 1;
                }
            }
            persist(checkpoint)?;
            let base = checkpoint
                .next_poll_seconds
                .clamp(1, 120)
                .max(2u64.saturating_pow(failures.min(5)));
            let jitter = u64::from(uuid::Uuid::new_v4().as_bytes()[0]) * 3;
            let delay = Duration::from_millis(base * 1000 + jitter)
                .min(deadline.saturating_duration_since(Instant::now()));
            tokio::select! { _ = cancellation.cancelled() => {}, _ = tokio::time::sleep(delay) => {} }
        }
    }

    async fn job_step<F>(
        &self,
        request: &ImageEditRequest,
        capability: &ImageCapability,
        checkpoint: &mut ImageCheckpoint,
        persist: &F,
        secret: &str,
        cancellation: &CancellationToken,
    ) -> Result<Option<ImageResult>, ImageError>
    where
        F: Fn(&ImageCheckpoint) -> Result<(), ImageError> + Send + Sync,
    {
        let query_timeout = self.config.timeout_seconds.min(30);
        let mut job = None;
        if let Some(id) = &checkpoint.job_id {
            job = Some(
                self.job_json(
                    self.http
                        .get(self.jobs_url(&format!("image-jobs/{id}"))?)
                        .bearer_auth(secret),
                    "query",
                    query_timeout,
                    cancellation,
                )
                .await?,
            );
        } else if checkpoint.first_sent_at.is_some() {
            match self
                .job_json(
                    self.http
                        .get(self.jobs_url(&format!(
                            "image-jobs/by-key/{}",
                            checkpoint.idempotency_key
                        ))?)
                        .bearer_auth(secret),
                    "query",
                    query_timeout,
                    cancellation,
                )
                .await
            {
                Ok(found) => job = Some(found),
                Err(error)
                    if error.detail().http_status == Some(404)
                        && error.detail().code == "image_job_not_found" => {}
                Err(error) => return Err(error),
            }
        }
        if job.is_none() {
            if checkpoint.first_sent_at.is_some_and(|first| {
                now().saturating_sub(first) >= checkpoint.idempotency_retention_seconds
            }) {
                return Err(failure(
                    "image_recovery_expired",
                    "recovery_guard",
                    "unknown",
                    "verify",
                    0,
                ));
            }
            if checkpoint.create_attempts >= checkpoint.create_attempt_limit.max(3) {
                return Err(failure(
                    "image_create_attempts_exhausted",
                    "recovery_guard",
                    &checkpoint.generation_state,
                    "query_original",
                    0,
                ));
            }
            if checkpoint.create_attempts > 0 {
                let operation = if request.references.is_empty() {
                    "generate"
                } else {
                    "edit"
                };
                let confirmed = self
                    .discover_jobs(&request.model, operation, cancellation)
                    .await?;
                if confirmed.is_none_or(|cap| {
                    cap.instance_id != checkpoint.instance_id
                        || cap.idempotency_retention_seconds
                            < checkpoint.idempotency_retention_seconds
                }) {
                    return Err(failure(
                        "image_recovery_identity_changed",
                        "capabilities",
                        "unknown",
                        "verify",
                        query_timeout,
                    ));
                }
            }
            let fields = image_output_fields(
                capability,
                request.size.as_deref(),
                request.resolution.as_deref(),
            )?;
            let builder = self
                .http
                .post(self.jobs_url("image-jobs")?)
                .bearer_auth(secret)
                .header("Idempotency-Key", &checkpoint.idempotency_key);
            let builder = if request.references.is_empty() {
                let mut body = json!({"operation":"generate","model":request.model,"prompt":request.prompt,"n":1,"response_format":"b64_json"});
                for (field, value) in fields {
                    body[field] = json!(value);
                }
                builder.json(&body)
            } else {
                let mut form = multipart::Form::new()
                    .text("operation", "edit")
                    .text("model", request.model.clone())
                    .text("prompt", request.prompt.clone())
                    .text("n", "1")
                    .text("response_format", "b64_json");
                for (field, value) in fields {
                    form = form.text(field, value);
                }
                for (index, reference) in request.references.iter().enumerate() {
                    let metadata = inspect_image(&reference.bytes)?;
                    let part = multipart::Part::bytes(reference.bytes.clone())
                        .file_name(format!("reference-{index}"))
                        .mime_str(&metadata.media_type)
                        .map_err(|_| {
                            ImageError::InvalidImage("unsupported reference type".into())
                        })?;
                    form = form.part("image[]", part);
                }
                builder.multipart(form)
            };
            checkpoint.first_sent_at.get_or_insert(now());
            checkpoint.create_attempts += 1;
            checkpoint.generation_state = "unknown".into();
            checkpoint.stage = "create".into();
            persist(checkpoint)?;
            job = Some(
                self.job_json(
                    builder,
                    "create",
                    self.config
                        .timeout_seconds
                        .max(checkpoint.upload_timeout_seconds + 30),
                    cancellation,
                )
                .await?,
            );
        }
        let job = job.expect("created or found task");
        if job["instance_id"].as_str() != Some(&checkpoint.instance_id)
            || job["idempotency_key"].as_str() != Some(&checkpoint.idempotency_key)
        {
            return Err(failure(
                "image_recovery_identity_changed",
                "query",
                "unknown",
                "verify",
                query_timeout,
            ));
        }
        let id = crate::image_errors::identifier(job.get("job_id"))
            .filter(|id| {
                id.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
            })
            .ok_or_else(|| {
                failure(
                    "image_response_invalid",
                    "query",
                    "unknown",
                    "query_original",
                    query_timeout,
                )
            })?;
        if checkpoint
            .job_id
            .as_ref()
            .is_some_and(|previous| previous != &id)
        {
            return Err(failure(
                "image_recovery_identity_changed",
                "query",
                "unknown",
                "verify",
                query_timeout,
            ));
        }
        checkpoint.job_id = Some(id.clone());
        checkpoint.state = job["state"].as_str().unwrap_or("unknown").to_owned();
        checkpoint.stage = job["stage"].as_str().unwrap_or("unknown").to_owned();
        checkpoint.generation_state = job["generation_state"]
            .as_str()
            .filter(|s| matches!(*s, "not_started" | "submitted" | "unknown"))
            .unwrap_or("unknown")
            .to_owned();
        checkpoint.next_poll_seconds = job["next_poll_seconds"].as_u64().unwrap_or(2).clamp(1, 60);
        persist(checkpoint)?;
        match checkpoint.state.as_str() {
            "completed" => {
                let response = self
                    .job_request(
                        self.http
                            .get(self.jobs_url(&format!("image-jobs/{id}/result"))?)
                            .bearer_auth(secret),
                        "result_download",
                        120,
                        cancellation,
                    )
                    .await?;
                let bytes = read_limited(
                    response,
                    MAX_IMAGE_BYTES,
                    Instant::now() + Duration::from_secs(120),
                    cancellation,
                )
                .await?;
                let digest = format!("{:x}", Sha256::digest(&bytes));
                if job["result"]["sha256"].as_str() != Some(digest.as_str())
                    || job["result"]["size"].as_u64() != Some(bytes.len() as u64)
                {
                    return Err(failure(
                        "image_result_invalid",
                        "result_download",
                        "submitted",
                        "download_original",
                        120,
                    ));
                }
                Ok(Some(decoded_result(bytes)?))
            }
            "failed" | "unknown" | "expired" => {
                let body = if job["error"].is_object() {
                    job.clone()
                } else {
                    json!({"error":{"code":if checkpoint.state == "expired" {"result_expired"} else {"image_submit_unknown"},"generation_state":checkpoint.generation_state}})
                };
                let mut detail = ImageFailure::from_gateway(
                    &body,
                    job["error"]["http_status"].as_u64().unwrap_or(502) as u16,
                    crate::image_errors::identifier(job.get("request_id")),
                    "query",
                    query_timeout,
                );
                detail.recovery_action = if checkpoint.state == "failed" {
                    "new_generation_explicit"
                } else {
                    "verify"
                }
                .into();
                Err(ImageError::Detailed(Box::new(detail)))
            }
            "queued" | "preparing" | "reference_upload" | "submitting" | "generating"
            | "downloading" => Ok(None),
            _ => Err(failure(
                "image_submit_unknown",
                "query",
                "unknown",
                "verify",
                query_timeout,
            )),
        }
    }
}

fn decoded_result(bytes: Vec<u8>) -> Result<ImageResult, ImageError> {
    let metadata = inspect_image(&bytes).map_err(|_| {
        failure(
            "image_result_invalid",
            "decode",
            "submitted",
            "download_original",
            0,
        )
    })?;
    Ok(ImageResult {
        images: vec![GeneratedImage {
            bytes,
            media_type: metadata.media_type,
            width: metadata.width,
            height: metadata.height,
            revised_prompt: None,
        }],
    })
}
