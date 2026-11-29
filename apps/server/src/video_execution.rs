//! Job execution and reconciliation are independent of page lifetimes.
use super::*;
use renovel_providers::linseek_video::{Error as ProviderFailure, LinSeekVideo, VideoInput};

type JobFailure = (&'static str, String);
type JobResult<T> = Result<T, JobFailure>;

pub(in crate::videos) fn start(state: AppState, mut job: VideoJob) {
    let Ok(storage) = storage(&state) else { return };
    let operation = format!("video:{}", job.id);
    let guard = match state.video_requests.begin(&operation) {
        Ok(guard) => guard,
        Err("rewrite generation already running" | "rewrite cancelled") => return,
        Err(error) => {
            let _ = checkpoint(&storage, &mut job, "paused", Some(error.to_owned()));
            return;
        }
    };
    tokio::spawn(async move {
        let result = tokio::select! {
            _ = guard.token.cancelled() => return,
            result = execute(&state,&storage,&mut job,&guard.token) => result,
        };
        if let Err((status, error)) = result {
            job.status = status.into();
            job.error = Some(error);
            let _ = storage.checkpoint_video_job(&mut job);
        }
    });
}

pub(in crate::videos) fn cancel(state: &AppState, id: EntityId) {
    let _ = state.video_requests.cancel(&format!("video:{id}"));
}

pub(crate) fn resume_after_startup(state: &AppState) {
    if tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    let Ok(storage) = storage(state) else { return };
    let Ok(jobs) = storage.resumable_video_jobs() else {
        return;
    };
    for mut job in jobs {
        if job.status == "submitting" && job.provider_request_id.is_none() {
            job.status = "unknown".into();
            job.error = Some("上次提交中断，可用同一请求恢复核对".into());
            let _ = storage.checkpoint_video_job(&mut job);
        } else {
            start(state.clone(), job);
        }
    }
}

async fn execute(
    state: &AppState,
    storage: &Arc<Storage>,
    job: &mut VideoJob,
    token: &CancellationToken,
) -> JobResult<()> {
    if !job.input["composer"].is_null() {
        if job.frame_blob_hash.is_none() {
            let image = &job.input["composer"]["image"];
            let request = serde_json::from_value(image["request"].clone())
                .map_err(|_| ("failed", "首帧任务参数无法恢复".into()))?;
            let model: composer::ModelBinding = serde_json::from_value(image["model"].clone())
                .map_err(|_| ("failed", "首帧模型快照无法恢复".into()))?;
            checkpoint(storage, job, "generating_frame", None)?;
            let asset =
                illustrations::video_first_frame(state, request, &model.into_record(), token)
                    .await?;
            if asset.byte_len > linseek_video::MAX_FRAME_BYTES {
                return Err((
                    "failed",
                    "生成的首帧超过 20 MiB，请调低图片尺寸后重试".into(),
                ));
            }
            job.frame_blob_hash = Some(asset.blob_hash);
            job.frame_mime_type = Some(asset.mime_type);
            checkpoint(storage, job, "queued", None)?;
        }
        if job.input["operation"] == "frame_only" {
            checkpoint(storage, job, "succeeded", None)?;
            return Ok(());
        }
    }
    let frozen = &job.input["composer"]["videoModel"];
    let model = if frozen.is_null() {
        job.model_id
            .and_then(|id| storage.get_model_record(id).ok())
    } else {
        serde_json::from_value::<composer::ModelBinding>(frozen.clone())
            .ok()
            .map(composer::ModelBinding::into_record)
    };
    let model = model
        .filter(is_video_model)
        .ok_or_else(|| ("paused", "原 LinSeek 视频模型不可用，请恢复连接配置".into()))?;
    let reference = model
        .credential_ref
        .as_deref()
        .ok_or_else(|| ("paused", "LinSeek 视频模型尚未配置项目密钥".into()))?;
    let key = state
        .secrets
        .get(reference)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| {
            (
                "paused",
                "LinSeek 项目密钥读取失败，请重新保存模型配置".into(),
            )
        })?;
    let client = LinSeekVideo::new(key).map_err(|error| ("paused", error.to_string()))?;
    let project = client
        .project_id()
        .await
        .map_err(|error| ("paused", error.to_string()))?;
    if let Some(expected) = &job.provider_project_id {
        if expected != &project {
            return Err(("paused", "恢复需要使用同一 LinSeek 项目的密钥".into()));
        }
    } else {
        job.provider_project_id = Some(project);
        checkpoint(storage, job, "queued", None)?;
    }
    if job.provider_request_id.is_none() {
        upload_required_frame(&client, storage, job).await?;
        submit(&client, storage, job).await?;
    }
    let id = job
        .provider_request_id
        .clone()
        .ok_or_else(|| ("unknown", "LinSeek 任务 ID 缺失".into()))?;
    if job.status != "downloading" {
        poll(&client, storage, job, &id).await?;
    }
    save_video(&client, storage, job, &id).await
}

