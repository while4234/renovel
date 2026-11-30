//! Shared first-frame and video authoring. Only the scene input supplies novel context.
use super::*;
use renovel_domain::{IllustrationInput, ImageAsset, ImageAssetRequest, ImageJobRequest};
use renovel_providers::image_capability_for_config;
use renovel_storage::videos::{VideoComposerDraft, VideoFrameObservation};

pub(super) const PURPOSE: &str = "video_first_frame";
const FACE_RULE: &str = "镜头从正面拍摄画面中的每位角色，每位角色的脸都正对镜头。每张正脸完整入画，脸部有足够的画面占比、清晰对焦和均匀光照，五官清晰可辨。避开侧脸、背影，以及人物、道具、阴影或画框造成的遮挡和裁切。使用立绘作为参考时，保留每位角色对应立绘的五官特征。";
const LEGACY_FACE_RULE: &str = "清晰展示每个角色的外貌与脸部。每张立绘按编号只对应一个角色，保持各自的身份与五官。安排足够的脸部画面占比和均匀光照，正面或清晰的四分之三侧面，脸部完整、清晰对焦，人物彼此无遮挡，脸部不被道具、阴影或画框裁切。";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum ComposerSource {
    Scene {
        scene_id: String,
        scene_revision: EntityId,
    },
    Custom,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Portrait {
    character_id: EntityId,
    asset_id: EntityId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Input {
    source: ComposerSource,
    #[serde(default)]
    plot: String,
    #[serde(default)]
    portraits: Vec<Portrait>,
    first_frame_asset_id: Option<EntityId>,
    prompt_model_id: Option<EntityId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vision_model_id: Option<EntityId>,
    #[serde(skip_serializing)]
    first_frame_observation_id: Option<EntityId>,
    first_frame_template_id: Option<EntityId>,
    video_template_id: Option<EntityId>,
    image_model_id: Option<EntityId>,
    image_size: Option<String>,
    image_resolution: Option<String>,
    style_id: Option<String>,
    // Keep the legacy field in persisted input and request comparisons.
    #[serde(default)]
    unknown_style_confirmed: bool,
    video_model_id: Option<EntityId>,
    duration_seconds: u8,
    aspect_ratio: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Operation {
    FrameOnly,
    VideoOnly,
    Chain,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Start {
    request_id: EntityId,
    pub(super) input: Input,
    operation: Operation,
    draft_id: Option<EntityId>,
    #[serde(default)]
    first_frame_prompt: String,
    #[serde(default)]
    video_prompt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Render {
    pub(super) mode: VideoMode,
    pub(super) prompt: String,
    pub(super) duration_seconds: u8,
    pub(super) aspect_ratio: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DraftQuery {
    scene_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Retry {
    request_id: EntityId,
}

// Store the model configuration and the local credential reference at submission.
#[derive(Serialize, Deserialize)]
pub(super) struct ModelBinding {
    model: renovel_domain::Model,
    credential_ref: Option<String>,
    config_hash: String,
}

impl ModelBinding {
    fn capture(record: &ModelRecord) -> Self {
        Self {
            model: record.model.clone(),
            credential_ref: record.credential_ref.clone(),
            config_hash: record.config_hash.clone(),
        }
    }

    pub(super) fn into_record(self) -> ModelRecord {
        ModelRecord {
            model: self.model,
            credential_ref: self.credential_ref,
            is_default: false,
            config_hash: self.config_hash,
        }
    }
}

struct Material {
    scene: Option<IllustrationScene>,
    characters: Value,
    frame: Option<ImageAsset>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ObservationModels {
    vision_model_id: Option<EntityId>,
    prompt_model_id: Option<EntityId>,
}

fn resolve_vision_model(
    storage: &Storage,
    ids: ObservationModels,
) -> Result<ModelRecord, Response> {
    let defaults = defaults(storage)?;
    let id = ids
        .vision_model_id
        .or(default_id(&defaults, "visionModelId")?)
        .or(ids.prompt_model_id)
        .or(default_id(&defaults, "illustrationPromptModelId")?)
        .ok_or_else(|| invalid("请先在模型配置中设置默认识图模型"))?;
    let model = storage
        .get_model_record(id)
        .map_err(|_| invalid("所选识图模型已删除或不存在，请重新选择"))?;
    if illustrations::is_image_model(&model) || is_video_model(&model) {
        return Err(invalid("请选择支持图片输入的文本模型"));
    }
    if model.credential_ref.is_none() {
        return Err(invalid("所选识图模型尚未配置凭据"));
    }
    Ok(model)
}

fn supported_frame(asset: &ImageAsset) -> bool {
    asset.purpose == PURPOSE
        && asset.byte_len <= linseek_video::MAX_FRAME_BYTES
        && matches!(
            asset.mime_type.as_str(),
            "image/jpeg" | "image/png" | "image/webp"
        )
}

fn frame_asset(storage: &Storage, project: EntityId, id: EntityId) -> Result<ImageAsset, Response> {
    let asset = storage
        .get_image_asset(project, id)
        .map_err(storage_failure)?;
    if !supported_frame(&asset) {
        return Err(invalid("请从本项目的场景首帧资产库选择有效图片"));
    }
    Ok(asset)
}

fn material(
    storage: &Arc<Storage>,
    project: EntityId,
    input: &Input,
    need_plot: bool,
) -> Result<Material, Response> {
    validate_video_specs(input.duration_seconds, &input.aspect_ratio)?;
    storage.get_project(project).map_err(storage_failure)?;
    let scene = match &input.source {
        ComposerSource::Scene {
            scene_id,
            scene_revision,
        } => {
            let scene = current_scene(storage, project, scene_id)?;
            if scene.source.summary_revision_id != *scene_revision {
                return Err(conflict("场景识别已更新，请刷新并重新起草"));
            }
            Some(scene)
        }
        ComposerSource::Custom => {
            if need_plot && input.plot.trim().is_empty() {
                return Err(invalid("请填写视频定制剧情"));
            }
            None
        }
    };
    if input.plot.chars().count() > 8_000 {
        return Err(invalid("请将剧情或补充要求精简到 8000 字以内"));
    }
    let mut characters = Vec::new();
    let mut seen_characters = HashSet::new();
    let mut seen_assets = HashSet::new();
    let roster = storage
        .list_illustration_characters(project)
        .map_err(storage_failure)?;
    let scene_characters = scene
        .as_ref()
        .map(|scene| {
            if scene.participant_selection_required {
                scene
                    .candidate_character_ids
                    .iter()
                    .map(|&id| {
                        storage
                            .canonical_illustration_character_id(project, id)
                            .map_err(storage_failure)
                    })
                    .collect()
            } else {
                crate::illustrations::batch_scene_character_ids(
                    &IllustrationService::new(Arc::clone(storage)),
                    project,
                    scene,
                )
                .map_err(|error| conflict(error.to_string()))
            }
        })
        .transpose()?;
    for (index, selection) in input.portraits.iter().enumerate() {
        let id = storage
            .canonical_illustration_character_id(project, selection.character_id)
            .map_err(storage_failure)?;
        if scene_characters
            .as_ref()
            .is_some_and(|ids| !ids.contains(&id))
        {
            return Err(invalid("场景视频只能选择当前场景中的角色"));
        }
        if !seen_characters.insert(id) || !seen_assets.insert(selection.asset_id) {
            return Err(invalid("每个角色只选择一张立绘"));
        }
        let character = roster
            .iter()
            .find(|character| character.id == id)
            .ok_or_else(|| conflict("角色已更新，请重新选择立绘"))?;
        let portrait = storage
            .get_image_asset(project, selection.asset_id)
            .map_err(storage_failure)?;
        if portrait.purpose != "character"
            || portrait.target_id.as_deref() != Some(id.to_string().as_str())
        {
            return Err(conflict("所选立绘与角色不匹配"));
        }
        characters.push(json!({"referenceNumber":index+1,"id":id,"name":character.name,
            "description":character.description.chars().take(400).collect::<String>(),
            "portraitId":portrait.id,"portraitHash":portrait.blob_hash,"style":portrait.origin_style_group}));
    }
    if let Some(ids) = scene_characters {
        if characters.is_empty() {
            characters = roster
                .iter()
                .filter(|character| ids.contains(&character.id))
                .take(8)
                .map(|character| {
                    json!({"id":character.id,"name":character.name,
                    "description":character.description.chars().take(400).collect::<String>()})
                })
                .collect();
        }
    }
    let frame = input
        .first_frame_asset_id
        .map(|id| frame_asset(storage, project, id))
        .transpose()?;
    Ok(Material {
        scene,
        characters: json!(characters),
        frame,
    })
}

fn preferred_size(capability: &renovel_providers::ImageCapability, ratio: &str) -> Option<String> {
    let (left, right) = ratio.split_once(':')?;
    let target = left.parse::<f64>().ok()? / right.parse::<f64>().ok()?;
    capability
        .sizes
        .iter()
        .filter_map(|entry| {
            let (width, height) = entry.size.split_once('x')?;
            let actual = width.parse::<f64>().ok()? / height.parse::<f64>().ok()?;
            Some(((actual / target).ln().abs(), &entry.size))
        })
        .min_by(|left, right| left.0.total_cmp(&right.0))
        .map(|(_, size)| size.clone())
}

fn image_input(
    storage: &Storage,
    project: EntityId,
    input: &Input,
    material: &Material,
    job_id: EntityId,
) -> Result<(IllustrationInput, ModelRecord), Response> {
    if input.portraits.is_empty() && material.scene.is_none() {
        return Err(invalid("生成定制首帧前请为至少一个角色选择立绘"));
    }
    let model_id = input
        .image_model_id
        .or(default_id(&defaults(storage)?, "imageModelId")?)
        .ok_or_else(|| invalid("请设置支持首帧生成的图片模型"))?;
    let model = storage
        .get_model_record(model_id)
        .map_err(storage_failure)?;
    if !illustrations::is_image_model(&model) || model.credential_ref.is_none() {
        return Err(invalid("请选择已配置凭据的图片模型"));
    }
    let config: Value =
        serde_json::from_str(&model.model.config_json).map_err(|_| invalid("图片模型配置无效"))?;
    let capability = image_capability_for_config(&model.model.model_id, &config)
        .map_err(|error| provider_error_response(error).into_response())?;
    let editing = !input.portraits.is_empty();
    if editing
        && (capability.edit_model_id.is_none() || input.portraits.len() > capability.max_references)
    {
        return Err(invalid(format!(
            "所选模型最多支持 {} 张图生图参考图",
            capability.max_references
        )));
    }
    if !editing && capability.generation_model_id.is_none() {
        return Err(invalid("此场景未选立绘，请选择支持文生图的图片模型"));
    }
    let groups: HashSet<_> = material
        .characters
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["style"].as_str())
        .filter(|group| !group.is_empty())
        .collect();
    if editing && groups.len() > 1 {
        return Err(invalid("请选择同一画风的角色立绘"));
    }
    let size = input
        .image_size
        .clone()
        .or_else(|| preferred_size(&capability, &input.aspect_ratio))
        .ok_or_else(|| invalid("图片模型没有可用首帧尺寸"))?;
    if !capability.sizes.iter().any(|option| option.size == size) {
        return Err(invalid("首帧尺寸超出图片模型能力"));
    }
    capability
        .selected_resolution(Some(&size), input.image_resolution.as_deref())
        .map_err(invalid)?;
    let style = (!editing).then(|| {
        input
            .style_id
            .clone()
            .unwrap_or_else(|| "japanese_anime".into())
    });
    if style.as_deref().is_some_and(|value| {
        !matches!(
            value,
            "photorealistic" | "japanese_game_cg" | "japanese_anime" | "korean_manhwa"
        )
    }) {
        return Err(invalid("首帧画风无效"));
    }
    Ok((
        IllustrationInput {
            project_id: project,
            purpose: PURPOSE.into(),
            target_id: Some(job_id.to_string()),
            mode: if editing {
                "image_to_image"
            } else {
                "text_to_image"
            }
            .into(),
            style_id: style,
            user_instructions: String::new(),
            reference_asset_ids: input.portraits.iter().map(|item| item.asset_id).collect(),
            participant_character_ids: input
                .portraits
                .iter()
                .map(|item| item.character_id)
                .collect(),
            unknown_style_confirmed: editing,
            requested_size: size,
            resolution: input.image_resolution.clone(),
            context_revision: None,
        },
        model,
    ))
}

fn system_with_template(before: &str, rules: &str, after: &str) -> String {
    [before, rules, after]
        .into_iter()
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn frame_prompt(prompt: &str) -> Result<String, Response> {
    let body = prompt.replace(LEGACY_FACE_RULE, "").replace(FACE_RULE, "");
    if body.trim().is_empty() && !prompt.trim().is_empty() {
        return Ok(FACE_RULE.to_owned());
    }
    Ok(format!("{}\n\n{FACE_RULE}", valid_prompt(&body)?))
}

pub(super) async fn list_draft_pairs(
    State(state): State<AppState>,
    Path(project): Path<EntityId>,
    Query(query): Query<DraftQuery>,
) -> ApiResult<Vec<VideoComposerDraft>> {
    let storage = storage(&state)?;
    storage.get_project(project).map_err(storage_failure)?;
    Ok(Json(
        storage
            .list_video_composer_drafts(project, query.scene_id.as_deref())
            .map_err(storage_failure)?,
    ))
}

pub(super) async fn observe_frame(
    State(state): State<AppState>,
    Path((project, id)): Path<(EntityId, EntityId)>,
    Json(ids): Json<ObservationModels>,
) -> ApiResult<VideoFrameObservation> {
    let storage = storage(&state)?;
    let frame = frame_asset(&storage, project, id)?;
    let model = resolve_vision_model(&storage, ids)?;
    let description =
        prompts::describe_first_frame(&state, &storage, &model, frame.blob_hash).await?;
    let observation = VideoFrameObservation {
        id: EntityId::new_v4(),
        asset_id: frame.id,
        model_id: model.model.id,
        model_revision: model.model.revision,
        description,
    };
    storage
        .save_video_frame_observation(&observation)
        .map_err(storage_failure)?;
    Ok(Json(observation))
}

pub(super) async fn draft_pair(
    State(state): State<AppState>,
    Path(project): Path<EntityId>,
    Json(input): Json<Input>,
) -> ApiResult<VideoComposerDraft> {
    let storage = storage(&state)?;
    let context = material(&storage, project, &input, true)?;
    let planned_image = if context.frame.is_none() {
        Some(image_input(&storage, project, &input, &context, EntityId::nil())?.0)
    } else {
        None
    };
    let model = if context.frame.is_some() {
        illustration_prompts::resolve_prompt_model_with_template_snapshot(
            &storage,
            project,
            "scene",
            input.prompt_model_id,
            None,
        )
    } else {
        illustration_prompts::resolve_prompt_model_with_overrides(
            &storage,
            project,
            "scene",
            input.prompt_model_id,
            input.first_frame_template_id,
        )
    }
    .map_err(invalid)?;
    let frame_template = model.prompt_template.as_ref();
    let video_template = prompts::resolve_template(&storage, input.video_template_id)?;
    let mut facts = composer_facts(&input, &context);
    let (description, vision_model) = if let Some(frame) = context.frame.as_ref() {
        let vision = resolve_vision_model(
            &storage,
            ObservationModels {
                vision_model_id: input.vision_model_id,
                prompt_model_id: input.prompt_model_id,
            },
        )?;
        let description = if let Some(observation) = input.first_frame_observation_id {
            storage
                .video_frame_observation(frame.id, observation, &vision)
                .map_err(storage_failure)?
                .ok_or_else(|| conflict("首帧或识图模型已更新，请重新识别首帧"))?
        } else {
            prompts::describe_first_frame(&state, &storage, &vision, frame.blob_hash.clone())
                .await?
        };
        facts["observedFirstFrame"] = json!(description);
        (Some(description), Some(vision.model))
    } else {
        (None, None)
    };
    let first_frame_prompt = if let Some(image) = planned_image {
        let frame_rules = if context.scene.is_some() {
            "为场景视频起草首帧图片提示词，按本次剧情组织动作、构图与环境。有立绘时，角色按所列顺序对应立绘编号，保持各自的身份与五官。只输出可编辑的首帧图片提示词正文。"
        } else {
            "仅根据用户填写的本次剧情组织首帧的动作、构图、物件、光线与环境。模板仅用于表达和风格。角色立绘随图片生成请求提供，禁止额外补写角色姓名、面容、五官、体貌、身份或背景设定。只输出首帧图片提示词正文。"
        };
        let frame_system = system_with_template(
            frame_template.map_or("", |template| &template.system_prompt),
            frame_rules,
            frame_template.map_or("", |template| &template.system_prompt_after),
        );
        let frame_system = format!(
            "{frame_system}\n\n首帧的正面构图优先于模板和剧情中的冲突镜头安排，必须写入提示词正文。\n{FACE_RULE}"
        );
        let mut frame_facts = facts.clone();
        frame_facts["imageSize"] = json!(image.requested_size);
        frame_facts["imageStyle"] = json!(image.style_id);
        frame_facts["templateInstructions"] =
            json!(frame_template.map_or("", |template| &template.rewrite_context));
        let draft =
            prompts::generate_text(&state, &model, frame_system, frame_facts.to_string()).await?;
        let prompt = frame_prompt(&draft)?;
        if context.scene.is_some() {
            facts["firstFramePrompt"] = json!(prompt);
        }
        prompt
    } else {
        String::new()
    };
    facts["templateInstructions"] = json!(video_template.common_prompt);
    let video_rules = if context.frame.is_some() {
        "你是图生视频的镜头编导。以本次用户剧情为故事来源，未填写时使用当前场景资料。识图结果只用于开场，延续其中的站位、衣着、动作、道具和空间关系。沿用识图中的通用人物称呼，例如一个男生、一个女生；省略姓名、身份、外貌、表情及画风。按实际时长和画幅，组织连贯的动作、镜头运动、环境声和收束，使提示词可直接用于生成。模板只用于表达和结构。只输出视频提示词正文。"
    } else if context.scene.is_some() {
        "根据当前场景和本次要求编排图生视频。从真实首帧或拟定首帧出发，保持画风和空间关系；按指定时长安排动作、环境声、运镜和收束。应用规则和实际规格优先于模板。只输出视频提示词正文。"
    } else {
        "本次用户剧情是定制视频的唯一故事来源。已有真实首帧时，以观察到的构图、主体位置、物件、光线和空间关系衔接开场。人物称呼沿用本次剧情，只用动作推进故事，禁止新增角色面容、五官、发型、身材、其他外貌特征或背景设定。模板只用于镜头表达与结构。按实际时长组织动作、环境声、运镜和收束，只输出视频提示词正文。"
    };
    let video_system = system_with_template(
        &video_template.system_prompt,
        video_rules,
        &video_template.system_prompt_after,
    );
    let video_prompt =
        prompts::generate_text(&state, &model, video_system, facts.to_string()).await?;
    let draft = VideoComposerDraft {
        id: EntityId::new_v4(),
        project_id: project,
        input: json!(input),
        snapshot: json!({"ruleVersion":"video-composer-v4","imageTemplate":frame_template,
            "videoTemplate":video_template,"promptModelId":model.record.model.id,"promptModelRevision":model.model_revision,
            "characterBindings":facts["characters"],"sceneSource":context.scene.as_ref().map(|scene| &scene.source),
            "firstFrameHash":context.frame.as_ref().map(|frame| &frame.blob_hash),
            "visionModelId":vision_model.as_ref().map(|model|model.id),
            "visionModelRevision":vision_model.as_ref().map(|model|model.revision),
            "firstFrameObservation":description}),
        first_frame_prompt,
        video_prompt: valid_prompt(&video_prompt)?.to_owned(),
        created_at: unix_now(),
    };
    storage
        .save_video_composer_draft(&draft)
        .map_err(storage_failure)?;
    Ok(Json(draft))
}

fn composer_facts(input: &Input, context: &Material) -> Value {
    let mut facts = json!({
        "userPlotOrInstructions":input.plot.trim(),"aspectRatio":input.aspect_ratio,"durationSeconds":input.duration_seconds,
    });
    if let Some(scene) = &context.scene
        && (context.frame.is_none() || input.plot.trim().is_empty())
    {
        facts["scene"] = json!({"chapter":scene.chapter_title,"category":scene.category_name,
            "evidence":scene.evidence.chars().take(8_000).collect::<String>()});
        if context.frame.is_none() {
            facts["characters"] = context.characters.clone();
        }
    }
    facts
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct EditedPrompts {
    #[serde(default)]
    first_frame_prompt: String,
    video_prompt: String,
}

pub(super) async fn save_edited_draft(
    State(state): State<AppState>,
    Path((project, draft_id)): Path<(EntityId, EntityId)>,
    Json(edit): Json<EditedPrompts>,
) -> ApiResult<VideoComposerDraft> {
    let storage = storage(&state)?;
    let mut draft = storage
        .video_composer_draft(project, draft_id)
        .map_err(storage_failure)?;
    let first_frame_prompt = if draft.input["firstFrameAssetId"].is_string() {
        String::new()
    } else {
        frame_prompt(&edit.first_frame_prompt)?
    };
    let video_prompt = valid_prompt(&edit.video_prompt)?.to_owned();
    if draft.first_frame_prompt != first_frame_prompt || draft.video_prompt != video_prompt {
        draft.id = EntityId::new_v4();
        draft.first_frame_prompt = first_frame_prompt;
        draft.video_prompt = video_prompt;
        draft.created_at = unix_now();
        storage
            .save_video_composer_draft(&draft)
            .map_err(storage_failure)?;
    }
    Ok(Json(draft))
}

pub(super) async fn submit(
    state: AppState,
    project: EntityId,
    request: Start,
) -> Result<(StatusCode, Json<VideoJob>), Response> {
    let storage = storage(&state)?;
    let raw = json!(request);
    if let Some(job) = storage
        .video_job_for_request(project, request.request_id)
        .map_err(storage_failure)?
    {
        return acknowledge_job(state, &raw, job);
    }
    let needs_frame = request.operation != Operation::VideoOnly;
    let needs_video = request.operation != Operation::FrameOnly;
    let context = material(&storage, project, &request.input, needs_frame)?;
    if needs_frame == context.frame.is_some() {
        return Err(invalid(if needs_frame {
            "生成新首帧前请清除已选图片"
        } else {
            "请先上传或选择一张首帧图片"
        }));
    }
    let draft = request
        .draft_id
        .map(|id| storage.video_composer_draft(project, id))
        .transpose()
        .map_err(storage_failure)?;
    if let Some(draft) = &draft {
        let frame_hash = context.frame.as_ref().map(|frame| frame.blob_hash.as_str());
        if draft.input != json!(request.input)
            || draft.snapshot["firstFrameHash"].as_str() != frame_hash
        {
            return Err(conflict("生成条件已变化，请重新生成或核对提示词"));
        }
    }
    let id = EntityId::new_v4();
    let image = if needs_frame {
        let prompt = frame_prompt(&request.first_frame_prompt)?;
        let (input, model) = image_input(&storage, project, &request.input, &context, id)?;
        Some(
            json!({"request":ImageJobRequest{input,request_id:format!("video/{id}/frame"),
            model_id:model.model.id,model_revision:model.model.revision,effective_prompt:prompt,
            prompt_draft_id:None,reference_bindings:Vec::new(),parameters:Value::Null},"model":ModelBinding::capture(&model)}),
        )
    } else {
        None
    };
    let render = if needs_video {
        Some(Render {
            mode: VideoMode::FirstFrame,
            prompt: valid_prompt(&request.video_prompt)?.to_owned(),
            duration_seconds: request.input.duration_seconds,
            aspect_ratio: request.input.aspect_ratio.clone(),
        })
    } else {
        None
    };
    let model = if needs_video {
        Some(resolve_video_model(&storage, request.input.video_model_id)?)
    } else {
        None
    };
    let scene = context.scene.as_ref();
    let job = storage.create_video_job(&VideoJob {
        id, project_id:project, scene_id:scene.map(|value|value.id.clone()), request_id:request.request_id,
        model_id:model.as_ref().map(|record|record.model.id),
        model_revision:model.as_ref().map_or(0,|record|record.model.revision),
        input:json!({"request":raw,"origin":if scene.is_some() {"scene"} else {"custom"},
            "operation":request.operation,"composer":{"image":image,"render":render,
                "videoModel": model.as_ref().map(ModelBinding::capture),"draft":draft.as_ref().map(|draft| &draft.snapshot)},
            "modelName":model.as_ref().map(|record| &record.model.display_name),
            "chapterTitle":scene.and_then(|value|value.chapter_title.as_ref()),
            "categoryName":scene.and_then(|value|value.category_name.as_ref())}),
        frame_blob_hash:context.frame.as_ref().map(|asset|asset.blob_hash.clone()),
        frame_mime_type:context.frame.as_ref().map(|asset|asset.mime_type.clone()),
        status:"queued".into(),provider_project_id:None,provider_frame_id:None,provider_request_id:None,
        blob_hash:None,error:None,revision:0,created_at:0,updated_at:0,
    }).map_err(storage_failure)?;
    acknowledge_job(state, &raw, job)
}

pub(super) async fn retry(
    State(state): State<AppState>,
    Path((project, id)): Path<(EntityId, EntityId)>,
    Json(retry): Json<Retry>,
) -> Result<(StatusCode, Json<VideoJob>), Response> {
    let storage = storage(&state)?;
    let mut job = project_job(&storage, project, id)?;
    if job.status != "failed" || job.input["composer"].is_null() {
        return Err(conflict("只有确定失败的首帧或视频任务可以重新生成"));
    }
    job.id = EntityId::new_v4();
    job.request_id = retry.request_id;
    job.input["request"]["requestId"] = json!(retry.request_id);
    if job.frame_blob_hash.is_none() {
        job.input["composer"]["image"]["request"]["requestId"] =
            json!(format!("video/{}/frame", job.id));
        job.input["composer"]["image"]["request"]["targetId"] = json!(job.id);
    }
    job.status = "queued".into();
    job.provider_project_id = None;
    job.provider_frame_id = None;
    job.provider_request_id = None;
    job.blob_hash = None;
    job.error = None;
    let request = job.input["request"].clone();
    let saved = storage.create_video_job(&job).map_err(storage_failure)?;
    acknowledge_job(state, &request, saved)
}

pub(super) async fn list_frames(
    State(state): State<AppState>,
    Path(project): Path<EntityId>,
) -> ApiResult<Vec<ImageAsset>> {
    let storage = storage(&state)?;
    storage.get_project(project).map_err(storage_failure)?;
    let mut assets = storage
        .list_image_assets(project)
        .map_err(storage_failure)?;
    assets.retain(|asset| asset.purpose == PURPOSE);
    Ok(Json(assets))
}

pub(super) async fn upload(
    State(state): State<AppState>,
    Path(project): Path<EntityId>,
    bytes: Bytes,
) -> ApiResult<ImageAsset> {
    let storage = storage(&state)?;
    tokio::task::spawn_blocking(move || {
        if bytes.len() > linseek_video::MAX_FRAME_BYTES {
            return Err(invalid("首帧图片最大为 20 MiB"));
        }
        let metadata =
            inspect_image(&bytes).map_err(|_| invalid("请选择有效的 JPEG、PNG 或 WebP 图片"))?;
        storage
            .store_image_asset(
                &ImageAssetRequest {
                    project_id: project,
                    purpose: PURPOSE.into(),
                    target_id: None,
                    mime_type: metadata.media_type,
                    width: metadata.width,
                    height: metadata.height,
                    requested_size: None,
                    origin_style_group: None,
                    prompt_draft_id: None,
                    provenance: json!({"origin":"upload"}),
                },
                &bytes,
            )
            .map(Json)
            .map_err(storage_failure)
    })
    .await
    .map_err(|_| invalid("首帧图片保存失败"))?
}

pub(super) async fn delete_frame(
    State(state): State<AppState>,
    Path((project, id)): Path<(EntityId, EntityId)>,
) -> ApiResult {
    let storage = storage(&state)?;
    if storage
        .get_image_asset(project, id)
        .map_err(storage_failure)?
        .purpose
        != PURPOSE
    {
        return Err(problem(StatusCode::NOT_FOUND, "找不到此首帧"));
    }
    tokio::task::spawn_blocking(move || storage.delete_image_asset(project, id))
        .await
        .map_err(|_| invalid("首帧图片删除失败"))?
        .map_err(storage_failure)?;
    Ok(Json(json!({"deleted":true})))
}

pub(super) async fn job_frame(
    State(state): State<AppState>,
    Path((project, id)): Path<(EntityId, EntityId)>,
    headers: HeaderMap,
) -> Result<Response, Response> {
    let storage = storage(&state)?;
    let job = project_job(&storage, project, id)?;
    let (Some(hash), Some(mime)) = (job.frame_blob_hash, job.frame_mime_type) else {
        return Err(problem(StatusCode::NOT_FOUND, "首帧尚未保存"));
    };
    media(&storage, &hash, &mime, headers, None).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editable_prompt_keeps_the_shared_face_rule() {
        let prompt = frame_prompt("两人交谈").unwrap();
        assert_eq!(prompt, format!("两人交谈\n\n{FACE_RULE}"));
        assert_eq!(frame_prompt(&prompt).unwrap(), prompt);
        assert_eq!(
            frame_prompt(&format!("两人交谈\n\n{LEGACY_FACE_RULE}")).unwrap(),
            prompt
        );
        let full_prompt = "景".repeat(8_000);
        let with_rule = frame_prompt(&full_prompt).unwrap();
        assert_eq!(frame_prompt(&with_rule).unwrap(), with_rule);
        assert!(frame_prompt(" ").is_err());
        assert_eq!(
            system_with_template("前置", FACE_RULE, "后置"),
            format!("前置\n\n{FACE_RULE}\n\n后置")
        );
    }
}
