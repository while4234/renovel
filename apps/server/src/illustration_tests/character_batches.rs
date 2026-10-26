use super::*;
use renovel_domain::{IllustrationBatch, ImageAsset, ImageAssetRequest};

fn portrait(
    fixture: &Fixture,
    project: EntityId,
    character: EntityId,
    style: Option<&str>,
) -> ImageAsset {
    fixture.storage.store_image_asset(&ImageAssetRequest {
        project_id:project,purpose:"character".into(),target_id:Some(character.to_string()),mime_type:"image/png".into(),width:1,height:1,requested_size:None,origin_style_group:style.map(str::to_owned),prompt_draft_id:None,provenance:json!({"origin":"fixture"}),
    }, &base64::Engine::decode(&base64::engine::general_purpose::STANDARD,"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNQCGgAAAGEAPEM84MXAAAAAElFTkSuQmCC").unwrap()).unwrap()
}

async fn input(fixture: &Fixture, provider: &FakeProvider, character: EntityId) -> Value {
    let image = create_image(fixture, provider).await;
    let prompt = create_text(fixture, provider, "character-batch-prompt").await;
    json!({"purpose":"character","requestId":EntityId::new_v4(),"characterIds":[character],"styleIds":["photorealistic","japanese_game_cg"],"mode":"text_to_image","skipExistingPortraits":true,"imageModelId":image["id"],"promptModelId":prompt,"requestedSize":"1024x1536","concurrency":1,"promptMaxAttempts":2,"imageMaxAttempts":2})
}

async fn wait_batch(
    fixture: &Fixture,
    id: EntityId,
    predicate: impl Fn(&IllustrationBatch) -> bool,
) -> IllustrationBatch {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let batch = fixture.storage.get_illustration_batch(id).unwrap();
            if predicate(&batch) {
                return batch;
            }
            tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        }
    })
    .await
    .expect("batch reached expected state")
}

