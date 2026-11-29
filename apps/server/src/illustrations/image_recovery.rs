use super::*;
use renovel_providers::{ImageCheckpoint, ImageFailure, ProviderConfig};
use std::sync::OnceLock;

fn slots() -> &'static tokio::sync::Semaphore {
    static SLOTS: OnceLock<tokio::sync::Semaphore> = OnceLock::new();
    SLOTS.get_or_init(|| tokio::sync::Semaphore::new(3))
}

fn local_save_error() -> ImageError {
    ImageError::Detailed(Box::new(ImageFailure::local(
        "local_image_save_failed",
        "local_save",
        "submitted",
        "save_original",
        0,
    )))
}

pub(super) fn can_recover(job: &ImageGenerationJob) -> bool {
    let checkpoint = &job.request.parameters["recovery"];
    (checkpoint["protocol"] == "jobs"
        && !matches!(
            checkpoint["state"].as_str(),
            Some("failed" | "unknown" | "expired")
        ))
        || checkpoint["legacyResultUrl"].is_string()
        || job.request.parameters["imageError"]["category"] == "save"
}

pub(super) fn record_failure(
    service: &IllustrationService,
    job: &ImageGenerationJob,
    error: &ImageError,
) {
    let mut detail = error.detail();
    detail.operation_id = Some(job.id.to_string());
    detail.model_id = job.request.parameters["remoteModelId"]
        .as_str()
        .map(str::to_owned);
    if let Ok(current) = service.get_job(job.id) {
        detail.job_id = current.request.parameters["recovery"]["jobId"]
            .as_str()
            .map(str::to_owned);
        detail.attempt = current.request.parameters["recovery"]["createAttempts"]
            .as_u64()
            .unwrap_or(1) as u32;
        if detail.timeout_seconds == 0 && detail.client_stage != "recovery_guard" {
            detail.timeout_seconds =
                current.request.parameters["providerSnapshot"]["config"]["timeout_seconds"]
                    .as_u64()
                    .unwrap_or(0);
        }
        detail.service_host = current.request.parameters["providerSnapshot"]["serviceHost"]
            .as_str()
            .map(str::to_owned);
    }
    let _ = service
        .storage()
        .checkpoint_image_job(job.id, &json!({"imageError": detail}));
    let _ = service.fail_job(
        job.id,
        &detail.summary,
        detail.uncertain()
            || matches!(
                detail.recovery_action.as_str(),
                "query_original" | "save_original" | "download_original"
            ),
    );
}

