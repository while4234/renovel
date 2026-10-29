use super::*;

const STYLES: [&str; 4] = [
    "photorealistic",
    "japanese_game_cg",
    "japanese_anime",
    "korean_manhwa",
];

pub(super) fn options(state: AppState, project: EntityId) -> ApiResult {
    let service = service(&state)?;
    service.refresh_characters(project).map_err(error)?;
    let store = storage(&state)?;
    let characters = service.character_index(project).map_err(error)?;
    let assets = service
        .list_assets(
            project,
            ImageAssetFilter {
                purpose: Some("character".into()),
                target_id: None,
            },
        )
        .map_err(error)?;
    let active = store
        .active_character_batch_items(project)
        .map_err(|err| error(err.into()))?;
    let rows: Vec<Value> = characters.iter().map(|character| {
        let portraits: Vec<_> = assets.iter().filter(|asset| asset.target_id.as_deref() == Some(character.id.to_string().as_str()) && store.read_blob(&asset.blob_hash).is_ok()).collect();
        json!({"character":character,"portraits":portraits,"activeStyleIds":active.iter().filter(|item|item.character_id == character.id).map(|item|item.style_id.clone()).collect::<Vec<_>>()})
    }).collect();
    Ok(Json(json!({
        "purpose":"character","scenes":[],"characters":characters,"characterOptions":rows,
        "models":image_models(&state)?,
        "defaults":{"imageModelId":global_default_id(&store,"imageModelId")?,"promptModelId":global_default_id(&store,"illustrationPromptModelId")?,"promptTemplateId":global_default_id(&store,"illustrationPromptTemplateId")?,"mode":"text_to_image","styleId":"photorealistic","concurrency":2,"promptMaxAttempts":2,"imageMaxAttempts":2},
        "batches":store.list_illustration_batches(project).map_err(|err|error(err.into()))?.into_iter().filter(|batch|batch.purpose == "character").collect::<Vec<_>>()
    })))
}

fn normalize_request(request: &mut IllustrationBatchCreateRequest) -> Result<(), Response> {
    if !request.scene_ids.is_empty()
        || !request.participants_by_scene.is_empty()
        || request.style_id.is_some()
    {
        return Err(invalid("角色批次请使用角色和风格列表"));
    }
    request.character_ids.sort_unstable();
    request.character_ids.dedup();
    if request.character_ids.is_empty() {
        return Err(invalid("请至少选择一位角色"));
    }
    if request
        .style_ids
        .iter()
        .any(|style| !STYLES.contains(&style.as_str()))
    {
        return Err(invalid("请选择有效的立绘风格"));
    }
    request.style_ids = STYLES
        .iter()
        .filter(|style| request.style_ids.iter().any(|value| value == **style))
        .map(|style| (*style).to_owned())
        .collect();
    match request.mode.as_str() {
        "text_to_image" if !request.style_ids.is_empty() => {
            if !request.reference_asset_by_character.is_empty() {
                return Err(invalid("文生图不使用参考图片"));
            }
        }
        "text_to_image" => return Err(invalid("请至少选择一种画面风格")),
        "image_to_image" if request.style_ids.is_empty() && !request.skip_existing_portraits => {}
        "image_to_image" => {
            return Err(invalid(
                "图生图沿用参考图风格，不支持指定风格或跳过已有风格",
            ));
        }
        _ => return Err(invalid("生成模式必须是文生图或图生图")),
    }
    if request
        .reference_asset_by_character
        .keys()
        .any(|id| !request.character_ids.contains(id))
    {
        return Err(invalid("参考图必须对应本次选择的角色"));
    }
    if !(1..=8).contains(&request.concurrency.unwrap_or(2))
        || !(1..=5).contains(&request.prompt_max_attempts.unwrap_or(2))
        || !(1..=5).contains(&request.image_max_attempts.unwrap_or(2))
    {
        return Err(invalid("并发数须为 1–8，各阶段最多尝试次数须为 1–5"));
    }
    if request
        .request_id
        .as_deref()
        .and_then(|id| id.parse::<EntityId>().ok())
        .is_none()
    {
        return Err(invalid("角色批次需要有效的请求标识"));
    }
    Ok(())
}