#[tokio::test]
async fn character_batch_skips_exact_styles_is_idempotent_and_keeps_primary() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let project = fixture.project();
    let (character, _) = fixture.prepared_scene(project);
    let original = portrait(&fixture, project, character, Some("photorealistic"));
    let body = input(&fixture, &provider, character).await;
    let endpoint = format!("/api/projects/{project}/illustration-batches");
    let (status, response) = request(&fixture.app, "POST", &endpoint, body.clone()).await;
    assert_eq!(status, StatusCode::OK, "{response}");
    let id: EntityId = response["batch"]["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(response["batch"]["total"], 2);
    assert_eq!(response["batch"]["skipped"], 1);
    let repeated = request(&fixture.app, "POST", &endpoint, body.clone()).await;
    assert_eq!(repeated.0, StatusCode::OK, "{}", repeated.1);
    assert_eq!(repeated.1["batch"]["id"], response["batch"]["id"]);
    let mut changed = body.clone();
    changed["skipExistingPortraits"] = json!(false);
    assert_eq!(
        request(&fixture.app, "POST", &endpoint, changed).await.0,
        StatusCode::CONFLICT
    );
    wait_batch(&fixture, id, |batch| {
        batch
            .character_items
            .iter()
            .any(|item| item.image_job_id.is_some())
    })
    .await;
    provider.image_release.notify_one();
    let completed = wait_batch(&fixture, id, |batch| batch.status == "completed").await;
    assert_eq!(
        (completed.succeeded, completed.skipped, completed.failed),
        (1, 1, 0)
    );
    assert_eq!(provider.completions.lock().unwrap().len(), 1);
    assert_eq!(provider.image_requests.lock().unwrap().len(), 1);
    let skipped = completed
        .character_items
        .iter()
        .find(|item| item.status == "skipped")
        .unwrap();
    assert_eq!(skipped.matched_asset_id, Some(original.id));
    assert_eq!((skipped.prompt_attempts, skipped.image_attempts), (0, 0));
    let characters = fixture
        .storage
        .list_illustration_characters(project)
        .unwrap();
    assert_eq!(characters[0].primary_portrait_asset_id, Some(original.id));
    let jobs = fixture.storage.list_image_jobs(project).unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].request.input.purpose, "character");
    assert!(
        fixture
            .storage
            .list_illustration_placements(project)
            .unwrap()
            .is_empty()
    );
    let (_, overview) = request(&fixture.app, "GET", "/api/illustration-jobs", Value::Null).await;
    assert_eq!(overview["batches"][0]["purpose"], "character");
    assert_eq!(overview["batches"][0]["skipped"], 1);
    assert_eq!(overview["jobs"].as_array().unwrap().len(), 0);
    let (_, scenes) = request(
        &fixture.app,
        "GET",
        &format!("{endpoint}/options"),
        Value::Null,
    )
    .await;
    assert!(scenes["batches"].as_array().unwrap().is_empty());
    let (_, options) = request(
        &fixture.app,
        "GET",
        &format!("{endpoint}/options?purpose=character"),
        Value::Null,
    )
    .await;
    assert_eq!(
        options["characterOptions"][0]["portraits"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let (_, again) = request(
        &fixture.app,
        "GET",
        &format!("{endpoint}/{id}"),
        Value::Null,
    )
    .await;
    assert_eq!(again["batch"]["succeeded"], 1);
    assert_eq!(provider.image_requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn character_batch_all_existing_creates_nothing_and_unknown_styles_do_not_skip() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let project = fixture.project();
    let (character, _) = fixture.prepared_scene(project);
    portrait(&fixture, project, character, Some("photorealistic"));
    portrait(&fixture, project, character, Some("japanese_game_cg"));
    let mut body = input(&fixture, &provider, character).await;
    let endpoint = format!("/api/projects/{project}/illustration-batches");
    let (status, result) = request(&fixture.app, "POST", &endpoint, body.clone()).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["allSkipped"], true);
    assert!(result["batch"].is_null());
    assert!(
        fixture
            .storage
            .list_illustration_batches(project)
            .unwrap()
            .is_empty()
    );
    assert_eq!(provider.posts.load(Ordering::SeqCst), 0);
    for asset in fixture.storage.list_image_assets(project).unwrap() {
        fixture
            .storage
            .delete_image_asset(project, asset.id)
            .unwrap();
    }
    portrait(&fixture, project, character, None);
    body["styleIds"] = json!(["photorealistic"]);
    body["requestId"] = json!(EntityId::new_v4());
    let (status, result) = request(&fixture.app, "POST", &endpoint, body).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    let id = result["batch"]["id"].as_str().unwrap().parse().unwrap();
    wait_batch(&fixture, id, |batch| {
        batch.character_items[0].image_job_id.is_some()
    })
    .await;
    provider.image_release.notify_one();
    let completed = wait_batch(&fixture, id, |batch| batch.status == "completed").await;
    assert_eq!(completed.skipped, 0);
    assert_eq!(completed.succeeded, 1);
}

#[tokio::test]
async fn character_batch_checks_new_assets_after_prompt_and_does_not_set_primary() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let project = fixture.project();
    let (character, _) = fixture.prepared_scene(project);
    let mut body = input(&fixture, &provider, character).await;
    body["styleIds"] = json!(["photorealistic"]);
    provider.completion_delay_ms.store(250, Ordering::SeqCst);
    let endpoint = format!("/api/projects/{project}/illustration-batches");
    let (_, result) = request(&fixture.app, "POST", &endpoint, body.clone()).await;
    let id = result["batch"]["id"].as_str().unwrap().parse().unwrap();
    wait_batch(&fixture, id, |batch| {
        batch.character_items[0].prompt_task_id.is_some()
    })
    .await;
    let existing = portrait(&fixture, project, character, Some("photorealistic"));
    let completed = wait_batch(&fixture, id, |batch| batch.status == "completed").await;
    assert_eq!(completed.skipped, 1);
    assert_eq!(completed.character_items[0].image_attempts, 0);
    assert!(provider.image_requests.lock().unwrap().is_empty());
    fixture
        .storage
        .delete_image_asset(project, existing.id)
        .unwrap();
    body["requestId"] = json!(EntityId::new_v4());
    body["skipExistingPortraits"] = json!(false);
    let (_, result) = request(&fixture.app, "POST", &endpoint, body).await;
    let id = result["batch"]["id"].as_str().unwrap().parse().unwrap();
    wait_batch(&fixture, id, |batch| {
        batch.character_items[0].image_job_id.is_some()
    })
    .await;
    provider.image_release.notify_one();
    wait_batch(&fixture, id, |batch| batch.status == "completed").await;
    assert_eq!(
        fixture
            .storage
            .list_illustration_characters(project)
            .unwrap()[0]
            .primary_portrait_asset_id,
        None
    );
}