async fn upload_required_frame(
    client: &LinSeekVideo,
    storage: &Arc<Storage>,
    job: &mut VideoJob,
) -> JobResult<()> {
    if let Some(hash) = job
        .frame_blob_hash
        .clone()
        .filter(|_| job.provider_frame_id.is_none())
    {
        checkpoint(storage, job, "uploading", None)?;
        let source = Arc::clone(storage);
        let jpeg = tokio::task::spawn_blocking(move || {
            let bytes = source
                .read_blob(&hash)
                .map_err(|error| ("failed", error.to_string()))?;
            renovel_providers::video_frame_jpeg(&bytes, linseek_video::FRAME_MAX_EDGE)
                .map_err(|_| ("failed", "首帧文件无法解码，请重新选择原图。".into()))
        })
        .await
        .map_err(|_| ("failed", "读取首帧失败".into()))??;
        job.provider_frame_id = Some(
            client
                .upload_frame(jpeg)
                .await
                .map_err(|error| ("paused", format!("首帧上传失败 · {error}")))?,
        );
        checkpoint(storage, job, "queued", None)?;
    }
    Ok(())
}

fn render_spec(job: &VideoJob) -> JobResult<composer::Render> {
    let invalid_input = |_| ("failed", "视频任务参数无法恢复".into());
    if !job.input["composer"].is_null() {
        return serde_json::from_value(job.input["composer"]["render"].clone())
            .map_err(invalid_input);
    }
    let request: StartRequest =
        serde_json::from_value(job.input["request"].clone()).map_err(invalid_input)?;
    Ok(composer::Render {
        mode: request.input.mode,
        prompt: request.prompt,
        duration_seconds: request.input.duration_seconds,
        aspect_ratio: request.input.aspect_ratio,
    })
}

async fn submit(client: &LinSeekVideo, storage: &Storage, job: &mut VideoJob) -> JobResult<()> {
    let render = render_spec(job)?;
    let input = VideoInput {
        mode: render.mode,
        prompt: render.prompt,
        resolution: "480p",
        duration: render.duration_seconds,
        aspect_ratio: render.aspect_ratio,
        first_frame: job.provider_frame_id.clone(),
    };
    let key = job.id.to_string();
    let mut delay = 10;
    loop {
        if let Err(error) = client.quote(&input).await {
            let Some(retry) = error.slot_delay() else {
                return Err(submission_preflight(error));
            };
            wait_for_slot(storage, job, retry, &mut delay).await?;
            continue;
        }
        checkpoint(storage, job, "submitting", None)?;
        match client.submit(&key, &input).await {
            Ok(id) => {
                job.provider_request_id = Some(id);
                return checkpoint(storage, job, "polling", None);
            }
            Err(error) if error.slot_delay().is_some() => {
                wait_for_slot(storage, job, error.slot_delay().flatten(), &mut delay).await?;
            }
            Err(error) if error.indeterminate_submission() => {
                return Err(("unknown", format!("LinSeek 提交结果待核对 · {error}")));
            }
            Err(error) => return Err(submission_preflight(error)),
        }
    }
}

