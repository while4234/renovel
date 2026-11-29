//! HTTP orchestration for project illustrations. Provider calls never hold a DB transaction.
use super::*;
use axum::routing::{delete, patch, put};
use base64::{Engine, engine::general_purpose::STANDARD};
use renovel_domain::*;
use renovel_providers::{
    ImageClient, ImageEditRequest, ImageError, ImageReference, image_capability_for_config,
    inspect_image,
};
use runtime_core::{IllustrationError, IllustrationService};
use serde_json::Value;

mod batch_execution;
mod categories;
mod character_batches;
mod image_recovery;
mod smart_merge;
use batch_execution::BatchWorkItem;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .merge(smart_merge::routes())
        .route("/api/illustration-capabilities", get(capabilities))
        .route("/api/illustration-jobs", get(global_jobs))
        .route(
            "/api/projects/{project_id}/illustrations/jobs/{job_id}/recover",
            post(image_recovery::recover),
        )
        .route("/api/illustration-jobs/delete", post(delete_job_history))
        .route("/api/projects/{project_id}/illustrations", get(workspace))
        .route(
            "/api/projects/{project_id}/illustration-batches/options",
            get(batch_options),
        )
        .route(
            "/api/projects/{project_id}/illustration-batches",
            get(list_batches).post(create_batch),
        )
        .route(
            "/api/projects/{project_id}/illustration-batches/{batch_id}",
            get(get_batch),
        )
        .route(
            "/api/projects/{project_id}/illustration-batches/{batch_id}/cancel",
            post(cancel_batch),
        )
        .route(
            "/api/projects/{project_id}/illustrations/characters/refresh",
            post(refresh_characters),
        )
        .route(
            "/api/projects/{project_id}/illustrations/characters/{character_id}",
            patch(update_character),
        )
        .route(
            "/api/projects/{project_id}/illustrations/characters/{character_id}/primary-portrait",
            put(set_primary_portrait),
        )
        .route(
            "/api/projects/{project_id}/illustrations/characters/{character_id}/merge",
            post(merge_character),
        )
        .route(
            "/api/projects/{project_id}/illustrations/scenes/{scene_id}/draft",
            put(save_scene),
        )
        .route(
            "/api/projects/{project_id}/illustration-prompt-drafts",
            get(list_prompt_drafts).post(generate_prompt),
        )
        .route(
            "/api/projects/{project_id}/illustration-prompt-drafts/manual",
            post(save_manual_prompt),
        )
        .route(
            "/api/projects/{project_id}/illustration-prompt-drafts/{draft_id}",
            patch(edit_prompt_draft).delete(delete_prompt_draft),
        )
        .route(
            "/api/projects/{project_id}/illustration-prompt-drafts/tasks",
            get(list_prompt_tasks),
        )
        .route(
            "/api/projects/{project_id}/illustration-prompt-drafts/tasks/{task_id}",
            get(get_prompt_task),
        )
        .route(
            "/api/projects/{project_id}/illustration-prompt-drafts/{request_id}/cancel",
            post(cancel_prompt),
        )
        .route(
            "/api/projects/{project_id}/illustrations/jobs",
            post(create_job),
        )
        .route(
            "/api/projects/{project_id}/illustrations/jobs/{job_id}",
            get(get_job),
        )
        .route(
            "/api/projects/{project_id}/illustrations/jobs/{job_id}/cancel",
            post(cancel_job),
        )
        .route(
            "/api/projects/{project_id}/illustrations/jobs/{job_id}/abandon",
            post(abandon_job),
        )
        .route(
            "/api/projects/{project_id}/illustrations/assets",
            post(import_asset),
        )
        .route(
            "/api/projects/{project_id}/illustrations/assets/{asset_id}",
            delete(delete_asset),
        )
        .route(
            "/api/projects/{project_id}/illustrations/assets/{asset_id}/content",
            get(asset_content),
        )
        .route(
            "/api/projects/{project_id}/illustrations/cover",
            get(get_cover).put(set_cover),
        )
        .route(
            "/api/projects/{project_id}/illustrations/placements",
            post(insert_placement),
        )
        .route(
            "/api/projects/{project_id}/illustrations/placements/{placement_id}",
            delete(delete_placement),
        )
        .route(
            "/api/projects/{project_id}/illustrations/chapters/{chapter_id}/reader",
            get(reader),
        )
}

type ApiResult = Result<Json<Value>, Response>;
fn invalid(message: impl Into<String>) -> Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({"error":message.into()})),
    )
        .into_response()
}

