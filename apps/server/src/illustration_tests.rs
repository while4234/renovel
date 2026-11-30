//! HTTP-boundary checks use only in-process storage and loopback fake providers.
use super::*;
use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use runtime_contracts::HostKind;
use serde_json::Value;
use std::sync::atomic::{AtomicUsize, Ordering};
use tempfile::TempDir;
use tower::util::ServiceExt;

struct Fixture {
    _directory: TempDir,
    storage: Arc<Storage>,
    app: Router,
}

impl Fixture {
    fn new() -> Self {
        let directory = TempDir::new().unwrap();
        let storage = Arc::new(Storage::open_in_memory(directory.path().join("blobs")).unwrap());
        let app = router_with_storage_and_secrets(
            RuntimeService::new(HostKind::Web),
            Arc::clone(&storage),
            Arc::new(PlatformSecretStore::default()),
        );
        Self {
            _directory: directory,
            storage,
            app,
        }
    }

    fn project(&self) -> EntityId {
        let project = self
            .storage
            .create_project(&format!("Illustration HTTP fixture {}", EntityId::new_v4()))
            .unwrap();
        self.storage.create_source(project.id).unwrap();
        project.id
    }

    fn illustration_prompt_default(&self, model_id: EntityId) {
        let config = self.storage.get_global_config().unwrap();
        self.storage
            .save_global_config(
                config.revision,
                &json!({"defaults":{"illustrationPromptModelId":model_id}}).to_string(),
                "[]",
            )
            .unwrap();
    }

    fn prepared_scene(&self, project_id: EntityId) -> (EntityId, String) {
        let source = self.storage.get_source_for_project(project_id).unwrap();
        let text = "第一章\n旅行者在庭院整理地图。";
        let revision = self
            .storage
            .append_source_revision(source.id, 0, text.as_bytes(), "UTF-8")
            .unwrap();
        let split = renovel_text::split::preview(text, &SplitOptions::default())
            .unwrap()
            .confirm()
            .unwrap();
        let saved = self
            .storage
            .append_split_revision(
                source.id,
                1,
                "http-fixture",
                "{}",
                &serde_json::to_vec(&split).unwrap(),
                split.nodes.len() as i64,
                split.chapter_count as i64,
            )
            .unwrap();
        let index = self
            .storage
            .split_chapter_index(&saved.node_blob_hash)
            .unwrap();
        let chapter = &index[0];
        let specs = [renovel_storage::SummaryChapterSpec {
            chapter_id: chapter.id.clone(),
            chapter_order: chapter.order as i64,
            source_hash: chapter.source_hash.clone(),
        }];
        let run = self
            .storage
            .start_summary_run(
                project_id,
                source.id,
                1,
                1,
                &revision.working_blob_hash,
                "fixture",
                "{}",
                &format!("fixture-run-{project_id}"),
                &specs,
            )
            .unwrap();
        let task = self
            .storage
            .get_summary_chapter_by_id(run.id, &chapter.id)
            .unwrap();
        let summary = json!({"characters":["旅行者：随身带着地图"],"keyEvents":["整理地图"],"plot":"旅行者在庭院整理地图。"});
        let identification = json!({"sourceHash":chapter.source_hash,"scenes":[{"categoryId":"scene","startParagraphId":"p2","endParagraphId":"p2","startQuote":"旅行者在庭院整理地图。","endQuote":"旅行者在庭院整理地图。","evidence":"整理地图"}]});
        self.storage
            .append_summary_revision(
                task.id,
                "completed",
                "succeeded",
                "succeeded",
                Some(&summary.to_string()),
                Some(&identification.to_string()),
                None,
                None,
                true,
            )
            .unwrap();
        self.storage.reconcile_summary_run(run.id).unwrap();
        let service = runtime_core::IllustrationService::new(Arc::clone(&self.storage));
        service.refresh_characters(project_id).unwrap();
        let character = self
            .storage
            .list_illustration_characters(project_id)
            .unwrap()
            .remove(0);
        let scene = service.list_scenes(project_id, None).unwrap().remove(0);
        service
            .save_scene_draft(renovel_domain::SceneDraftRequest {
                project_id,
                scene_id: scene.id.clone(),
                expected_revision: 0,
                description: "旅行者整理地图".to_owned(),
                character_ids: vec![character.id],
                characters_confirmed: true,
            })
            .unwrap();
        (character.id, scene.id)
    }
}

struct FakeProvider {
    base_url: String,
    catalog: Arc<Mutex<Value>>,
    gets: Arc<AtomicUsize>,
    posts: Arc<AtomicUsize>,
    completions: Arc<Mutex<Vec<Value>>>,
    completion_delay_ms: Arc<AtomicUsize>,
    image_requests: Arc<Mutex<Vec<Value>>>,
    image_release: Arc<tokio::sync::Notify>,
    task: tokio::task::JoinHandle<()>,
}