fn submission_preflight(error: ProviderFailure) -> JobFailure {
    let status = if error.retryable_read() || matches!(&error, ProviderFailure::NotMonthly) {
        "paused"
    } else {
        "failed"
    };
    (status, error.to_string())
}

async fn wait_for_slot(
    storage: &Storage,
    job: &mut VideoJob,
    retry_after: Option<u64>,
    delay: &mut u64,
) -> JobResult<()> {
    checkpoint(
        storage,
        job,
        "waiting_slot",
        Some("LinSeek 账号当前已有包月任务".into()),
    )?;
    tokio::time::sleep(Duration::from_secs(retry_after.unwrap_or(*delay).max(1))).await;
    *delay = (*delay * 2).min(60);
    checkpoint(storage, job, "queued", None)
}

async fn poll(
    client: &LinSeekVideo,
    storage: &Storage,
    job: &mut VideoJob,
    id: &str,
) -> JobResult<()> {
    let mut delay = 5;
    loop {
        match client.status(id).await {
            Ok(task) => {
                delay = 5;
                match task.status.as_str() {
                    "SUCCEEDED" => return checkpoint(storage, job, "downloading", None),
                    "FAILED" | "REJECTED" | "CANCELLED" => {
                        return Err((
                            if task.status == "CANCELLED" {
                                "cancelled"
                            } else {
                                "failed"
                            },
                            format!(
                                "LinSeek {} {}",
                                task.status,
                                task.error_code.unwrap_or_default()
                            )
                            .trim_end()
                            .to_owned(),
                        ));
                    }
                    "PENDING_REGISTRATION"
                    | "QUEUED"
                    | "ALLOCATED"
                    | "SUBMITTING"
                    | "RUNNING"
                    | "FINALIZING" => {
                        if job.error.is_some() {
                            checkpoint(storage, job, "polling", None)?;
                        }
                    }
                    "SUBMISSION_UNKNOWN" => {
                        if job.error.is_none() {
                            checkpoint(
                                storage,
                                job,
                                "polling",
                                Some("LinSeek 正在核对原请求".into()),
                            )?;
                        }
                    }
                    _ => {
                        return Err((
                            "paused",
                            format!("LinSeek 返回新的任务状态 {}", task.status),
                        ));
                    }
                }
            }
            Err(error) if error.retryable_read() => {
                let detail = format!("状态查询暂时中断 · {error}");
                if job.error.as_deref() != Some(&detail) {
                    checkpoint(storage, job, "polling", Some(detail))?;
                }
                delay = (delay * 2).min(60);
            }
            Err(error) => return Err(("paused", error.to_string())),
        }
        tokio::time::sleep(Duration::from_secs(delay)).await;
    }
}

async fn save_video(
    client: &LinSeekVideo,
    storage: &Arc<Storage>,
    job: &mut VideoJob,
    id: &str,
) -> JobResult<()> {
    let staged = storage.video_staging_path(job.id);
    if let Err(error) = client.download(id, &staged).await {
        let _ = tokio::fs::remove_file(&staged).await;
        return Err(("download_failed", error.to_string()));
    }
    let target = Arc::clone(storage);
    let mut saved = job.clone();
    let result = tokio::task::spawn_blocking(move || {
        let result = target.publish_video_job(&mut saved, &staged);
        let _ = std::fs::remove_file(&staged);
        result.map(|()| saved)
    })
    .await
    .map_err(|_| ("download_failed", "保存视频失败".into()))?;
    *job = result.map_err(|error| ("download_failed", error.to_string()))?;
    Ok(())
}

fn checkpoint(
    storage: &Storage,
    job: &mut VideoJob,
    status: &str,
    error: Option<String>,
) -> JobResult<()> {
    job.status = status.to_owned();
    job.error = error;
    storage
        .checkpoint_video_job(job)
        .map_err(|error| ("paused", error.to_string()))
}