pub(super) async fn execute(
    service: &IllustrationService,
    client: &ImageClient<PlatformSecretStore>,
    job: &ImageGenerationJob,
    remote_id: &str,
    token: &CancellationToken,
) -> Result<(), ImageError> {
    let _slot = tokio::select! {
        permit = slots().acquire() => permit.map_err(|_| local_save_error())?,
        _ = token.cancelled() => return Err(ImageError::Provider(renovel_providers::ProviderError::Cancelled)),
    };
    let store = service.storage();
    let mut current = service.get_job(job.id).map_err(|_| local_save_error())?;
    if current.asset_id.is_some() {
        return Ok(());
    }
    let mut checkpoint: ImageCheckpoint =
        serde_json::from_value(current.request.parameters["recovery"].clone()).unwrap_or_default();
    if checkpoint.idempotency_key.is_empty() {
        checkpoint.idempotency_key = job.id.to_string();
    }
    if current.request.parameters.get("providerSnapshot").is_none() {
        current = store.checkpoint_image_job(job.id, &json!({"providerSnapshot": client.recovery_snapshot(remote_id)?, "recovery": checkpoint})).map_err(|_| local_save_error())?;
    }
    if matches!(current.status.as_str(), "queued" | "unknown") {
        store
            .transition_image_job(job.id, &["queued", "unknown"], "running", None, None)
            .map_err(|_| local_save_error())?;
    }
    // This read precedes credentials, downloads and any new request. A crash
    // after fsync/rename but before the asset transaction reuses these bytes.
    let bytes = if let Some(bytes) = store
        .retained_image_job_result(job.id)
        .map_err(|_| local_save_error())?
    {
        bytes
    } else {
        let mut references = Vec::new();
        for binding in job
            .request
            .reference_bindings
            .iter()
            .filter(|_| checkpoint.job_id.is_none() && checkpoint.legacy_result_url.is_none())
        {
            // Read the frozen content hash, not a mutable selection or filename.
            let bytes = store
                .read_blob(&binding.blob_hash)
                .map_err(|_| ImageError::InvalidImage("reference unavailable".into()))?;
            references.push(ImageReference {
                filename: format!("reference-{}", binding.ordinal),
                bytes,
            });
        }
        let result = client
            .execute_recoverable(
                ImageEditRequest {
                    model: remote_id.to_owned(),
                    prompt: job.request.effective_prompt.clone(),
                    size: Some(job.request.input.requested_size.clone()),
                    resolution: job.request.input.resolution.clone(),
                    references,
                },
                &mut checkpoint,
                |value| {
                    store
                        .checkpoint_image_job(job.id, &json!({"recovery": value}))
                        .map(|_| ())
                        .map_err(|_| local_save_error())
                },
                token,
            )
            .await?;
        let image = result
            .images
            .into_iter()
            .next()
            .ok_or_else(local_save_error)?;
        store
            .retain_image_job_result(job.id, &image.bytes)
            .map_err(|_| local_save_error())?;
        image.bytes
    };
    let metadata = inspect_image(&bytes).map_err(|_| local_save_error())?;
    store.checkpoint_image_job(job.id, &json!({"imageSave":{"stage":"asset_binding","receivedBytes":bytes.len(),"decoded":true,"originalRetained":true}})).map_err(|_|local_save_error())?;
    service.complete_job(job.id, renovel_domain::GeneratedImage { bytes, mime_type: metadata.media_type,
        width: metadata.width, height: metadata.height,
        provenance: json!({"remoteModelId":remote_id,"operationId":job.id,"gatewayJobId":checkpoint.job_id})
    }).map_err(|_| local_save_error())?;
    let _ = store.clear_retained_image_job_result(job.id);
    Ok(())
}

pub(super) fn client_for_recovery(
    state: &AppState,
    job: &ImageGenerationJob,
) -> Result<(ImageClient<PlatformSecretStore>, String), String> {
    let snapshot = &job.request.parameters["providerSnapshot"];
    let mut config: ProviderConfig = serde_json::from_value(snapshot["config"].clone())
        .map_err(|_| "缺少原任务的服务配置快照".to_owned())?;
    let capability = serde_json::from_value(snapshot["capability"].clone())
        .map_err(|_| "缺少原任务的模型能力快照".to_owned())?;
    // An ngrok hostname may change. Only adopt the endpoint/credential reference;
    // the protocol then proves the original instance and credential identity.
    if let Ok(record) = batch_storage(state)?.get_model_record(job.request.model_id)
        && let Ok(current) = provider_client_for_record(&record, &state.secrets)
    {
        config.base_url = current.config().base_url.clone();
        config.credential_ref = current.config().credential_ref.clone();
        config.allow_insecure_http = current.config().allow_insecure_http;
        config.timeout_seconds = current.config().timeout_seconds;
    }
    let remote = job.request.parameters["remoteModelId"]
        .as_str()
        .ok_or("缺少原任务模型")?
        .to_owned();
    let client = ImageClient::new(config, Arc::clone(&state.secrets))
        .map_err(|e| e.safe_summary())?
        .with_capability(capability);
    Ok((client, remote))
}

pub(super) fn spawn_if_running(state: &AppState, job: &ImageGenerationJob) {
    if job.status == "running" && job.request.parameters.get("recovery").is_some() {
        spawn(state.clone(), job.clone());
    }
}

pub(super) fn spawn(state: AppState, job: ImageGenerationJob) {
    let _ = spawn_recovery(state, job, false);
}

