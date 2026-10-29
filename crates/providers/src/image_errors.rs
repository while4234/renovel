//! Image-only diagnostics: cause, submission knowledge and recovery are independent.
use std::time::{SystemTime, UNIX_EPOCH};

use reqwest::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::images::ImageError;
use crate::{ProviderError, await_with_deadline};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageFailure {
    pub category: String,
    pub summary: String,
    pub code: String,
    pub error_type: Option<String>,
    pub http_status: Option<u16>,
    pub client_stage: String,
    pub upstream_stage: Option<String>,
    pub generation_state: String,
    pub recovery_action: String,
    pub request_id: Option<String>,
    pub operation_id: Option<String>,
    pub job_id: Option<String>,
    pub attempt: u32,
    pub timeout_seconds: u64,
    pub occurred_at: u64,
    pub received_bytes: usize,
    #[serde(default)]
    pub elapsed_millis: u64,
    #[serde(default)]
    pub retry_after_seconds: Option<u64>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub service_host: Option<String>,
    #[serde(default)]
    pub prepared_bytes: Option<usize>,
    #[serde(default)]
    pub gateway_received_bytes: Option<u64>,
    #[serde(default)]
    pub gateway_expected_bytes: Option<u64>,
}

impl ImageFailure {
    pub fn local(code: &str, stage: &str, state: &str, action: &str, timeout: u64) -> Self {
        let (category, summary) = describe(code, None, "");
        Self {
            category: category.into(),
            summary: summary.into(),
            code: code.into(),
            error_type: None,
            http_status: None,
            client_stage: stage.into(),
            upstream_stage: None,
            generation_state: state.into(),
            recovery_action: action.into(),
            request_id: None,
            operation_id: None,
            job_id: None,
            attempt: 1,
            timeout_seconds: timeout,
            occurred_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            received_bytes: 0,
            elapsed_millis: 0,
            retry_after_seconds: None,
            model_id: None,
            service_host: None,
            prepared_bytes: None,
            gateway_received_bytes: None,
            gateway_expected_bytes: None,
        }
    }

    pub fn from_gateway(
        body: &Value,
        status: u16,
        request_id: Option<String>,
        stage: &str,
        timeout: u64,
    ) -> Self {
        let error = body.get("error").unwrap_or(body);
        let code = identifier(error.get("code")).unwrap_or_else(|| "upstream_error".into());
        // Raw upstream messages may echo prompts/URLs/credentials. Only use them to
        // recognize a bounded reason; never persist or display arbitrary response text.
        let reason = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase();
        let state = match error.get("generation_state").and_then(Value::as_str) {
            Some("not_started") => "not_started",
            Some("submitted") => "submitted",
            _ => "unknown",
        };
        let (category, summary) = describe(&code, Some(status), &reason);
        let mut detail = Self::local(&code, stage, state, "verify", timeout);
        detail.category = category.into();
        detail.summary = summary.into();
        detail.http_status = Some(status);
        detail.error_type = identifier(error.get("type"));
        detail.upstream_stage = identifier(error.get("stage"));
        if detail.upstream_stage.as_deref() == Some("presign") && category == "upstream" {
            detail.category = "presign".into();
            detail.summary = "申请 A2E 上传地址失败，需核查；上传地址可能已经计费".into();
        }
        detail.request_id = identifier(error.get("request_id")).or(request_id);
        detail.job_id = identifier(error.get("job_id"));
        detail.gateway_received_bytes = error.get("input_received_bytes").and_then(Value::as_u64);
        detail.gateway_expected_bytes = error.get("input_expected_bytes").and_then(Value::as_u64);
        if matches!(stage, "query" | "capabilities") {
            detail.recovery_action = "query_original".into();
        }
        if stage == "result_download" {
            detail.recovery_action = "download_original".into();
        }
        if matches!(
            category,
            "authentication"
                | "permission"
                | "quota"
                | "balance"
                | "model"
                | "route"
                | "invalid_input"
        ) {
            detail.recovery_action = "fix_configuration".into();
        }
        if matches!(category, "generation_failed" | "rejected") {
            detail.recovery_action = "new_generation_explicit".into();
        }
        if code == "result_expired" {
            detail.recovery_action = "verify".into();
        }
        if stage == "result_download" && code != "result_expired" {
            detail.recovery_action = "download_original".into();
            detail.category = "download".into();
            detail.summary = "生成结果已找到，但图片下载失败".into();
        }
        detail
    }

