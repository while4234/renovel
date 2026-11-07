use super::*;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

#[test]
fn start_defaults_to_fifty_thousand_and_accepts_custom_budgets() {
    let request: Start = serde_json::from_value(json!({"requestId":"new"})).unwrap();
    assert_eq!(request.input_token_limit, 50_000);
    assert_eq!(request.minimum_appearance_percent, 5.0);
    assert!(request.model_id.is_none());
    for limit in [10_000, 50_000, 100_000] {
        let request: Start =
            serde_json::from_value(json!({"requestId":"new", "inputTokenLimit":limit})).unwrap();
        assert_eq!(request.input_token_limit, limit);
        validate_input_token_limit(request.input_token_limit).unwrap();
    }
    for limit in [json!(null), json!("50000"), json!(-1), json!(1.5)] {
        assert!(
            serde_json::from_value::<Start>(
                json!({"requestId":"invalid", "inputTokenLimit":limit})
            )
            .is_err()
        );
    }
    for limit in [0u64, 9_007_199_254_740_992] {
        let result = serde_json::from_value::<Start>(
            json!({"requestId":"invalid", "inputTokenLimit":limit}),
        );
        assert!(
            result.is_err()
                || validate_input_token_limit(result.unwrap().input_token_limit).is_err()
        );
    }
}

#[test]
fn model_override_uses_saved_text_model_without_changing_global_defaults() {
    let directory = tempfile::TempDir::new().unwrap();
    let store = Storage::open(
        directory.path().join("models.db"),
        directory.path().join("blobs"),
    )
    .unwrap();
    let summary = store
        .create_model("openai-compatible", "gpt-5", "Summary", "{}")
        .unwrap();
    let other = store
        .create_model("openai-compatible", "claude", "Other", "{}")
        .unwrap();
    let image = store
        .create_model("custom_image", "image", "Image", "{}")
        .unwrap();
    let global = store.get_global_config().unwrap();
    let config = json!({"defaults":{"summaryModelId":summary.id}}).to_string();
    store
        .save_global_config(global.revision, &config, "{}")
        .unwrap();
    assert_eq!(selected_model(&store, None).unwrap().model.id, summary.id);
    assert_eq!(
        selected_model(&store, Some(other.id)).unwrap().model.id,
        other.id
    );
    assert!(
        selected_model(&store, Some(image.id))
            .unwrap_err()
            .contains("文本")
    );
    assert!(selected_model(&store, Some(EntityId::new_v4())).is_err());
    assert_eq!(store.get_global_config().unwrap().provider_json, config);
    let request: Start =
        serde_json::from_value(json!({"requestId":"explicit", "modelId":other.id})).unwrap();
    assert_eq!(request.model_id, Some(other.id));
    assert!(
        serde_json::from_value::<Start>(json!({"requestId":"invalid", "modelId":"missing"}))
            .is_err()
    );
}

