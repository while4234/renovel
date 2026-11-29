//! Scene video HTTP API shared by the native and authenticated Web hosts.
use super::*;
use axum::{body::Body, extract::DefaultBodyLimit};
use renovel_domain::{IllustrationCharacter, IllustrationScene};
use renovel_providers::{
    inspect_image,
    linseek_video::{self, VideoMode},
};
use renovel_storage::{
    ModelRecord, StorageError,
    videos::{
        VideoFrame, VideoJob, VideoJobNotifications, VideoJobOverviewPage, VideoNoticeCleanup,
        VideoNoticeCleanupResult, VideoPromptDraft,
    },
};
use runtime_core::IllustrationService;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

#[path = "video_composer.rs"]
mod composer;
#[path = "video_execution.rs"]
mod execution;
#[path = "video_prompts.rs"]
mod prompts;
pub(super) use execution::resume_after_startup;
pub(super) use prompts::probe_image_input;

type ApiResult<T = Value> = Result<Json<T>, Response>;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/video-jobs", get(global_jobs))
        .route("/api/video-jobs/notifications", get(notifications))
        .route("/api/video-jobs/cleanup", post(clear_notifications))
        .route(
            "/api/projects/{project_id}/videos/jobs",
            get(list_jobs).post(create_job),
        )
        .route("/api/projects/{project_id}/videos/jobs/{id}", get(get_job))
        .route(
            "/api/projects/{project_id}/videos/jobs/{id}/retry",
            post(composer::retry),
        )
        .route(
            "/api/projects/{project_id}/videos/jobs/{id}/first-frame",
            get(composer::job_frame),
        )
        .route(
            "/api/projects/{project_id}/videos/composer/drafts",
            get(composer::list_draft_pairs).post(composer::draft_pair),
        )
        .route(
            "/api/projects/{project_id}/videos/composer/drafts/{id}",
            axum::routing::patch(composer::save_edited_draft),
        )
        .route(
            "/api/projects/{project_id}/videos/first-frames",
            get(composer::list_frames)
                .post(composer::upload)
                .layer(DefaultBodyLimit::max(linseek_video::MAX_FRAME_BYTES)),
        )
        .route(
            "/api/projects/{project_id}/videos/first-frames/{id}",
            axum::routing::delete(composer::delete_frame),
        )
        .route(
            "/api/projects/{project_id}/videos/first-frames/{id}/observe",
            post(composer::observe_frame),
        )
        .route(
            "/api/projects/{project_id}/videos/jobs/{id}/recover",
            post(recover_job),
        )
        .route(
            "/api/projects/{project_id}/videos/jobs/{id}/cancel",
            post(cancel_job),
        )
        .route(
            "/api/projects/{project_id}/videos/jobs/{id}/content",
            get(video_content),
        )
        .route(
            "/api/projects/{project_id}/videos/scenes/{scene_id}/drafts",
            get(list_drafts),
        )
        .route(
            "/api/projects/{project_id}/videos/drafts",
            post(create_draft),
        )
        .route(
            "/api/projects/{project_id}/videos/frames/{scene_id}",
            post(upload_frame).layer(DefaultBodyLimit::max(linseek_video::MAX_FRAME_BYTES)),
        )
        .route(
            "/api/projects/{project_id}/videos/frames/{id}/content",
            get(frame_content),
        )
}

#[derive(Deserialize)]
struct OverviewQuery {
    page: Option<i64>,
}

async fn notifications(State(state): State<AppState>) -> ApiResult<VideoJobNotifications> {
    let storage = storage(&state)?;
    let result = tokio::task::spawn_blocking(move || storage.video_job_notifications())
        .await
        .map_err(|_| invalid("视频任务角标读取失败"))?
        .map_err(storage_failure)?;
    Ok(Json(result))
}

