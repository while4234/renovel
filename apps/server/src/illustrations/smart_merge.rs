//! Long-running identity analysis; all publications are fenced by the saved draft.
use super::*;
use renovel_providers::token_budget::{count_request, counter_name};
use runtime_core::character_merging::{
    canonical_pairs, cross_batch_pairs, discovery_batches, pair_batches, parse_edges,
    request_for_batch, select_characters, split_batch, validate_input_token_limit,
};
use std::collections::{HashMap, HashSet};

#[cfg(test)]
mod tests;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/projects/{project_id}/illustrations/character-merge-analyses",get(latest).post(start))
        .route("/api/projects/{project_id}/illustrations/character-merge-analyses/{analysis_id}",get(get_analysis))
        .route("/api/projects/{project_id}/illustrations/character-merge-analyses/{analysis_id}/resume",post(resume))
        .route("/api/projects/{project_id}/illustrations/character-merge-analyses/{analysis_id}/cancel",post(cancel))
        .route("/api/projects/{project_id}/illustrations/character-merge-analyses/{analysis_id}/selection",put(select))
        .route("/api/projects/{project_id}/illustrations/character-merge-analyses/{analysis_id}/apply",post(apply))
}

fn storage_error(reason: renovel_storage::StorageError) -> Response {
    error(reason.into())
}

fn view(run: &CharacterMergeAnalysis) -> Value {
    let mut groups = Vec::new();
    if matches!(run.status.as_str(), "ready" | "applied") {
        let sources = run
            .proposals
            .iter()
            .map(|e| e.source)
            .collect::<HashSet<_>>();
        let mut targets = HashMap::<usize, Vec<Value>>::new();
        for edge in &run.proposals {
            let card = &run.cards[edge.source];
            let mut evidence = Vec::new();
            for &index in &[edge.source, edge.target] {
                for item in &run.cards[index].evidence {
                    if edge.evidence_ids.contains(&item.id) {
                        evidence.push(json!({"characterName":run.cards[index].character.name,"chapterOrder":item.chapter_order,"chapterId":item.chapter_id,"description":item.description}));
                    }
                }
            }
            targets.entry(edge.target).or_default().push(json!({"source":card.character,"reason":edge.reason,"evidence":evidence,"selected":run.selected_source_ids.contains(&card.character.id)}));
        }
        for (index, card) in run.cards.iter().enumerate() {
            if !sources.contains(&index) {
                groups.push(json!({"id":card.character.id,"target":card.character,"aliases":targets.remove(&index).unwrap_or_default()}));
            }
        }
    }
    let reported_input_tokens = run
        .batches
        .iter()
        .filter_map(|batch| batch.reported_input_tokens)
        .sum::<u64>();
    let reported_cached_input_tokens = run
        .batches
        .iter()
        .filter_map(|batch| batch.reported_cached_input_tokens)
        .sum::<u64>();
    let cache_ratio_bps = (reported_input_tokens > 0).then(|| {
        (reported_cached_input_tokens
            .min(reported_input_tokens)
            .saturating_mul(10_000)
            / reported_input_tokens)
            .min(10_000) as u16
    });
    json!({"id":run.id,"projectId":run.project_id,"revision":run.revision,"status":run.status,"stage":run.stage,"modelName":run.model_name,"modelId":run.model_id,"modelRevision":run.model_revision,"minimumAppearancePercent":run.minimum_appearance_percent,"projectCharacterCount":run.project_character_count.max(run.cards.len()),"characterCount":run.cards.len(),"completedBatches":run.batches.iter().filter(|b|b.status=="completed").count(),"totalBatches":run.batches.iter().filter(|b|b.status!="superseded").count(),"suggestionCount":run.proposals.len(),"appliedCount":run.applied_source_ids.len(),"errorMessage":run.error_message,"inputTokenLimit":run.input_token_limit,"maxInputTokens":run.batches.iter().map(|b|b.input_tokens).max().unwrap_or(0),"reportedInputTokens":reported_input_tokens,"reportedCachedInputTokens":reported_cached_input_tokens,"cacheRatioBps":cache_ratio_bps,"tokenizer":run.tokenizer,"groups":groups})
}