impl FakeProvider {
    async fn start() -> Self {
        let catalog = Arc::new(Mutex::new(json!({"data":[
            {"id":"gpt-5"},
            {"id":"vision-input-only","capabilities":{"input_modalities":["image"],"output_modalities":["text"]}},
            {"id":"image-looking-name"},
            {"id":"openai-codex-oauth:gpt-image-2"},
            {"id":"openai-codex-oauth:gpt-image-2-i2i"},
            {"id":"openai-codex-oauth:gpt-image-2.5-sunburst"},
            {"id":"openai-codex-oauth:gpt-image-2.5-sunburst-i2i"},
            {"id":"openai-codex-oauth:gpt-image-2.5-flare"},
            {"id":"openai-codex-oauth:gpt-image-2.5-flare-i2i"},
            {"id":"explicit-image","output_modalities":["image"]}
        ]})));
        let gets = Arc::new(AtomicUsize::new(0));
        let posts = Arc::new(AtomicUsize::new(0));
        let completions = Arc::new(Mutex::new(Vec::new()));
        let completion_delay_ms = Arc::new(AtomicUsize::new(0));
        let image_requests = Arc::new(Mutex::new(Vec::new()));
        let image_release = Arc::new(tokio::sync::Notify::new());
        let catalog_route = Arc::clone(&catalog);
        let get_count = Arc::clone(&gets);
        let post_count = Arc::clone(&posts);
        let completion_log = Arc::clone(&completions);
        let completion_delay = Arc::clone(&completion_delay_ms);
        let unexpected_posts = Arc::clone(&posts);
        let image_log = Arc::clone(&image_requests);
        let image_gate = Arc::clone(&image_release);
        let image_posts = Arc::clone(&posts);
        let edit_log = Arc::clone(&image_requests);
        let edit_gate = Arc::clone(&image_release);
        let fake = Router::new()
            .route("/v1/image-jobs/capabilities", get(|| async {
                Json(json!({"protocol_version":1,"gateway_version":"1.0.1","instance_id":"legacy-fixture",
                    "idempotency":true,"idempotency_retention_seconds":2592000,"result_retention_seconds":604800,"models":[]}))
            }))
            .route("/v1/models", get(move || {
                let catalog = Arc::clone(&catalog_route);
                let count = Arc::clone(&get_count);
                async move {
                    count.fetch_add(1, Ordering::SeqCst);
                    Json(catalog.lock().unwrap().clone())
                }
            }))
            .route("/v1/chat/completions", post(move |Json(body):Json<Value>| {
                let count = Arc::clone(&post_count);
                let log = Arc::clone(&completion_log);
                let delay = Arc::clone(&completion_delay);
                async move {
                    count.fetch_add(1, Ordering::SeqCst);
                    let result = if body["messages"][1]["content"].is_array() {
                        json!({"subjects":[
                            {"person":"男生","position":"在左侧","clothing":"穿蓝色外套","name":"名叫某人","appearance":"高个子","expression":"微笑"},
                            {"person":"女生","position":"在右侧","action":"举起雨伞"}
                        ],"setting":"在河边","style":"真人写实","lighting":"真人摄影风格"}).to_string()
                    } else {
                        "一位旅行者站在温暖日光下，构图清晰，保留完整人物。".into()
                    };
                    log.lock().unwrap().push(body);
                    tokio::time::sleep(std::time::Duration::from_millis(delay.load(Ordering::SeqCst) as u64)).await;
                    Json(json!({"choices":[{"message":{"content":result}}]}))
                }
            }))
            .route("/v1/images/generations", post(move |Json(body):Json<Value>| {
                let log = Arc::clone(&image_log);
                let gate = Arc::clone(&image_gate);
                let count = Arc::clone(&image_posts);
                async move {
                    log.lock().unwrap().push(body);
                    count.fetch_add(1, Ordering::SeqCst);
                    gate.notified().await;
                    Json(json!({"data":[{"b64_json":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNQCGgAAAGEAPEM84MXAAAAAElFTkSuQmCC"}]}))
                }
            }))
            .route("/v1/images/edits", post(move |body: axum::body::Bytes| {
                let log = Arc::clone(&edit_log);
                let gate = Arc::clone(&edit_gate);
                async move {
                    log.lock().unwrap().push(json!({"mode":"edit","multipart":String::from_utf8_lossy(&body)}));
                    gate.notified().await;
                    Json(json!({"data":[{"b64_json":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNQCGgAAAGEAPEM84MXAAAAAElFTkSuQmCC"}]}))
                }
            }))
            .fallback(move |request:Request<Body>| {
                let count = Arc::clone(&unexpected_posts);
                async move {
                    if request.method() == Method::POST {
                        count.fetch_add(1, Ordering::SeqCst);
                    }
                    StatusCode::NOT_FOUND
                }
            });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}/v1", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, fake).await.unwrap() });
        Self {
            base_url,
            catalog,
            gets,
            posts,
            completions,
            completion_delay_ms,
            image_requests,
            image_release,
            task,
        }
    }
}

impl Drop for FakeProvider {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn request(app: &Router, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let body = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| json!({"unparsed":String::from_utf8_lossy(&bytes)}));
    (status, body)
}

fn image_model_input(provider: &FakeProvider) -> Value {
    json!({
        "provider":"custom_image","protocol":"openai_images",
        "modelId":"openai-codex-oauth:gpt-image-2","displayName":"Fixture image model",
        "baseUrl":provider.base_url,"apiKey":"test-only-placeholder",
        "timeoutSeconds":10,"allowInsecureHttp":true,
        "configJson":json!({
            "generationModelId":"openai-codex-oauth:gpt-image-2",
            "editModelId":"openai-codex-oauth:gpt-image-2-i2i",
            "temperature":99,"maxTokens":1234,"max_tokens":42,
            "reasoning":"invalid-text-only-selection","reasoning_effort":"high",
            "thinkingLevel":"high","retryDelaySeconds":30
        }).to_string()
    })
}

async fn create_image(fixture: &Fixture, provider: &FakeProvider) -> Value {
    let (status, response) = request(
        &fixture.app,
        "POST",
        "/api/models",
        image_model_input(provider),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{response}");
    response["model"].clone()
}

#[tokio::test]
async fn workspace_enriches_deleted_image_model_provenance() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let model = create_image(&fixture, &provider).await;
    let model_id: EntityId = model["id"].as_str().unwrap().parse().unwrap();
    let record = fixture.storage.get_model_record(model_id).unwrap();
    fixture
        .storage
        .delete_model(model_id, record.model.revision)
        .unwrap();
    let project = fixture.project();
    let mut assets = vec![renovel_domain::ImageAsset {
        id: EntityId::new_v4(),
        project_id: project,
        purpose: "cover".to_owned(),
        target_id: None,
        blob_hash: "fixture".to_owned(),
        mime_type: "image/png".to_owned(),
        width: 1,
        height: 1,
        requested_size: None,
        byte_len: 1,
        origin_style_group: None,
        prompt_draft_id: None,
        provenance: json!({"origin":"generation","modelId":model_id}),
        created_at: 0,
    }];
    crate::illustrations::enrich_asset_model_provenance(&fixture.storage, &mut assets);
    assert!(
        assets[0].provenance["modelName"]
            .as_str()
            .is_some_and(|name| name.starts_with("Fixture image model"))
    );
    assert_eq!(
        assets[0].provenance["remoteModelId"],
        json!("openai-codex-oauth:gpt-image-2")
    );
}

async fn create_text(fixture: &Fixture, provider: &FakeProvider, name: &str) -> EntityId {
    let (status, response) = request(
        &fixture.app,
        "POST",
        "/api/models",
        json!({
            "provider":"custom","modelId":name,"displayName":name,"baseUrl":provider.base_url,
            "apiKey":"test-only-placeholder","allowInsecureHttp":true,"timeoutSeconds":10
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{response}");
    response["model"]["id"].as_str().unwrap().parse().unwrap()
}

#[tokio::test]
async fn uploaded_custom_video_inspects_pixels_then_uses_plot_without_cast_metadata() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use renovel_domain::ImageAssetRequest;

    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let project = fixture.project();
    let (scene_character, scene_id) = fixture.prepared_scene(project);
    let service = runtime_core::IllustrationService::new(Arc::clone(&fixture.storage));
    let scene = service.scene(project, &scene_id).unwrap();
    fixture
        .storage
        .refresh_illustration_characters(
            project,
            &[renovel_storage::CharacterObservation {
                name: "场外商人".into(),
                description: "ARCHIVED_STORY_DESCRIPTION_SENTINEL".into(),
                chapter_id: scene.source.chapter_id.clone(),
                chapter_order: 0,
                summary_revision_id: scene.source.summary_revision_id,
            }],
            1,
        )
        .unwrap();
    let outsider = fixture
        .storage
        .list_illustration_characters(project)
        .unwrap()
        .into_iter()
        .find(|character| character.name == "场外商人")
        .unwrap()
        .id;
    assert_ne!(outsider, scene_character);
    let png = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNQCGgAAAGEAPEM84MXAAAAAElFTkSuQmCC").unwrap();
    let store_asset = |purpose: &str, target_id: Option<String>| {
        fixture
            .storage
            .store_image_asset(
                &ImageAssetRequest {
                    project_id: project,
                    purpose: purpose.into(),
                    target_id,
                    mime_type: "image/png".into(),
                    width: 1,
                    height: 1,
                    requested_size: None,
                    origin_style_group: Some("japanese_anime".into()),
                    prompt_draft_id: None,
                    provenance: json!({"effectivePrompt":"OLD_NOVEL_SCENE_SENTINEL"}),
                },
                &png,
            )
            .unwrap()
    };
    let frame = store_asset("video_first_frame", None);
    let portrait = store_asset("character", Some(outsider.to_string()));
    let model = create_text(&fixture, &provider, "gpt-5").await;
    let vision_model = create_text(&fixture, &provider, "grok-4.7").await;
    let global = fixture.storage.get_global_config().unwrap();
    let (status, saved) = request(
        &fixture.app,
        "PUT",
        "/api/global-config",
        json!({
            "expectedRevision":global.revision,
            "providerJson":json!({"defaults":{"visionModelId":vision_model}}).to_string(),
            "credentialRefsJson":"[]",
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let path = format!("/api/projects/{project}/videos/composer/drafts");
    let mut input = json!({
        "source":{"kind":"scene","sceneId":scene.id,"sceneRevision":scene.source.summary_revision_id},
        "plot":"在河边收起一把雨伞。","firstFrameAssetId":frame.id,"durationSeconds":8,"aspectRatio":"16:9",
        "promptModelId":model,"firstFrameTemplateId":EntityId::new_v4(),
        "portraits":[{"characterId":outsider,"assetId":portrait.id}],
    });
    let (status, rejected) = request(&fixture.app, "POST", &path, input.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{rejected}");
    assert!(rejected["error"].as_str().unwrap().contains("当前场景"));
    assert!(provider.completions.lock().unwrap().is_empty());

    input["source"] = json!({"kind":"custom"});
    let (status, observation) = request(
        &fixture.app,
        "POST",
        &format!(
            "/api/projects/{project}/videos/first-frames/{}/observe",
            frame.id
        ),
        json!({"promptModelId":model}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{observation}");
    assert_eq!(observation["modelId"], json!(vision_model));
    assert_eq!(
        observation["description"],
        "一个男生，在左侧，穿蓝色外套\n一个女生，在右侧，举起雨伞\n在河边"
    );
    assert_eq!(provider.completions.lock().unwrap().len(), 1);
    input["firstFrameObservationId"] = json!(EntityId::new_v4());
    let (status, _) = request(&fixture.app, "POST", &path, input.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(provider.completions.lock().unwrap().len(), 1);
    input["firstFrameObservationId"] = observation["id"].clone();
    let (status, draft) = request(&fixture.app, "POST", &path, input).await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    assert_eq!(draft["firstFramePrompt"], "");
    assert!(
        draft["videoPrompt"]
            .as_str()
            .is_some_and(|prompt| !prompt.is_empty())
    );
    assert!(draft["snapshot"]["sceneSource"].is_null());
    let calls = provider.completions.lock().unwrap().clone();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0]["model"], "grok-4.7");
    assert_eq!(calls[1]["model"], "gpt-5");
    assert!(calls[0]["temperature"].is_null() && calls[0]["reasoning_effort"].is_null());
    let first = &calls[0]["messages"][1]["content"];
    let jpeg = STANDARD
        .decode(
            first[0]["image_url"]["url"]
                .as_str()
                .unwrap()
                .strip_prefix("data:image/jpeg;base64,")
                .unwrap(),
        )
        .unwrap();
    assert_eq!(renovel_providers::inspect_image(&jpeg).unwrap().width, 1);
    assert!(!calls[0].to_string().contains("在河边收起一把雨伞"));
    let facts: Value =
        serde_json::from_str(calls[1]["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert!(facts.get("characters").is_none());
    assert!(!facts.to_string().contains("场外商人"));
    assert_eq!(facts["userPlotOrInstructions"], "在河边收起一把雨伞。");
    assert_eq!(
        facts["observedFirstFrame"],
        draft["snapshot"]["firstFrameObservation"]
    );
    assert!(!facts["observedFirstFrame"].as_str().unwrap().is_empty());
    assert!(facts.get("scene").is_none() && facts.get("firstFramePrompt").is_none());
    assert!(draft["input"].get("firstFrameObservationId").is_none());
    assert!(!facts.to_string().contains("OLD_NOVEL_SCENE_SENTINEL"));
    assert!(
        !facts
            .to_string()
            .contains("ARCHIVED_STORY_DESCRIPTION_SENTINEL")
    );

    let (status, edited) = request(
        &fixture.app,
        "PATCH",
        &format!("{path}/{}", draft["id"].as_str().unwrap()),
        json!({"videoPrompt":"镜头停在雨伞上"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["firstFramePrompt"], "");
    assert_eq!(edited["videoPrompt"], "镜头停在雨伞上");
}

fn prompt_input(purpose: &str) -> Value {
    json!({"purpose":purpose,"mode":"text_to_image","styleId":"japanese_anime",
        "requestedSize":"1536x1024","userInstructions":"旅行者在温暖的日光下整理地图",
        "referenceAssetIds":[],"participantCharacterIds":[],"unknownStyleConfirmed":false})
}

#[tokio::test]
async fn new_video_frames_accept_unknown_portraits_and_use_frontal_faces_in_both_composers() {
    use base64::{Engine, engine::general_purpose::STANDARD};

    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let project = fixture.project();
    let (character, scene_id) = fixture.prepared_scene(project);
    let scene = runtime_core::IllustrationService::new(Arc::clone(&fixture.storage))
        .scene(project, &scene_id)
        .unwrap();
    let png = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNQCGgAAAGEAPEM84MXAAAAAElFTkSuQmCC").unwrap();
    let portrait = fixture
        .storage
        .store_image_asset(
            &renovel_domain::ImageAssetRequest {
                project_id: project,
                purpose: "character".into(),
                target_id: Some(character.to_string()),
                mime_type: "image/png".into(),
                width: 1,
                height: 1,
                requested_size: None,
                origin_style_group: None,
                prompt_draft_id: None,
                provenance: json!({"origin":"upload"}),
            },
            &png,
        )
        .unwrap();
    let image_model = create_image(&fixture, &provider).await;
    let writer = create_text(&fixture, &provider, "gpt-5").await;
    let template_after = "要求镜头从角色背后拍摄。";
    let document = json!({"schemaVersion":2,"id":"frame-shot-fixture","name":"Frame shot","revision":1,
        "systemPrompt":"用自然光。","systemPromptAfter":template_after,"summaryPrompt":"概括剧情。",
        "identification":{"categories":[]},"rewriting":{"commonPrompt":"","categoryPrompts":{}}});
    let (template, _) = fixture
        .storage
        .create_template_with_revision("Frame shot", None, &serde_json::to_vec(&document).unwrap())
        .unwrap();
    let draft_path = format!("/api/projects/{project}/videos/composer/drafts");
    let jobs_path = format!("/api/projects/{project}/videos/jobs");
    for (index, source) in [
        json!({"kind":"scene","sceneId":scene_id,"sceneRevision":scene.source.summary_revision_id}),
        json!({"kind":"custom"}),
    ]
    .into_iter()
    .enumerate()
    {
        let mut input = json!({"source":source,"plot":"在庭院摊开地图。","durationSeconds":5,"aspectRatio":"16:9",
            "portraits":[{"characterId":character,"assetId":portrait.id}],"imageModelId":image_model["id"],
            "promptModelId":writer,"firstFrameTemplateId":template.id});
        if index == 0 {
            input["unknownStyleConfirmed"] = json!(false);
        }
        let (status, draft) = request(&fixture.app, "POST", &draft_path, input.clone()).await;
        assert_eq!(status, StatusCode::OK, "{draft}");
        assert!(
            draft["firstFramePrompt"]
                .as_str()
                .unwrap()
                .contains("正对镜头")
        );
        {
            let calls = provider.completions.lock().unwrap();
            let system = calls[2 * index]["messages"][0]["content"].as_str().unwrap();
            assert!(system.find(template_after).unwrap() < system.find("正对镜头").unwrap());
            let video_system = calls[2 * index + 1]["messages"][0]["content"]
                .as_str()
                .unwrap();
            assert!(!video_system.contains("正对镜头"));
        }

        let (status, edited) = request(
            &fixture.app,
            "PATCH",
            &format!("{draft_path}/{}", draft["id"].as_str().unwrap()),
            json!({"firstFramePrompt":"旅行者摊开地图。","videoPrompt":"镜头缓缓靠近地图。"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{edited}");
        assert!(
            edited["firstFramePrompt"]
                .as_str()
                .unwrap()
                .contains("正对镜头")
        );
        assert_eq!(edited["videoPrompt"], "镜头缓缓靠近地图。");

        let (status, job) = request(
            &fixture.app,
            "POST",
            &jobs_path,
            json!({
                "requestId":EntityId::new_v4(),"input":input,"operation":"frame_only",
                "draftId":edited["id"],"firstFramePrompt":"旅行者摊开地图。",
            }),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED, "{job}");
        wait_for_image_request(&provider, index + 1).await;
        let sent = provider.image_requests.lock().unwrap()[index]["multipart"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(sent.contains("旅行者摊开地图。") && sent.contains("正对镜头"));
        provider.image_release.notify_one();
    }
}

fn image_job_input(project_id: EntityId, model: &Value, request_id: &str) -> Value {
    let mut input = prompt_input("cover");
    input["projectId"] = json!(project_id);
    input["modelId"] = model["id"].clone();
    input["requestId"] = json!(request_id);
    input["effectivePrompt"] = json!("A neutral cover illustration");
    input
}

async fn wait_for_image_request(provider: &FakeProvider, count: usize) {
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while provider.image_requests.lock().unwrap().len() < count {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("fake image provider did not receive the request");
}

#[tokio::test]
async fn history_cleanup_removes_both_public_lists_and_draft_without_replaying_providers() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let image_model = create_image(&fixture, &provider).await;
    let prompt_model = create_text(&fixture, &provider, "history-drafter").await;
    fixture.illustration_prompt_default(prompt_model);
    let project = fixture.project();
    let prompt_path = format!("/api/projects/{project}/illustration-prompt-drafts");
    let mut prompt_request = prompt_input("cover");
    prompt_request["requestId"] = json!("delete-history-prompt");
    let (status, prompt) =
        request(&fixture.app, "POST", &prompt_path, prompt_request.clone()).await;
    assert_eq!(status, StatusCode::OK, "{prompt}");
    let draft_id = prompt["draft"]["id"].clone();
    let task = fixture
        .storage
        .illustration_prompt_task_for_request(project, "delete-history-prompt")
        .unwrap()
        .unwrap();
    let mut image_request = image_job_input(project, &image_model, "delete-history-image");
    image_request["promptDraftId"] = draft_id.clone();
    let service = runtime_core::IllustrationService::new(Arc::clone(&fixture.storage));
    let job = service
        .create_job(serde_json::from_value(image_request.clone()).unwrap())
        .unwrap();
    let unknown = service
        .fail_job(job.id, "test-only unconfirmed outcome", true)
        .unwrap();
    let active_project = fixture.project();
    let active = service
        .create_job(
            serde_json::from_value(image_job_input(active_project, &image_model, "keep-active"))
                .unwrap(),
        )
        .unwrap();
    let selection = json!({"projectId":project,"jobId":job.id,"expectedStatus":unknown.status,"expectedUpdatedAt":unknown.updated_at});
    let cleanup = json!({"jobs":[selection.clone(),{"projectId":active_project,"jobId":active.id,"expectedStatus":active.status,"expectedUpdatedAt":active.updated_at}]});
    let calls_before = provider.posts.load(Ordering::SeqCst);
    let (status, deleted) = request(
        &fixture.app,
        "POST",
        "/api/illustration-jobs/delete",
        cleanup,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(deleted["deletedJobIds"], json!([job.id]));
    assert_eq!(deleted["deletedPromptDraftIds"], json!([draft_id]));
    assert_eq!(
        deleted["skipped"],
        json!([{"jobId":active.id,"reason":"active"}])
    );
    let (_, overview) = request(&fixture.app, "GET", "/api/illustration-jobs", Value::Null).await;
    assert_eq!(overview["jobs"].as_array().unwrap().len(), 1);
    assert_eq!(overview["jobs"][0]["id"], json!(active.id));
    let (_, workspace) = request(
        &fixture.app,
        "GET",
        &format!("/api/projects/{project}/illustrations"),
        Value::Null,
    )
    .await;
    assert_eq!(workspace["jobs"], json!([]));
    let (_, drafts) = request(&fixture.app, "GET", &prompt_path, Value::Null).await;
    assert_eq!(drafts["drafts"], json!([]));
    let (_, tasks) = request(
        &fixture.app,
        "GET",
        &format!("{prompt_path}/tasks"),
        Value::Null,
    )
    .await;
    assert_eq!(tasks["tasks"], json!([]));
    assert_eq!(
        request(
            &fixture.app,
            "GET",
            &format!("{prompt_path}/tasks/{}", task.id),
            Value::Null
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert!(
        request(
            &fixture.app,
            "GET",
            &format!("/api/projects/{project}/illustrations/jobs/{}", job.id),
            Value::Null
        )
        .await
        .0
        .is_client_error()
    );
    assert_eq!(
        request(&fixture.app, "POST", &prompt_path, prompt_request)
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        request(
            &fixture.app,
            "POST",
            &format!("/api/projects/{project}/illustrations/jobs"),
            image_request
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(provider.posts.load(Ordering::SeqCst), calls_before);
    let (status, repeated) = request(
        &fixture.app,
        "POST",
        "/api/illustration-jobs/delete",
        json!({"jobs":[selection]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{repeated}");
    assert_eq!(service.get_job(job.id).unwrap().status, "abandoned");
}

#[tokio::test]
async fn manual_prompt_save_is_listed_and_can_be_deleted_independently() {
    let fixture = Fixture::new();
    let project = fixture.project();
    let endpoint = format!("/api/projects/{project}/illustration-prompt-drafts");
    let mut input = prompt_input("cover");
    input["requestId"] = json!("manual-prompt-save");
    input["effectivePrompt"] = json!("手动输入的角色立绘提示词");

    let (status, saved) = request(&fixture.app, "POST", &format!("{endpoint}/manual"), input).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        saved["draft"]["effectivePrompt"],
        "手动输入的角色立绘提示词"
    );
    assert_eq!(saved["task"]["status"], "succeeded");
    assert_eq!(saved["task"]["providerRequestSent"], false);

    let draft_id = saved["draft"]["id"].as_str().unwrap();
    let (status, history) = request(&fixture.app, "GET", &endpoint, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{history}");
    assert_eq!(history["drafts"].as_array().unwrap().len(), 1);
    assert_eq!(history["drafts"][0]["input"]["projectId"], json!(project));

    let mut edited_input = prompt_input("cover");
    edited_input["projectId"] = json!(project);
    edited_input["contextRevision"] = saved["draft"]["context"]["contextHash"].clone();
    let (status, edited) = request(
        &fixture.app,
        "PATCH",
        &format!("{endpoint}/{draft_id}"),
        json!({
            "input": edited_input,
            "effectivePrompt": "手动保存后的第二版提示词",
            "expectedRevision": 1
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["draft"]["revision"], 2);
    let edited_id = edited["draft"]["id"].as_str().unwrap();
    let (status, history) = request(&fixture.app, "GET", &endpoint, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{history}");
    assert_eq!(history["drafts"].as_array().unwrap().len(), 2);

    let (status, deleted) = request(
        &fixture.app,
        "DELETE",
        &format!("{endpoint}/{edited_id}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(deleted["deleted"], true);
    assert!(
        fixture
            .storage
            .is_image_prompt_draft_deleted(project, edited_id.parse().unwrap())
            .unwrap()
    );
    let (status, history) = request(&fixture.app, "GET", &endpoint, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{history}");
    assert_eq!(history["drafts"].as_array().unwrap().len(), 1);
    let (status, deleted) = request(
        &fixture.app,
        "DELETE",
        &format!("{endpoint}/{draft_id}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    let (status, history) = request(&fixture.app, "GET", &endpoint, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{history}");
    assert!(history["drafts"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn global_history_lists_every_terminal_event_and_abandon_hides_its_record() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let model = create_image(&fixture, &provider).await;
    let project = fixture.project();
    let service = runtime_core::IllustrationService::new(Arc::clone(&fixture.storage));
    for index in 0..105 {
        let job = service
            .create_job(
                serde_json::from_value(image_job_input(
                    project,
                    &model,
                    &format!("all-history-{index}"),
                ))
                .unwrap(),
            )
            .unwrap();
        service.cancel_job(job.id).unwrap();
    }
    let (_, overview) = request(&fixture.app, "GET", "/api/illustration-jobs", Value::Null).await;
    assert_eq!(
        overview["jobs"].as_array().unwrap().len(),
        105,
        "all cleanup must include events beyond the old 100-entry cap"
    );
    let unknown = service
        .create_job(
            serde_json::from_value(image_job_input(project, &model, "abandon-and-hide")).unwrap(),
        )
        .unwrap();
    service.mark_job_sent(unknown.id).unwrap();
    service.cancel_job(unknown.id).unwrap();
    let (status, abandoned) = request(
        &fixture.app,
        "POST",
        &format!(
            "/api/projects/{project}/illustrations/jobs/{}/abandon",
            unknown.id
        ),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{abandoned}");
    assert_eq!(abandoned["deletedJobIds"], json!([unknown.id]));
    assert_eq!(abandoned["deletedPromptDraftIds"], json!([]));
    assert_eq!(service.list_jobs(project).unwrap().len(), 105);
    let jobs: Vec<_> = overview["jobs"].as_array().unwrap().iter().map(|job| json!({"projectId":project,"jobId":job["id"],"expectedStatus":job["status"],"expectedUpdatedAt":job["updatedAt"]})).collect();
    let (_, result) = request(
        &fixture.app,
        "POST",
        "/api/illustration-jobs/delete",
        json!({"jobs":jobs}),
    )
    .await;
    assert_eq!(result["deletedJobIds"].as_array().unwrap().len(), 105);
    assert!(service.list_jobs(project).unwrap().is_empty());
    assert_eq!(
        fixture.storage.list_image_jobs(project).unwrap().len(),
        106,
        "internal idempotency attempts remain intact"
    );
    assert_eq!(provider.posts.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn image_job_http_replays_the_frozen_job_after_model_deletion_without_dispatch() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let model = create_image(&fixture, &provider).await;
    let project = fixture.project();
    let other_project = fixture.project();
    let input = image_job_input(project, &model, "persisted-before-dispatch");
    let service = runtime_core::IllustrationService::new(Arc::clone(&fixture.storage));
    let frozen = service
        .create_job(serde_json::from_value(input.clone()).unwrap())
        .unwrap();
    let model_id = model["id"].as_str().unwrap().parse().unwrap();
    let record = fixture.storage.get_model_record(model_id).unwrap();
    fixture
        .storage
        .delete_model(model_id, record.model.revision)
        .unwrap();

    let endpoint = format!("/api/projects/{project}/illustrations/jobs");
    let (status, replay) = request(&fixture.app, "POST", &endpoint, input.clone()).await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(replay["job"]["id"], json!(frozen.id));
    assert_eq!(
        replay["job"]["request"],
        serde_json::to_value(&frozen.request).unwrap()
    );
    assert_eq!(replay["job"]["status"], "queued");
    let mut conflicting = input.clone();
    conflicting["effectivePrompt"] = json!("Changed intent with the same request ID");
    assert_eq!(
        request(&fixture.app, "POST", &endpoint, conflicting)
            .await
            .0,
        StatusCode::CONFLICT
    );
    for (method, suffix) in [("GET", ""), ("POST", "/cancel"), ("POST", "/abandon")] {
        let (status, _) = request(
            &fixture.app,
            method,
            &format!(
                "/api/projects/{other_project}/illustrations/jobs/{}{suffix}",
                frozen.id
            ),
            json!({}),
        )
        .await;
        assert!(status.is_client_error());
    }
    let (status, other_replay) = request(
        &fixture.app,
        "POST",
        &format!("/api/projects/{other_project}/illustrations/jobs"),
        input,
    )
    .await;
    assert!(status.is_client_error(), "{other_replay}");
    assert_eq!(service.get_job(frozen.id).unwrap().status, "queued");
    assert_eq!(provider.posts.load(Ordering::SeqCst), 0);
    assert_eq!(provider.gets.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn official_image_ratios_persist_and_reach_openai_compatible_gateways() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let project = fixture.project();
    for (index, (remote, size, count, resolution, wire_field, wire_value)) in [
        ("a2e:seedream-5.0", "2016x864", 8, None, "resolution", "2K"),
        (
            "another/qwen-image-3.0-pro",
            "1365x2048",
            15,
            Some("2K"),
            "size",
            "1365x2048",
        ),
        ("flux-2-pro", "1536x864", 7, Some("2K"), "resolution", "2K"),
        (
            "nano-banana-2-1",
            "512x2048",
            14,
            Some("4K"),
            "image_size",
            "4K",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut input = image_model_input(&provider);
        input["modelId"] = json!(remote);
        input["displayName"] = json!(remote);
        input["configJson"] = json!(
            json!({
                "protocol":"openai_images", "generationModelId":remote, "editModelId":null
            })
            .to_string()
        );
        let (status, created) = request(&fixture.app, "POST", "/api/models", input).await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        let model = &created["model"];
        let id = model["id"].as_str().unwrap();
        let stored = fixture
            .storage
            .get_model_record(id.parse().unwrap())
            .unwrap();
        let config: Value = serde_json::from_str(&stored.model.config_json).unwrap();
        assert_eq!(
            config["imageCapability"]["sizes"].as_array().unwrap().len(),
            count
        );
        assert_eq!(config["imageCapability"]["profile"]["revision"], 3);
        let (status, caps) = request(
            &fixture.app,
            "GET",
            &format!("/api/illustration-capabilities?modelId={id}"),
            json!({}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{caps}");
        assert_eq!(caps["capability"]["sizes"].as_array().unwrap().len(), count);
        let mut job = image_job_input(project, model, &format!("official-{index}"));
        job["requestedSize"] = json!(size);
        if let Some(resolution) = resolution {
            job["resolution"] = json!(resolution);
        }
        let (status, accepted) = request(
            &fixture.app,
            "POST",
            &format!("/api/projects/{project}/illustrations/jobs"),
            job,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{accepted}");
        wait_for_image_request(&provider, index + 1).await;
        {
            let sent = provider.image_requests.lock().unwrap();
            assert_eq!(sent[index]["size"], size);
            assert_eq!(sent[index]["model"], remote);
            assert_eq!(sent[index][wire_field], wire_value);
        }
        provider.image_release.notify_one();
        let job_id = accepted["job"]["id"].as_str().unwrap().parse().unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while fixture.storage.get_image_job(job_id).unwrap().status != "succeeded" {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        let saved_job = fixture.storage.get_image_job(job_id).unwrap();
        assert_eq!(saved_job.request.input.resolution.as_deref(), resolution);
        if let Some(resolution) = resolution {
            assert_eq!(saved_job.request.parameters["resolution"], resolution);
        }
        let mut invalid_tier = image_job_input(project, model, &format!("invalid-tier-{index}"));
        invalid_tier["requestedSize"] = json!(size);
        invalid_tier["resolution"] = json!("8K");
        let (status, _) = request(
            &fixture.app,
            "POST",
            &format!("/api/projects/{project}/illustrations/jobs"),
            invalid_tier,
        )
        .await;
        assert!(status.is_client_error());
        assert_eq!(provider.image_requests.lock().unwrap().len(), index + 1);
        if remote == "flux-2-pro" {
            let mut invalid = image_job_input(project, model, "flux-invalid-wide");
            invalid["requestedSize"] = json!("2016x864");
            let (status, _) = request(
                &fixture.app,
                "POST",
                &format!("/api/projects/{project}/illustrations/jobs"),
                invalid,
            )
            .await;
            assert!(status.is_client_error());
            assert_eq!(provider.image_requests.lock().unwrap().len(), index + 1);
        }
    }
}

#[tokio::test]
async fn image_jobs_continue_after_submission_returns_and_preserve_project_ownership() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let model = create_image(&fixture, &provider).await;
    let project = fixture.project();
    let other_project = fixture.project();
    let endpoint = format!("/api/projects/{project}/illustrations/jobs");
    let input = image_job_input(project, &model, "background-success");
    let (status, accepted) = request(&fixture.app, "POST", &endpoint, input.clone()).await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    let job_id: EntityId = accepted["job"]["id"].as_str().unwrap().parse().unwrap();
    wait_for_image_request(&provider, 1).await;
    let (status, replay) = request(&fixture.app, "POST", &endpoint, input).await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(replay["job"]["id"], json!(job_id));
    assert_eq!(provider.image_requests.lock().unwrap().len(), 1);
    // A different project can be read while this request owns its original project.
    let (status, other) = request(
        &fixture.app,
        "GET",
        &format!("/api/projects/{other_project}/illustrations"),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{other}");
    assert_eq!(other["jobs"], json!([]));
    let (status, overview) =
        request(&fixture.app, "GET", "/api/illustration-jobs", json!({})).await;
    assert_eq!(status, StatusCode::OK, "{overview}");
    assert_eq!(overview["jobs"][0]["projectId"], json!(project));
    assert!(overview["jobs"][0].get("effectivePrompt").is_none());
    provider.image_release.notify_one();
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while fixture.storage.get_image_job(job_id).unwrap().status != "succeeded" {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("background image did not publish");
    let assets = fixture.storage.list_image_assets(project).unwrap();
    assert_eq!(assets.len(), 1);
    assert_eq!(assets[0].project_id, project);
    assert_eq!(assets[0].provenance["jobId"], json!(job_id));
    assert!(
        fixture
            .storage
            .list_image_assets(other_project)
            .unwrap()
            .is_empty()
    );

    let (_, second) = request(
        &fixture.app,
        "POST",
        &endpoint,
        image_job_input(project, &model, "background-cancel"),
    )
    .await;
    let second_id: EntityId = second["job"]["id"].as_str().unwrap().parse().unwrap();
    wait_for_image_request(&provider, 2).await;
    let (status, cancelled) = request(
        &fixture.app,
        "POST",
        &format!("{endpoint}/{second_id}/cancel"),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled}");
    assert_eq!(cancelled["job"]["status"], "unknown");
    assert!(
        cancelled["job"]["error"]
            .as_str()
            .unwrap()
            .contains("upstream outcome is unknown")
    );
    provider.image_release.notify_one();
    tokio::task::yield_now().await;
    assert_eq!(
        fixture.storage.get_image_job(second_id).unwrap().status,
        "unknown"
    );
    assert_eq!(fixture.storage.list_image_assets(project).unwrap().len(), 1);
    assert_eq!(provider.image_requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn image_model_crud_removes_text_parameters_and_preserves_operation_ids() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let created = create_image(&fixture, &provider).await;
    let id: EntityId = created["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(created["protocol"], "openai_images");
    assert_eq!(created["modelKind"], "image");
    assert_eq!(created["reasoningSupported"], false);
    assert_eq!(
        created["generationModelId"],
        "openai-codex-oauth:gpt-image-2"
    );
    assert_eq!(created["editModelId"], "openai-codex-oauth:gpt-image-2-i2i");
    assert!(!created.to_string().contains("test-only-placeholder"));
    let record = fixture.storage.get_model_record(id).unwrap();
    let config: Value = serde_json::from_str(&record.model.config_json).unwrap();
    for key in [
        "temperature",
        "maxTokens",
        "max_tokens",
        "reasoning",
        "reasoning_effort",
        "thinkingLevel",
        "retryDelaySeconds",
    ] {
        assert!(config.get(key).is_none(), "text parameter persisted: {key}");
    }
    let mut update = image_model_input(&provider);
    update["expectedRevision"] = created["revision"].clone();
    update["displayName"] = json!("Fixture image renamed");
    update["apiKey"] = Value::Null;
    let (status, updated) =
        request(&fixture.app, "PUT", &format!("/api/models/{id}"), update).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["model"]["editModelId"], created["editModelId"]);
    assert_eq!(provider.gets.load(Ordering::SeqCst), 0);
    assert_eq!(provider.posts.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn image_model_catalog_preserves_automatic_and_manual_empty_edit_bindings() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    for follows in [true, false] {
        let mut input = image_model_input(&provider);
        input["modelId"] = json!("z-image-turbo");
        input["displayName"] = json!(format!("Z-Image follow {follows}"));
        input["configJson"] = json!(
            json!({
                "generationModelId":"z-image-turbo", "editModelId":"",
                "editModelFollowsGeneration":follows
            })
            .to_string()
        );
        let (status, created) = request(&fixture.app, "POST", "/api/models", input).await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        assert_eq!(created["model"]["editModelFollowsGeneration"], follows);
        assert!(created["model"]["editModelId"].is_null());
        let (_, catalog) = request(&fixture.app, "GET", "/api/models", Value::Null).await;
        let model = catalog["models"]
            .as_array()
            .unwrap()
            .iter()
            .find(|model| model["id"] == created["model"]["id"])
            .unwrap();
        assert_eq!(model["editModelFollowsGeneration"], follows);
        assert!(model["editModelId"].is_null());
    }
    assert_eq!(provider.posts.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn image_catalog_and_connection_tests_only_get_models_and_keep_real_ids() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let input = image_model_input(&provider);
    let (status, catalog) = request(
        &fixture.app,
        "POST",
        "/api/models/preview/info",
        input.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{catalog}");
    let ids: Vec<_> = catalog["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|model| model["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        vec![
            "openai-codex-oauth:gpt-image-2",
            "openai-codex-oauth:gpt-image-2-i2i",
            "openai-codex-oauth:gpt-image-2.5-sunburst",
            "openai-codex-oauth:gpt-image-2.5-sunburst-i2i",
            "openai-codex-oauth:gpt-image-2.5-flare",
            "openai-codex-oauth:gpt-image-2.5-flare-i2i",
            "explicit-image"
        ]
    );
    assert_eq!(
        catalog["models"][0]["capabilities"]["sizes"]
            .as_array()
            .unwrap()
            .len(),
        7
    );
    assert!(fixture.storage.list_model_records().unwrap().is_empty());
    let (status, preview) = request(&fixture.app, "POST", "/api/models/preview/test", input).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["generationTested"], false);
    assert!(fixture.storage.list_model_records().unwrap().is_empty());
    let model = create_image(&fixture, &provider).await;
    let id = model["id"].as_str().unwrap();
    let (status, saved) = request(
        &fixture.app,
        "POST",
        &format!("/api/models/{id}/test"),
        json!({"mode":"completion"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["generationTested"], false);
    let (status, info) = request(
        &fixture.app,
        "GET",
        &format!("/api/models/{id}/info"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{info}");
    assert_eq!(info["models"].as_array().unwrap().len(), 7);
    assert_eq!(
        info["models"], catalog["models"],
        "editing must return the complete image catalog, not just the configured IDs"
    );
    let mut same_id_update = image_model_input(&provider);
    same_id_update["expectedRevision"] = model["revision"].clone();
    same_id_update["apiKey"] = Value::Null;
    let mut same_id_config: Value =
        serde_json::from_str(same_id_update["configJson"].as_str().unwrap()).unwrap();
    same_id_config["editModelId"] = same_id_config["generationModelId"].clone();
    same_id_update["configJson"] = json!(same_id_config.to_string());
    let (status, updated) = request(
        &fixture.app,
        "PUT",
        &format!("/api/models/{id}"),
        same_id_update,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(
        updated["model"]["generationModelId"],
        updated["model"]["editModelId"]
    );
    let (status, reopened) = request(
        &fixture.app,
        "GET",
        &format!("/api/models/{id}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reopened}");
    assert_eq!(
        reopened["model"]["editModelId"],
        "openai-codex-oauth:gpt-image-2"
    );
    assert_eq!(provider.gets.load(Ordering::SeqCst), 4);
    assert_eq!(provider.posts.load(Ordering::SeqCst), 0);
    *provider.catalog.lock().unwrap() = json!({"data":[]});
    let (_, failed) = request(
        &fixture.app,
        "POST",
        &format!("/api/models/{id}/test"),
        json!({}),
    )
    .await;
    assert_eq!(failed["ok"], false, "{failed}");
    assert_eq!(failed["kind"], "model_not_found");
    assert_eq!(provider.posts.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn image_models_are_rejected_from_all_global_text_default_aliases() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let model = create_image(&fixture, &provider).await;
    for key in [
        "summaryModelId",
        "summary_model_id",
        "summaryProviderId",
        "summary_provider_id",
        "rewriteModelId",
        "rewrite_model_id",
        "rewriteProviderId",
        "rewrite_provider_id",
    ] {
        let before = fixture.storage.get_global_config().unwrap();
        let mut nested = serde_json::Map::new();
        nested.insert(key.to_owned(), model["id"].clone());
        let(status,response)=request(&fixture.app,"PUT","/api/global-config",json!({
            "expectedRevision":before.revision,"providerJson":json!({"defaultConfig":{"models":nested}}).to_string(),"credentialRefsJson":"[]"
        })).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "alias {key}: {response}"
        );
        assert_eq!(
            fixture.storage.get_global_config().unwrap().revision,
            before.revision
        );
    }
}

#[tokio::test]
async fn prompt_http_uses_only_the_dedicated_default_for_all_purposes_without_image_jobs() {
    let fixture = Fixture::new();
    let global = FakeProvider::start().await;
    let project_provider = FakeProvider::start().await;
    let rewrite = FakeProvider::start().await;
    let prompt = FakeProvider::start().await;
    let global_model = create_text(&fixture, &global, "global-summary-wire").await;
    let project_model = create_text(&fixture, &project_provider, "project-summary-wire").await;
    let rewrite_model = create_text(&fixture, &rewrite, "rewrite-wire").await;
    let prompt_model = create_text(&fixture, &prompt, "illustration-prompt-wire").await;
    let project_id = fixture.project();
    let (character_id, scene_id) = fixture.prepared_scene(project_id);
    let summary_runs_before = fixture.storage.list_summary_runs(project_id).unwrap().len();
    let config = fixture.storage.get_global_config().unwrap();
    fixture
        .storage
        .save_global_config(
            config.revision,
            &json!({"defaults":{"summaryModelId":global_model,"illustrationPromptModelId":prompt_model}}).to_string(),
            "[]",
        )
        .unwrap();
    let settings = fixture
        .storage
        .get_or_create_project_settings(project_id)
        .unwrap();
    fixture.storage.save_project_settings(project_id,settings.revision,"{}",&json!({
        "summaryModelId":project_model,"rewriteModelId":rewrite_model,"modelId":rewrite_model,
        "modelConfig":{"modelName":"rewrite-wire","baseUrl":rewrite.base_url},
        "systemPromptAfter":"summary-only-marker-must-not-copy"
    }).to_string(),"{}","{}",&[]).unwrap();
    let revision_before = fixture
        .storage
        .get_project_settings(project_id)
        .unwrap()
        .revision;
    let endpoint = format!("/api/projects/{project_id}/illustration-prompt-drafts");
    let (status, cover) = request(&fixture.app, "POST", &endpoint, prompt_input("cover")).await;
    assert_eq!(status, StatusCode::OK, "{cover}");
    assert_eq!(
        cover["draft"]["context"]["modelId"],
        prompt_model.to_string()
    );
    assert_eq!(cover["visionUsed"], false);
    let mut character_input = prompt_input("character");
    character_input["targetId"] = json!(character_id);
    let (status, character_draft) = request(&fixture.app, "POST", &endpoint, character_input).await;
    assert_eq!(status, StatusCode::OK, "{character_draft}");
    assert_eq!(
        character_draft["draft"]["context"]["modelId"],
        prompt_model.to_string()
    );
    let mut scene_input = prompt_input("scene");
    scene_input["targetId"] = json!(scene_id);
    scene_input["participantCharacterIds"] = json!([character_id]);
    let (status, scene_draft) = request(&fixture.app, "POST", &endpoint, scene_input).await;
    assert_eq!(status, StatusCode::OK, "{scene_draft}");
    assert_eq!(
        scene_draft["draft"]["context"]["modelId"],
        json!(prompt_model)
    );
    for draft in [&cover, &character_draft, &scene_draft] {
        assert_eq!(
            draft["draft"]["context"]["modelScope"],
            "illustration_prompt_default"
        );
        assert_eq!(
            draft["draft"]["context"]["templateVersion"],
            "illustration-draft-v5"
        );
    }
    let calls = prompt.completions.lock().unwrap();
    assert_eq!(calls.len(), 3);
    assert!(
        calls
            .iter()
            .all(|call| call["model"] == "illustration-prompt-wire")
    );
    for call in calls.iter() {
        let material: Value =
            serde_json::from_str(call["messages"][1]["content"].as_str().unwrap()).unwrap();
        assert_eq!(material["requestedSize"], "1536x1024");
        assert_eq!(material["aspectRatio"], "3:2");
    }
    assert!(
        !calls[0]
            .to_string()
            .contains("summary-only-marker-must-not-copy")
    );
    assert_eq!(rewrite.posts.load(Ordering::SeqCst), 0);
    assert_eq!(global.posts.load(Ordering::SeqCst), 0);
    assert_eq!(project_provider.posts.load(Ordering::SeqCst), 0);
    assert_eq!(
        fixture
            .storage
            .get_project_settings(project_id)
            .unwrap()
            .revision,
        revision_before
    );
    assert_eq!(
        fixture.storage.list_summary_runs(project_id).unwrap().len(),
        summary_runs_before
    );
    assert!(
        fixture
            .storage
            .list_template_snapshots(project_id)
            .unwrap()
            .is_empty()
    );
    assert!(
        fixture
            .storage
            .list_image_jobs(project_id)
            .unwrap()
            .is_empty()
    );
    assert!(
        fixture
            .storage
            .list_image_assets(project_id)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        fixture
            .storage
            .list_image_prompt_drafts(project_id)
            .unwrap()
            .len(),
        3
    );
}

#[tokio::test]
async fn invalid_i2i_style_is_rejected_before_text_or_image_dispatch() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let image = create_image(&fixture, &provider).await;
    let project_id = fixture.project();
    let mut invalid = prompt_input("cover");
    invalid["mode"] = json!("image_to_image");
    invalid["referenceAssetIds"] = json!([EntityId::new_v4()]);
    let (status, response) = request(
        &fixture.app,
        "POST",
        &format!("/api/projects/{project_id}/illustration-prompt-drafts"),
        invalid.clone(),
    )
    .await;
    assert!(status.is_client_error(), "{response}");
    invalid["requestId"] = json!("invalid-i2i-style");
    invalid["modelId"] = image["id"].clone();
    invalid["effectivePrompt"] = json!("Keep the reference image style");
    let (status, response) = request(
        &fixture.app,
        "POST",
        &format!("/api/projects/{project_id}/illustrations/jobs"),
        invalid,
    )
    .await;
    assert!(status.is_client_error(), "{response}");
    assert_eq!(provider.posts.load(Ordering::SeqCst), 0);
    assert_eq!(provider.gets.load(Ordering::SeqCst), 0);
    assert!(
        fixture
            .storage
            .list_image_jobs(project_id)
            .unwrap()
            .is_empty()
    );
    assert!(
        fixture
            .storage
            .list_image_prompt_drafts(project_id)
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn missing_prompt_default_does_not_use_summary_project_or_default_catalog_models() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let model = create_text(&fixture, &provider, "otherwise-valid").await;
    fixture.storage.set_default_model(model).unwrap();
    let global = fixture.storage.get_global_config().unwrap();
    fixture
        .storage
        .save_global_config(
            global.revision,
            &json!({"defaults":{"summaryModelId":model}}).to_string(),
            "[]",
        )
        .unwrap();
    let project_id = fixture.project();
    let settings = fixture
        .storage
        .get_or_create_project_settings(project_id)
        .unwrap();
    fixture
        .storage
        .save_project_settings(
            project_id,
            settings.revision,
            "{}",
            &json!({"summaryModelId":model}).to_string(),
            "{}",
            "{}",
            &[],
        )
        .unwrap();
    let (status, response) = request(
        &fixture.app,
        "POST",
        &format!("/api/projects/{project_id}/illustration-prompt-drafts"),
        prompt_input("cover"),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{response}");
    assert_eq!(provider.posts.load(Ordering::SeqCst), 0);
    assert!(
        fixture
            .storage
            .list_image_prompt_drafts(project_id)
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn prompt_tasks_replay_success_once_and_keep_project_boundaries() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let model = create_text(&fixture, &provider, "summary-task-replay").await;
    fixture.illustration_prompt_default(model);
    let project_id = fixture.project();
    let other_project = fixture.project();
    let endpoint = format!("/api/projects/{project_id}/illustration-prompt-drafts");
    let mut input = prompt_input("cover");
    input["requestId"] = json!("one-completion-only");
    let (status, first) = request(&fixture.app, "POST", &endpoint, input.clone()).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["task"]["status"], "succeeded");
    assert_eq!(first["task"]["providerRequestSent"], true);
    assert_eq!(first["task"]["draftId"], first["draft"]["id"]);
    assert_eq!(first["task"]["input"]["projectId"], json!(project_id));
    let (status, replay) = request(&fixture.app, "POST", &endpoint, input.clone()).await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(replay["draft"]["id"], first["draft"]["id"]);
    assert_eq!(replay["task"], first["task"]);
    assert_eq!(provider.posts.load(Ordering::SeqCst), 1);

    input["userInstructions"] = json!("改成另一个构图但保留请求 ID");
    let (status, conflict) = request(&fixture.app, "POST", &endpoint, input).await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");
    assert_eq!(provider.posts.load(Ordering::SeqCst), 1);

    let task_id = first["task"]["id"].as_str().unwrap();
    let (status, listed) = request(
        &fixture.app,
        "GET",
        &format!("{endpoint}/tasks"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(listed["tasks"][0], first["task"]);
    let (status, detail) = request(
        &fixture.app,
        "GET",
        &format!("{endpoint}/tasks/{task_id}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["task"], first["task"]);
    let other_endpoint = format!("/api/projects/{other_project}/illustration-prompt-drafts/tasks");
    let (status, other) = request(&fixture.app, "GET", &other_endpoint, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{other}");
    assert!(other["tasks"].as_array().unwrap().is_empty());
    let (status, denied) = request(
        &fixture.app,
        "GET",
        &format!("{other_endpoint}/{task_id}"),
        Value::Null,
    )
    .await;
    assert!(status.is_client_error(), "{denied}");
    assert!(denied.get("task").is_none());
    assert_eq!(
        fixture
            .storage
            .list_image_prompt_drafts(project_id)
            .unwrap()
            .len(),
        1
    );
    assert!(
        fixture
            .storage
            .list_image_jobs(project_id)
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn missing_summary_failure_is_persisted_and_retries_require_a_new_request() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let model = create_text(&fixture, &provider, "summary-after-config-repair").await;
    let project_id = fixture.project();
    let endpoint = format!("/api/projects/{project_id}/illustration-prompt-drafts");
    let mut input = prompt_input("cover");
    input["requestId"] = json!("failed-before-provider-call");
    let (status, failed) = request(&fixture.app, "POST", &endpoint, input.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{failed}");
    let task = fixture
        .storage
        .illustration_prompt_task_for_request(project_id, "failed-before-provider-call")
        .unwrap()
        .unwrap();
    assert_eq!(task.status, "failed");
    assert_eq!(task.error_code.as_deref(), Some("HTTP_422"));
    assert!(!task.provider_request_sent);
    assert!(task.draft_id.is_none());
    assert_eq!(provider.posts.load(Ordering::SeqCst), 0);

    fixture.illustration_prompt_default(model);
    let (status, replay) = request(&fixture.app, "POST", &endpoint, input.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{replay}");
    assert_eq!(provider.posts.load(Ordering::SeqCst), 0);
    let (status, detail) = request(
        &fixture.app,
        "GET",
        &format!("{endpoint}/tasks/{}", task.id),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["task"]["status"], "failed");
    assert_eq!(detail["task"]["input"]["requestId"], Value::Null);
    assert!(
        fixture
            .storage
            .list_image_prompt_drafts(project_id)
            .unwrap()
            .is_empty()
    );

    input["requestId"] = json!("explicit-new-attempt");
    let (status, fresh) = request(&fixture.app, "POST", &endpoint, input).await;
    assert_eq!(status, StatusCode::OK, "{fresh}");
    assert_eq!(provider.posts.load(Ordering::SeqCst), 1);
    assert_eq!(
        fixture
            .storage
            .get_illustration_prompt_task(task.id)
            .unwrap()
            .status,
        "failed"
    );
    assert_eq!(
        fixture
            .storage
            .list_illustration_prompt_tasks(project_id)
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test]
async fn cancelling_a_sent_prompt_preserves_the_previous_draft_and_never_replays() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let model = create_text(&fixture, &provider, "summary-cancellation").await;
    fixture.illustration_prompt_default(model);
    let project_id = fixture.project();
    let endpoint = format!("/api/projects/{project_id}/illustration-prompt-drafts");
    let mut previous_input = prompt_input("cover");
    previous_input["requestId"] = json!("saved-previous-draft");
    let (status, previous) = request(&fixture.app, "POST", &endpoint, previous_input).await;
    assert_eq!(status, StatusCode::OK, "{previous}");

    provider.completion_delay_ms.store(30_000, Ordering::SeqCst);
    let mut pending_input = prompt_input("cover");
    pending_input["requestId"] = json!("cancel-sent-prompt");
    let app = fixture.app.clone();
    let pending_endpoint = endpoint.clone();
    let pending_body = pending_input.clone();
    let pending =
        tokio::spawn(async move { request(&app, "POST", &pending_endpoint, pending_body).await });
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while provider.posts.load(Ordering::SeqCst) < 2 {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("fake summary provider was not called");
    let active = fixture
        .storage
        .illustration_prompt_task_for_request(project_id, "cancel-sent-prompt")
        .unwrap()
        .unwrap();
    assert_eq!(active.status, "running");
    assert!(active.provider_request_sent);

    let (status, cancelled) = request(
        &fixture.app,
        "POST",
        &format!("{endpoint}/cancel-sent-prompt/cancel"),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled}");
    assert_eq!(cancelled["task"]["status"], "cancelled");
    let (status, result) = tokio::time::timeout(std::time::Duration::from_secs(5), pending)
        .await
        .expect("cancellation did not interrupt the provider wait")
        .unwrap();
    assert!(!status.is_success(), "{result}");
    let cancelled_task = fixture
        .storage
        .get_illustration_prompt_task(active.id)
        .unwrap();
    assert_eq!(cancelled_task.status, "cancelled");
    assert!(cancelled_task.provider_request_sent);
    assert!(cancelled_task.draft_id.is_none());
    let drafts = fixture
        .storage
        .list_image_prompt_drafts(project_id)
        .unwrap();
    assert_eq!(drafts.len(), 1);
    assert_eq!(json!(drafts[0].id), previous["draft"]["id"]);
    assert!(
        fixture
            .storage
            .list_image_jobs(project_id)
            .unwrap()
            .is_empty()
    );
    let (status, replay) = request(&fixture.app, "POST", &endpoint, pending_input).await;
    assert_eq!(status, StatusCode::CONFLICT, "{replay}");
    assert_eq!(provider.posts.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn image_model_cannot_be_the_dedicated_prompt_default() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let image = create_image(&fixture, &provider).await;
    let before = fixture.storage.get_global_config().unwrap();
    let (status, response) = request(&fixture.app, "PUT", "/api/global-config", json!({
        "expectedRevision":before.revision,
        "providerJson":json!({"defaults":{"illustrationPromptModelId":image["id"]}}).to_string(),
        "credentialRefsJson":"[]"
    })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{response}");
    assert_eq!(
        fixture.storage.get_global_config().unwrap().revision,
        before.revision
    );
    assert_eq!(provider.posts.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn deleted_prompt_default_fails_durably_without_using_a_valid_summary_model() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let prompt_model = create_text(&fixture, &provider, "deleted-prompt-default").await;
    let other = create_text(&fixture, &provider, "otherwise-valid-summary").await;
    fixture.storage.set_default_model(other).unwrap();
    let global = fixture.storage.get_global_config().unwrap();
    fixture
        .storage
        .save_global_config(
            global.revision,
            &json!({"defaults":{"summaryModelId":other,"illustrationPromptModelId":prompt_model}})
                .to_string(),
            "[]",
        )
        .unwrap();
    let record = fixture.storage.get_model_record(prompt_model).unwrap();
    fixture
        .storage
        .delete_model(prompt_model, record.model.revision)
        .unwrap();
    let project = fixture.project();
    let endpoint = format!("/api/projects/{project}/illustration-prompt-drafts");
    let mut input = prompt_input("cover");
    input["requestId"] = json!("deleted-prompt-request");
    let (status, response) = request(&fixture.app, "POST", &endpoint, input.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{response}");
    assert!(
        response["error"]
            .as_str()
            .unwrap()
            .contains("已删除或不存在")
    );
    let task = fixture
        .storage
        .illustration_prompt_task_for_request(project, "deleted-prompt-request")
        .unwrap()
        .unwrap();
    assert_eq!(task.status, "failed");
    assert!(!task.provider_request_sent);
    fixture.illustration_prompt_default(other);
    assert_eq!(
        request(&fixture.app, "POST", &endpoint, input).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(provider.posts.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn capabilities_and_prompt_preflight_enforce_reference_limits_without_dispatch() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let text = create_text(&fixture, &provider, "prompt-must-not-be-called").await;
    fixture.illustration_prompt_default(text);
    let known = create_image(&fixture, &provider).await;
    let mut unreviewed_input = image_model_input(&provider);
    unreviewed_input["displayName"] = json!("Fixture conservative image model");
    let mut config: Value =
        serde_json::from_str(unreviewed_input["configJson"].as_str().unwrap()).unwrap();
    config["editModelId"] = json!("unreviewed-explicit-edit-id");
    unreviewed_input["configJson"] = json!(config.to_string());
    let (status, unreviewed) = request(&fixture.app, "POST", "/api/models", unreviewed_input).await;
    assert_eq!(status, StatusCode::CREATED, "{unreviewed}");
    let project = fixture.project();
    for (model, limit, source) in [
        (&known, 16, "reviewed"),
        (&unreviewed["model"], 1, "conservative"),
    ] {
        let id = model["id"].as_str().unwrap();
        let (status, response) = request(
            &fixture.app,
            "GET",
            &format!("/api/illustration-capabilities?modelId={id}"),
            Value::Null,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{response}");
        let capability = &response["capability"];
        assert_eq!(capability["maxReferenceImages"], limit);
        assert_eq!(capability["maxReferences"], limit);
        assert_eq!(capability["referenceLimitSource"], source);
        assert_eq!(
            capability["modeLimits"]["image_to_image"]["maxReferenceImages"],
            limit
        );
        assert_eq!(
            capability["modeLimits"]["image_to_image"]["supported"],
            true
        );
        assert_eq!(
            capability["modeLimits"]["text_to_image"]["maxReferenceImages"],
            0
        );
        let mut input = prompt_input("cover");
        input["requestId"] = json!(format!("too-many-{source}"));
        input["imageModelId"] = model["id"].clone();
        input["mode"] = json!("image_to_image");
        input["styleId"] = Value::Null;
        input["requestedSize"] = json!("1024x1024");
        input["referenceAssetIds"] =
            json!((0..=limit).map(|_| EntityId::new_v4()).collect::<Vec<_>>());
        let (status, response) = request(
            &fixture.app,
            "POST",
            &format!("/api/projects/{project}/illustration-prompt-drafts"),
            input,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{response}");
        assert!(
            response["error"]
                .as_str()
                .unwrap()
                .contains("超过该模型允许"),
            "{response}"
        );
    }
    assert_eq!(provider.posts.load(Ordering::SeqCst), 0);
    assert_eq!(provider.gets.load(Ordering::SeqCst), 0);
    assert!(fixture.storage.list_image_jobs(project).unwrap().is_empty());
    assert!(
        fixture
            .storage
            .list_image_prompt_drafts(project)
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn primary_portrait_http_requires_an_explicit_asset_or_null_and_preserves_ownership() {
    let fixture = Fixture::new();
    let project = fixture.project();
    let (character, _) = fixture.prepared_scene(project);
    let (status, imported) = request(&fixture.app, "POST", &format!("/api/projects/{project}/illustrations/assets"), json!({
        "purpose":"character","targetId":character,
        "contentBase64":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNQCGgAAAGEAPEM84MXAAAAAElFTkSuQmCC"
    })).await;
    assert_eq!(status, StatusCode::OK, "{imported}");
    let endpoint =
        format!("/api/projects/{project}/illustrations/characters/{character}/primary-portrait");
    let (status, set) = request(
        &fixture.app,
        "PUT",
        &endpoint,
        json!({"assetId":imported["asset"]["id"]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{set}");
    assert_eq!(
        set["character"]["primaryPortraitAssetId"],
        imported["asset"]["id"]
    );
    let (status, empty) = request(&fixture.app, "PUT", &endpoint, json!({})).await;
    assert!(status.is_client_error(), "{empty}");
    let current = fixture
        .storage
        .list_illustration_characters(project)
        .unwrap();
    assert_eq!(
        json!(current[0].primary_portrait_asset_id),
        imported["asset"]["id"]
    );
    let other_project = fixture.project();
    let (status, _) = request(
        &fixture.app,
        "PUT",
        &format!(
            "/api/projects/{other_project}/illustrations/characters/{character}/primary-portrait"
        ),
        json!({"assetId":imported["asset"]["id"]}),
    )
    .await;
    assert!(status.is_client_error());
    let (status, clear) = request(&fixture.app, "PUT", &endpoint, json!({"assetId":null})).await;
    assert_eq!(status, StatusCode::OK, "{clear}");
    assert!(clear["character"]["primaryPortraitAssetId"].is_null());
}

#[tokio::test]
async fn batch_options_allow_text_and_image_when_a_scene_has_any_primary_portrait() {
    let fixture = Fixture::new();
    let project = fixture.project();
    let (character, scene_id) = fixture.prepared_scene(project);
    let service = runtime_core::IllustrationService::new(Arc::clone(&fixture.storage));
    let scene = service
        .list_scenes(project, None)
        .unwrap()
        .into_iter()
        .find(|scene| scene.id == scene_id)
        .unwrap();
    let draft = scene.draft.clone().unwrap();
    // Identity merges can invalidate the confirmation revision while retaining
    // the selected scene characters. That must not block either batch mode when
    // at least one selected character still has a primary portrait.
    service
        .save_scene_draft(renovel_domain::SceneDraftRequest {
            project_id: project,
            scene_id: scene_id.clone(),
            expected_revision: draft.revision,
            description: draft.description,
            character_ids: draft.character_ids,
            characters_confirmed: false,
        })
        .unwrap();
    let (status, imported) = request(
        &fixture.app,
        "POST",
        &format!("/api/projects/{project}/illustrations/assets"),
        json!({
            "purpose":"character",
            "targetId":character,
            "contentBase64":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNQCGgAAAGEAPEM84MXAAAAAElFTkSuQmCC"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{imported}");
    let (status, set) = request(
        &fixture.app,
        "PUT",
        &format!("/api/projects/{project}/illustrations/characters/{character}/primary-portrait"),
        json!({"assetId":imported["asset"]["id"]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{set}");

    let (status, options) = request(
        &fixture.app,
        "GET",
        &format!("/api/projects/{project}/illustration-batches/options"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{options}");
    let row = options["scenes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["scene"]["id"] == scene_id)
        .unwrap();
    assert_eq!(row["locked"], json!(false));
    assert_eq!(row["textToImageSelectable"], json!(true));
    assert_eq!(row["imageToImageSelectable"], json!(true), "{options}");
    assert_eq!(row["eligibleCharacterIds"].as_array().unwrap().len(), 1);
}

#[test]
fn batch_scene_roles_follow_canonical_candidates_after_character_merge() {
    let fixture = Fixture::new();
    let project = fixture.project();
    let chapter_id = "chapter-1";
    fixture
        .storage
        .refresh_illustration_characters(
            project,
            &[
                renovel_storage::CharacterObservation {
                    name: "主角色".into(),
                    description: "主角色描述".into(),
                    chapter_id: chapter_id.into(),
                    chapter_order: 0,
                    summary_revision_id: EntityId::new_v4(),
                },
                renovel_storage::CharacterObservation {
                    name: "别名角色".into(),
                    description: "别名角色描述".into(),
                    chapter_id: chapter_id.into(),
                    chapter_order: 0,
                    summary_revision_id: EntityId::new_v4(),
                },
            ],
            1,
        )
        .unwrap();
    let characters = fixture
        .storage
        .list_illustration_characters(project)
        .unwrap();
    let target = characters
        .iter()
        .find(|character| character.name == "主角色")
        .unwrap();
    let source = characters
        .iter()
        .find(|character| character.name == "别名角色")
        .unwrap();
    fixture
        .storage
        .merge_illustration_character_into(
            project,
            source.id,
            target.id,
            source.revision,
            target.revision,
        )
        .unwrap();

    let binding = renovel_domain::IllustrationSourceBinding {
        source_id: EntityId::new_v4(),
        source_revision: 1,
        split_revision: 1,
        chapter_id: chapter_id.into(),
        chapter_hash: "hash".into(),
        summary_revision_id: EntityId::new_v4(),
        candidate_id: "candidate".into(),
        start_byte: None,
        end_byte: None,
    };
    let scene = renovel_domain::IllustrationScene {
        id: "scene".into(),
        project_id: project,
        chapter_order: 0,
        chapter_title: None,
        source: binding.clone(),
        category_name: None,
        category_id: None,
        evidence: "别名角色出现在场景中".into(),
        review_required: false,
        rewrite_decision: "include".into(),
        candidate_character_ids: vec![target.id],
        participant_selection_required: false,
        draft: Some(renovel_domain::IllustrationSceneDraft {
            project_id: project,
            scene_id: "scene".into(),
            source: binding,
            description: String::new(),
            character_ids: vec![source.id],
            characters_confirmed: false,
            revision: 1,
        }),
    };
    let service = runtime_core::IllustrationService::new(Arc::clone(&fixture.storage));
    assert_eq!(
        crate::illustrations::batch_scene_character_ids(&service, project, &scene).unwrap(),
        vec![target.id]
    );

    let mut confirmed = scene;
    confirmed.draft.as_mut().unwrap().characters_confirmed = true;
    confirmed.candidate_character_ids.clear();
    assert_eq!(
        crate::illustrations::batch_scene_character_ids(&service, project, &confirmed).unwrap(),
        vec![target.id]
    );
}

#[tokio::test]
async fn reviewed_or_deleted_batch_scene_becomes_selectable_again() {
    for action in ["abandon", "delete_job", "delete_batch"] {
        let fixture = Fixture::new();
        let project = fixture.project();
        let (_, scene_id) = fixture.prepared_scene(project);
        let job_id = EntityId::new_v4();
        let batch_id = EntityId::new_v4();
        let pending = serde_json::from_value(json!({
            "id":job_id,"projectId":project,"requestId":"review-fixture","requestHash":"review-fixture",
            "request":{"projectId":project,"purpose":"scene","targetId":scene_id,"mode":"text_to_image",
                "requestId":"review-fixture","modelId":EntityId::new_v4(),"effectivePrompt":"A quiet courtyard"},
            "status":"unknown","error":"timeout","assetId":null,"createdAt":10,"updatedAt":20
        })).unwrap();
        fixture.storage.create_image_job(&pending).unwrap();
        let batch = serde_json::from_value(json!({
            "id":batch_id,"projectId":project,"status":"completed_with_failures","total":1,"succeeded":0,"failed":1,"cancelled":0,
            "createdAt":10,"updatedAt":20,"cancelRequested":false,
            "config":{"mode":"text_to_image","styleId":"photorealistic","promptModelId":null,"promptTemplateId":null,
                "imageModelId":EntityId::new_v4(),"requestedSize":"1024x1536","concurrency":1,"promptMaxAttempts":1,"imageMaxAttempts":1}
        })).unwrap();
        let scene = serde_json::from_value(json!({
            "id":EntityId::new_v4(),"batchId":batch_id,"projectId":project,"sceneId":scene_id,"chapterId":"chapter-1","chapterOrder":0,
            "participantCharacterIds":[],"referenceAssetIds":[],"status":"unknown","promptAttempts":1,"imageAttempts":1,
            "imageJobId":job_id,"createdAt":10,"updatedAt":20
        })).unwrap();
        fixture
            .storage
            .create_illustration_batch(&batch, &[scene])
            .unwrap();
        let options_path = format!("/api/projects/{project}/illustration-batches/options");
        let (status, before) = request(&fixture.app, "GET", &options_path, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{before}");
        assert_eq!(before["scenes"][0]["lockReason"], "一键生成正在处理此场景");
        let (status, result) = if action == "abandon" {
            request(
                &fixture.app,
                "POST",
                &format!("/api/projects/{project}/illustrations/jobs/{job_id}/abandon"),
                json!({}),
            )
            .await
        } else {
            let selection = json!({"projectId":project,"jobId":job_id,"expectedStatus":"unknown","expectedUpdatedAt":20});
            let batch_selection = json!({"projectId":project,"batchId":batch_id,"expectedStatus":"completed_with_failures","expectedUpdatedAt":20});
            request(
                &fixture.app,
                "POST",
                "/api/illustration-jobs/delete",
                if action == "delete_job" {
                    json!({"jobs":[selection]})
                } else {
                    json!({"jobs":[],"batches":[batch_selection]})
                },
            )
            .await
        };
        assert_eq!(status, StatusCode::OK, "{action}: {result}");
        let (status, after) = request(&fixture.app, "GET", &options_path, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{after}");
        assert_eq!(after["scenes"][0]["locked"], false, "{action}: {after}");
        assert_eq!(after["scenes"][0]["textToImageSelectable"], true);
        assert!(after["scenes"][0]["lockReason"].is_null());
    }
}

#[tokio::test]
async fn character_merge_http_rejects_self_and_lower_frequency_targets_and_requires_current_revisions()
 {
    let fixture = Fixture::new();
    let project = fixture.project();
    let observations = [
        ("Traveler", 0),
        ("Traveler", 1),
        ("Alias", 2),
        ("Alias", 3),
        ("Companion", 4),
    ]
    .map(
        |(name, chapter_order)| renovel_storage::CharacterObservation {
            name: name.into(),
            description: format!("First description of {name}"),
            chapter_id: format!("chapter-{chapter_order}"),
            chapter_order,
            summary_revision_id: EntityId::new_v4(),
        },
    );
    fixture
        .storage
        .refresh_illustration_characters(project, &observations, 5)
        .unwrap();
    let characters = fixture
        .storage
        .list_illustration_characters(project)
        .unwrap();
    let source = characters
        .iter()
        .find(|character| character.name == "Alias")
        .unwrap();
    let target = characters
        .iter()
        .find(|character| character.name == "Traveler")
        .unwrap();
    let lower = characters
        .iter()
        .find(|character| character.name == "Companion")
        .unwrap();
    let endpoint = format!(
        "/api/projects/{project}/illustrations/characters/{}/merge",
        source.id
    );
    let valid = json!({"targetCharacterId":target.id,"expectedSourceRevision":source.revision,"expectedTargetRevision":target.revision});

    for target_id in [source.id, lower.id] {
        let mut body = valid.clone();
        body["targetCharacterId"] = json!(target_id);
        let (status, response) = request(&fixture.app, "POST", &endpoint, body).await;
        assert!(status.is_client_error(), "{response}");
        assert_eq!(
            fixture
                .storage
                .list_illustration_characters(project)
                .unwrap()
                .len(),
            3
        );
    }
    let mut stale = valid.clone();
    stale["expectedTargetRevision"] = json!(target.revision + 1);
    assert_eq!(
        request(&fixture.app, "POST", &endpoint, stale).await.0,
        StatusCode::CONFLICT
    );
    let other = fixture.project();
    assert!(
        request(
            &fixture.app,
            "POST",
            &format!(
                "/api/projects/{other}/illustrations/characters/{}/merge",
                source.id
            ),
            valid.clone()
        )
        .await
        .0
        .is_client_error()
    );
    assert_eq!(
        fixture
            .storage
            .list_illustration_characters(project)
            .unwrap()
            .len(),
        3
    );

    let (status, merged) = request(&fixture.app, "POST", &endpoint, valid.clone()).await;
    assert_eq!(status, StatusCode::OK, "{merged}");
    assert_eq!(merged["character"]["id"], json!(target.id));
    assert_eq!(merged["character"]["appearanceChapters"], 4);
    assert!(
        merged["character"]["aliases"]
            .as_array()
            .unwrap()
            .contains(&json!(source.name))
    );
    assert_eq!(
        fixture
            .storage
            .list_illustration_characters(project)
            .unwrap()
            .len(),
        2
    );
    assert!(
        request(&fixture.app, "POST", &endpoint, valid)
            .await
            .0
            .is_client_error()
    );
}

#[tokio::test]
async fn character_merge_http_allows_an_equal_frequency_target() {
    let fixture = Fixture::new();
    let project = fixture.project();
    fixture
        .storage
        .refresh_illustration_characters(
            project,
            &[
                renovel_storage::CharacterObservation {
                    name: "甲".into(),
                    description: "甲的描述".into(),
                    chapter_id: "chapter-0".into(),
                    chapter_order: 0,
                    summary_revision_id: EntityId::new_v4(),
                },
                renovel_storage::CharacterObservation {
                    name: "乙".into(),
                    description: "乙的描述".into(),
                    chapter_id: "chapter-1".into(),
                    chapter_order: 1,
                    summary_revision_id: EntityId::new_v4(),
                },
            ],
            2,
        )
        .unwrap();
    let characters = fixture
        .storage
        .list_illustration_characters(project)
        .unwrap();
    let source = characters
        .iter()
        .find(|character| character.name == "甲")
        .unwrap();
    let target = characters
        .iter()
        .find(|character| character.name == "乙")
        .unwrap();
    let endpoint = format!(
        "/api/projects/{project}/illustrations/characters/{}/merge",
        source.id
    );
    let (status, merged) = request(
        &fixture.app,
        "POST",
        &endpoint,
        json!({
            "targetCharacterId": target.id,
            "expectedSourceRevision": source.revision,
            "expectedTargetRevision": target.revision
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{merged}");
    assert_eq!(merged["character"]["id"], json!(target.id));
    assert_eq!(
        fixture
            .storage
            .list_illustration_characters(project)
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn prompt_templates_freeze_system_and_rewrite_sections_before_dispatch() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let model = create_text(&fixture, &provider, "dedicated-template-drafter").await;
    let project = fixture.project();
    let endpoint = format!("/api/projects/{project}/illustration-prompt-drafts");
    for version in [1, 2] {
        let before = "使用清晰简洁的主体描述与柔和自然的光线。";
        let after = "最后核对人物名单、服饰要求及构图完整性。";
        let document = if version == 1 {
            json!({"name":"Safe legacy style","breakthroughTemplate":before,"breakthroughTemplateAfter":after,
                "summaryTemplate":"EXCLUDED_SUMMARY",
                "identifyTemplate":json!({"categories":[{"id":"fixture","name":"Fixture","conditions":"EXCLUDED_IDENTIFICATION"}]}).to_string(),
                "rewriteTemplate":json!({"commonPrompt":"EXCLUDED_REWRITING","categoryPrompts":{}}).to_string()})
        } else {
            json!({"schemaVersion":2,"id":"safe-style-fixture","name":"Safe modern style","revision":1,"systemPrompt":before,"systemPromptAfter":after,
                "summaryPrompt":"EXCLUDED_SUMMARY","identification":{"categories":[{"id":"fixture","name":"Fixture","conditions":"EXCLUDED_IDENTIFICATION"}]},
                "rewriting":{"commonPrompt":"EXCLUDED_REWRITING","categoryPrompts":{}}})
        };
        let (template, _) = fixture
            .storage
            .create_template_with_revision(
                &format!("Drawing style V{version}"),
                None,
                &serde_json::to_vec(&document).unwrap(),
            )
            .unwrap();
        let global = fixture.storage.get_global_config().unwrap();
        fixture.storage.save_global_config(global.revision, &json!({"defaults":{"illustrationPromptModelId":model,"illustrationPromptTemplateId":template.id}}).to_string(), "[]").unwrap();
        let mut input = prompt_input("cover");
        input["requestId"] = json!(format!("selected-template-v{version}"));
        let (status, response) = request(&fixture.app, "POST", &endpoint, input.clone()).await;
        assert_eq!(status, StatusCode::OK, "{response}");
        let snapshot = &response["draft"]["context"]["promptTemplate"];
        assert_eq!(snapshot["id"], json!(template.id));
        assert_eq!(snapshot["revision"], 1);
        assert_eq!(snapshot["hash"].as_str().unwrap().len(), 64);
        assert_eq!(snapshot["systemPrompt"], before);
        assert_eq!(snapshot["systemPromptAfter"], after);
        assert_eq!(snapshot.as_object().unwrap().len(), 6);
        assert_eq!(response["task"]["context"]["promptTemplate"], *snapshot);
        assert_eq!(
            response["draft"]["context"]["templateVersion"],
            "illustration-draft-v5"
        );
        let call = provider.completions.lock().unwrap().last().unwrap().clone();
        assert!(
            call["messages"][0]["content"]
                .as_str()
                .unwrap()
                .contains(before)
        );
        assert!(
            call["messages"][0]["content"]
                .as_str()
                .unwrap()
                .contains("requestedSize 和 aspectRatio")
        );
        let tail = call["messages"].as_array().unwrap().last().unwrap();
        assert_eq!(tail["role"], "system");
        assert!(tail["content"].as_str().unwrap().contains(after));
        for ignored in ["EXCLUDED_SUMMARY", "EXCLUDED_IDENTIFICATION"] {
            assert!(!call.to_string().contains(ignored));
            assert!(!snapshot.to_string().contains(ignored));
        }
        assert!(call.to_string().contains("EXCLUDED_REWRITING"));
        assert!(snapshot.to_string().contains("EXCLUDED_REWRITING"));
        let before_delete_calls = provider.posts.load(Ordering::SeqCst);
        fixture
            .storage
            .soft_delete_template(template.id, 1)
            .unwrap();
        let (status, replay) = request(&fixture.app, "POST", &endpoint, input.clone()).await;
        assert_eq!(status, StatusCode::OK, "{replay}");
        assert_eq!(replay["draft"], response["draft"]);
        input["requestId"] = json!(format!("deleted-template-v{version}"));
        let (status, failed) = request(&fixture.app, "POST", &endpoint, input).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{failed}");
        assert!(
            failed["error"]
                .as_str()
                .unwrap()
                .contains("模板已删除或不存在")
        );
        assert_eq!(provider.posts.load(Ordering::SeqCst), before_delete_calls);
        let task = fixture
            .storage
            .illustration_prompt_task_for_request(project, &format!("deleted-template-v{version}"))
            .unwrap()
            .unwrap();
        assert_eq!(task.status, "failed");
        assert!(!task.provider_request_sent);
    }
    assert_eq!(provider.posts.load(Ordering::SeqCst), 2);
    assert!(fixture.storage.list_image_jobs(project).unwrap().is_empty());
    assert!(
        fixture
            .storage
            .list_template_snapshots(project)
            .unwrap()
            .is_empty()
    );

    let service = runtime_core::IllustrationService::new(Arc::clone(&fixture.storage));
    let mut old_input = prompt_input("cover");
    old_input["projectId"] = json!(project);
    let old_input: renovel_domain::IllustrationInput = serde_json::from_value(old_input).unwrap();
    let mut old_context = service.prepare_prompt_context(old_input.clone()).unwrap();
    old_context.template_version = "illustration-draft-v4".to_owned();
    assert!(old_context.prompt_template.is_none());
    let legacy = service
        .save_prompt_draft(renovel_domain::PromptDraftRequest {
            input: old_input,
            draft_key: "historical-v4".to_owned(),
            expected_revision: 0,
            generated_prompt: "保留人物与自然光线。".to_owned(),
            effective_prompt: "保留人物与自然光线。".to_owned(),
            context: old_context,
        })
        .unwrap();
    let (status, history) = request(&fixture.app, "GET", &endpoint, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{history}");
    let historical = history["drafts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["draft"]["id"] == json!(legacy.id))
        .unwrap();
    assert_eq!(
        historical["draft"]["context"]["templateVersion"],
        "illustration-draft-v4"
    );
    assert!(
        historical["draft"]["context"]
            .get("promptTemplate")
            .is_none()
    );
}

#[tokio::test]
async fn long_character_and_v5_system_template_are_budgeted_before_fake_provider_dispatch() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let model = create_text(&fixture, &provider, "bounded-template-drafter").await;
    let project = fixture.project();
    let (character_id, _) = fixture.prepared_scene(project);
    let character = fixture
        .storage
        .list_illustration_characters(project)
        .unwrap()
        .remove(0);
    let mut description = (0..2_000)
        .map(|index| format!("记录第{index}段旅途。"))
        .collect::<String>();
    description.push_str("年龄二十五岁，体型肥胖，眼角有浅疤，穿普通深色夹克而不是制服。");
    fixture
        .storage
        .update_illustration_character(
            project,
            character_id,
            &renovel_domain::CharacterUpdate {
                expected_revision: character.revision,
                name: character.name,
                aliases: (0..1_200).map(|index| format!("旅行代号{index}")).collect(),
                description: description.clone(),
                merge_character_ids: vec![],
            },
        )
        .unwrap();
    let before = "使用清晰简洁的主体描述与柔和自然的光线。".repeat(220);
    let after = "核对人物名单、服饰要求及构图完整性。".repeat(100);
    let document = json!({"schemaVersion":2,"id":"long-safe-template","name":"Long safe style","revision":1,
        "systemPrompt":before,"systemPromptAfter":after,"summaryPrompt":"EXCLUDED_SUMMARY",
        "identification":{"categories":[]},"rewriting":{"commonPrompt":"EXCLUDED_REWRITING","categoryPrompts":{}}});
    let (template, _) = fixture
        .storage
        .create_template_with_revision(
            "Long safe style",
            None,
            &serde_json::to_vec(&document).unwrap(),
        )
        .unwrap();
    let config = fixture.storage.get_global_config().unwrap();
    fixture.storage.save_global_config(config.revision,
        &json!({"defaults":{"illustrationPromptModelId":model,"illustrationPromptTemplateId":template.id}}).to_string(), "[]").unwrap();
    let mut input = prompt_input("character");
    input["targetId"] = json!(character_id);
    input["requestId"] = json!("long-character-v5-budget");
    input["userInstructions"] =
        json!("保留肥胖体型和普通夹克；手持蓝色地图。\"\\\n\u{001f}👨‍👩‍👧‍👦e\u{0301}");
    let endpoint = format!("/api/projects/{project}/illustration-prompt-drafts");
    let (status, response) = request(&fixture.app, "POST", &endpoint, input.clone()).await;
    assert_eq!(status, StatusCode::OK, "{response}");
    assert_eq!(provider.posts.load(Ordering::SeqCst), 1);
    let call = provider.completions.lock().unwrap().last().unwrap().clone();
    let messages = call["messages"].as_array().unwrap();
    assert!(
        messages
            .iter()
            .map(|message| message["content"].as_str().unwrap().chars().count())
            .sum::<usize>()
            <= 256_000
    );
    assert!(messages[0]["content"].as_str().unwrap().contains(&before));
    assert!(
        messages.last().unwrap()["content"]
            .as_str()
            .unwrap()
            .contains(&after)
    );
    assert!(messages[0]["content"].as_str().unwrap().contains("赛璐璐"));
    let data: Value = serde_json::from_str(messages[1]["content"].as_str().unwrap()).unwrap();
    let merged_user_instructions = data["userInstructions"].as_str().unwrap();
    assert!(merged_user_instructions.starts_with("通用改写规则：\nEXCLUDED_REWRITING"));
    assert!(merged_user_instructions.contains(input["userInstructions"].as_str().unwrap()));
    for fact in [
        "年龄二十五岁",
        "体型肥胖",
        "眼角有浅疤",
        "普通深色夹克而不是制服",
    ] {
        assert!(
            data["material"].as_str().unwrap().contains(fact),
            "missing {fact}"
        );
    }
    let context = &response["draft"]["context"];
    assert!(context["materialBudget"].as_u64().unwrap() <= 12_000);
    assert_eq!(context["materialCoverage"]["compacted"], true);
    assert_eq!(
        context["materialCoverage"]["characters"][0]["availableAliases"],
        1_200
    );
    assert_eq!(response["task"]["context"], *context);
    assert_eq!(
        fixture
            .storage
            .list_illustration_characters(project)
            .unwrap()[0]
            .description,
        description
    );
    let (status, replay) = request(&fixture.app, "POST", &endpoint, input).await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(replay["draft"], response["draft"]);
    assert_eq!(provider.posts.load(Ordering::SeqCst), 1);
    assert!(fixture.storage.list_image_jobs(project).unwrap().is_empty());
}

#[tokio::test]
async fn prompt_messages_canonicalize_redirected_participants_but_keep_the_frozen_request() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let model = create_text(&fixture, &provider, "canonical-drafter").await;
    fixture.illustration_prompt_default(model);
    let project = fixture.project();
    let (original, scene) = fixture.prepared_scene(project);
    fixture
        .storage
        .refresh_illustration_character_index(
            project,
            &[
                renovel_storage::CharacterObservation {
                    name: "旅行者".into(),
                    description: "整理地图".into(),
                    chapter_id: "fixture-existing".into(),
                    chapter_order: 0,
                    summary_revision_id: EntityId::new_v4(),
                },
                renovel_storage::CharacterObservation {
                    name: "行路人".into(),
                    description: "另一个已保存身份".into(),
                    chapter_id: "fixture-alias".into(),
                    chapter_order: 1,
                    summary_revision_id: EntityId::new_v4(),
                },
                renovel_storage::CharacterObservation {
                    name: "行路人".into(),
                    description: "再次整理地图".into(),
                    chapter_id: "fixture-alias-second".into(),
                    chapter_order: 2,
                    summary_revision_id: EntityId::new_v4(),
                },
            ],
            3,
            None,
        )
        .unwrap();
    let alias = fixture
        .storage
        .list_illustration_characters(project)
        .unwrap()
        .into_iter()
        .find(|character| character.name == "行路人")
        .unwrap();
    let original_revision = fixture
        .storage
        .list_illustration_characters(project)
        .unwrap()
        .into_iter()
        .find(|character| character.id == original)
        .unwrap()
        .revision;
    fixture
        .storage
        .merge_illustration_character_into(
            project,
            original,
            alias.id,
            original_revision,
            alias.revision,
        )
        .unwrap();
    let mut input = prompt_input("scene");
    input["targetId"] = json!(scene);
    input["participantCharacterIds"] = json!([original]);
    input["requestId"] = json!("redirected-participant-prompt");
    let (status, response) = request(
        &fixture.app,
        "POST",
        &format!("/api/projects/{project}/illustration-prompt-drafts"),
        input,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{response}");
    let call = provider.completions.lock().unwrap().last().unwrap().clone();
    let data: Value =
        serde_json::from_str(call["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(data["participantCharacterIds"], json!([alias.id]));
    assert!(
        data["material"]
            .as_str()
            .unwrap()
            .contains(&alias.id.to_string())
    );
    assert!(
        !data["material"]
            .as_str()
            .unwrap()
            .contains(&original.to_string())
    );
    assert_eq!(
        response["task"]["input"]["participantCharacterIds"],
        json!([original])
    );
}

#[tokio::test]
async fn batch_categories_use_the_effective_summary_template_including_unseen_and_legacy_categories()
 {
    let fixture = Fixture::new();
    let project = fixture.project();
    fixture.prepared_scene(project);
    let endpoint = format!("/api/projects/{project}/illustration-batches/options");
    let settings = fixture
        .storage
        .get_or_create_project_settings(project)
        .unwrap();
    let document = json!({"schemaVersion":2,"id":"summary-local","name":"总结规则","revision":1,
        "systemPrompt":"","summaryPrompt":"总结","identification":{"categories":[
            {"id":"unseen","name":"尚未出现的类别","conditions":"条件","order":2},
            {"id":"scene","name":"旅行对话","conditions":"条件","order":1}]},
        "rewriting":{"commonPrompt":"","categoryPrompts":{}}});
    let rewrite =
        json!({"identification":{"categories":[{"id":"wrong","name":"不应混入改写类别"}]}});
    let saved = fixture
        .storage
        .save_project_settings(
            project,
            settings.revision,
            "{}",
            "{}",
            &json!({"summaryTemplateDocument":document,"rewriteTemplateDocument":rewrite})
                .to_string(),
            "{}",
            &[],
        )
        .unwrap();
    let (status, response) = request(&fixture.app, "GET", &endpoint, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{response}");
    assert_eq!(
        response["sceneCategoryCatalog"]["templateId"],
        "summary-local"
    );
    assert_eq!(
        response["sceneCategoryCatalog"]["categories"],
        json!([
        {"id":"scene","name":"旅行对话"},{"id":"unseen","name":"尚未出现的类别"}])
    );
    assert_eq!(response["scenes"][0]["scene"]["categoryId"], "scene");
    let legacy = json!({"name":"旧总结模板","summaryTemplate":"总结","breakthroughTemplate":"",
        "identifyTemplate":json!({"categories":[{"id":"scene","name":"旧版类别","conditions":"条件"}]}).to_string(),
        "rewriteTemplate":json!({"commonPrompt":"","categoryPrompts":{}}).to_string()});
    fixture
        .storage
        .save_project_settings(
            project,
            saved.revision,
            "{}",
            "{}",
            &json!({"templateDocument":legacy}).to_string(),
            "{}",
            &[],
        )
        .unwrap();
    let (status, first) = request(&fixture.app, "GET", &endpoint, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let (_, second) = request(&fixture.app, "GET", &endpoint, json!({})).await;
    assert_eq!(
        first["sceneCategoryCatalog"],
        second["sceneCategoryCatalog"]
    );
    assert_eq!(
        first["sceneCategoryCatalog"]["categories"][0]["name"],
        "旧版类别"
    );
}

mod character_batches;