async fn global_jobs(
    State(state): State<AppState>,
    Query(query): Query<OverviewQuery>,
) -> ApiResult<VideoJobOverviewPage> {
    let storage = storage(&state)?;
    tokio::task::spawn_blocking(move || {
        storage
            .video_job_overview(query.page.unwrap_or(1))
            .map(Json)
            .map_err(storage_failure)
    })
    .await
    .map_err(|_| invalid("后台视频任务读取失败"))?
}

async fn clear_notifications(
    State(state): State<AppState>,
    Json(request): Json<VideoNoticeCleanup>,
) -> ApiResult<VideoNoticeCleanupResult> {
    let storage = storage(&state)?;
    tokio::task::spawn_blocking(move || storage.clear_video_notifications(request))
        .await
        .map_err(|_| invalid("视频通知清理失败"))?
        .map(Json)
        .map_err(storage_failure)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SceneInput {
    scene_id: String,
    scene_revision: EntityId,
    mode: VideoMode,
    duration_seconds: u8,
    aspect_ratio: String,
    style_id: Option<String>,
    #[serde(default)]
    participant_character_ids: Vec<EntityId>,
    first_frame: Option<FrameSelection>,
    #[serde(default)]
    user_instructions: String,
    prompt_model_id: Option<EntityId>,
    prompt_template_id: Option<EntityId>,
    video_model_id: Option<EntityId>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum FrameSelection {
    SceneAsset { id: EntityId },
    Upload { id: EntityId },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StartRequest {
    request_id: EntityId,
    input: SceneInput,
    prompt: String,
    draft_id: Option<EntityId>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum VideoStart {
    Composer(composer::Start),
    Legacy(StartRequest),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DraftRequest {
    input: SceneInput,
    effective_prompt: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JobQuery {
    scene_id: Option<String>,
    #[serde(default)]
    history: bool,
}

#[derive(Deserialize)]
struct ContentQuery {
    #[serde(default)]
    download: bool,
}

struct SceneContext {
    scene: IllustrationScene,
    characters: Vec<IllustrationCharacter>,
    frame: Option<FrameContext>,
}

struct FrameContext {
    hash: String,
    mime: String,
    material: Value,
}

fn storage(state: &AppState) -> Result<Arc<Storage>, Response> {
    state
        .service
        .wizard()
        .map(|wizard| Arc::clone(wizard.storage()))
        .ok_or_else(|| invalid("视频存储不可用"))
}

fn problem(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({"error":message.into()}))).into_response()
}

fn invalid(message: impl Into<String>) -> Response {
    problem(StatusCode::UNPROCESSABLE_ENTITY, message)
}

fn conflict(message: impl Into<String>) -> Response {
    problem(StatusCode::CONFLICT, message)
}

fn storage_failure(error: StorageError) -> Response {
    storage_error_response(error).into_response()
}

pub(super) fn is_video_model(record: &ModelRecord) -> bool {
    record.model.provider == linseek_video::PROVIDER
}

pub(super) async fn probe_model(
    state: &AppState,
    reference: Option<&str>,
    key: Option<String>,
) -> (StatusCode, Json<Value>) {
    let key = match (key, reference) {
        (Some(key), _) if !key.trim().is_empty() => Some(SecretValue::new(key.trim().to_owned())),
        (_, Some(reference)) => state.secrets.get(reference).await.ok().flatten(),
        _ => None,
    };
    let Some(key) = key else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"ok":false,"message":"请填写 LinSeek 通用项目密钥"})),
        );
    };
    let result = match linseek_video::LinSeekVideo::new(key) {
        Ok(client) => client.check_monthly().await,
        Err(error) => Err(error),
    };
    match result {
        Ok(()) => (
            StatusCode::OK,
            Json(
                json!({"ok":true,"kind":"ok","message":"密钥可用，MiniMax H3 包月报价为零","generationTested":false}),
            ),
        ),
        Err(error) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"ok":false,"kind":"provider","message":error.to_string()})),
        ),
    }
}