fn default_model(store: &Storage) -> Result<renovel_storage::ModelRecord, String> {
    let global = store.get_global_config().map_err(|e| e.to_string())?;
    let config: Value =
        serde_json::from_str(&global.provider_json).map_err(|_| "默认模型配置无效")?;
    let defaults = config
        .get("defaults")
        .or_else(|| config.get("defaultConfig"))
        .or_else(|| config.get("default_config"))
        .unwrap_or(&Value::Null);
    let nested = defaults
        .get("models")
        .or_else(|| defaults.get("model"))
        .unwrap_or(&Value::Null);
    let id = [defaults, nested]
        .iter()
        .find_map(|scope| {
            scope
                .get("summaryModelId")
                .or_else(|| scope.get("summary_model_id"))
                .and_then(Value::as_str)
        })
        .ok_or("请先设置默认总结模型。")?
        .parse::<EntityId>()
        .map_err(|_| "默认总结模型ID无效")?;
    let record = store
        .get_model_record(id)
        .map_err(|_| "默认总结模型不存在，请重新设置。")?;
    Ok(record)
}

fn selected_model(
    store: &Storage,
    model_id: Option<EntityId>,
) -> Result<renovel_storage::ModelRecord, String> {
    let record = match model_id {
        Some(id) => store
            .get_model_record(id)
            .map_err(|_| "所选分析模型已删除或不存在，请重新选择。".to_string())?,
        None => default_model(store)?,
    };
    if is_image_model(&record) {
        return Err("请选择文本分析模型。".into());
    }
    Ok(record)
}