    pub fn uncertain(&self) -> bool {
        self.code == "image_presign_unknown"
            || (!matches!(self.category.as_str(), "rejected" | "generation_failed")
                && self.generation_state != "not_started"
                && self.recovery_action != "new_generation_explicit")
    }
}

pub(crate) fn identifier(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 128
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
        })
        .map(str::to_owned)
}

fn describe<'a>(code: &str, status: Option<u16>, reason: &str) -> (&'a str, &'a str) {
    match code {
        "invalid_input"
        | "invalid_image_job"
        | "invalid_image_reference"
        | "invalid_size"
        | "image_payload_too_large" => ("invalid_input", "图片或参数不符合要求，请检查后重试"),
        "connection_not_sent" => (
            "connection",
            "无法连接服务，请检查地址和网络；尚未发送生成请求",
        ),
        "image_upload_interrupted" => ("client_upload", "参考图上传到 AI2API 时中断，尚未提交生成"),
        "image_presign_unknown" | "image_upload_address_expired" => (
            "presign",
            "上传地址申请结果不明或已过期，需核查；再次申请可能产生费用",
        ),
        "a2e_upload_failed" | "a2e_upload_timeout" => (
            "reference_upload",
            "参考图已到 AI2API，但上传到 A2E 存储失败或超时，尚未生成；上传地址可能已计费",
        ),
        "a2e_reference_check_failed" => (
            "reference_check",
            "暂时无法确认已上传参考图是否可用，尚未生成",
        ),
        "a2e_timeout" => ("waiting", "A2E 已受理，等待结果超时，任务可能仍在生成"),
        "a2e_generation_failed" => ("generation_failed", "A2E 已受理，但生成失败"),
        "a2e_generation_rejected"
        | "generation_rejected"
        | "content_policy_violation"
        | "content_filter"
        | "image_generation_rejected" => ("rejected", "供应商拒绝本次生成，请调整输入"),
        "model_not_found" => ("model", "所选模型不可用，请重新获取模型列表"),
        "result_expired" => (
            "expired",
            "原任务图片已超过保留期限，请核查；不会自动重新生成",
        ),
        "a2e_download_failed" | "a2e_image_too_large" | "result_download_failed" => {
            ("download", "生成结果已找到，但图片下载失败或超过大小限制")
        }
        "image_result_invalid" | "image_response_invalid" => {
            ("decode", "图片响应不完整或无法解码，不能据此判断未生成")
        }
        "local_image_save_failed" => ("save", "图片已生成，但保存到项目失败；请恢复保存原结果"),
        "timed_out_after_send" | "image_wait_expired" => {
            ("unknown", "等待结果超时，生成结果尚未确认")
        }
        "cancelled_after_send" => (
            "unknown",
            "已停止等待，生成结果尚未确认；上游任务可能仍在运行",
        ),
        "connection_lost_after_send" | "image_query_interrupted" => {
            ("connection", "连接中断，正在恢复原任务")
        }
        "image_submit_unknown" | "image_job_recovery_exhausted" => {
            ("unknown", "结果未知，需核查；不会自动重新生成")
        }
        "image_job_service_changed" | "image_recovery_identity_changed" => {
            ("configuration", "服务实例或账号已变化，无法安全恢复原任务")
        }
        "image_recovery_expired" => ("expired", "已超过原任务的幂等保护期限，不能自动再次提交"),
        "image_create_attempts_exhausted" => (
            "retry_limit",
            "本轮上传尝试已用完，可恢复原任务继续查询或上传；没有新建生成任务",
        ),
        "idempotency_conflict" => ("configuration", "原任务编号对应的输入不同，已停止提交"),
        "image_job_not_found" => (
            "missing_task",
            "当前服务未找到原任务，请核查实例、账号与保留期限",
        ),
        "insufficient_quota" | "quota_exceeded" => ("quota", "供应商额度不足"),
        "insufficient_balance" | "balance_not_enough" => ("balance", "供应商余额不足"),
        _ if reason.contains("servers are currently overloaded")
            || reason.contains("server overloaded") =>
        {
            (
                "upstream_busy",
                "上游生图服务当前繁忙；结果尚未确认，请稍后核查原任务",
            )
        }
        _ if code.starts_with("ERR_NGROK_") => ("route", "公网服务入口不可用，请检查当前服务地址"),
        _ if reason.contains("image generation rejected") || reason.contains("content policy") => {
            ("rejected", "供应商拒绝本次生成，请调整输入")
        }
        _ if reason.contains("insufficient balance") => ("balance", "供应商余额不足"),
        _ if reason.contains("insufficient quota") || reason.contains("quota exceeded") => {
            ("quota", "供应商额度不足")
        }
        _ if status == Some(401) || code == "invalid_api_key" => {
            ("authentication", "API Key 无效或已失效")
        }
        _ if status == Some(403) => ("permission", "服务拒绝访问，具体权限原因未提供"),
        _ if status == Some(429) => ("rate_limit", "请求过于频繁，请稍后恢复原任务"),
        _ if status == Some(404) => ("route", "服务地址或 API 路径不可用"),
        _ => (
            "upstream",
            "上游返回错误，具体原因未提供；无法确认是否已生成",
        ),
    }
}

