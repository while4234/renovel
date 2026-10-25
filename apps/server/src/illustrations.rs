//! HTTP orchestration for project illustrations. Provider calls never hold a DB transaction.
use super::*;
use axum::routing::{delete, patch, put};
use base64::{Engine, engine::general_purpose::STANDARD};
use renovel_domain::*;
use renovel_providers::{
    ImageClient, ImageEditRequest, ImageError, ImageGenerationRequest, ImageReference,
    image_capability_for_config, inspect_image,
};
use runtime_core::{IllustrationError, IllustrationService};
use serde_json::Value;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/illustration-capabilities", get(capabilities))
        .route("/api/illustration-jobs", get(global_jobs))
        .route("/api/illustration-jobs/delete", post(delete_job_history))
        .route("/api/projects/{project_id}/illustrations", get(workspace))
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
                if is_image_model(&record) {
                    return Err(
                        "图片模型不能用于提示词、总结或改写；请设置独立的生图默认模型".to_owned(),
                    );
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
        let mut jobs=Vec::new();
        for project in projects {
            for job in store.list_visible_image_jobs(project.id).map_err(|err|error(err.into()))? {
                jobs.push((job,project.name.clone()));
            }
        }
        jobs.sort_by_key(|(job,_)|std::cmp::Reverse((matches!(job.status.as_str(),"queued"|"running"|"sent"),job.updated_at,job.id)));
        let rows:Vec<_>=jobs.into_iter()
            .map(|(job,name)|json!({"id":job.id,"projectId":job.project_id,"projectName":name,"status":job.status,"purpose":job.request.input.purpose,"targetId":job.request.input.target_id,"assetId":job.asset_id,"error":job.error,"createdAt":job.created_at,"updatedAt":job.updated_at})).collect();
        Ok(Json(json!({"jobs":rows})))
    }).await.map_err(|_|invalid("后台图片任务读取失败"))?
}
async fn delete_job_history(
    State(state): State<AppState>,
    Json(request): Json<ImageHistoryDeleteRequest>,
) -> ApiResult {
    if request.jobs.len() > 10_000 {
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
        &request_id,
        task.id,
        &guard.token,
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
    request_id: &str,
    task_id: EntityId,
    token: &CancellationToken,
) -> Result<ImagePromptDraft, Response> {
    validate_prompt_image_selection(state, input, image_model_id)?;
    let service = service(state)?;
    let prompt_input = service
        .canonical_prompt_input(input.clone())
        .map_err(error)?;
    let resolved = illustration_prompts::resolve_prompt_model(
        storage(state)?.as_ref(),
        input.project_id,
        &input.purpose,
    )
    .map_err(invalid)?;
    let material_budget =
        illustration_prompts::material_budget(&prompt_input, resolved.prompt_template.as_ref())
            .map_err(invalid)?;
    let mut context = service
        .prepare_prompt_context_with_budget(prompt_input.clone(), material_budget)
        .map_err(error)?;
    let client = provider_client_for_record_with_config(
        &resolved.record,
        &state.secrets,
        Some(&resolved.config_json),
    )
    .map_err(|err| provider_error_response(err).into_response())?;
    if client.config().protocol == Protocol::OpenAiImages {
        return Err(invalid("生图提示词模型不能使用图片模型"));
    }
    context.model_id = Some(resolved.record.model.id);
    context.model_revision = Some(resolved.model_revision);
    context.model_scope = resolved.source.clone();
    context.settings_revision = resolved.settings_revision;
    context.template_version = illustration_prompts::TEMPLATE_VERSION.to_owned();
    context.prompt_template = resolved.prompt_template.clone();
    let messages =
        illustration_prompts::build_messages(&prompt_input, &context).map_err(invalid)?;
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
    service
        .save_prompt_draft(PromptDraftRequest {
            input: input.clone(),
            draft_key: request_id.to_owned(),
            expected_revision: 0,
            generated_prompt: prompt.clone(),
            effective_prompt: prompt,
            context,
        })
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
    payload["projectId"] = json!(project_id);
    let mut request: ImageJobRequest =
        serde_json::from_value(payload).map_err(|err| invalid(err.to_string()))?;
    let service = service(&state)?;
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
        if let Err(message) =
            run_image_job(&service, &client, &pending, &remote_id, &guard.token).await
        {
            let (message, uncertain) = match message {
                ImageError::UnknownOutcome { reason } => (
                    format!("请求结果未知：{reason}。请核查中转服务后再决定是否重新生成"),
                    true,
                ),
                ImageError::OutputUnavailable(_) => (
                    "生成响应已返回但图片不可读取，请核查服务端结果；不会自动重新生成".to_owned(),
                    true,
                ),
                ImageError::Provider(ref error) => (
                    format!("图片请求失败：{}", provider_error_kind(error)),
                    false,
                ),
                ImageError::InvalidImage(ref message) => (format!("图片不可用：{message}"), false),
            };
            let _ = service.fail_job(pending.id, &message, uncertain);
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
    let mut references = Vec::new();
    for binding in &job.request.reference_bindings {
        let bytes = service
            .asset_bytes(job.project_id, binding.asset_id)
            .map_err(|error| ImageError::InvalidImage(error.to_string()))?;
        references.push(ImageReference {
            filename: format!("reference-{}.png", binding.ordinal),
            bytes,
        });
    }
    service
        .mark_job_sent(job.id)
        .map_err(|error| ImageError::InvalidImage(error.to_string()))?;
    let result = if job.request.input.mode == "image_to_image" {
        client
            .edit(
                ImageEditRequest {
                    model: remote_id.to_owned(),
                    prompt: job.request.effective_prompt.clone(),
                    size: Some(job.request.input.requested_size.clone()),
                    resolution: job.request.input.resolution.clone(),
                    references,
                },
                token,
            )
            .await?
    } else {
        client
            .generate(
                ImageGenerationRequest {
                    model: remote_id.to_owned(),
                    prompt: job.request.effective_prompt.clone(),
                    size: Some(job.request.input.requested_size.clone()),
                    resolution: job.request.input.resolution.clone(),
                },
                token,
            )
            .await?
    };
    let image = result
        .images
        .into_iter()
        .next()
        .ok_or_else(|| ImageError::OutputUnavailable("empty image result".to_owned()))?;
    service
        .complete_job(
            job.id,
            renovel_domain::GeneratedImage {
                bytes: image.bytes,
                mime_type: image.media_type,
                width: image.width,
                height: image.height,
                provenance: json!({"remoteModelId":remote_id,"revisedPrompt":image.revised_prompt}),
            },
        )
        .map_err(|_| ImageError::OutputUnavailable("local asset publication failed".to_owned()))?;
    Ok(())
}
async fn get_job(
    State(state): State<AppState>,
    Path((project_id, job_id)): Path<(EntityId, EntityId)>,
) -> ApiResult {
    let service = service(&state)?;
    let job = service.get_visible_job(project_id, job_id).map_err(error)?;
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