#[tokio::test]
async fn configured_limit_bounds_sends_retries_and_reported_usage() {
    let requests = Arc::new(Mutex::new(Vec::<Value>::new()));
    let malformed = Arc::new(AtomicBool::new(false));
    let usage = Arc::new(AtomicU64::new(12_345));
    let captured = Arc::clone(&requests);
    let invalid_reply = Arc::clone(&malformed);
    let reported = Arc::clone(&usage);
    let provider = Router::new().route("/v1/chat/completions", post(move |Json(body): Json<Value>| {
        let captured = Arc::clone(&captured);
        let invalid_reply = Arc::clone(&invalid_reply);
        let reported = Arc::clone(&reported);
        async move {
            captured.lock().unwrap().push(body);
            let content = if invalid_reply.swap(false, Ordering::SeqCst) { "{" } else { "{\"same\":[]}" };
            Json(json!({"choices":[{"message":{"content":content}}],"usage":{"prompt_tokens":reported.load(Ordering::SeqCst),"completion_tokens":10}}))
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, provider).await.unwrap() });
    let secrets = Arc::new(PlatformSecretStore::default());
    let credential_ref = format!("provider/merge-budget-test-{}", EntityId::new_v4());
    secrets
        .put(&credential_ref, SecretValue::new("not-real"))
        .await
        .unwrap();
    let client = ProviderClient::new(
        ProviderConfig {
            id: EntityId::new_v4(),
            display_name: "merge budget test".into(),
            protocol: Protocol::OpenAiChatCompletions,
            base_url: format!("http://{address}"),
            credential_ref: credential_ref.clone(),
            completion_route: None,
            models_route: None,
            allow_insecure_http: true,
            timeout_seconds: 10,
            prompt_cache_capability: renovel_providers::PromptCacheCapability::Disabled,
            prompt_cache_layout: renovel_providers::PromptCacheLayout::Legacy,
            prompt_cache_scope_id: None,
            revision: 1,
        },
        Arc::clone(&secrets),
    )
    .unwrap();
    let record = renovel_storage::ModelRecord {
        model: Model {
            id: EntityId::new_v4(),
            provider: "openai-compatible".into(),
            model_id: "gpt-5".into(),
            display_name: "budget test".into(),
            config_json: "{}".into(),
            revision: 1,
        },
        credential_ref: Some(credential_ref.clone()),
        is_default: false,
        config_hash: "test".into(),
    };
    let mut run: CharacterMergeAnalysis = serde_json::from_value(json!({
        "id":EntityId::new_v4(),"projectId":EntityId::new_v4(),"requestId":"test","revision":1,
        "modelId":record.model.id,"modelRevision":1,"modelName":"gpt-5","tokenizer":"o200k_base",
        "inputTokenLimit":50000,"sourceSignature":"test","status":"running","stage":"discover","errorMessage":null,
        "cards":[],"batches":[{"stage":"discover","characterIndices":[],"pairs":[],"status":"queued","inputTokens":0,"reportedInputTokens":null,"attempts":0,"edges":[]}],
        "proposals":[],"selectedSourceIds":[],"appliedSourceIds":[],"createdAt":1
    })).unwrap();
    let token = CancellationToken::new();
    assert_eq!(view(&run)["inputTokenLimit"], 50_000);
    let (_, batch, error) = analyze_batch(&run, Some(0), &client, &record, &token)
        .await
        .unwrap();
    assert!(error.is_none());
    assert_eq!(batch.status, "completed");
    assert_eq!(batch.reported_input_tokens, Some(12_345));
    assert_eq!(requests.lock().unwrap()[0]["max_tokens"], 8192);

    usage.store(50_001, Ordering::SeqCst);
    let (_, batch, error) = analyze_batch(&run, Some(0), &client, &record, &token)
        .await
        .unwrap();
    assert!(error.unwrap().0.contains("50000 token"));
    assert_ne!(batch.status, "completed");
    assert!(batch.edges.is_empty());
    run.input_token_limit = 100_000;
    assert_eq!(view(&run)["inputTokenLimit"], 100_000);
    assert!(
        analyze_batch(&run, Some(0), &client, &record, &token)
            .await
            .unwrap()
            .2
            .is_none()
    );

    let sent = requests.lock().unwrap().len();
    run.input_token_limit = 1;
    let (_, _, error) = analyze_batch(&run, Some(0), &client, &record, &token)
        .await
        .unwrap();
    assert!(error.unwrap().0.contains("1 token"));
    assert_eq!(requests.lock().unwrap().len(), sent);

    usage.store(1, Ordering::SeqCst);
    malformed.store(true, Ordering::SeqCst);
    run.input_token_limit = count_request(&request_for_batch(
        &run.cards,
        &run.batches[0],
        &run.model_name,
    ));
    let (_, batch, error) = analyze_batch(&run, Some(0), &client, &record, &token)
        .await
        .unwrap();
    assert!(error.unwrap().0.contains("已停止发送"));
    assert_eq!(batch.attempts, 1);
    assert_eq!(requests.lock().unwrap().len(), sent + 1);

    malformed.store(true, Ordering::SeqCst);
    run.input_token_limit = 50_000;
    let (_, batch, error) = analyze_batch(&run, Some(0), &client, &record, &token)
        .await
        .unwrap();
    assert!(error.is_none());
    assert_eq!(batch.attempts, 2);
    assert!(batch.input_tokens <= run.input_token_limit);
    let captured = requests.lock().unwrap();
    assert!(
        captured.last().unwrap()["messages"]
            .to_string()
            .contains("上次响应格式错误")
    );
    drop(captured);
    server.abort();
    secrets.delete(&credential_ref).await.unwrap();
}