fn defaults(storage: &Storage) -> Result<Value, Response> {
    let configuration = storage.get_global_config().map_err(storage_failure)?;
    let provider: Value = serde_json::from_str(&configuration.provider_json)
        .map_err(|_| invalid("全局模型配置格式无效"))?;
    Ok(provider["defaults"].clone())
}

fn default_id(value: &Value, key: &str) -> Result<Option<EntityId>, Response> {
    value[key]
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .map(|id| {
            id.parse()
                .map_err(|_| invalid("默认配置的 ID 无效，请重新设置"))
        })
        .transpose()
}

pub(super) fn validate_defaults(storage: &Storage, provider_json: &str) -> Result<(), String> {
    let provider: Value =
        serde_json::from_str(provider_json).map_err(|_| "全局模型配置格式无效")?;
    let defaults = &provider["defaults"];
    if let Some(id) = defaults["videoModelId"]
        .as_str()
        .filter(|id| !id.is_empty())
    {
        let id: EntityId = id.parse().map_err(|_| "默认视频模型 ID 无效")?;
        let model = storage
            .get_model_record(id)
            .map_err(|_| "默认视频模型不存在")?;
        if !is_video_model(&model) {
            return Err("默认视频模型必须选择 LinSeek 视频模型".into());
        }
    }
    if let Some(id) = defaults["videoPromptTemplateId"]
        .as_str()
        .filter(|id| !id.is_empty())
    {
        let id: EntityId = id.parse().map_err(|_| "默认视频提示词模板 ID 无效")?;
        storage
            .get_template(id)
            .map_err(|_| "默认视频提示词模板不存在")?;
    }
    if let Some(id) = defaults["imageModelId"]
        .as_str()
        .and_then(|id| id.parse::<EntityId>().ok())
        && storage
            .get_model_record(id)
            .is_ok_and(|model| is_video_model(&model))
    {
        return Err("LinSeek 视频模型只能设置为默认视频模型".into());
    }
    Ok(())
}

fn current_scene(
    storage: &Arc<Storage>,
    project: EntityId,
    id: &str,
) -> Result<IllustrationScene, Response> {
    IllustrationService::new(Arc::clone(storage))
        .scene(project, id)
        .map_err(|error| problem(StatusCode::NOT_FOUND, error.to_string()))
}

fn validate_video_specs(duration: u8, ratio: &str) -> Result<(), Response> {
    if !(5..=15).contains(&duration) || !matches!(ratio, "16:9" | "9:16" | "1:1") {
        return Err(invalid(
            "MiniMax H3 包月的视频规格为 480p、5–15 秒和支持的画幅",
        ));
    }
    Ok(())
}

fn resolve_video_model(
    storage: &Storage,
    selected: Option<EntityId>,
) -> Result<ModelRecord, Response> {
    let id = selected
        .or(default_id(&defaults(storage)?, "videoModelId")?)
        .ok_or_else(|| invalid("请在模型配置中设置默认视频模型"))?;
    let model = storage.get_model_record(id).map_err(storage_failure)?;
    if !is_video_model(&model) || model.credential_ref.is_none() {
        return Err(invalid("请选择已配置项目密钥的 LinSeek 视频模型"));
    }
    Ok(model)
}