#[tokio::test]
async fn character_batch_validates_reference_ownership_and_releases_cancelled_reservations() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let project = fixture.project();
    let (character, _) = fixture.prepared_scene(project);
    let mut body = input(&fixture, &provider, character).await;
    let endpoint = format!("/api/projects/{project}/illustration-batches");
    body["mode"] = json!("image_to_image");
    body["styleIds"] = json!([]);
    body["skipExistingPortraits"] = json!(false);
    assert!(
        request(&fixture.app, "POST", &endpoint, body.clone())
            .await
            .0
            .is_client_error()
    );
    let other_project = fixture.project();
    let (other, _) = fixture.prepared_scene(other_project);
    let wrong = portrait(&fixture, other_project, other, None);
    body["referenceAssetByCharacter"] = json!({character.to_string():wrong.id});
    assert!(
        request(&fixture.app, "POST", &endpoint, body.clone())
            .await
            .0
            .is_client_error()
    );
    body["mode"] = json!("text_to_image");
    body["styleIds"] = json!(["photorealistic", "japanese_game_cg"]);
    body["referenceAssetByCharacter"] = json!({});
    provider.completion_delay_ms.store(200, Ordering::SeqCst);
    let (status, result) = request(&fixture.app, "POST", &endpoint, body.clone()).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    let id: EntityId = result["batch"]["id"].as_str().unwrap().parse().unwrap();
    body["requestId"] = json!(EntityId::new_v4());
    assert!(
        request(&fixture.app, "POST", &endpoint, body.clone())
            .await
            .0
            .is_client_error()
    );
    request(
        &fixture.app,
        "POST",
        &format!("{endpoint}/{id}/cancel"),
        json!({}),
    )
    .await;
    let cancelled = wait_batch(&fixture, id, |batch| batch.status == "cancelled").await;
    assert_eq!(cancelled.cancelled, 2);
    assert!(
        fixture
            .storage
            .active_character_batch_items(project)
            .unwrap()
            .is_empty()
    );
    assert!(provider.image_requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn character_batch_image_edit_inherits_reference_style_and_keeps_primary() {
    let fixture = Fixture::new();
    let provider = FakeProvider::start().await;
    let project = fixture.project();
    let (character, _) = fixture.prepared_scene(project);
    let primary = portrait(&fixture, project, character, Some("photorealistic"));
    let reference = portrait(&fixture, project, character, Some("korean_manhwa"));
    let mut body = input(&fixture, &provider, character).await;
    body["mode"] = json!("image_to_image");
    body["styleIds"] = json!([]);
    body["skipExistingPortraits"] = json!(false);
    body["referenceAssetByCharacter"] = json!({character.to_string(): reference.id});
    let (status, response) = request(
        &fixture.app,
        "POST",
        &format!("/api/projects/{project}/illustration-batches"),
        body,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{response}");
    let id = response["batch"]["id"].as_str().unwrap().parse().unwrap();
    wait_batch(&fixture, id, |batch| {
        batch.character_items[0].image_job_id.is_some()
    })
    .await;
    provider.image_release.notify_one();
    let finished = wait_batch(&fixture, id, |batch| batch.status == "completed").await;
    let item = &finished.character_items[0];
    assert_eq!(item.reference_style_id.as_deref(), Some("korean_manhwa"));
    let asset = fixture
        .storage
        .get_image_asset(project, item.asset_id.unwrap())
        .unwrap();
    assert_eq!(asset.origin_style_group.as_deref(), Some("korean_manhwa"));
    assert_eq!(
        asset.target_id.as_deref(),
        Some(character.to_string().as_str())
    );
    assert_eq!(
        fixture
            .storage
            .list_illustration_characters(project)
            .unwrap()[0]
            .primary_portrait_asset_id,
        Some(primary.id)
    );
    let requests = provider.image_requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["mode"], "edit");
    assert!(
        requests[0]["multipart"]
            .as_str()
            .unwrap()
            .contains("filename=")
    );
}

#[tokio::test]
async fn character_batch_recovers_success_before_skip_and_unknown_only_after_review() {
    let directory = TempDir::new().unwrap();
    let storage = Arc::new(
        Storage::open(
            directory.path().join("book.db"),
            directory.path().join("blobs"),
        )
        .unwrap(),
    );
    let app = router_with_storage_and_secrets(
        RuntimeService::new(HostKind::Web),
        Arc::clone(&storage),
        Arc::new(PlatformSecretStore::default()),
    );
    let fixture = Fixture {
        _directory: directory,
        storage,
        app,
    };
    let provider = FakeProvider::start().await;
    let project = fixture.project();
    let (character, _) = fixture.prepared_scene(project);
    let mut body = input(&fixture, &provider, character).await;
    body["styleIds"] = json!(["photorealistic"]);
    body["skipExistingPortraits"] = json!(false);
    let endpoint = format!("/api/projects/{project}/illustration-batches");
    let (status, response) = request(&fixture.app, "POST", &endpoint, body).await;
    assert_eq!(status, StatusCode::OK, "{response}");
    let id = response["batch"]["id"].as_str().unwrap().parse().unwrap();
    wait_batch(&fixture, id, |batch| {
        batch.character_items[0].image_job_id.is_some()
    })
    .await;
    provider.image_release.notify_one();
    let completed = wait_batch(&fixture, id, |batch| batch.status == "completed").await;
    // Even the very first batch portrait must not become the primary portrait.
    assert_eq!(
        fixture
            .storage
            .list_illustration_characters(project)
            .unwrap()[0]
            .primary_portrait_asset_id,
        None
    );
    let reopened = Storage::open(
        fixture._directory.path().join("book.db"),
        fixture._directory.path().join("blobs"),
    )
    .unwrap();
    assert_eq!(
        reopened.list_illustration_characters(project).unwrap()[0].primary_portrait_asset_id,
        None
    );
    assert_eq!(reopened.get_illustration_batch(id).unwrap().succeeded, 1);
    drop(reopened);
    let original_job = fixture
        .storage
        .get_image_job(completed.character_items[0].image_job_id.unwrap())
        .unwrap();
    for unknown in [false, true] {
        let mut recovered = completed.clone();
        recovered.id = EntityId::new_v4();
        recovered.request_id = Some(EntityId::new_v4().to_string());
        recovered.status = "running".into();
        recovered.succeeded = 0;
        recovered.failed = 0;
        let mut job = original_job.clone();
        if unknown {
            job.id = EntityId::new_v4();
            job.request_id = EntityId::new_v4().to_string();
            job.request.request_id = job.request_id.clone();
            job.request_hash = job.request_id.clone();
            job.status = "unknown".into();
            job.asset_id = None;
            fixture.storage.create_image_job(&job).unwrap();
        }
        let item = &mut recovered.character_items[0];
        item.id = EntityId::new_v4();
        item.batch_id = recovered.id;
        item.status = "generating".into();
        item.asset_id = None;
        item.image_job_id = Some(job.id);
        let mut saved = fixture
            .storage
            .create_character_illustration_batch(&recovered)
            .unwrap()
            .unwrap();
        // Model the persisted stage after a restart, with skip enabled after the job had already been sent.
        saved.config.skip_existing_portraits = true;
        fixture.storage.update_illustration_batch(&saved).unwrap();
        request(
            &fixture.app,
            "GET",
            &format!("{endpoint}/{}", saved.id),
            Value::Null,
        )
        .await;
        let finished = wait_batch(&fixture, saved.id, |batch| {
            batch.status.starts_with("completed")
        })
        .await;
        assert_eq!(finished.skipped, 0);
        assert_eq!(
            finished.character_items[0].status,
            if unknown { "unknown" } else { "succeeded" }
        );
        if unknown {
            assert_eq!(
                fixture
                    .storage
                    .active_character_batch_items(project)
                    .unwrap()
                    .len(),
                1
            );
            fixture
                .storage
                .abandon_image_job_and_delete_history(job.id)
                .unwrap();
            assert!(
                fixture
                    .storage
                    .active_character_batch_items(project)
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(
                fixture
                    .storage
                    .get_illustration_batch(saved.id)
                    .unwrap()
                    .cancelled,
                1
            );
            assert_eq!(
                fixture
                    .storage
                    .update_illustration_batch_character(&recovered.character_items[0])
                    .unwrap()
                    .status,
                "cancelled"
            );
        }
        assert_eq!(provider.image_requests.lock().unwrap().len(), 1);
    }
    assert_eq!(fixture.storage.list_image_assets(project).unwrap().len(), 1);
}