pub(crate) async fn response_error(
    mut response: Response,
    stage: &str,
    timeout: u64,
    cancellation: &CancellationToken,
) -> ImageError {
    let started = std::time::Instant::now();
    let status = response.status().as_u16();
    let retry_after = response
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    let request_id = response
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| identifier(Some(&Value::String(v.into()))));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout.min(10));
    let mut bytes = Vec::new();
    while bytes.len() < 16 * 1024 {
        match await_with_deadline(response.chunk(), deadline, cancellation).await {
            Ok(Some(chunk)) => {
                let keep = chunk.len().min(16 * 1024 - bytes.len());
                bytes.extend_from_slice(&chunk[..keep]);
            }
            _ => break,
        }
    }
    let mut body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    if body.is_null() {
        let text = String::from_utf8_lossy(&bytes);
        if let Some((_, rest)) = text.split_once("ERR_NGROK_") {
            let digits: String = rest
                .chars()
                .take_while(char::is_ascii_digit)
                .take(8)
                .collect();
            if !digits.is_empty() {
                body = serde_json::json!({"error":{"code":format!("ERR_NGROK_{digits}")}});
            }
        }
    }
    let mut detail = ImageFailure::from_gateway(&body, status, request_id, stage, timeout);
    detail.received_bytes = bytes.len();
    detail.elapsed_millis = started.elapsed().as_millis() as u64;
    detail.retry_after_seconds = retry_after.map(|seconds| seconds.clamp(1, 120));
    ImageError::Detailed(Box::new(detail))
}

pub(crate) fn provider_detail(error: &ProviderError) -> ImageFailure {
    let code = match error {
        ProviderError::Unauthorized | ProviderError::MissingCredential => "invalid_api_key",
        ProviderError::InvalidRequest(_) | ProviderError::InvalidUrl(_) => "invalid_input",
        _ => "connection_not_sent",
    };
    ImageFailure::local(code, "prepare", "not_started", "fix_configuration", 0)
}