fn spawn_recovery(state: AppState, job: ImageGenerationJob, manual: bool) -> Result<(), String> {
    let guard = state
        .illustration_requests
        .begin(&format!("image/{}", job.id))
        .map_err(|_| "原任务已在恢复中".to_owned())?;
    let activity = state
        .background_work
        .begin()
        .map_err(|_| "无法启动后台恢复".to_owned())?;
    if manual {
        let service = batch_service(&state)?;
        let current = service.get_job(job.id).map_err(|e| e.to_string())?;
        if current.status == "unknown" {
            let mut checkpoint: ImageCheckpoint =
                serde_json::from_value(current.request.parameters["recovery"].clone())
                    .unwrap_or_default();
            checkpoint.allow_manual_create_recovery();
            service
                .storage()
                .checkpoint_image_job(job.id, &json!({"recovery":checkpoint,"imageError":null}))
                .map_err(|e| e.to_string())?;
            service
                .storage()
                .transition_image_job(job.id, &["unknown"], "running", None, None)
                .map_err(|e| e.to_string())?;
        }
    }
    tokio::spawn(async move {
        let _activity = activity;
        let Ok(service) = batch_service(&state) else {
            return;
        };
        let result = match client_for_recovery(&state, &job) {
            Ok((client, remote)) => execute(&service, &client, &job, &remote, &guard.token).await,
            Err(_) => Err(ImageError::Detailed(Box::new(ImageFailure::local(
                "image_recovery_identity_changed",
                "prepare",
                "unknown",
                "fix_configuration",
                0,
            )))),
        };
        if let Err(error) = result {
            record_failure(&service, &job, &error);
        }
        if let Ok(completed) = service.get_job(job.id) {
            let _ = reconcile_completed(&state, &completed);
        }
    });
    Ok(())
}

pub(super) fn reconcile_completed(
    state: &AppState,
    job: &ImageGenerationJob,
) -> Result<(), String> {
    let Some(asset_id) = job.asset_id.filter(|_| job.status == "succeeded") else {
        return Ok(());
    };
    let store = batch_storage(state)?;
    for batch in store
        .list_illustration_batches(job.project_id)
        .map_err(|e| e.to_string())?
    {
        let mut changed = false;
        for mut item in batch
            .scenes
            .iter()
            .filter(|item| item.image_job_id == Some(job.id) && item.status != "succeeded")
            .cloned()
        {
            item.asset_id = Some(asset_id);
            match batch_service(state)?.insert_illustration(PlacementRequest {
                project_id: job.project_id,
                scene_id: item.scene_id.clone(),
                asset_id,
                expected_output_hash: None,
                manual_after_byte: None,
                caption: "场景插图".into(),
            }) {
                Ok(placement) => {
                    item.placement_id = Some(placement.id);
                    batch_scene_update(&store, &mut item, "succeeded", None)?;
                }
                Err(_) => {
                    batch_scene_update(
                        &store,
                        &mut item,
                        "placement_pending",
                        Some("原图片已保存，正文位置需要重新确认".into()),
                    )?;
                }
            }
            changed = true;
        }
        for mut item in batch
            .character_items
            .iter()
            .filter(|item| item.image_job_id == Some(job.id) && item.status != "succeeded")
            .cloned()
        {
            item.asset_id = Some(asset_id);
            batch_scene_update(&store, &mut item, "succeeded", None)?;
            changed = true;
        }
        if changed {
            let mut updated = store
                .refresh_illustration_batch_summary(batch.id)
                .map_err(|e| e.to_string())?;
            if updated.progress_items().all(|item| {
                !matches!(
                    item.status.as_str(),
                    "queued" | "prompting" | "generating" | "placing"
                )
            }) {
                updated.status = if updated.failed > 0 {
                    "completed_with_failures"
                } else {
                    "completed"
                }
                .into();
                store
                    .update_illustration_batch(&updated)
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

pub(super) async fn recover(
    State(state): State<AppState>,
    Path((project_id, job_id)): Path<(EntityId, EntityId)>,
) -> ApiResult {
    let service = service(&state)?;
    let job = service.get_visible_job(project_id, job_id).map_err(error)?;
    if job.status == "succeeded" {
        return Ok(Json(json!({"job":job})));
    }
    if !can_recover(&job) {
        return Err(invalid(
            "该任务没有可安全恢复的结果，请先核查；不会创建新生成",
        ));
    }
    if job.status == "unknown" {
        spawn_recovery(state, job, true).map_err(invalid)?;
    } else {
        spawn(state, job);
    }
    let job = service.get_visible_job(project_id, job_id).map_err(error)?;
    Ok(Json(json!({"job":job})))
}