fn validate_scene(
    storage: &Arc<Storage>,
    project: EntityId,
    input: &SceneInput,
) -> Result<SceneContext, Response> {
    validate_video_specs(input.duration_seconds, &input.aspect_ratio)?;
    if input.user_instructions.chars().count() > 8_000 {
        return Err(invalid("生成要求过长，请精简到 8000 字符以内"));
    }
    let scene = current_scene(storage, project, &input.scene_id)?;
    if scene.source.summary_revision_id != input.scene_revision {
        return Err(conflict("场景识别结果已更新，请刷新后重新起草"));
    }
    let frame = match (input.mode, input.style_id.as_deref(), input.first_frame) {
        (
            VideoMode::Text,
            Some("photorealistic" | "japanese_game_cg" | "japanese_anime" | "korean_manhwa"),
            None,
        ) => None,
        (VideoMode::FirstFrame, None, Some(selection)) => {
            Some(resolve_frame(storage, project, &input.scene_id, selection)?)
        }
        (VideoMode::Text, _, _) => return Err(invalid("文生视频需要选定一种画面风格")),
        (VideoMode::FirstFrame, _, _) => return Err(invalid("图生视频需要确认一张首帧图片")),
    };
    let service = IllustrationService::new(Arc::clone(storage));
    let mut characters = Vec::new();
    if !input.participant_character_ids.is_empty() {
        let records = service
            .character_index(project)
            .map_err(|error| invalid(error.to_string()))?;
        let eligible: HashSet<_> = scene
            .candidate_character_ids
            .iter()
            .chain(scene.draft.iter().flat_map(|draft| &draft.character_ids))
            .copied()
            .collect();
        let mut seen = HashSet::new();
        for id in &input.participant_character_ids {
            if !seen.insert(*id) || !eligible.contains(id) {
                return Err(conflict("场景角色选择已过期，请刷新并确认角色"));
            }
            let character = records
                .iter()
                .find(|character| character.id == *id)
                .ok_or_else(|| conflict("场景角色已更新，请重新选择"))?;
            characters.push(character.clone());
        }
    }
    Ok(SceneContext {
        scene,
        characters,
        frame,
    })
}

fn resolve_frame(
    storage: &Storage,
    project: EntityId,
    scene: &str,
    selected: FrameSelection,
) -> Result<FrameContext, Response> {
    match selected {
        FrameSelection::SceneAsset { id } => {
            let asset = storage
                .get_image_asset(project, id)
                .map_err(storage_failure)?;
            if asset.purpose != "scene"
                || asset.target_id.as_deref() != Some(scene)
                || asset.byte_len > linseek_video::MAX_FRAME_BYTES
            {
                return Err(invalid("首帧需使用本场景中不超过 20 MiB 的插图"));
            }
            let intent = asset
                .prompt_draft_id
                .and_then(|id| storage.get_image_prompt_draft(id).ok())
                .filter(|draft| draft.project_id == project)
                .map(|draft| {
                    draft
                        .effective_prompt
                        .chars()
                        .take(1_200)
                        .collect::<String>()
                });
            Ok(FrameContext {
                hash: asset.blob_hash,
                mime: asset.mime_type,
                material: json!({"source":"scene_asset","width":asset.width,"height":asset.height,"priorImagePrompt":intent}),
            })
        }
        FrameSelection::Upload { id } => {
            let frame = storage.video_frame(project, id).map_err(storage_failure)?;
            if frame.scene_id != scene {
                return Err(invalid("请选择当前场景的首帧"));
            }
            Ok(FrameContext {
                hash: frame.blob_hash,
                mime: frame.mime_type,
                material: json!({"source":"upload","width":frame.width,"height":frame.height}),
            })
        }
    }
}

async fn upload_frame(
    State(state): State<AppState>,
    Path((project, scene_id)): Path<(EntityId, String)>,
    bytes: Bytes,
) -> ApiResult<VideoFrame> {
    let storage = storage(&state)?;
    current_scene(&storage, project, &scene_id)?;
    let frame = tokio::task::spawn_blocking(move || {
        if bytes.len() > linseek_video::MAX_FRAME_BYTES {
            return Err(invalid("首帧图片最大为 20 MiB"));
        }
        let metadata =
            inspect_image(&bytes).map_err(|_| invalid("请选择有效的 JPEG、PNG 或 WebP 图片"))?;
        let frame = VideoFrame {
            id: EntityId::new_v4(),
            project_id: project,
            scene_id,
            blob_hash: String::new(),
            mime_type: metadata.media_type,
            width: metadata.width,
            height: metadata.height,
        };
        storage
            .save_video_frame(&frame, &bytes)
            .map_err(storage_failure)
    })
    .await
    .map_err(|_| invalid("首帧保存失败"))??;
    Ok(Json(frame))
}