pub(super) async fn create(
    state: AppState,
    project: EntityId,
    mut request: IllustrationBatchCreateRequest,
) -> ApiResult {
    let _activity = state.background_work.begin().map_err(invalid)?;
    normalize_request(&mut request)?;
    let store = storage(&state)?;
    let hash = sha256_hex(&serde_json::to_vec(&request).map_err(|err| invalid(err.to_string()))?);
    if let Some(previous) = store
        .illustration_batch_for_request(project, request.request_id.as_deref().unwrap_or_default())
        .map_err(|err| error(err.into()))?
    {
        if previous.request_hash.as_deref() != Some(&hash) {
            return Err(error(IllustrationError::Conflict(
                "同一请求标识不能用于不同的批次配置".into(),
            )));
        }
        if matches!(
            previous.status.as_str(),
            "queued" | "running" | "cancelling"
        ) {
            spawn_batch_worker(state, previous.id);
        }
        return Ok(Json(json!({"batch":previous})));
    }
    let service = service(&state)?;
    service.refresh_characters(project).map_err(error)?;
    let characters = service.character_index(project).map_err(error)?;
    if request
        .character_ids
        .iter()
        .any(|id| !characters.iter().any(|character| character.id == *id))
    {
        return Err(invalid(
            "角色已删除、合并或不属于当前项目，请刷新后重新选择",
        ));
    }
    let model_id = request
        .image_model_id
        .or(global_default_id(&store, "imageModelId")?)
        .ok_or_else(|| invalid("请先选择生图模型"))?;
    let (model, caps) = image_model_capability(&store, model_id)?;
    if (request.mode == "text_to_image" && caps.generation_model_id.is_none())
        || (request.mode == "image_to_image" && caps.edit_model_id.is_none())
    {
        return Err(invalid("所选模型不支持当前生成方式"));
    }
    let size = request
        .requested_size
        .clone()
        .or_else(|| preferred_batch_size(&caps))
        .ok_or_else(|| invalid("当前模型没有可用尺寸"))?;
    if !caps.sizes.iter().any(|option| option.size == size) {
        return Err(invalid("图片尺寸不受当前模型支持"));
    }
    let resolution = request.resolution.clone().or_else(|| {
        caps.resolution
            .as_ref()
            .and_then(|options| options.options.first().map(|option| option.value.clone()))
    });
    caps.selected_resolution(Some(&size), resolution.as_deref())
        .map_err(invalid)?;
    let prompt_model = request
        .prompt_model_id
        .or(global_default_id(&store, "illustrationPromptModelId")?)
        .ok_or_else(|| invalid("请先配置生图提示词模型"))?;
    let template = request
        .prompt_template_id
        .or(global_default_id(&store, "illustrationPromptTemplateId")?);
    let resolved = illustration_prompts::resolve_prompt_model_with_overrides(
        &store,
        project,
        "character",
        Some(prompt_model),
        template,
    )
    .map_err(invalid)?;
    let id = EntityId::new_v4();
    let mut items = Vec::new();
    let variants: Vec<Option<String>> = if request.mode == "text_to_image" {
        request.style_ids.iter().cloned().map(Some).collect()
    } else {
        vec![None]
    };
    for character in characters
        .iter()
        .filter(|character| request.character_ids.contains(&character.id))
    {
        let mut reference_style_id = None;
        let references = if request.mode == "image_to_image" {
            let reference = request
                .reference_asset_by_character
                .get(&character.id)
                .copied()
                .or(character.primary_portrait_asset_id)
                .ok_or_else(|| invalid(format!("请为「{}」选择参考立绘", character.name)))?;
            let asset = store
                .get_image_asset(project, reference)
                .map_err(|_| invalid(format!("「{}」的参考立绘已失效", character.name)))?;
            if asset.purpose != "character"
                || asset.target_id.as_deref() != Some(character.id.to_string().as_str())
                || store.read_blob(&asset.blob_hash).is_err()
            {
                return Err(invalid(format!(
                    "「{}」的参考立绘无效或归属不一致",
                    character.name
                )));
            }
            reference_style_id = asset.origin_style_group;
            vec![reference]
        } else {
            Vec::new()
        };
        for style in &variants {
            items.push(IllustrationBatchCharacter {
                progress: IllustrationBatchProgress {
                    id: EntityId::new_v4(),
                    batch_id: id,
                    project_id: project,
                    status: "queued".into(),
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
                character_id: character.id,
                character_name: character.name.clone(),
                character_revision: character.revision,
                ordinal: items.len(),
                style_id: style.clone(),
                reference_style_id: reference_style_id.clone(),
                reference_asset_ids: references.clone(),
                matched_asset_id: None,
            });
        }
    }
    let batch = IllustrationBatch {
        id,
        project_id: project,
        purpose: "character".into(),
        request_id: request.request_id,
        request_hash: Some(hash),
        config: IllustrationBatchConfig {
            mode: request.mode,
            style_id: None,
            style_ids: request.style_ids,
            skip_existing_portraits: request.skip_existing_portraits,
            prompt_model_id: Some(prompt_model),
            prompt_model_revision: Some(resolved.model_revision),
            prompt_template_id: template,
            prompt_template_snapshot: resolved.prompt_template.clone(),
            prompt_template_frozen: true,
            image_model_id: model_id,
            image_model_revision: model.model.revision,
            image_model_config_hash: model.config_hash,
            requested_size: size,
            resolution,
            concurrency: request.concurrency.unwrap_or(2),
            prompt_max_attempts: request.prompt_max_attempts.unwrap_or(2),
            image_max_attempts: request.image_max_attempts.unwrap_or(1),
        },
        status: "queued".into(),
        total: items.len(),
        succeeded: 0,
        failed: 0,
        cancelled: 0,
        skipped: 0,
        created_at: batch_now(),
        updated_at: batch_now(),
        cancel_requested: false,
        scenes: Vec::new(),
        character_items: items,
    };
    let created = store
        .create_character_illustration_batch(&batch)
        .map_err(|err| {
            if err
                .to_string()
                .contains("illustration_batch_characters.project_id")
                || err
                    .to_string()
                    .contains("illustration_batch_active_character")
            {
                invalid("所选角色风格已在其他批次中生成或待核查，请刷新后重新选择")
            } else {
                error(err.into())
            }
        })?;
    if let Some(batch) = created {
        spawn_batch_worker(state, batch.id);
        Ok(Json(json!({"batch":batch})))
    } else {
        Ok(Json(
            json!({"batch":null,"allSkipped":true,"skipped":batch.total}),
        ))
    }
}

pub(super) async fn run_item(
    state: &AppState,
    original: &IllustrationBatchCharacter,
    token: &CancellationToken,
) -> Result<(), String> {
    let store = batch_storage(state)?;
    let batch = store
        .get_illustration_batch(original.batch_id)
        .map_err(|err| err.to_string())?;
    let mut item = batch
        .character_items
        .iter()
        .find(|item| item.id == original.id)
        .cloned()
        .ok_or("角色任务不存在")?;
    if matches!(
        item.status.as_str(),
        "succeeded" | "skipped" | "cancelled" | "unknown" | "failed"
    ) {
        return Ok(());
    }
    // Reconcile an existing job before skip checks: our own successful asset is not a skip.
    if let Some(job_id) = item.image_job_id {
        let job = store.get_image_job(job_id).map_err(|err| err.to_string())?;
        match job.status.as_str() {
            "succeeded" => {
                item.asset_id = Some(job.asset_id.ok_or("已完成任务缺少图片资产")?);
                batch_scene_update(&store, &mut item, "succeeded", None)?;
                return Ok(());
            }
            "queued" | "sent" | "running" | "unknown" => {
                image_recovery::spawn_if_running(state, &job);
                batch_scene_update(
                    &store,
                    &mut item,
                    "unknown",
                    Some("应用重启后生图结果待核查，未重复提交".into()),
                )?;
                return Ok(());
            }
            _ => {
                batch_scene_update(&store, &mut item, "failed", job.error.clone())?;
                return Ok(());
            }
        }
    }
    if batch_scene_cancelled(state, batch.id, token) {
        batch_scene_update(&store, &mut item, "cancelled", Some("批次已取消".into()))?;
        return Ok(());
    }
    if !item.ready(&batch, &store)? {
        return Ok(());
    }
    if item.prompt_draft_id.is_none()
        && let Some(id) = item.prompt_task_id
    {
        let task = store
            .get_illustration_prompt_task(id)
            .map_err(|error| error.to_string())?;
        if task.status == "succeeded" {
            item.prompt_draft_id = task.draft_id;
            item = item.save(&store)?;
        }
    }
    let prompt = if let Some(id) = item.prompt_draft_id {
        store
            .get_visible_image_prompt_draft(id)
            .map_err(|err| err.to_string())?
    } else {
        let Some(prompt) = run_batch_prompt(state, &batch, &mut item, token).await? else {
            return Ok(());
        };
        prompt
    };
    if let Some(asset) = run_batch_image(state, &batch, &mut item, &prompt, token).await? {
        item.asset_id = Some(asset);
        batch_scene_update(&store, &mut item, "succeeded", None)?;
    }
    Ok(())
}