fn optional_entity_id(payload: &Value, key: &str) -> Result<Option<EntityId>, String> {
    let Some(value) = payload.get(key).filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let text = value
        .as_str()
        .ok_or_else(|| format!("{key} 必须是有效的 ID"))?;
    if text.trim().is_empty() {
        return Ok(None);
    }
    text.parse::<EntityId>()
        .map(Some)
        .map_err(|_| format!("{key} 不是有效的 ID"))
}
fn error(error: IllustrationError) -> Response {
    // Domain errors are safe, contextual descriptions; provider bodies never pass here.
    (
        StatusCode::from_u16(error.status_code()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        Json(json!({"error":error.to_string()})),
    )
        .into_response()
}
fn storage(state: &AppState) -> Result<Arc<Storage>, Response> {
    state
        .service
        .wizard()
        .map(|wizard| Arc::clone(wizard.storage()))
        .ok_or_else(|| invalid("插图存储不可用"))
}
fn service(state: &AppState) -> Result<IllustrationService, Response> {
    Ok(IllustrationService::new(storage(state)?))
}
fn stored_model(state: &AppState, id: EntityId) -> Result<renovel_storage::ModelRecord, Response> {
    storage(state)?
        .get_model_record(id)
        .map_err(|err| storage_error_response(err).into_response())
}
pub(super) fn is_image_model(record: &renovel_storage::ModelRecord) -> bool {
    let config: Value = serde_json::from_str(&record.model.config_json).unwrap_or_default();
    record.model.provider == "custom_image"
        || config["modelKind"] == "image"
        || config["protocol"] == "openai_images"
}
fn image_models(state: &AppState) -> Result<Vec<Value>, Response> {
    Ok(storage(state)?
        .list_model_records()
        .map_err(|err| storage_error_response(err).into_response())?
        .into_iter()
        .filter(is_image_model)
        .map(|record| model_dto(&record))
        .collect())
}

pub(super) fn enrich_asset_model_provenance(
    storage: &renovel_storage::Storage,
    assets: &mut [ImageAsset],
) {
    for asset in assets {
        let Some(provenance) = asset.provenance.as_object_mut() else {
            continue;
        };
        let Some(model_id) = provenance
            .get("modelId")
            .and_then(Value::as_str)
            .and_then(|value| value.parse::<EntityId>().ok())
        else {
            continue;
        };
        let Ok(record) = storage.get_model_record(model_id) else {
            continue;
        };
        provenance
            .entry("modelName".to_owned())
            .or_insert_with(|| json!(record.model.display_name));
        if provenance.get("remoteModelId").is_none() {
            let config =
                serde_json::from_str::<Value>(&record.model.config_json).unwrap_or_default();
            if let Ok(capability) = image_capability_for_config(&record.model.model_id, &config) {
                if let Some(remote_model_id) = capability.generation_model_id {
                    provenance.insert("remoteModelId".to_owned(), json!(remote_model_id));
                }
            }
        }
    }
}

pub(super) fn validate_text_defaults(storage: &Storage, provider_json: &str) -> Result<(), String> {
    let provider: Value =
        serde_json::from_str(provider_json).map_err(|_| "模型默认配置格式无效".to_owned())?;
    let defaults = provider
        .get("defaults")
        .or_else(|| provider.get("defaultConfig"))
        .or_else(|| provider.get("default_config"))
        .unwrap_or(&Value::Null);
    for scope in [
        defaults,
        defaults
            .get("models")
            .or_else(|| defaults.get("model"))
            .unwrap_or(&Value::Null),
    ] {
        for key in [
            "illustrationPromptModelId",
            "visionModelId",
            "summaryModelId",
            "summary_model_id",
            "summaryProviderId",
            "summary_provider_id",
            "rewriteModelId",
            "rewrite_model_id",
            "rewriteProviderId",
            "rewrite_provider_id",
        ] {
            if let Some(id) = scope[key].as_str().filter(|id| !id.trim().is_empty()) {
                let id = id
                    .parse::<EntityId>()
                    .map_err(|_| "默认模型 ID 无效".to_owned())?;
                let record = storage
                    .get_model_record(id)
                    .map_err(|_| "默认模型不存在".to_owned())?;
                if is_image_model(&record) || super::videos::is_video_model(&record) {
                    return Err("图片或视频模型不能用于提示词、总结或改写".to_owned());
                }
            }
        }
    }
    if let Some(template_id) = defaults["illustrationPromptTemplateId"]
        .as_str()
        .filter(|value| !value.trim().is_empty())
    {
        let template_id = template_id
            .parse::<EntityId>()
            .map_err(|_| "生图提示词默认模板 ID 无效".to_owned())?;
        storage
            .get_template(template_id)
            .map_err(|_| "生图提示词默认模板不存在，请重新选择".to_owned())?;
    }
    Ok(())
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkspaceQuery {
    character_page: Option<usize>,
    search: Option<String>,
    chapter_id: Option<String>,
}
async fn workspace(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Query(query): Query<WorkspaceQuery>,
) -> ApiResult {
    tokio::task::spawn_blocking(move || build_workspace(state, project_id, query))
        .await
        .map_err(|_| invalid("插图工作台读取失败"))?
}
fn build_workspace(state: AppState, project_id: EntityId, query: WorkspaceQuery) -> ApiResult {
    let service = service(&state)?;
    let store = storage(&state)?;
    for job in store
        .list_visible_image_jobs(project_id)
        .map_err(|err| error(err.into()))?
    {
        image_recovery::spawn_if_running(&state, &job);
        let _ = image_recovery::reconcile_completed(&state, &job);
    }
    service.refresh_characters(project_id).map_err(error)?;
    let mut characters = service
        .list_characters(project_id, query.character_page.unwrap_or(1))
        .map_err(error)?;
    let index = service.character_index(project_id).map_err(error)?;
    if let Some(search) = query.search.filter(|value| !value.trim().is_empty()) {
        let needle = search.to_lowercase();
        let found: Vec<_> = index
            .iter()
            .filter(|character| {
                character.name.to_lowercase().contains(&needle)
                    || character
                        .aliases
                        .iter()
                        .any(|name| name.to_lowercase().contains(&needle))
            })
            .cloned()
            .collect();
        characters.total = found.len();
        characters.total_pages = found.len().div_ceil(5).max(1);
        characters.page = query
            .character_page
            .unwrap_or(1)
            .max(1)
            .min(characters.total_pages);
        characters.items = found
            .into_iter()
            .skip((characters.page - 1) * 5)
            .take(5)
            .collect();
    }
    let mut assets = service
        .list_assets(project_id, ImageAssetFilter::default())
        .map_err(error)?;
    assets.retain(|asset| asset.purpose != "video_first_frame");
    enrich_asset_model_provenance(&store, &mut assets);
    Ok(Json(json!({
        "projectName": storage(&state)?.get_project(project_id).map_err(|err| storage_error_response(err).into_response())?.name,
        "characters":characters, "characterIndex":index,
        "characterRedirects":service.character_redirects(project_id).map_err(error)?,
        "identityRecovery":storage(&state)?.illustration_identity_recovery_status(project_id).map_err(|err| storage_error_response(err).into_response())?,
        "scenes":service.list_scenes(project_id, query.chapter_id.as_deref()).map_err(error)?,
        "assets":assets,
        "jobs":service.list_jobs(project_id).map_err(error)?,
        "placements":service.list_placements(project_id, query.chapter_id.as_deref()).map_err(error)?,
        "cover":service.get_cover(project_id).map_err(error)?,
        "thumbnailCrop":service.get_cover_crop(project_id).map_err(error)?,
        "models":image_models(&state)?,
    })))
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct IllustrationBatchCreateRequest {
    #[serde(default = "default_batch_purpose")]
    purpose: String,
    #[serde(default)]
    character_ids: Vec<EntityId>,
    #[serde(default)]
    style_ids: Vec<String>,
    #[serde(default)]
    reference_asset_by_character: std::collections::BTreeMap<EntityId, EntityId>,
    #[serde(default)]
    skip_existing_portraits: bool,
    #[serde(default)]
    request_id: Option<String>,
    #[serde(default)]
    scene_ids: Vec<String>,
    mode: String,
    #[serde(default)]
    style_id: Option<String>,
    #[serde(default)]
    prompt_model_id: Option<EntityId>,
    #[serde(default)]
    prompt_template_id: Option<EntityId>,
    #[serde(default)]
    image_model_id: Option<EntityId>,
    #[serde(default)]
    requested_size: Option<String>,
    #[serde(default)]
    resolution: Option<String>,
    #[serde(default)]
    concurrency: Option<u8>,
    #[serde(default)]
    prompt_max_attempts: Option<u8>,
    #[serde(default)]
    image_max_attempts: Option<u8>,
    #[serde(default)]
    participants_by_scene: HashMap<String, Vec<EntityId>>,
}

fn global_default_id(storage: &Storage, key: &str) -> Result<Option<EntityId>, Response> {
    let config: Value = serde_json::from_str(
        &storage
            .get_global_config()
            .map_err(|err| storage_error_response(err).into_response())?
            .provider_json,
    )
    .map_err(|_| invalid("全局模型配置 JSON 无效"))?;
    let defaults = config
        .get("defaults")
        .or_else(|| config.get("defaultConfig"))
        .or_else(|| config.get("default_config"))
        .and_then(Value::as_object);
    defaults
        .and_then(|value| value.get(key))
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(|value| {
            value
                .parse::<EntityId>()
                .map_err(|_| invalid(format!("默认配置 {key} 不是有效的模型 ID")))
        })
        .transpose()
}

fn preferred_batch_size(capability: &renovel_providers::ImageCapability) -> Option<String> {
    capability
        .sizes
        .iter()
        .find(|size| size.size == "1024x1536")
        .or_else(|| {
            capability.sizes.iter().find(|size| {
                size.size.contains("x") && {
                    let mut parts = size.size.split('x');
                    let width = parts.next().and_then(|value| value.parse::<f64>().ok());
                    let height = parts.next().and_then(|value| value.parse::<f64>().ok());
                    width
                        .zip(height)
                        .is_some_and(|(width, height)| width < height)
                }
            })
        })
        .or_else(|| capability.sizes.first())
        .map(|size| size.size.clone())
}

fn image_model_capability(
    storage: &Storage,
    model_id: EntityId,
) -> Result<
    (
        renovel_storage::ModelRecord,
        renovel_providers::ImageCapability,
    ),
    Response,
> {
    let record = storage
        .get_model_record(model_id)
        .map_err(|err| storage_error_response(err).into_response())?;
    if !is_image_model(&record) {
        return Err(invalid("请选择已配置的图片模型"));
    }
    let config: Value = serde_json::from_str(&record.model.config_json)
        .map_err(|_| invalid("图片模型配置 JSON 无效"))?;
    let capability = image_capability_for_config(&record.model.model_id, &config)
        .map_err(|err| provider_error_response(err).into_response())?;
    Ok((record, capability))
}

fn primary_portrait_ids(
    characters: &[IllustrationCharacter],
    assets: &[ImageAsset],
) -> HashMap<EntityId, EntityId> {
    characters
        .iter()
        .filter_map(|character| {
            let asset_id = character.primary_portrait_asset_id?;
            let character_id = character.id.to_string();
            assets
                .iter()
                .any(|asset| {
                    asset.id == asset_id
                        && asset.purpose == "character"
                        && asset.target_id.as_deref() == Some(character_id.as_str())
                })
                .then_some((character.id, asset_id))
        })
        .collect()
}

fn canonical_scene_character_ids(
    service: &IllustrationService,
    project_id: EntityId,
    character_ids: &[EntityId],
) -> Result<Vec<EntityId>, IllustrationError> {
    let mut seen = HashSet::new();
    character_ids
        .iter()
        .map(|id| service.canonical_character_id(project_id, *id))
        .collect::<Result<Vec<_>, _>>()
        .map(|ids| ids.into_iter().filter(|id| seen.insert(*id)).collect())
}

pub(crate) fn batch_scene_character_ids(
    service: &IllustrationService,
    project_id: EntityId,
    scene: &IllustrationScene,
) -> Result<Vec<EntityId>, IllustrationError> {
    let character_ids = match scene.draft.as_ref() {
        Some(draft) if draft.characters_confirmed => &draft.character_ids,
        _ => &scene.candidate_character_ids,
    };
    canonical_scene_character_ids(service, project_id, character_ids)
}

#[derive(Default, Deserialize)]
struct BatchPurposeQuery {
    purpose: Option<String>,
}

impl BatchPurposeQuery {
    fn purpose(&self) -> Result<&str, Response> {
        match self.purpose.as_deref().unwrap_or("scene") {
            purpose @ ("scene" | "character") => Ok(purpose),
            _ => Err(invalid("不支持的批次类型")),
        }
    }
}

async fn batch_options(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Query(query): Query<BatchPurposeQuery>,
) -> ApiResult {
    let purpose = query.purpose()?.to_owned();
    resume_project_batches(&state, project_id)?;
    tokio::task::spawn_blocking(move || {
        if purpose == "character" {
            character_batches::options(state, project_id)
        } else {
            build_batch_options(state, project_id)
        }
    })
    .await
    .map_err(|_| invalid("一键生成选项读取失败"))?
}

fn build_batch_options(state: AppState, project_id: EntityId) -> ApiResult {
    let service = service(&state)?;
    let store = storage(&state)?;
    let scenes = service.list_scenes(project_id, None).map_err(error)?;
    let assets = service
        .list_assets(project_id, ImageAssetFilter::default())
        .map_err(error)?;
    let characters = service.character_index(project_id).map_err(error)?;
    let placements = service.list_placements(project_id, None).map_err(error)?;
    let active_scene_ids = scenes
        .iter()
        .map(|scene| store.illustration_batch_for_scene(project_id, &scene.id))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|value| error(value.into()))?
        .into_iter()
        .flatten()
        .map(|scene| scene.scene_id)
        .collect::<HashSet<_>>();
    let portraits = primary_portrait_ids(&characters, &assets);
    let rows = scenes
        .into_iter()
        .map(|scene| -> Result<Value, IllustrationError> {
            let has_asset = assets.iter().any(|asset| {
                asset.purpose == "scene" && asset.target_id.as_deref() == Some(scene.id.as_str())
            });
            let placement_count = placements.iter().filter(|placement| placement.scene_id == scene.id).count();
            let lock_reason = if has_asset {
                Some("已有插图，请使用当前场景生成重新生成".to_owned())
            } else if active_scene_ids.contains(&scene.id) {
                Some("一键生成正在处理此场景".to_owned())
            } else if scene.review_required {
                Some("未完成场景定位".to_owned())
            } else {
                None
            };
            let scene_character_ids = batch_scene_character_ids(&service, project_id, &scene)?;
            let eligible_character_ids = scene_character_ids
                .into_iter()
                .filter(|id| portraits.contains_key(id))
                .collect::<Vec<_>>();
            Ok(json!({
                "scene": scene,
                "hasAsset": has_asset,
                "placementCount": placement_count,
                "locked": lock_reason.is_some(),
                "lockReason": lock_reason,
                "eligibleCharacterIds": eligible_character_ids,
                // Text-to-image can generate directly from the scene evidence. Role
                // confirmation and primary portraits are only required by the
                // image-to-image mode below.
                "textToImageSelectable": !has_asset && !active_scene_ids.contains(&scene.id) && !scene.review_required,
                "imageToImageSelectable": !has_asset && !active_scene_ids.contains(&scene.id) && !scene.review_required && !eligible_character_ids.is_empty(),
            }))
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(error)?;
    let image_model_id = global_default_id(&store, "imageModelId")?;
    let prompt_model_id = global_default_id(&store, "illustrationPromptModelId")?;
    let prompt_template_id = global_default_id(&store, "illustrationPromptTemplateId")?;
    let category_catalog = categories::summary_categories(&store, project_id)?;
    Ok(Json(json!({
        "scenes": rows,
        "characters": characters,
        "models": image_models(&state)?,
        "sceneCategoryCatalog": category_catalog,
        "defaults": {
            "imageModelId": image_model_id,
            "promptModelId": prompt_model_id,
            "promptTemplateId": prompt_template_id,
            "mode": "text_to_image",
            "styleId": "photorealistic",
            "concurrency": 2,
            "promptMaxAttempts": 2,
            "imageMaxAttempts": 2,
        },
        "batches": store.list_illustration_batches(project_id).map_err(|err| error(err.into()))?.into_iter().filter(|batch| batch.purpose == "scene").collect::<Vec<_>>(),
    })))
}

async fn list_batches(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Query(query): Query<BatchPurposeQuery>,
) -> ApiResult {
    let purpose = query.purpose()?;
    resume_project_batches(&state, project_id)?;
    let store = storage(&state)?;
    Ok(Json(
        json!({"batches":store.list_illustration_batches(project_id).map_err(|err| error(err.into()))?.into_iter().filter(|batch| batch.purpose == purpose).collect::<Vec<_>>()}),
    ))
}

async fn create_batch(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(mut request): Json<IllustrationBatchCreateRequest>,
) -> ApiResult {
    let _activity = state.background_work.begin().map_err(invalid)?;
    if request.purpose == "character" {
        return character_batches::create(state, project_id, request).await;
    }
    if request.purpose != "scene" {
        return Err(invalid("不支持的批次类型"));
    }
    request.scene_ids = request
        .scene_ids
        .into_iter()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .collect();
    if request.scene_ids.is_empty() {
        return Err(invalid("请至少选择一个可生成场景"));
    }
    if !matches!(request.mode.as_str(), "text_to_image" | "image_to_image") {
        return Err(invalid("生成模式必须是文生图或图生图"));
    }
    let concurrency = request.concurrency.unwrap_or(2);
    let prompt_max_attempts = request.prompt_max_attempts.unwrap_or(2);
    let image_max_attempts = request.image_max_attempts.unwrap_or(1);
    if !(1..=8).contains(&concurrency) {
        return Err(invalid("并发数必须在 1 到 8 之间"));
    }
    if !(1..=5).contains(&prompt_max_attempts) || !(1..=5).contains(&image_max_attempts) {
        return Err(invalid("每个阶段最多尝试次数必须在 1 到 5 之间"));
    }
    let store = storage(&state)?;
    let service = service(&state)?;
    let image_model_id = request
        .image_model_id
        .or(Some(
            global_default_id(&store, "imageModelId")?
                .ok_or_else(|| invalid("请先设置默认生图模型"))?,
        ))
        .ok_or_else(|| invalid("请先设置默认生图模型"))?;
    let (image_record, capability) = image_model_capability(&store, image_model_id)?;
    let supported_mode = match request.mode.as_str() {
        "text_to_image" => capability.generation_model_id.is_some(),
        "image_to_image" => capability.edit_model_id.is_some(),
        _ => false,
    };
    if !supported_mode {
        return Err(invalid("所选生图模型不支持当前生成模式"));
    }
    let style_id = if request.mode == "text_to_image" {
        let style = request
            .style_id
            .unwrap_or_else(|| "photorealistic".to_owned());
        if !matches!(
            style.as_str(),
            "photorealistic" | "japanese_game_cg" | "japanese_anime" | "korean_manhwa"
        ) {
            return Err(invalid("请选择真人、3D、日漫或韩漫风格"));
        }
        Some(style)
    } else {
        if request.style_id.is_some() {
            return Err(invalid("图生图沿用参考图风格，不需要选择风格"));
        }
        None
    };
    let requested_size = request
        .requested_size
        .or_else(|| preferred_batch_size(&capability))
        .ok_or_else(|| invalid("所选生图模型没有可用图片尺寸"))?;
    if !capability
        .sizes
        .iter()
        .any(|size| size.size == requested_size)
    {
        return Err(invalid("所选图片尺寸不受当前生图模型支持"));
    }
    let resolution = request.resolution.or_else(|| {
        capability
            .resolution
            .as_ref()
            .and_then(|value| value.options.first().map(|option| option.value.clone()))
    });
    capability
        .selected_resolution(Some(&requested_size), resolution.as_deref())
        .map_err(invalid)?;
    let prompt_model_id = request
        .prompt_model_id
        .or(global_default_id(&store, "illustrationPromptModelId")?);
    let prompt_model_id = prompt_model_id.ok_or_else(|| invalid("请先设置默认生图提示词模型"))?;
    let prompt_record = store
        .get_model_record(prompt_model_id)
        .map_err(|err| storage_error_response(err).into_response())?;
    if is_image_model(&prompt_record) {
        return Err(invalid("提示词模型必须是文本模型"));
    }
    let prompt_template_id = request
        .prompt_template_id
        .or(global_default_id(&store, "illustrationPromptTemplateId")?);
    let resolved_prompt = illustration_prompts::resolve_prompt_model_with_overrides(
        &store,
        project_id,
        "scene",
        Some(prompt_model_id),
        prompt_template_id,
    )
    .map_err(invalid)?;
    let scenes = service.list_scenes(project_id, None).map_err(error)?;
    let assets = service
        .list_assets(project_id, ImageAssetFilter::default())
        .map_err(error)?;
    let characters = service.character_index(project_id).map_err(error)?;
    let portraits = primary_portrait_ids(&characters, &assets);
    let mut seen = HashSet::new();
    let mut batch_scenes = Vec::with_capacity(request.scene_ids.len());
    let batch_id = EntityId::new_v4();
    for scene_id in &request.scene_ids {
        if !seen.insert(scene_id.clone()) {
            return Err(invalid("同一场景不能重复选择"));
        }
        let scene = scenes
            .iter()
            .find(|scene| scene.id == *scene_id)
            .ok_or_else(|| invalid("所选场景不存在或已刷新"))?;
        if assets.iter().any(|asset| {
            asset.purpose == "scene" && asset.target_id.as_deref() == Some(scene.id.as_str())
        }) {
            return Err(invalid(format!(
                "场景 {} 已有插图，请使用当前场景生成重新生成",
                scene.id
            )));
        }
        if store
            .illustration_batch_for_scene(project_id, &scene.id)
            .map_err(|value| error(value.into()))?
            .is_some()
        {
            return Err(invalid("所选场景已经在其他一键生成批次中"));
        }
        if scene.review_required {
            return Err(invalid("所选场景尚未完成定位"));
        }
        let participant_ids = if request.mode == "image_to_image" {
            let scene_character_ids =
                batch_scene_character_ids(&service, project_id, scene).map_err(error)?;
            let selected = request
                .participants_by_scene
                .get(&scene.id)
                .map(|ids| canonical_scene_character_ids(&service, project_id, ids))
                .transpose()
                .map_err(error)?
                .unwrap_or_else(|| {
                    scene_character_ids
                        .iter()
                        .filter(|id| portraits.contains_key(id))
                        .copied()
                        .collect()
                });
            let mut participant_seen = HashSet::new();
            if selected.is_empty() {
                return Err(invalid(format!(
                    "场景 {} 没有可用主立绘，无法使用图生图",
                    scene.id
                )));
            }
            for id in &selected {
                if !participant_seen.insert(*id)
                    || !scene_character_ids.contains(id)
                    || !portraits.contains_key(id)
                {
                    return Err(invalid(format!("场景 {} 的图生图角色选择无效", scene.id)));
                }
            }
            selected
        } else {
            // Text-to-image does not depend on scene-role confirmation. If a
            // confirmed draft exists, keep its participants in the frozen
            // prompt context; otherwise generate from the scene evidence alone.
            scene
                .draft
                .as_ref()
                .filter(|draft| draft.characters_confirmed)
                .map(|draft| {
                    canonical_scene_character_ids(&service, project_id, &draft.character_ids)
                })
                .transpose()
                .map_err(error)?
                .unwrap_or_default()
        };
        // Text-to-image keeps the scene participants in the frozen prompt
        // input, but it must not bind their portrait files as image
        // references. The generation model's text mode commonly has a zero
        // reference-image limit; only image-to-image batches consume the
        // selected primary portraits.
        let reference_asset_ids = if request.mode == "image_to_image" {
            participant_ids
                .iter()
                .filter_map(|id| portraits.get(id).copied())
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        if request.mode == "image_to_image" && reference_asset_ids.len() > capability.max_references
        {
            return Err(invalid(format!(
                "场景 {} 需要 {} 张参考图，超过模型上限 {}",
                scene.id,
                reference_asset_ids.len(),
                capability.max_references
            )));
        }
        batch_scenes.push(IllustrationBatchScene {
            progress: IllustrationBatchProgress {
                id: EntityId::new_v4(),
                batch_id,
                project_id,
                status: "queued".to_owned(),
                prompt_attempts: 0,
                image_attempts: 0,
                prompt_task_id: None,
                image_job_id: None,
                prompt_draft_id: None,
                asset_id: None,
                error: None,
                created_at: batch_now(),
                updated_at: batch_now(),
            },
            scene_id: scene.id.clone(),
            chapter_id: scene.source.chapter_id.clone(),
            chapter_order: scene.chapter_order,
            participant_character_ids: participant_ids,
            reference_asset_ids,
            placement_id: None,
        });
    }
    let batch = IllustrationBatch {
        purpose: "scene".into(),
        request_id: None,
        request_hash: None,
        skipped: 0,
        character_items: Vec::new(),

        id: batch_id,
        project_id,
        config: IllustrationBatchConfig {
            style_ids: Vec::new(),
            skip_existing_portraits: false,
            mode: request.mode,
            style_id,
            prompt_model_id: Some(prompt_model_id),
            prompt_model_revision: Some(resolved_prompt.model_revision),
            prompt_template_id,
            prompt_template_snapshot: resolved_prompt.prompt_template.clone(),
            prompt_template_frozen: true,
            image_model_id: image_record.model.id,
            image_model_revision: image_record.model.revision,
            image_model_config_hash: image_record.config_hash.clone(),
            requested_size,
            resolution,
            concurrency,
            prompt_max_attempts,
            image_max_attempts,
        },
        status: "queued".to_owned(),
        total: batch_scenes.len(),
        succeeded: 0,
        failed: 0,
        cancelled: 0,
        created_at: batch_now(),
        updated_at: batch_now(),
        cancel_requested: false,
        scenes: batch_scenes.clone(),
    };
    store
        .create_illustration_batch(&batch, &batch_scenes)
        .map_err(|value| {
            if value
                .to_string()
                .contains("illustration_batch_active_scene")
            {
                invalid("所选场景已经在其他一键生成批次中")
            } else {
                error(value.into())
            }
        })?;
    spawn_batch_worker(state, batch_id);
    Ok(Json(
        json!({"batch":store.get_illustration_batch(batch_id).map_err(|value| error(value.into()))?}),
    ))
}

async fn get_batch(
    State(state): State<AppState>,
    Path((project_id, batch_id)): Path<(EntityId, EntityId)>,
) -> ApiResult {
    let batch = storage(&state)?
        .get_illustration_batch(batch_id)
        .map_err(|err| error(err.into()))?;
    if batch.project_id != project_id {
        return Err(invalid("批次不属于当前项目"));
    }
    if matches!(batch.status.as_str(), "queued" | "running" | "cancelling") {
        spawn_batch_worker(state.clone(), batch.id);
    }
    Ok(Json(json!({"batch":batch})))
}

async fn cancel_batch(
    State(state): State<AppState>,
    Path((project_id, batch_id)): Path<(EntityId, EntityId)>,
) -> ApiResult {
    let store = storage(&state)?;
    let mut batch = store
        .get_illustration_batch(batch_id)
        .map_err(|err| error(err.into()))?;
    if batch.project_id != project_id {
        return Err(invalid("批次不属于当前项目"));
    }
    if matches!(
        batch.status.as_str(),
        "completed" | "completed_with_failures" | "cancelled"
    ) {
        return Ok(Json(json!({"batch":batch})));
    }
    batch.cancel_requested = true;
    batch.status = "cancelling".to_owned();
    batch.updated_at = batch_now();
    store
        .update_illustration_batch(&batch)
        .map_err(|err| error(err.into()))?;
    state
        .illustration_requests
        .cancel(&format!("batch/{batch_id}"))
        .map_err(invalid)?;
    Ok(Json(
        json!({"batch":store.get_illustration_batch(batch_id).map_err(|err| error(err.into()))?}),
    ))
}

fn resume_project_batches(state: &AppState, project_id: EntityId) -> Result<(), Response> {
    let batches = storage(state)?
        .list_illustration_batches(project_id)
        .map_err(|err| storage_error_response(err).into_response())?;
    for batch in batches {
        if matches!(batch.status.as_str(), "queued" | "running" | "cancelling") {
            spawn_batch_worker(state.clone(), batch.id);
        }
    }
    Ok(())
}

fn batch_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_secs().min(i64::MAX as u64) as i64)
        .unwrap_or_default()
}

fn batch_storage(state: &AppState) -> Result<Arc<Storage>, String> {
    storage(state).map_err(|_| "插图批次存储不可用".to_owned())
}

fn batch_service(state: &AppState) -> Result<IllustrationService, String> {
    service(state).map_err(|_| "插图批次服务不可用".to_owned())
}

fn batch_scene_update<T: BatchWorkItem>(
    store: &Storage,
    scene: &mut T,
    status: &str,
    error: Option<String>,
) -> Result<(), String> {
    scene.status = status.to_owned();
    scene.error = error;
    scene.updated_at = batch_now();
    *scene = scene.save(store)?;
    store
        .refresh_illustration_batch_summary(scene.batch_id)
        .map_err(|value| value.to_string())?;
    Ok(())
}

fn batch_input<T: BatchWorkItem>(
    batch: &IllustrationBatch,
    scene: &T,
    prompt_context_hash: Option<String>,
) -> IllustrationInput {
    scene.input(batch, prompt_context_hash)
}

fn batch_error_response(response: Response, phase: &str) -> String {
    format!("{phase}失败（HTTP {}）", response.status().as_u16())
}

fn is_unknown_image_error(error: &ImageError) -> bool {
    error.is_unknown_outcome()
}

fn batch_prompt_input_model(config: &IllustrationBatchConfig) -> Value {
    json!(config.image_model_id.to_string())
}

fn batch_scene_cancelled(state: &AppState, batch_id: EntityId, token: &CancellationToken) -> bool {
    if token.is_cancelled() {
        return true;
    }
    storage(state)
        .ok()
        .and_then(|store| store.get_illustration_batch(batch_id).ok())
        .is_some_and(|batch| batch.cancel_requested || batch.status == "cancelling")
}

fn spawn_batch_worker(state: AppState, batch_id: EntityId) {
    let key = format!("batch/{batch_id}");
    let guard = match state.illustration_requests.begin(&key) {
        Ok(guard) => guard,
        Err(_) => return,
    };
    let token = guard.token.clone();
    tokio::spawn(async move {
        let _guard = guard;
        if let Err(message) = run_batch(&state, batch_id, &token).await {
            if let Ok(store) = batch_storage(&state) {
                if let Ok(mut batch) = store.get_illustration_batch(batch_id) {
                    batch.status = "completed_with_failures".to_owned();
                    batch.updated_at = batch_now();
                    let _ = store.update_illustration_batch(&batch);
                    let _ = store.refresh_illustration_batch_summary(batch_id);
                }
            }
            eprintln!("illustration batch {batch_id} failed: {message}");
        }
    });
}

async fn run_batch(
    state: &AppState,
    batch_id: EntityId,
    token: &CancellationToken,
) -> Result<(), String> {
    let store = batch_storage(state)?;
    let mut batch = store
        .get_illustration_batch(batch_id)
        .map_err(|value| value.to_string())?;
    if matches!(
        batch.status.as_str(),
        "completed" | "completed_with_failures" | "cancelled"
    ) {
        return Ok(());
    }
    batch.status = if batch.cancel_requested {
        "cancelling".to_owned()
    } else {
        "running".to_owned()
    };
    batch.updated_at = batch_now();
    store
        .update_illustration_batch(&batch)
        .map_err(|value| value.to_string())?;
    let semaphore = Arc::new(tokio::sync::Semaphore::new(
        batch.config.concurrency as usize,
    ));
    let mut handles = Vec::new();
    let tasks = batch
        .scenes
        .iter()
        .cloned()
        .map(batch_execution::BatchTask::Scene)
        .chain(
            batch
                .character_items
                .iter()
                .cloned()
                .map(batch_execution::BatchTask::Character),
        );
    for task in tasks.filter(batch_execution::BatchTask::runnable) {
        let state = state.clone();
        let semaphore = Arc::clone(&semaphore);
        let token = token.clone();
        handles.push(tokio::spawn(async move {
            let permit = semaphore
                .acquire_owned()
                .await
                .map_err(|_| "批次并发调度已关闭".to_owned())?;
            let result = task.run(&state, &token).await;
            drop(permit);
            result
        }));
    }
    for handle in handles {
        if let Err(error) = handle
            .await
            .map_err(|value| format!("场景任务线程失败：{value}"))?
        {
            eprintln!("illustration batch {batch_id} scene failed: {error}");
        }
    }
    let mut final_batch = store
        .refresh_illustration_batch_summary(batch_id)
        .map_err(|value| value.to_string())?;
    if !final_batch.cancel_requested && !token.is_cancelled() {
        for mut scene in final_batch.scenes.clone() {
            if matches!(
                scene.status.as_str(),
                "queued" | "prompting" | "generating" | "placing"
            ) {
                batch_scene_update(
                    store.as_ref(),
                    &mut scene,
                    "failed",
                    Some("批次场景执行器未完成该场景".to_owned()),
                )?;
            }
        }
        for mut item in final_batch.character_items.clone() {
            if matches!(item.status.as_str(), "queued" | "prompting" | "generating") {
                batch_scene_update(
                    &store,
                    &mut item,
                    "failed",
                    Some("角色任务执行器未完成该任务".into()),
                )?;
            }
        }
        final_batch = store
            .refresh_illustration_batch_summary(batch_id)
            .map_err(|value| value.to_string())?;
    }
    if final_batch.cancel_requested || token.is_cancelled() {
        for mut scene in final_batch.scenes.clone() {
            if scene.status == "queued" {
                batch_scene_update(
                    store.as_ref(),
                    &mut scene,
                    "cancelled",
                    Some("批次已取消".to_owned()),
                )?;
            }
        }
        for mut item in final_batch.character_items.clone() {
            if matches!(item.status.as_str(), "queued" | "prompting" | "generating") {
                batch_scene_update(&store, &mut item, "cancelled", Some("批次已取消".into()))?;
            }
        }
        final_batch = store
            .refresh_illustration_batch_summary(batch_id)
            .map_err(|value| value.to_string())?;
        final_batch.status = "cancelled".to_owned();
    } else if final_batch.failed > 0 {
        final_batch.status = "completed_with_failures".to_owned();
    } else {
        final_batch.status = "completed".to_owned();
    }
    final_batch.updated_at = batch_now();
    store
        .update_illustration_batch(&final_batch)
        .map_err(|value| value.to_string())?;
    Ok(())
}

async fn run_batch_scene(
    state: &AppState,
    original_scene: &IllustrationBatchScene,
    token: &CancellationToken,
) -> Result<(), String> {
    let store = batch_storage(state)?;
    let batch = store
        .get_illustration_batch(original_scene.batch_id)
        .map_err(|value| value.to_string())?;
    let mut scene = store
        .get_illustration_batch(original_scene.batch_id)
        .map_err(|value| value.to_string())?
        .scenes
        .into_iter()
        .find(|value| value.id == original_scene.id)
        .ok_or_else(|| "批次场景不存在".to_owned())?;
    if batch_scene_cancelled(state, batch.id, token) {
        batch_scene_update(
            store.as_ref(),
            &mut scene,
            "cancelled",
            Some("批次已取消".to_owned()),
        )?;
        return Ok(());
    }
    let prompt = if let Some(prompt_id) = scene.prompt_draft_id {
        store
            .get_visible_image_prompt_draft(prompt_id)
            .map_err(|value| value.to_string())?
    } else {
        batch_scene_update(store.as_ref(), &mut scene, "prompting", None)?;
        let Some(prompt) = run_batch_prompt(state, &batch, &mut scene, token).await? else {
            return Ok(());
        };
        prompt
    };
    if batch_scene_cancelled(state, batch.id, token) {
        batch_scene_update(
            store.as_ref(),
            &mut scene,
            "cancelled",
            Some("批次已取消".to_owned()),
        )?;
        return Ok(());
    }
    let asset_id = if let Some(existing_asset_id) = scene.asset_id {
        existing_asset_id
    } else if let Some(existing_job_id) = scene.image_job_id {
        let job = batch_service(state)?
            .get_job(existing_job_id)
            .map_err(|value| value.to_string())?;
        match job.status.as_str() {
            "succeeded" => job
                .asset_id
                .ok_or_else(|| "已完成的生图任务缺少图片资产".to_owned())?,
            "queued" | "sent" | "running" | "unknown" => {
                image_recovery::spawn_if_running(state, &job);
                batch_scene_update(
                    store.as_ref(),
                    &mut scene,
                    "unknown",
                    Some(
                        if image_recovery::can_recover(&job) {
                            "正在恢复原生图任务，可在生成记录中查看进度"
                        } else {
                            "原生图任务结果待核查；未自动重复提交"
                        }
                        .to_owned(),
                    ),
                )?;
                return Ok(());
            }
            _ => {
                batch_scene_update(store.as_ref(), &mut scene, "failed", job.error.clone())?;
                return Ok(());
            }
        }
    } else {
        batch_scene_update(store.as_ref(), &mut scene, "generating", None)?;
        let Some(asset_id) = run_batch_image(state, &batch, &mut scene, &prompt, token).await?
        else {
            return Ok(());
        };
        asset_id
    };
    scene.asset_id = Some(asset_id);
    batch_scene_update(store.as_ref(), &mut scene, "placing", None)?;
    let placement = batch_service(state)?.insert_illustration(PlacementRequest {
        project_id: batch.project_id,
        scene_id: scene.scene_id.clone(),
        asset_id,
        expected_output_hash: None,
        manual_after_byte: None,
        caption: "场景插图".to_owned(),
    });
    match placement {
        Ok(placement) => {
            scene.placement_id = Some(placement.id);
            batch_scene_update(store.as_ref(), &mut scene, "succeeded", None)?;
        }
        Err(error) => {
            batch_scene_update(
                store.as_ref(),
                &mut scene,
                "placement_pending",
                Some(error.to_string()),
            )?;
        }
    }
    Ok(())
}

async fn run_batch_prompt<T: BatchWorkItem>(
    state: &AppState,
    batch: &IllustrationBatch,
    scene: &mut T,
    token: &CancellationToken,
) -> Result<Option<ImagePromptDraft>, String> {
    let store = batch_storage(state)?;
    let first_attempt = scene.prompt_attempts.saturating_add(1);
    if first_attempt > batch.config.prompt_max_attempts {
        batch_scene_update(
            store.as_ref(),
            scene,
            "failed",
            Some(format!(
                "提示词生成失败，已耗尽 {} 次尝试",
                batch.config.prompt_max_attempts
            )),
        )?;
        return Ok(None);
    }
    let mut last_error = None;
    for attempt in first_attempt..=batch.config.prompt_max_attempts {
        if batch_scene_cancelled(state, batch.id, token) {
            batch_scene_update(
                store.as_ref(),
                scene,
                "cancelled",
                Some("批次已取消".to_owned()),
            )?;
            return Ok(None);
        }
        if !scene.ready(batch, &store)? {
            return Ok(None);
        }
        scene.prompt_attempts = attempt;
        if let Some(model_id) = batch.config.prompt_model_id {
            let record = store
                .get_model_record(model_id)
                .map_err(|error| error.to_string())?;
            if batch
                .config
                .prompt_model_revision
                .is_some_and(|revision| revision != record.model.revision)
            {
                return Err("提示词模型配置已变化，请重新创建批次".into());
            }
        }
        scene.error = None;
        scene.status = "prompting".to_owned();
        scene.updated_at = batch_now();
        *scene = scene.save(&store)?;
        let input = batch_input(batch, scene, None);
        let request_id = format!(
            "batch/{}/{}/prompt/{attempt}/{}",
            batch.id,
            scene.id,
            uuid::Uuid::new_v4()
        );
        let input_hash =
            sha256_hex(&serde_json::to_vec(&input).map_err(|value| value.to_string())?);
        let task = store
            .begin_illustration_prompt_task(batch.project_id, &request_id, &input_hash, &input)
            .map_err(|value| value.to_string())?;
        scene.prompt_task_id = Some(task.id);
        scene.updated_at = batch_now();
        *scene = scene.save(&store)?;
        let guard = state
            .illustration_requests
            .begin(&format!("prompt/{}/{request_id}", batch.project_id))
            .map_err(|value| value.to_owned())?;
        let image_model = batch_prompt_input_model(&batch.config);
        let result = run_prompt_attempt(
            state,
            &input,
            Some(&image_model),
            batch.config.prompt_model_id,
            None,
            true,
            batch.config.prompt_template_snapshot.clone(),
            &request_id,
            task.id,
            &guard.token,
            true,
        )
        .await;
        drop(guard);
        match result {
            Ok(draft) => {
                store
                    .finish_illustration_prompt_task(
                        task.id,
                        "succeeded",
                        Some(draft.id),
                        None,
                        None,
                    )
                    .map_err(|value| value.to_string())?;
                scene.prompt_draft_id = Some(draft.id);
                scene.error = None;
                scene.updated_at = batch_now();
                *scene = scene.save(&store)?;
                return Ok(Some(draft));
            }
            Err(response) => {
                let cancelled =
                    token.is_cancelled() || batch_scene_cancelled(state, batch.id, token);
                let failure = batch_error_response(response, "提示词生成");
                store
                    .finish_illustration_prompt_task(
                        task.id,
                        if cancelled { "cancelled" } else { "failed" },
                        None,
                        Some(if cancelled {
                            "CANCELLED"
                        } else {
                            "PROMPT_FAILED"
                        }),
                        Some(&failure),
                    )
                    .map_err(|value| value.to_string())?;
                if cancelled {
                    batch_scene_update(
                        store.as_ref(),
                        scene,
                        "cancelled",
                        Some("批次已取消".to_owned()),
                    )?;
                    return Ok(None);
                }
                last_error = Some(failure.clone());
                scene.error = Some(format!("第 {attempt} 次：{failure}"));
                scene.updated_at = batch_now();
                *scene = scene.save(&store)?;
            }
        }
    }
    let message = last_error
        .map(|failure| {
            format!(
                "提示词生成失败，已耗尽 {} 次尝试：{failure}",
                batch.config.prompt_max_attempts
            )
        })
        .unwrap_or_else(|| {
            format!(
                "提示词生成失败，已耗尽 {} 次尝试",
                batch.config.prompt_max_attempts
            )
        });
    batch_scene_update(store.as_ref(), scene, "failed", Some(message))?;
    Ok(None)
}

async fn run_batch_image<T: BatchWorkItem>(
    state: &AppState,
    batch: &IllustrationBatch,
    scene: &mut T,
    prompt: &ImagePromptDraft,
    token: &CancellationToken,
) -> Result<Option<EntityId>, String> {
    let store = batch_storage(state)?;
    let service = batch_service(state)?;
    let first_attempt = scene.image_attempts.saturating_add(1);
    if first_attempt > batch.config.image_max_attempts {
        batch_scene_update(
            store.as_ref(),
            scene,
            "failed",
            Some(format!(
                "生图失败，已耗尽 {} 次尝试",
                batch.config.image_max_attempts
            )),
        )?;
        return Ok(None);
    }
    for attempt in first_attempt..=batch.config.image_max_attempts {
        if batch_scene_cancelled(state, batch.id, token) {
            batch_scene_update(
                store.as_ref(),
                scene,
                "cancelled",
                Some("批次已取消".to_owned()),
            )?;
            return Ok(None);
        }
        if !scene.ready(batch, &store)? {
            return Ok(None);
        }
        scene.image_attempts = attempt;
        scene.status = "generating".to_owned();
        scene.error = None;
        scene.updated_at = batch_now();
        *scene = scene.save(&store)?;
        let input = batch_input(batch, scene, Some(prompt.context.context_hash.clone()));
        let request_id = format!(
            "batch/{}/{}/image/{attempt}/{}",
            batch.id,
            scene.id,
            uuid::Uuid::new_v4()
        );
        let mut request = ImageJobRequest {
            input,
            request_id,
            model_id: batch.config.image_model_id,
            model_revision: 0,
            effective_prompt: prompt.effective_prompt.clone(),
            prompt_draft_id: Some(prompt.id),
            reference_bindings: Vec::new(),
            parameters: Value::Null,
        };
        let record = store
            .get_model_record(batch.config.image_model_id)
            .map_err(|value| value.to_string())?;
        if record.config_hash != batch.config.image_model_config_hash
            || record.model.revision != batch.config.image_model_revision
        {
            return Err("生图模型配置已变化，请重新创建批次".into());
        }
        let (client, remote_id) = image_connection(state, &record, &mut request)
            .map_err(|response| batch_error_response(response, "生图配置"))?;
        let job = service
            .create_batch_job_with_remote_model(request, &remote_id, &record.config_hash)
            .map_err(|value| value.to_string())?;
        scene.image_job_id = Some(job.id);
        scene.updated_at = batch_now();
        *scene = scene.save(&store)?;
        if batch_scene_cancelled(state, batch.id, token) && job.status == "queued" {
            let _ = service.cancel_job(job.id);
            batch_scene_update(
                store.as_ref(),
                scene,
                "cancelled",
                Some("批次已取消".to_owned()),
            )?;
            return Ok(None);
        }
        let guard = state
            .illustration_requests
            .begin(&format!("image/{}", job.id))
            .map_err(|value| value.to_owned())?;
        let result = run_image_job(&service, &client, &job, &remote_id, &guard.token).await;
        drop(guard);
        match result {
            Ok(()) => {
                let completed = service.get_job(job.id).map_err(|value| value.to_string())?;
                if let Some(asset_id) = completed.asset_id {
                    return Ok(Some(asset_id));
                }
                scene.error = Some("生图完成但未返回图片资产".to_owned());
            }
            Err(image_error) => {
                let unknown = is_unknown_image_error(&image_error) || token.is_cancelled();
                let message = image_error.safe_summary();
                image_recovery::record_failure(&service, &job, &image_error);
                batch_scene_update(
                    store.as_ref(),
                    scene,
                    if unknown { "unknown" } else { "failed" },
                    Some(message),
                )?;
                return Ok(None);
            }
        }
        scene.updated_at = batch_now();
        *scene = scene.save(&store)?;
    }
    batch_scene_update(
        store.as_ref(),
        scene,
        "failed",
        Some(format!(
            "生图失败，已耗尽 {} 次尝试",
            batch.config.image_max_attempts
        )),
    )?;
    Ok(None)
}
async fn refresh_characters(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
) -> ApiResult {
    Ok(Json(
        json!({"characters":service(&state)?.refresh_characters(project_id).map_err(error)?}),
    ))
}
async fn update_character(
    State(state): State<AppState>,
    Path((project_id, character_id)): Path<(EntityId, EntityId)>,
    Json(request): Json<CharacterUpdate>,
) -> ApiResult {
    Ok(Json(
        json!({"character":service(&state)?.update_character(project_id, character_id, request).map_err(error)?}),
    ))
}
async fn merge_character(
    State(state): State<AppState>,
    Path((project_id, character_id)): Path<(EntityId, EntityId)>,
    Json(request): Json<CharacterMergeRequest>,
) -> ApiResult {
    tokio::task::spawn_blocking(move || {
        Ok(Json(json!({"character":service(&state)?
            .merge_character(project_id, character_id, request).map_err(error)?})))
    })
    .await
    .map_err(|_| invalid("角色合并失败，请刷新后重试。"))?
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrimaryPortraitRequest {
    #[serde(deserialize_with = "required_nullable_asset_id")]
    asset_id: Option<EntityId>,
}
fn required_nullable_asset_id<'de, D>(deserializer: D) -> Result<Option<EntityId>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<EntityId>::deserialize(deserializer)
}
async fn set_primary_portrait(
    State(state): State<AppState>,
    Path((project_id, character_id)): Path<(EntityId, EntityId)>,
    Json(request): Json<PrimaryPortraitRequest>,
) -> ApiResult {
    Ok(Json(json!({"character":service(&state)?
        .set_primary_portrait(project_id, character_id, request.asset_id).map_err(error)?})))
}
async fn save_scene(
    State(state): State<AppState>,
    Path((project_id, scene_id)): Path<(EntityId, String)>,
    Json(mut payload): Json<Value>,
) -> ApiResult {
    payload["projectId"] = json!(project_id);
    payload["sceneId"] = json!(scene_id);
    let request = serde_json::from_value(payload).map_err(|err| invalid(err.to_string()))?;
    Ok(Json(
        json!({"draft":service(&state)?.save_scene_draft(request).map_err(error)?}),
    ))
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CapabilityQuery {
    model_id: Option<EntityId>,
}
async fn global_jobs(State(state): State<AppState>) -> ApiResult {
    tokio::task::spawn_blocking(move || {
        let store=storage(&state)?;
        let projects=store.list_projects().map_err(|err|error(err.into()))?;
        let mut batches = Vec::new();
        let mut batch_job_ids = std::collections::HashSet::new();
        for project in &projects {
            for batch in store.list_illustration_batches(project.id).map_err(|err|error(err.into()))? {
                for scene in batch.progress_items() {
                    if let Some(job_id) = scene.image_job_id {
                        batch_job_ids.insert(job_id);
                    }
                }
                batches.push(json!({
                    "id": batch.id,
                    "projectId": batch.project_id,
                    "projectName": project.name.clone(),
                    "purpose": batch.purpose,
                    "skipped": batch.skipped,
                    "status": batch.status,
                    "total": batch.total,
                    "succeeded": batch.succeeded,
                    "failed": batch.failed,
                    "cancelled": batch.cancelled,
                    "cancelRequested": batch.cancel_requested,
                    "createdAt": batch.created_at,
                    "updatedAt": batch.updated_at,
                }));
            }
        }
        let mut jobs=Vec::new();
        for project in projects {
            for job in store.list_visible_image_jobs(project.id).map_err(|err|error(err.into()))? {
                image_recovery::spawn_if_running(&state, &job);
                let _ = image_recovery::reconcile_completed(&state, &job);
                if batch_job_ids.contains(&job.id) {
                    continue;
                }
                jobs.push((job,project.name.clone()));
            }
        }
        jobs.sort_by_key(|(job,_)|std::cmp::Reverse((job.created_at,job.id)));
        let rows:Vec<_>=jobs.into_iter()
            .map(|(job,name)|json!({"id":job.id,"projectId":job.project_id,"projectName":name,"status":job.status,"purpose":job.request.input.purpose,"targetId":job.request.input.target_id,"assetId":job.asset_id,"error":job.error,"errorDetail":job.request.parameters["imageError"],"canRecover":image_recovery::can_recover(&job),"createdAt":job.created_at,"updatedAt":job.updated_at})).collect();
        batches.sort_by_key(|batch| std::cmp::Reverse((batch.get("createdAt").and_then(Value::as_i64).unwrap_or_default(), batch.get("id").and_then(Value::as_str).unwrap_or_default().to_owned())));
        Ok(Json(json!({"jobs":rows,"batches":batches})))
    }).await.map_err(|_|invalid("后台图片任务读取失败"))?
}
async fn delete_job_history(
    State(state): State<AppState>,
    Json(request): Json<ImageHistoryDeleteRequest>,
) -> ApiResult {
    if request.jobs.len().saturating_add(request.batches.len()) > 10_000 {
        return Err(invalid("一次最多清理 10000 条生成记录，请分批选择"));
    }
    tokio::task::spawn_blocking(move || {
        let result = service(&state)?
            .delete_job_history(request)
            .map_err(error)?;
        Ok(Json(json!(result)))
    })
    .await
    .map_err(|_| invalid("清理生成记录失败，请重试"))?
}
async fn capabilities(
    State(state): State<AppState>,
    Query(query): Query<CapabilityQuery>,
) -> ApiResult {
    if let Some(id) = query.model_id {
        let record = stored_model(&state, id)?;
        if !is_image_model(&record) {
            return Err(invalid("请选择图片模型"));
        }
        let config: Value = serde_json::from_str(&record.model.config_json).unwrap_or_default();
        let capability = image_capability_for_config(&record.model.model_id, &config)
            .map_err(|err| provider_error_response(err).into_response())?;
        return Ok(Json(json!({"capability":capability_response(&capability)})));
    }
    Ok(Json(json!({"models":image_models(&state)?})))
}

fn capability_response(capability: &renovel_providers::ImageCapability) -> Value {
    let mut value = serde_json::to_value(capability).expect("image capability is serializable");
    let generation = capability.generation_model_id.is_some();
    let edit = capability.edit_model_id.is_some();
    let modes: Vec<_> = [("text_to_image", generation), ("image_to_image", edit)]
        .into_iter()
        .filter_map(|(mode, enabled)| enabled.then_some(mode))
        .collect();
    value["maxReferenceImages"] = json!(capability.max_references);
    value["referenceLimitSource"] = json!(if capability.evidence.contains("conservative") {
        "conservative"
    } else {
        "reviewed"
    });
    value["modes"] = json!(modes);
    value["modeLimits"] = json!({
        "text_to_image":{"supported":generation,"maxReferenceImages":0},
        "image_to_image":{"supported":edit,"maxReferenceImages":capability.max_references}
    });
    value
}

async fn generate_prompt(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(mut payload): Json<Value>,
) -> ApiResult {
    let _activity = state.background_work.begin().map_err(invalid)?;
    payload["projectId"] = json!(project_id);
    let input: IllustrationInput =
        serde_json::from_value(payload.clone()).map_err(|err| invalid(err.to_string()))?;
    let request_id = payload["requestId"]
        .as_str()
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let key = format!("prompt/{project_id}/{request_id}");
    let store = storage(&state)?;
    let input_hash =
        sha256_hex(&serde_json::to_vec(&input).map_err(|err| invalid(err.to_string()))?);
    let task = store
        .begin_illustration_prompt_task(project_id, &request_id, &input_hash, &input)
        .map_err(|err| error(err.into()))?;
    if task.status == "succeeded" {
        let draft = store
            .get_visible_image_prompt_draft(
                task.draft_id.ok_or_else(|| invalid("提示词任务缺少草稿"))?,
            )
            .map_err(|err| error(err.into()))?;
        return Ok(Json(
            json!({"draft":draft,"requestId":request_id,"visionUsed":false,"task":task}),
        ));
    }
    if task.status != "queued" {
        return Err(error(IllustrationError::Conflict(format!(
            "提示词任务状态为 {}；不会自动重放，请重新点击起草创建新任务",
            task.status
        ))));
    }
    let guard = match state.illustration_requests.begin(&key) {
        Ok(guard) => guard,
        Err(message) => {
            let cancelled = message.contains("cancelled");
            if cancelled {
                let _ = store.finish_illustration_prompt_task(
                    task.id,
                    "cancelled",
                    None,
                    Some("CANCELLED"),
                    Some("用户在起草前取消任务"),
                );
            }
            return Err(error(IllustrationError::Conflict(
                if cancelled {
                    "提示词任务已取消，请重新起草"
                } else {
                    "此提示词任务仍在执行，请等待或取消"
                }
                .to_owned(),
            )));
        }
    };
    let result = run_prompt_attempt(
        &state,
        &input,
        payload.get("imageModelId"),
        optional_entity_id(&payload, "promptModelId").map_err(invalid)?,
        optional_entity_id(&payload, "promptTemplateId").map_err(invalid)?,
        false,
        None,
        &request_id,
        task.id,
        &guard.token,
        false,
    )
    .await;
    match result {
        Ok(draft) => {
            let task = store
                .finish_illustration_prompt_task(task.id, "succeeded", Some(draft.id), None, None)
                .map_err(|err| error(err.into()))?;
            Ok(Json(
                json!({"draft":draft,"requestId":request_id,"visionUsed":false,"task":task}),
            ))
        }
        Err(response) => {
            let cancelled = guard.token.is_cancelled();
            let status = if cancelled { "cancelled" } else { "failed" };
            let code = if cancelled {
                "CANCELLED".to_owned()
            } else {
                format!("HTTP_{}", response.status().as_u16())
            };
            let message = if cancelled {
                "提示词生成已取消，原草稿保留"
            } else {
                "提示词起草未完成，原草稿保留；重新起草需要新的任务"
            };
            let _ = store.finish_illustration_prompt_task(
                task.id,
                status,
                None,
                Some(&code),
                Some(message),
            );
            Err(response)
        }
    }
}
async fn run_prompt_attempt(
    state: &AppState,
    input: &IllustrationInput,
    image_model_id: Option<&Value>,
    prompt_model_id: Option<EntityId>,
    prompt_template_id: Option<EntityId>,
    prompt_template_frozen: bool,
    prompt_template_snapshot: Option<IllustrationPromptTemplateSnapshot>,
    request_id: &str,
    task_id: EntityId,
    token: &CancellationToken,
    allow_unconfirmed_scene: bool,
) -> Result<ImagePromptDraft, Response> {
    validate_prompt_image_selection(state, input, image_model_id)?;
    let service = service(state)?;
    let prompt_input = service
        .canonical_prompt_input(input.clone())
        .map_err(error)?;
    let resolved = if prompt_template_frozen {
        illustration_prompts::resolve_prompt_model_with_template_snapshot(
            storage(state)?.as_ref(),
            input.project_id,
            &input.purpose,
            prompt_model_id,
            prompt_template_snapshot,
        )
    } else {
        illustration_prompts::resolve_prompt_model_with_overrides(
            storage(state)?.as_ref(),
            input.project_id,
            &input.purpose,
            prompt_model_id,
            prompt_template_id,
        )
    }
    .map_err(invalid)?;
    let client = provider_client_for_record_with_config(
        &resolved.record,
        &state.secrets,
        Some(&resolved.config_json),
    )
    .map_err(|err| provider_error_response(err).into_response())?;
    if client.config().protocol == Protocol::OpenAiImages {
        return Err(invalid("生图提示词模型不能使用图片模型"));
    }
    let stable_layout =
        client.config().prompt_cache_layout == super::PromptCacheLayout::StableSystemV2;
    let material_budget = illustration_prompts::material_budget_for_layout(
        &prompt_input,
        resolved.prompt_template.as_ref(),
        stable_layout,
    )
    .map_err(invalid)?;
    let mut context = if allow_unconfirmed_scene {
        service.prepare_batch_prompt_context_with_budget(prompt_input.clone(), material_budget)
    } else {
        service.prepare_prompt_context_with_budget(prompt_input.clone(), material_budget)
    }
    .map_err(error)?;
    context.model_id = Some(resolved.record.model.id);
    context.model_revision = Some(resolved.model_revision);
    context.model_scope = resolved.source.clone();
    context.settings_revision = resolved.settings_revision;
    context.template_version = illustration_prompts::TEMPLATE_VERSION.to_owned();
    context.prompt_template = resolved.prompt_template.clone();
    let messages =
        illustration_prompts::build_messages_for_layout(&prompt_input, &context, stable_layout)
            .map_err(invalid)?;
    let template_hash = context
        .prompt_template
        .as_ref()
        .map(|template| template.hash.as_str())
        .unwrap_or(context.template_version.as_str());
    let variant_hash = (!stable_layout).then(|| {
        super::prompt_cache_sha256_hex(
            serde_json::to_vec(&serde_json::json!({
                "purpose": prompt_input.purpose,
                "mode": prompt_input.mode,
                "styleId": prompt_input.style_id,
                "targetId": prompt_input.target_id,
                "requestedSize": prompt_input.requested_size,
            }))
            .expect("illustration cache variant is serializable"),
        )
    });
    if token.is_cancelled() {
        return Err(invalid("提示词生成已取消；已保留原草稿"));
    }
    storage(state)?
        .freeze_illustration_prompt_task(task_id, &context, true)
        .map_err(|err| error(err.into()))?;
    let output = client
        .complete(
            ProviderRequest {
                model: resolved.model_name.clone(),
                system: None,
                messages,
                max_tokens: Some(4096),
                temperature: configured_temperature_for_model(
                    &resolved.config_json,
                    &resolved.record.model.provider,
                    &resolved.record.model.model_id,
                    client.config().protocol,
                ),
                reasoning_effort: reasoning_effort_from_config(&resolved.config_json),
                response_format: None,
                prompt_cache: super::prompt_cache_request(
                    &client,
                    input.project_id,
                    &resolved.model_name,
                    super::PromptCacheRole::Illustration,
                    template_hash,
                    variant_hash.as_deref(),
                ),
            },
            token,
        )
        .await
        .map_err(|err| provider_error_response(err).into_response())?;
    let prompt = output.text.trim().to_owned();
    if prompt.is_empty() {
        return Err(invalid("生图提示词模型返回空提示词；已保留原草稿"));
    }
    if token.is_cancelled() {
        return Err(invalid("提示词生成已取消；已保留原草稿"));
    }
    let save_prompt = PromptDraftRequest {
        input: input.clone(),
        draft_key: request_id.to_owned(),
        expected_revision: 0,
        generated_prompt: prompt.clone(),
        effective_prompt: prompt,
        context,
    };
    if allow_unconfirmed_scene {
        service.save_batch_prompt_draft(save_prompt)
    } else {
        service.save_prompt_draft(save_prompt)
    }
    .map_err(error)
}

fn validate_prompt_image_selection(
    state: &AppState,
    input: &IllustrationInput,
    image_model_id: Option<&Value>,
) -> Result<(), Response> {
    let Some(selected) = image_model_id.filter(|value| !value.is_null()) else {
        return if input.mode == "image_to_image" {
            Err(invalid("图生图起草前请选择图片模型，以校验参考图数量上限"))
        } else {
            Ok(())
        };
    };
    let id: EntityId = selected
        .as_str()
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| invalid("图片模型 ID 无效"))?;
    let record = storage(state)?
        .list_model_records()
        .map_err(|err| storage_error_response(err).into_response())?
        .into_iter()
        .find(|record| record.model.id == id)
        .ok_or_else(|| invalid("图片模型已删除或不存在，请重新选择"))?;
    if !is_image_model(&record) {
        return Err(invalid("请选择图片模型"));
    }
    let config: Value =
        serde_json::from_str(&record.model.config_json).map_err(|_| invalid("图片模型配置无效"))?;
    let capability = image_capability_for_config(&record.model.model_id, &config)
        .map_err(|err| provider_error_response(err).into_response())?;
    let operation = match input.mode.as_str() {
        "text_to_image" => &capability.generation_model_id,
        "image_to_image" => &capability.edit_model_id,
        _ => return Err(invalid("未知生图模式")),
    };
    if operation.is_none() {
        return Err(invalid("该图片模型尚未配置此生成方式的实际模型 ID"));
    }
    if input.reference_asset_ids.len() > capability.max_references {
        return Err(invalid(format!(
            "已选择 {} 张参考图，超过该模型允许的 {} 张；请选择支持更多参考图的模型",
            input.reference_asset_ids.len(),
            capability.max_references
        )));
    }
    if !capability
        .sizes
        .iter()
        .any(|size| size.size == input.requested_size)
    {
        return Err(invalid("该模型不支持所选尺寸，请重新选择"));
    }
    capability
        .selected_resolution(Some(&input.requested_size), input.resolution.as_deref())
        .map_err(invalid)?;
    Ok(())
}
async fn cancel_prompt(
    State(state): State<AppState>,
    Path((project_id, request_id)): Path<(EntityId, String)>,
) -> ApiResult {
    state
        .illustration_requests
        .cancel(&format!("prompt/{project_id}/{request_id}"))
        .map_err(invalid)?;
    let store = storage(&state)?;
    if let Some(task) = store
        .illustration_prompt_task_for_request(project_id, &request_id)
        .map_err(|err| error(err.into()))?
    {
        if matches!(task.status.as_str(), "queued" | "running") {
            let task = store
                .finish_illustration_prompt_task(
                    task.id,
                    "cancelled",
                    None,
                    Some("CANCELLED"),
                    Some("用户取消起草，原草稿保留"),
                )
                .map_err(|err| error(err.into()))?;
            return Ok(Json(json!({"cancelled":true,"task":task})));
        }
    }
    Ok(Json(json!({"cancelled":true})))
}
async fn list_prompt_tasks(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
) -> ApiResult {
    let store = storage(&state)?;
    let mut visible = Vec::new();
    for task in store
        .list_illustration_prompt_tasks(project_id)
        .map_err(|err| error(err.into()))?
    {
        if let Some(id) = task.draft_id
            && store
                .is_image_prompt_draft_deleted(project_id, id)
                .map_err(|err| error(err.into()))?
        {
            continue;
        }
        visible.push(task);
    }
    Ok(Json(json!({"tasks":visible})))
}
async fn list_prompt_drafts(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
) -> ApiResult {
    let store = storage(&state)?;
    let tasks = store
        .list_illustration_prompt_tasks(project_id)
        .map_err(|err| error(err.into()))?;
    let mut drafts = service(&state)?
        .list_prompt_drafts(project_id)
        .map_err(error)?;
    drafts.sort_by_key(|draft| std::cmp::Reverse((draft.created_at, draft.revision, draft.id)));
    let rows: Vec<_> = drafts
        .into_iter()
        .map(|draft| {
            let input = tasks
                .iter()
                .find(|task| task.request_id == draft.draft_key)
                .map(|task| task.input.clone());
            json!({"draft":draft,"input":input})
        })
        .collect();
    Ok(Json(json!({"drafts":rows})))
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EditPromptDraft {
    input: IllustrationInput,
    effective_prompt: String,
    expected_revision: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManualPromptDraft {
    #[serde(flatten)]
    input: IllustrationInput,
    effective_prompt: String,
    #[serde(default)]
    request_id: Option<String>,
}

async fn save_manual_prompt(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(mut payload): Json<Value>,
) -> ApiResult {
    payload["projectId"] = json!(project_id);
    let request: ManualPromptDraft =
        serde_json::from_value(payload).map_err(|err| invalid(err.to_string()))?;
    if request.effective_prompt.trim().is_empty() {
        return Err(invalid("提示词不能为空"));
    }
    let service = service(&state)?;
    let input = service
        .canonical_prompt_input(request.input)
        .map_err(error)?;
    let request_id = request
        .request_id
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let mut context = service
        .prepare_prompt_context(input.clone())
        .map_err(error)?;
    context.template_version = illustration_prompts::TEMPLATE_VERSION.to_owned();
    let store = storage(&state)?;
    let input_hash =
        sha256_hex(&serde_json::to_vec(&input).map_err(|err| invalid(err.to_string()))?);
    let task = store
        .begin_illustration_prompt_task(project_id, &request_id, &input_hash, &input)
        .map_err(|err| error(err.into()))?;
    if task.status == "succeeded" {
        let draft = store
            .get_visible_image_prompt_draft(
                task.draft_id.ok_or_else(|| invalid("提示词任务缺少草稿"))?,
            )
            .map_err(|err| error(err.into()))?;
        return Ok(Json(
            json!({"draft":draft,"requestId":request_id,"visionUsed":false,"task":task}),
        ));
    }
    if task.status != "queued" {
        return Err(error(IllustrationError::Conflict(format!(
            "提示词保存任务状态为 {}；请重新保存新的手动提示词",
            task.status
        ))));
    }
    let task = store
        .freeze_illustration_prompt_task(task.id, &context, false)
        .map_err(|err| error(err.into()))?;
    let draft = match service.save_prompt_draft(PromptDraftRequest {
        input,
        draft_key: request_id.clone(),
        expected_revision: 0,
        generated_prompt: request.effective_prompt.clone(),
        effective_prompt: request.effective_prompt,
        context,
    }) {
        Ok(draft) => draft,
        Err(error_value) => {
            let _ = store.finish_illustration_prompt_task(
                task.id,
                "failed",
                None,
                Some("MANUAL_SAVE_FAILED"),
                Some("手动提示词保存失败，原输入仍保留"),
            );
            return Err(error(error_value));
        }
    };
    let task = store
        .finish_illustration_prompt_task(task.id, "succeeded", Some(draft.id), None, None)
        .map_err(|err| error(err.into()))?;
    Ok(Json(
        json!({"draft":draft,"requestId":request_id,"visionUsed":false,"task":task}),
    ))
}

async fn edit_prompt_draft(
    State(state): State<AppState>,
    Path((project_id, draft_id)): Path<(EntityId, EntityId)>,
    Json(mut request): Json<EditPromptDraft>,
) -> ApiResult {
    let service = service(&state)?;
    let draft = service.get_prompt_draft(draft_id).map_err(error)?;
    if draft.project_id != project_id {
        return Err(invalid("草稿不属于当前项目"));
    }
    request.input.project_id = project_id;
    let updated = service
        .save_prompt_draft(PromptDraftRequest {
            input: request.input,
            draft_key: draft.draft_key,
            expected_revision: request.expected_revision,
            generated_prompt: draft.generated_prompt,
            effective_prompt: request.effective_prompt,
            context: draft.context,
        })
        .map_err(error)?;
    Ok(Json(json!({"draft":updated})))
}

async fn delete_prompt_draft(
    State(state): State<AppState>,
    Path((project_id, draft_id)): Path<(EntityId, EntityId)>,
) -> ApiResult {
    service(&state)?
        .delete_prompt_draft(project_id, draft_id)
        .map_err(error)?;
    Ok(Json(json!({"deleted":true})))
}
async fn get_prompt_task(
    State(state): State<AppState>,
    Path((project_id, task_id)): Path<(EntityId, EntityId)>,
) -> ApiResult {
    let store = storage(&state)?;
    let task = store
        .get_illustration_prompt_task(task_id)
        .map_err(|err| error(err.into()))?;
    if task.project_id != project_id {
        return Err(invalid("任务不属于当前项目"));
    }
    if let Some(id) = task.draft_id
        && store
            .is_image_prompt_draft_deleted(project_id, id)
            .map_err(|err| error(err.into()))?
    {
        return Err((
            StatusCode::NOT_FOUND,
            Json(json!({"error":"这条生成记录及其草稿已删除"})),
        )
            .into_response());
    }
    Ok(Json(json!({"task":task})))
}

fn image_connection(
    state: &AppState,
    record: &renovel_storage::ModelRecord,
    request: &mut ImageJobRequest,
) -> Result<(ImageClient<PlatformSecretStore>, String), Response> {
    if !is_image_model(record) {
        return Err(invalid("请选择 Custom (OpenAI Image Compatible) 图片模型"));
    }
    let config: Value =
        serde_json::from_str(&record.model.config_json).map_err(|_| invalid("图片模型配置无效"))?;
    let capability = image_capability_for_config(&record.model.model_id, &config)
        .map_err(|err| provider_error_response(err).into_response())?;
    if !capability
        .sizes
        .iter()
        .any(|size| size.size == request.input.requested_size)
    {
        return Err(invalid("该模型不支持所选尺寸，请重新选择"));
    }
    if request.input.reference_asset_ids.len() > capability.max_references {
        return Err(invalid("参考图数量超过该模型上限"));
    }
    capability
        .selected_resolution(
            Some(&request.input.requested_size),
            request.input.resolution.as_deref(),
        )
        .map_err(invalid)?;
    let remote_id = if request.input.mode == "image_to_image" {
        capability.edit_model_id.clone()
    } else {
        capability.generation_model_id.clone()
    }
    .ok_or_else(|| invalid("该图片模型尚未配置此生成方式的实际模型 ID"))?;
    let text_client = provider_client_for_record(record, &state.secrets)
        .map_err(|err| provider_error_response(err).into_response())?;
    let client = ImageClient::new(text_client.config().clone(), Arc::clone(&state.secrets))
        .map_err(|err| provider_error_response(err).into_response())?
        .with_capability(capability);
    request.model_revision = record.model.revision;
    request.parameters = json!({"remoteModelId":remote_id,"configHash":record.config_hash,"size":request.input.requested_size});
    request.reference_bindings.clear();
    Ok((client, remote_id))
}
async fn create_job(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(mut payload): Json<Value>,
) -> ApiResult {
    let activity = state.background_work.begin().map_err(invalid)?;
    payload["projectId"] = json!(project_id);
    let mut request: ImageJobRequest =
        serde_json::from_value(payload).map_err(|err| invalid(err.to_string()))?;
    let service = service(&state)?;
    if request.input.purpose == "video_first_frame" {
        return Err(invalid("视频首帧请从视频任务提交"));
    }
    if let Some(job) = service.existing_job_for_request(&request).map_err(error)? {
        return Ok(Json(json!({"job":job})));
    }
    let record = storage(&state)?
        .list_model_records()
        .map_err(|err| storage_error_response(err).into_response())?
        .into_iter()
        .find(|record| record.model.id == request.model_id)
        .ok_or_else(|| invalid("图像模型已删除或不存在，请重新选择"))?;
    let (client, remote_id) = image_connection(&state, &record, &mut request)?;
    let job = service
        .create_job_with_remote_model(request, &remote_id, &record.config_hash)
        .map_err(error)?;
    // Concurrent submissions can race the first replay check. Only a client
    // matching the persisted binding may claim the newly queued job.
    if job.status != "queued"
        || job.request.model_revision != record.model.revision
        || job.request.parameters["configHash"] != record.config_hash
        || job.request.parameters["remoteModelId"] != remote_id
    {
        return Ok(Json(json!({"job":job})));
    }
    let guard = match state
        .illustration_requests
        .begin(&format!("image/{}", job.id))
    {
        Ok(guard) => guard,
        Err(_) => return Ok(Json(json!({"job":job}))),
    };
    let pending = job.clone();
    tokio::spawn(async move {
        let _activity = activity;
        if let Err(message) =
            run_image_job(&service, &client, &pending, &remote_id, &guard.token).await
        {
            image_recovery::record_failure(&service, &pending, &message);
        }
    });
    Ok(Json(json!({"job":job})))
}
async fn run_image_job(
    service: &IllustrationService,
    client: &ImageClient<PlatformSecretStore>,
    job: &ImageGenerationJob,
    remote_id: &str,
    token: &CancellationToken,
) -> Result<(), ImageError> {
    image_recovery::execute(service, client, job, remote_id, token).await
}

/// Reuse the image job ledger and provider recovery for the first stage of a video.
pub(super) async fn video_first_frame(
    state: &AppState,
    mut request: ImageJobRequest,
    record: &renovel_storage::ModelRecord,
    token: &CancellationToken,
) -> Result<renovel_domain::ImageAsset, (&'static str, String)> {
    let failed = |reason: String| ("failed", reason);
    let store = storage(state).map_err(|_| failed("无法打开首帧存储".into()))?;
    let service = IllustrationService::new(Arc::clone(&store));
    let existing = service
        .existing_job_for_request(&request)
        .map_err(|e| failed(e.to_string()))?;
    if let Some(id) = existing.as_ref().and_then(|job| job.asset_id) {
        return store
            .get_image_asset(request.input.project_id, id)
            .map_err(|e| failed(e.to_string()));
    }
    if let Some(job) = &existing {
        if matches!(job.status.as_str(), "failed" | "cancelled" | "abandoned") {
            return Err(failed(
                job.error.clone().unwrap_or_else(|| "首帧生成失败".into()),
            ));
        }
    }
    let (job, client, remote) = if let Some(job) =
        existing.filter(|job| !job.request.parameters["providerSnapshot"].is_null())
    {
        let (client, remote) = image_recovery::client_for_recovery(state, &job)
            .map_err(|reason| ("frame_unknown", reason))?;
        (job, client, remote)
    } else {
        let (client, remote) = image_connection(state, record, &mut request)
            .map_err(|_| failed("首帧图像模型或尺寸配置不可用".into()))?;
        let job = service
            .create_video_first_frame_job(request, &remote, record)
            .map_err(|e| failed(e.to_string()))?;
        (job, client, remote)
    };
    let guard = state
        .illustration_requests
        .begin(&format!("image/{}", job.id))
        .map_err(|reason| ("frame_unknown", reason.to_owned()))?;
    let generated = tokio::select! {
        _ = token.cancelled() => return Err(("frame_unknown", "首帧任务已中断，请核对原任务".into())),
        value = run_image_job(&service, &client, &job, &remote, &guard.token) => value,
    };
    if let Err(error) = generated {
        image_recovery::record_failure(&service, &job, &error);
        let status = if is_unknown_image_error(&error) {
            "frame_unknown"
        } else {
            "failed"
        };
        return Err((status, error.safe_summary()));
    }
    let asset = service
        .get_job(job.id)
        .map_err(|e| failed(e.to_string()))?
        .asset_id
        .ok_or_else(|| failed("首帧未保存".into()))?;
    store
        .get_image_asset(job.project_id, asset)
        .map_err(|e| failed(e.to_string()))
}

async fn get_job(
    State(state): State<AppState>,
    Path((project_id, job_id)): Path<(EntityId, EntityId)>,
) -> ApiResult {
    let service = service(&state)?;
    let job = service.get_visible_job(project_id, job_id).map_err(error)?;
    image_recovery::spawn_if_running(&state, &job);
    if job.project_id != project_id {
        return Err(invalid("任务不属于当前项目"));
    }
    let asset = service
        .list_assets(project_id, ImageAssetFilter::default())
        .map_err(error)?
        .into_iter()
        .find(|asset| Some(asset.id) == job.asset_id);
    Ok(Json(json!({"job":job,"asset":asset})))
}
async fn cancel_job(
    State(state): State<AppState>,
    Path((project_id, job_id)): Path<(EntityId, EntityId)>,
) -> ApiResult {
    let service = service(&state)?;
    if service.get_job(job_id).map_err(error)?.project_id != project_id {
        return Err(invalid("任务不属于当前项目"));
    }
    let job = service.cancel_job(job_id).map_err(error)?;
    state
        .illustration_requests
        .cancel(&format!("image/{job_id}"))
        .map_err(invalid)?;
    Ok(Json(json!({"job":job})))
}
async fn abandon_job(
    State(state): State<AppState>,
    Path((project_id, job_id)): Path<(EntityId, EntityId)>,
) -> ApiResult {
    let service = service(&state)?;
    if service.get_job(job_id).map_err(error)?.project_id != project_id {
        return Err(invalid("任务不属于当前项目"));
    }
    let job = service.abandon_job(job_id).map_err(error)?;
    let store = storage(&state)?;
    let mut deleted_drafts = Vec::new();
    if let Some(id) = job.request.prompt_draft_id
        && store
            .is_image_prompt_draft_deleted(project_id, id)
            .map_err(|err| error(err.into()))?
    {
        deleted_drafts.push(id);
    }
    Ok(Json(
        json!({"job":job,"deletedJobIds":[job_id],"deletedPromptDraftIds":deleted_drafts}),
    ))
}

async fn import_asset(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(mut payload): Json<Value>,
) -> ApiResult {
    let encoded = payload["contentBase64"]
        .as_str()
        .ok_or_else(|| invalid("缺少图片内容"))?;
    if encoded.len() > (20 * 1024 * 1024 / 3 + 1) * 4 {
        return Err(invalid("图片不能超过 20 MiB"));
    }
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|_| invalid("图片数据无效"))?;
    let metadata =
        inspect_image(&bytes).map_err(|_| invalid("图片不能解码；仅支持 PNG、JPEG、WebP"))?;
    payload["projectId"] = json!(project_id);
    payload["width"] = json!(metadata.width);
    payload["height"] = json!(metadata.height);
    payload["mimeType"] = json!(metadata.media_type);
    payload["originStyleGroup"] = Value::Null;
    let request = serde_json::from_value(payload).map_err(|err| invalid(err.to_string()))?;
    Ok(Json(
        json!({"asset":service(&state)?.import_asset(request,&bytes).map_err(error)?}),
    ))
}
#[derive(Default, Deserialize)]
struct AssetQuery {
    #[serde(default)]
    thumbnail: bool,
}
async fn asset_content(
    State(state): State<AppState>,
    Path((project_id, asset_id)): Path<(EntityId, EntityId)>,
    Query(query): Query<AssetQuery>,
) -> Result<Response, Response> {
    tokio::task::spawn_blocking(move || {
        let mut bytes = service(&state)?
            .asset_bytes(project_id, asset_id)
            .map_err(error)?;
        if query.thumbnail {
            bytes = renovel_providers::image_thumbnail(&bytes, 512)
                .map_err(|_| invalid("缩略图无法解码"))?;
        }
        let metadata = inspect_image(&bytes).map_err(|_| invalid("已保存的图片无法解码"))?;
        Ok((
            [
                (header::CONTENT_TYPE, metadata.media_type),
                (
                    header::CACHE_CONTROL,
                    "private, max-age=31536000, immutable".to_owned(),
                ),
            ],
            bytes,
        )
            .into_response())
    })
    .await
    .map_err(|_| invalid("图片读取失败"))?
}
async fn delete_asset(
    State(state): State<AppState>,
    Path((project_id, asset_id)): Path<(EntityId, EntityId)>,
) -> ApiResult {
    service(&state)?
        .delete_asset(project_id, asset_id)
        .map_err(error)?;
    Ok(Json(json!({"deleted":true})))
}
async fn get_cover(State(state): State<AppState>, Path(project_id): Path<EntityId>) -> ApiResult {
    let service = service(&state)?;
    Ok(Json(
        json!({"cover":service.get_cover(project_id).map_err(error)?,"thumbnailCrop":service.get_cover_crop(project_id).map_err(error)?}),
    ))
}
async fn set_cover(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(payload): Json<Value>,
) -> ApiResult {
    let asset_id = payload["assetId"]
        .as_str()
        .map(|id| id.parse::<EntityId>())
        .transpose()
        .map_err(|_| invalid("无效图片 ID"))?;
    let service = service(&state)?;
    let cover = service
        .set_project_cover_with_crop(project_id, asset_id, payload.get("thumbnailCrop").cloned())
        .map_err(error)?;
    Ok(Json(
        json!({"cover":cover,"thumbnailCrop":service.get_cover_crop(project_id).map_err(error)?}),
    ))
}
async fn insert_placement(
    State(state): State<AppState>,
    Path(project_id): Path<EntityId>,
    Json(mut payload): Json<Value>,
) -> ApiResult {
    payload["projectId"] = json!(project_id);
    let request = serde_json::from_value(payload).map_err(|err| invalid(err.to_string()))?;
    Ok(Json(
        json!({"placement":service(&state)?.insert_illustration(request).map_err(error)?}),
    ))
}
async fn delete_placement(
    State(state): State<AppState>,
    Path((project_id, placement_id)): Path<(EntityId, EntityId)>,
) -> ApiResult {
    service(&state)?
        .remove_placement(project_id, placement_id)
        .map_err(error)?;
    Ok(Json(json!({"deleted":true})))
}
async fn reader(
    State(state): State<AppState>,
    Path((project_id, chapter_id)): Path<(EntityId, String)>,
) -> ApiResult {
    Ok(Json(
        json!({"reader":service(&state)?.reader_blocks(project_id,&chapter_id).map_err(error)?}),
    ))
}