async fn list_drafts(
    State(state): State<AppState>,
    Path((project, scene)): Path<(EntityId, String)>,
) -> ApiResult<Vec<VideoPromptDraft>> {
    let storage = storage(&state)?;
    storage.get_project(project).map_err(storage_failure)?;
    Ok(Json(
        storage
            .list_video_prompts(project, &scene)
            .map_err(storage_failure)?,
    ))
}

async fn create_draft(
    State(state): State<AppState>,
    Path(project): Path<EntityId>,
    Json(request): Json<DraftRequest>,
) -> ApiResult<VideoPromptDraft> {
    let storage = storage(&state)?;
    let context = validate_scene(&storage, project, &request.input)?;
    let template = prompts::resolve_template(&storage, request.input.prompt_template_id)?;
    let (prompt, snapshot) = if let Some(manual) = request.effective_prompt {
        (manual, prompts::snapshot(&template, &context, None))
    } else {
        prompts::generate(
            &state,
            &storage,
            project,
            &request.input,
            &context,
            &template,
        )
        .await?
    };
    let draft = VideoPromptDraft {
        id: EntityId::new_v4(),
        project_id: project,
        scene_id: request.input.scene_id.clone(),
        input: json!(request.input),
        snapshot,
        effective_prompt: valid_prompt(&prompt)?.to_owned(),
        created_at: unix_now(),
    };
    storage.save_video_prompt(&draft).map_err(storage_failure)?;
    Ok(Json(draft))
}