async fn latest(State(state): State<AppState>, Path(project): Path<EntityId>) -> ApiResult {
    let store = storage(&state)?;
    store.get_project(project).map_err(storage_error)?;
    Ok(Json(
        json!({"analysis":store.latest_character_merge_analysis(project).map_err(storage_error)?.as_ref().map(view)}),
    ))
}
async fn get_analysis(
    State(state): State<AppState>,
    Path((project, id)): Path<(EntityId, EntityId)>,
) -> ApiResult {
    Ok(Json(
        json!({"analysis":view(&storage(&state)?.character_merge_analysis(project,id).map_err(storage_error)?)}),
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Start {
    request_id: String,
    #[serde(default = "default_appearance_percent")]
    minimum_appearance_percent: f64,
    #[serde(default = "default_input_token_limit")]
    input_token_limit: usize,
    #[serde(default)]
    model_id: Option<EntityId>,
}

fn default_input_token_limit() -> usize {
    DEFAULT_CHARACTER_MERGE_INPUT_LIMIT
}

fn default_appearance_percent() -> f64 {
    5.0
}

async fn start(
    State(state): State<AppState>,
    Path(project): Path<EntityId>,
    Json(request): Json<Start>,
) -> ApiResult {
    let _activity = state.background_work.begin().map_err(invalid)?;
    if request.request_id.is_empty() || request.request_id.len() > 160 {
        return Err(invalid("请求标识无效。"));
    }
    validate_input_token_limit(request.input_token_limit).map_err(invalid)?;
    let store = storage(&state)?;
    let record = selected_model(&store, request.model_id).map_err(invalid)?;
    let client = provider_client_for_record_with_config(&record, &state.secrets, None)
        .map_err(|e| invalid(e.safe_summary()))?;
    if client.config().protocol == Protocol::OpenAiImages {
        return Err(invalid("请选择文本分析模型。"));
    }
    service(&state)?
        .refresh_characters(project)
        .map_err(error)?;
    let signature = store
        .illustration_character_source_signature(project)
        .map_err(storage_error)?;
    let cards = store
        .character_merge_cards(project)
        .map_err(storage_error)?;
    let project_character_count = cards.len();
    let cards = select_characters(cards, request.minimum_appearance_percent).map_err(invalid)?;
    if cards.len() < 2 {
        return Err(invalid(
            "达到所设出现率的角色不足两条，请降低出现率；输入0分析全部角色。",
        ));
    }
    let run = CharacterMergeAnalysis {
        id: EntityId::new_v4(),
        project_id: project,
        request_id: request.request_id,
        revision: 1,
        model_id: record.model.id,
        model_revision: record.model.revision,
        model_name: record.model.model_id.clone(),
        tokenizer: counter_name(&record.model.model_id).into(),
        input_token_limit: request.input_token_limit,
        source_signature: signature,
        minimum_appearance_percent: request.minimum_appearance_percent,
        project_character_count,
        status: "running".into(),
        stage: "prepare".into(),
        error_message: None,
        cards,
        batches: Vec::new(),
        proposals: Vec::new(),
        selected_source_ids: Vec::new(),
        applied_source_ids: Vec::new(),
        created_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64,
    };
    let run = store
        .create_character_merge_analysis(run)
        .map_err(storage_error)?;
    let response = view(&run);
    if run.status == "running" {
        dispatch(state, run)?;
    }
    Ok(Json(json!({"analysis":response})))
}

fn dispatch(state: AppState, run: CharacterMergeAnalysis) -> Result<(), Response> {
    let guard = match state
        .illustration_requests
        .begin(&format!("character-merge/{}", run.id))
    {
        Ok(guard) => guard,
        Err(message) if message.contains("already running") => return Ok(()),
        Err(message) => return Err(invalid(message)),
    };
    tokio::spawn(async move {
        let result = execute(&state, run.clone(), &guard.token).await;
        if let Err(message) = result {
            if let Ok(store) = storage(&state) {
                if let Ok(mut latest) = store.character_merge_analysis(run.project_id, run.id) {
                    if latest.status == "running" {
                        latest.status = if guard.token.is_cancelled() {
                            "cancelled"
                        } else {
                            "failed"
                        }
                        .into();
                        latest.error_message = Some(message);
                        let _ = store.save_character_merge_analysis(&mut latest);
                    }
                }
            }
        }
        drop(guard);
    });
    Ok(())
}

async fn execute(
    state: &AppState,
    mut run: CharacterMergeAnalysis,
    token: &CancellationToken,
) -> Result<(), String> {
    validate_input_token_limit(run.input_token_limit)?;
    let store = state.service.wizard().ok_or("存储不可用")?.storage();
    let record = store
        .get_model_record(run.model_id)
        .map_err(|e| e.to_string())?;
    if record.model.revision != run.model_revision {
        return Err("本任务使用的模型配置已变化，请重新分析，避免不同批次混用模型。".into());
    }
    store
        .validate_character_merge_analysis(&run)
        .map_err(|e| e.to_string())?;
    let client = provider_client_for_record_with_config(&record, &state.secrets, None)
        .map_err(|e| e.safe_summary())?;
    if run.stage == "prepare" {
        let cards = run.cards.clone();
        let model = run.model_name.clone();
        let input_token_limit = run.input_token_limit;
        run.batches = tokio::task::spawn_blocking(move || {
            discovery_batches(&cards, &model, input_token_limit)
        })
        .await
        .map_err(|e| e.to_string())??;
        run.stage = "discover".into();
        store
            .save_character_merge_analysis(&mut run)
            .map_err(|e| e.to_string())?;
    }
    loop {
        if token.is_cancelled() {
            return Err("分析已取消，原角色资料保持不变。".into());
        }
        let pending = run
            .batches
            .iter()
            .enumerate()
            .filter(|(_, batch)| batch.status == "queued")
            .map(|(i, _)| i)
            .take(3)
            .collect::<Vec<_>>();
        if !pending.is_empty() {
            // A small bounded wave keeps a long novel practical; checkpoints publish serially.
            let first = analyze_batch(&run, pending.first().copied(), &client, &record, token);
            let second = analyze_batch(&run, pending.get(1).copied(), &client, &record, token);
            let third = analyze_batch(&run, pending.get(2).copied(), &client, &record, token);
            let (a, b, c) = tokio::join!(first, second, third);
            if token.is_cancelled() {
                return Err("分析已取消。".into());
            }
            let mut failure = None;
            for (index, batch, error) in [a, b, c].into_iter().flatten() {
                run.batches[index] = batch;
                if let Some((message, format_error)) = error {
                    if let Some(children) = format_error
                        .then(|| split_batch(&run.batches[index]))
                        .flatten()
                    {
                        run.batches[index].status = "superseded".into();
                        run.batches.extend(children);
                    } else {
                        failure = Some(message);
                    }
                }
            }
            store
                .save_character_merge_analysis(&mut run)
                .map_err(|e| e.to_string())?;
            if let Some(message) = failure {
                return Err(message);
            }
            continue;
        }
        match run.stage.as_str() {
            "discover" => {
                let pairs = cross_batch_pairs(&run.cards, &run.batches);
                run.batches.extend(pair_batches(
                    &run.cards,
                    &pairs,
                    &run.model_name,
                    "cross",
                    run.input_token_limit,
                )?);
                run.stage = "cross".into();
            }
            "cross" => {
                let edges = run
                    .batches
                    .iter()
                    .flat_map(|b| b.edges.clone())
                    .collect::<Vec<_>>();
                let pairs = canonical_pairs(&run.cards, &edges);
                run.batches.extend(pair_batches(
                    &run.cards,
                    &pairs,
                    &run.model_name,
                    "verify",
                    run.input_token_limit,
                )?);
                run.stage = "verify".into();
            }
            "verify" => {
                run.proposals = run
                    .batches
                    .iter()
                    .filter(|b| b.stage == "verify")
                    .flat_map(|b| b.edges.clone())
                    .collect();
                run.selected_source_ids = run
                    .proposals
                    .iter()
                    .map(|e| run.cards[e.source].character.id)
                    .collect();
                run.status = "ready".into();
                run.stage = "review".into();
                store
                    .save_character_merge_analysis(&mut run)
                    .map_err(|e| e.to_string())?;
                return Ok(());
            }
            _ => return Err("分析阶段无效，请重新分析。".into()),
        }
        store
            .save_character_merge_analysis(&mut run)
            .map_err(|e| e.to_string())?;
    }
}

async fn analyze_batch(
    run: &CharacterMergeAnalysis,
    index: Option<usize>,
    client: &ProviderClient<PlatformSecretStore>,
    record: &renovel_storage::ModelRecord,
    token: &CancellationToken,
) -> Option<(usize, CharacterMergeBatch, Option<(String, bool)>)> {
    let index = index?;
    let mut batch = run.batches[index].clone();
    let mut error = None;
    for _ in 0..2 {
        if token.is_cancelled() {
            return Some((index, batch, Some(("分析已取消。".into(), false))));
        }
        let mut request = request_for_batch(&run.cards, &batch, &run.model_name);
        let template_hash = super::prompt_cache_sha256_hex("character-merge-v1");
        request.prompt_cache = super::prompt_cache_request(
            client,
            run.project_id,
            &run.model_name,
            super::PromptCacheRole::CharacterMerge,
            &template_hash,
            None,
        );
        if let Some((previous, _)) = &error {
            request.messages[0].content.push_str(&format!(
                "\n上次响应格式错误：{previous}。请返回约定完整JSON和双方evidenceIds。"
            ));
        }
        request.temperature = configured_temperature_for_model(
            &record.model.config_json,
            &record.model.provider,
            &record.model.model_id,
            client.config().protocol,
        );
        request.reasoning_effort = reasoning_effort_from_config(&record.model.config_json);
        batch.input_tokens = count_request(&request);
        if batch.input_tokens > run.input_token_limit {
            return Some((
                index,
                batch,
                Some((
                    format!(
                        "完整模型输入超过本次 {} token 上限，已停止发送。",
                        run.input_token_limit
                    ),
                    false,
                )),
            ));
        }
        batch.attempts += 1;
        let output = match client.complete(request, token).await {
            Ok(output) => output,
            Err(error) => return Some((index, batch, Some((error.safe_summary(), false)))),
        };
        batch.reported_input_tokens = output.usage.input_tokens;
        batch.reported_cached_input_tokens = output.usage.cached_input_tokens;
        batch.cache_ratio_bps = output.usage.cache_ratio_bps;
        batch.cache_key_hash = output.usage.cache_key_hash.clone();
        if output
            .usage
            .input_tokens
            .is_some_and(|n| n > run.input_token_limit as u64)
        {
            return Some((
                index,
                batch,
                Some((
                    format!(
                        "提供商报告输入超过本次 {} token 上限，已停止分析；请核对模型代理附加的上下文。未执行角色合并。",
                        run.input_token_limit
                    ),
                    false,
                )),
            ));
        }
        match parse_edges(&output.text, &run.cards, &batch) {
            Ok(edges) => {
                batch.edges = edges;
                batch.status = "completed".into();
                return Some((index, batch, None));
            }
            Err(message) => error = Some((message, true)),
        }
    }
    Some((index, batch, error))
}

async fn resume(
    State(state): State<AppState>,
    Path((project, id)): Path<(EntityId, EntityId)>,
) -> ApiResult {
    let _activity = state.background_work.begin().map_err(invalid)?;
    let store = storage(&state)?;
    let mut run = store
        .character_merge_analysis(project, id)
        .map_err(storage_error)?;
    if !matches!(run.status.as_str(), "paused" | "failed") {
        return Err(invalid("当前任务无需继续。"));
    }
    store
        .validate_character_merge_analysis(&run)
        .map_err(storage_error)?;
    run.status = "running".into();
    run.error_message = None;
    store
        .save_character_merge_analysis(&mut run)
        .map_err(storage_error)?;
    let response = view(&run);
    dispatch(state, run)?;
    Ok(Json(json!({"analysis":response})))
}
async fn cancel(
    State(state): State<AppState>,
    Path((project, id)): Path<(EntityId, EntityId)>,
) -> ApiResult {
    let store = storage(&state)?;
    let mut run = store
        .character_merge_analysis(project, id)
        .map_err(storage_error)?;
    if run.status == "running" {
        state
            .illustration_requests
            .cancel(&format!("character-merge/{id}"))
            .map_err(invalid)?;
        run.status = "cancelled".into();
        run.error_message = None;
        store
            .save_character_merge_analysis(&mut run)
            .map_err(storage_error)?;
    }
    Ok(Json(json!({"analysis":view(&run)})))
}
async fn select(
    State(state): State<AppState>,
    Path((project, id)): Path<(EntityId, EntityId)>,
    Json(selection): Json<CharacterMergeSelection>,
) -> ApiResult {
    let run = storage(&state)?
        .select_character_merge_proposals(project, id, selection.source_character_ids)
        .map_err(storage_error)?;
    Ok(Json(json!({"analysis":view(&run)})))
}
async fn apply(
    State(state): State<AppState>,
    Path((project, id)): Path<(EntityId, EntityId)>,
    Json(selection): Json<CharacterMergeSelection>,
) -> ApiResult {
    let run = storage(&state)?
        .apply_character_merge_analysis(project, id, selection.source_character_ids)
        .map_err(storage_error)?;
    Ok(Json(json!({"analysis":view(&run)})))
}