fn valid_prompt(value: &str) -> Result<&str, Response> {
    let value = value.trim();
    if value.is_empty() || value.encode_utf16().count() > 8000 {
        return Err(invalid("视频提示词需要 1–8000 字符"));
    }
    Ok(value)
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

async fn list_jobs(
    State(state): State<AppState>,
    Path(project): Path<EntityId>,
    Query(query): Query<JobQuery>,
) -> ApiResult<Vec<VideoJob>> {
    let storage = storage(&state)?;
    storage.get_project(project).map_err(storage_failure)?;
    let mut jobs = if query.history {
        storage.list_visible_video_jobs(project)
    } else {
        storage.list_video_jobs(project)
    }
    .map_err(storage_failure)?;
    if let Some(scene) = query.scene_id {
        jobs.retain(|job| job.scene_id.as_deref() == Some(scene.as_str()));
    }
    Ok(Json(jobs))
}

fn project_job(storage: &Storage, project: EntityId, id: EntityId) -> Result<VideoJob, Response> {
    let job = storage.video_job(id).map_err(storage_failure)?;
    if job.project_id != project {
        return Err(problem(StatusCode::NOT_FOUND, "找不到当前项目的视频任务"));
    }
    Ok(job)
}

async fn get_job(
    State(state): State<AppState>,
    Path((project, id)): Path<(EntityId, EntityId)>,
) -> ApiResult<VideoJob> {
    Ok(Json(project_job(storage(&state)?.as_ref(), project, id)?))
}

async fn create_job(
    State(state): State<AppState>,
    Path(project): Path<EntityId>,
    Json(request): Json<VideoStart>,
) -> Result<(StatusCode, Json<VideoJob>), Response> {
    let mut request = match request {
        VideoStart::Composer(request) => return composer::submit(state, project, request).await,
        VideoStart::Legacy(request) => request,
    };
    let storage = storage(&state)?;
    request.prompt = valid_prompt(&request.prompt)?.to_owned();
    let request_json = json!(request);
    if let Some(job) = storage
        .video_job_for_request(project, request.request_id)
        .map_err(storage_failure)?
    {
        return acknowledge_job(state, &request_json, job);
    }
    let context = validate_scene(&storage, project, &request.input)?;
    let model = resolve_video_model(&storage, request.input.video_model_id)?;
    let draft_snapshot = if let Some(id) = request.draft_id {
        let draft = storage.video_prompt(project, id).map_err(storage_failure)?;
        if draft.input != json!(request.input)
            || draft.snapshot["firstFrameHash"].as_str()
                != context.frame.as_ref().map(|frame| frame.hash.as_str())
        {
            return Err(conflict("视频草稿与当前场景或规格不一致，请重新起草"));
        }
        draft.snapshot
    } else {
        let template = prompts::resolve_template(&storage, request.input.prompt_template_id)?;
        prompts::snapshot(&template, &context, None)
    };
    let job = storage.create_video_job(&VideoJob {
        id: EntityId::new_v4(), project_id: project, request_id: request.request_id,
        scene_id: Some(request.input.scene_id.clone()), model_id: Some(model.model.id), model_revision: model.model.revision,
        input: json!({"request":request_json,"snapshot":draft_snapshot,"modelName":model.model.display_name,
            "chapterTitle":context.scene.chapter_title,"categoryName":context.scene.category_name}),
        frame_blob_hash: context.frame.as_ref().map(|frame|frame.hash.clone()),
        frame_mime_type: context.frame.map(|frame|frame.mime),
        status: "queued".into(), provider_project_id: None, provider_frame_id: None, provider_request_id: None,
        blob_hash: None, error: None, revision: 0, created_at: 0, updated_at: 0,
    }).map_err(storage_failure)?;
    acknowledge_job(state, &request_json, job)
}

fn acknowledge_job(
    state: AppState,
    request: &Value,
    job: VideoJob,
) -> Result<(StatusCode, Json<VideoJob>), Response> {
    let mut expected = request.clone();
    if !job.input["composer"].is_null() {
        // Two windows may submit the same active immutable job concurrently.
        expected["requestId"] = json!(job.request_id);
    }
    if job.input["request"] != expected {
        return Err(conflict("该请求 ID 已绑定不同的视频参数"));
    }
    if job.status == "queued" {
        execution::start(state, job.clone());
    }
    Ok((StatusCode::ACCEPTED, Json(job)))
}

async fn recover_job(
    State(state): State<AppState>,
    Path((project, id)): Path<(EntityId, EntityId)>,
) -> ApiResult<VideoJob> {
    let storage = storage(&state)?;
    let mut job = project_job(&storage, project, id)?;
    job.status = match job.status.as_str() {
        "unknown" | "frame_unknown" => "queued",
        "paused" if job.provider_request_id.is_some() => "polling",
        "paused" => "queued",
        "download_failed" => "downloading",
        _ => return Err(conflict("当前状态无需恢复")),
    }
    .into();
    job.error = None;
    storage
        .checkpoint_video_job(&mut job)
        .map_err(storage_failure)?;
    execution::start(state, job.clone());
    Ok(Json(job))
}

async fn cancel_job(
    State(state): State<AppState>,
    Path((project, id)): Path<(EntityId, EntityId)>,
) -> ApiResult<VideoJob> {
    let storage = storage(&state)?;
    let mut job = project_job(&storage, project, id)?;
    if !matches!(job.status.as_str(), "queued" | "uploading" | "waiting_slot")
        || job.provider_request_id.is_some()
    {
        return Err(conflict("仅可取消尚未提交的视频任务"));
    }
    job.status = "cancelled".into();
    job.error = None;
    storage
        .checkpoint_video_job(&mut job)
        .map_err(storage_failure)?;
    execution::cancel(&state, id);
    Ok(Json(job))
}

async fn frame_content(
    State(state): State<AppState>,
    Path((project, id)): Path<(EntityId, EntityId)>,
    headers: HeaderMap,
) -> Result<Response, Response> {
    let storage = storage(&state)?;
    let frame = storage.video_frame(project, id).map_err(storage_failure)?;
    media(&storage, &frame.blob_hash, &frame.mime_type, headers, None).await
}

async fn video_content(
    State(state): State<AppState>,
    Path((project, id)): Path<(EntityId, EntityId)>,
    Query(query): Query<ContentQuery>,
    headers: HeaderMap,
) -> Result<Response, Response> {
    let storage = storage(&state)?;
    let job = project_job(&storage, project, id)?;
    let hash = job
        .blob_hash
        .as_deref()
        .ok_or_else(|| problem(StatusCode::NOT_FOUND, "视频尚未保存"))?;
    let attachment = query
        .download
        .then(|| format!("attachment; filename=\"renovel-video-{id}.mp4\""));
    media(&storage, hash, "video/mp4", headers, attachment.as_deref()).await
}

async fn media(
    storage: &Storage,
    hash: &str,
    mime: &str,
    headers: HeaderMap,
    attachment: Option<&str>,
) -> Result<Response, Response> {
    let path = storage.video_media_path(hash).map_err(storage_failure)?;
    let mut file = tokio::fs::File::open(path)
        .await
        .map_err(|_| problem(StatusCode::NOT_FOUND, "媒体文件不存在"))?;
    let length = file
        .metadata()
        .await
        .map_err(|_| invalid("无法读取媒体文件"))?
        .len();
    let etag = format!("\"{hash}\"");
    let mut builder = Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "private, no-cache")
        .header(header::ETAG, &etag);
    if headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        == Some(etag.as_str())
    {
        return builder
            .status(StatusCode::NOT_MODIFIED)
            .body(Body::empty())
            .map_err(|_| invalid("视频响应无效"));
    }
    if let Some(value) = attachment {
        builder = builder.header(header::CONTENT_DISPOSITION, value);
    }
    let range = headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .filter(|_| {
            headers
                .get(header::IF_RANGE)
                .is_none_or(|value| value.as_bytes() == etag.as_bytes())
        });
    let count = if let Some(requested) = range {
        let Some((start, end)) = byte_range(requested, length) else {
            let mut response = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
            if let Ok(value) = HeaderValue::from_str(&format!("bytes */{length}")) {
                response.headers_mut().insert(header::CONTENT_RANGE, value);
            }
            return Ok(response);
        };
        file.seek(std::io::SeekFrom::Start(start))
            .await
            .map_err(|_| invalid("视频定位失败"))?;
        builder = builder.status(StatusCode::PARTIAL_CONTENT).header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{end}/{length}"),
        );
        end - start + 1
    } else {
        length
    };
    builder
        .header(header::CONTENT_LENGTH, count)
        .body(Body::from_stream(ReaderStream::new(file.take(count))))
        .map_err(|_| invalid("视频响应无效"))
}

fn byte_range(value: &str, length: u64) -> Option<(u64, u64)> {
    let last = length.checked_sub(1)?;
    let (start, end) = value.strip_prefix("bytes=")?.split_once('-')?;
    if start.is_empty() {
        let count = end.parse::<u64>().ok()?.min(length);
        if count == 0 {
            return None;
        }
        return Some((length - count, last));
    }
    let start = start.parse::<u64>().ok()?;
    let end = if end.is_empty() {
        last
    } else {
        end.parse::<u64>().ok()?.min(last)
    };
    (start <= end).then_some((start, end))
}

#[cfg(test)]
#[test]
fn video_ranges_handle_seek_suffix_and_invalid_offsets() {
    assert_eq!(byte_range("bytes=42-", 100), Some((42, 99)));
    assert_eq!(byte_range("bytes=42-55", 100), Some((42, 55)));
    assert_eq!(byte_range("bytes=-10", 100), Some((90, 99)));
    assert_eq!(byte_range("bytes=100-", 100), None);
    assert_eq!(byte_range("bytes=0-1,9-10", 100), None);
    assert_eq!(byte_range("bytes=0-", 0), None);
}
