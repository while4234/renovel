use super::*;
use crate::{PlatformSecretStore, SecretValue};
use axum::{
    Json, Router,
    body::Body,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

fn png() -> Vec<u8> {
    let mut output = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(24, 16)
        .write_to(&mut output, ImageFormat::Png)
        .unwrap();
    output.into_inner()
}

async fn serve(router: Router) -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    (
        base,
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() }),
    )
}

async fn client(base: &str) -> ImageClient<PlatformSecretStore> {
    let secrets = Arc::new(PlatformSecretStore::default());
    secrets
        .put("image-recovery-test", SecretValue::new("test-only"))
        .await
        .unwrap();
    ImageClient::new(
        ProviderConfig {
            id: uuid::Uuid::nil(),
            display_name: "test".into(),
            protocol: Protocol::OpenAiImages,
            base_url: base.into(),
            credential_ref: "image-recovery-test".into(),
            completion_route: None,
            models_route: None,
            allow_insecure_http: true,
            timeout_seconds: 8,
            revision: 1,
        },
        secrets,
    )
    .unwrap()
}

fn request() -> ImageEditRequest {
    ImageEditRequest {
        model: "seedream-5.0-pro".into(),
        prompt: "safe test drawing".into(),
        size: Some("1024x1024".into()),
        resolution: None,
        references: vec![],
    }
}

fn capabilities(instance: &str) -> Value {
    json!({"protocol_version":1,"gateway_version":"1.0.1","instance_id":instance,"idempotency":true,
        "idempotency_retention_seconds":2592000,"result_retention_seconds":604800,
        "models":[{"model":"seedream-5.0-pro","operations":["generate"]}]})
}

fn remote_job(key: &str, state: &str) -> Value {
    json!({"job_id":"original_job","idempotency_key":key,"instance_id":"gateway-one","state":state,"stage":"poll",
        "generation_state":"submitted","next_poll_seconds":1,"error":null,
        "result":{"sha256":format!("{:x}",Sha256::digest(png())),"size":png().len()}})
}

#[tokio::test]
async fn lost_create_and_download_response_resume_one_original_generation_after_restart() {
    let posts = Arc::new(AtomicUsize::new(0));
    let downloads = Arc::new(AtomicUsize::new(0));
    let saved = Arc::new(Mutex::new(Value::Null));
    let post_count = posts.clone();
    let remote = saved.clone();
    let read = saved.clone();
    let download_count = downloads.clone();
    let router = Router::new()
        .route(
            "/v1/image-jobs/capabilities",
            get(|| async { Json(capabilities("gateway-one")) }),
        )
        .route(
            "/v1/image-jobs",
            post(
                move |headers: axum::http::HeaderMap, Json(body): Json<Value>| {
                    let count = post_count.clone();
                    let remote = remote.clone();
                    async move {
                        assert_eq!(body["operation"], "generate");
                        count.fetch_add(1, Ordering::SeqCst);
                        *remote.lock().unwrap() =
                            remote_job(headers["idempotency-key"].to_str().unwrap(), "completed");
                        (
                            StatusCode::BAD_GATEWAY,
                            "<html>lost 202; private content</html>",
                        )
                    }
                },
            ),
        )
        .route(
            "/v1/image-jobs/by-key/{key}",
            get(move || {
                let read = read.clone();
                async move { Json(read.lock().unwrap().clone()) }
            }),
        )
        .route(
            "/v1/image-jobs/original_job",
            get(|| async { Json(remote_job("stable-operation-key", "completed")) }),
        )
        .route(
            "/v1/image-jobs/original_job/result",
            get(move || {
                let count = download_count.clone();
                async move {
                    count.fetch_add(1, Ordering::SeqCst);
                    png()
                }
            }),
        );
    let (base, server) = serve(router).await;
    let token = CancellationToken::new();
    let journal = Mutex::new(ImageCheckpoint {
        idempotency_key: "stable-operation-key".into(),
        ..Default::default()
    });
    let mut checkpoint = journal.lock().unwrap().clone();
    let result = client(&base)
        .await
        .execute_recoverable(
            request(),
            &mut checkpoint,
            |cp| {
                *journal.lock().unwrap() = cp.clone();
                if cp.state == "completed" {
                    token.cancel();
                } // process exits before result transfer
                Ok(())
            },
            &token,
        )
        .await;
    assert!(result.is_err());
    let bytes = serde_json::to_vec(&*journal.lock().unwrap()).unwrap();
    let mut reopened: ImageCheckpoint = serde_json::from_slice(&bytes).unwrap();
    let result = client(&base)
        .await
        .execute_recoverable(
            request(),
            &mut reopened,
            |_| Ok(()),
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(result.images[0].bytes, png());
    assert_eq!(posts.load(Ordering::SeqCst), 1);
    assert!(downloads.load(Ordering::SeqCst) <= 2);
    assert_eq!(reopened.job_id.as_deref(), Some("original_job"));
    server.abort();
}

#[tokio::test]
async fn changed_instance_or_expired_promise_never_creates_or_falls_back() {
    for changed_instance in [false, true] {
        let posts = Arc::new(AtomicUsize::new(0));
        let count = posts.clone();
        let (base, server) = serve(
            Router::new()
                .route(
                    "/v1/image-jobs/capabilities",
                    get(move || async move {
                        Json(capabilities(if changed_instance {
                            "different-gateway"
                        } else {
                            "gateway-one"
                        }))
                    }),
                )
                .route(
                    "/v1/image-jobs/by-key/{key}",
                    get(|| async {
                        (
                            StatusCode::NOT_FOUND,
                            Json(json!({"error":{"code":"image_job_not_found"}})),
                        )
                    }),
                )
                .fallback(move |request: axum::http::Request<Body>| {
                    let count = count.clone();
                    async move {
                        if request.method() == axum::http::Method::POST {
                            count.fetch_add(1, Ordering::SeqCst);
                        }
                        StatusCode::NOT_FOUND
                    }
                }),
        )
        .await;
        let mut cp = ImageCheckpoint {
            protocol: "jobs".into(),
            instance_id: "gateway-one".into(),
            idempotency_key: "stable-operation-key".into(),
            first_sent_at: Some(1),
            idempotency_retention_seconds: 30,
            create_attempts: 1,
            ..Default::default()
        };
        assert!(
            client(&base)
                .await
                .execute_recoverable(request(), &mut cp, |_| Ok(()), &CancellationToken::new())
                .await
                .is_err()
        );
        assert_eq!(posts.load(Ordering::SeqCst), 0);
        server.abort();
    }
}

#[tokio::test]
async fn capability_failure_does_not_dispatch_legacy_generation() {
    let posts = Arc::new(AtomicUsize::new(0));
    let count = posts.clone();
    let (base, server) = serve(
        Router::new()
            .route(
                "/v1/image-jobs/capabilities",
                get(|| async { (StatusCode::BAD_GATEWAY, "proxy down") }),
            )
            .fallback(move |request: axum::http::Request<Body>| {
                let count = count.clone();
                async move {
                    if request.method() == axum::http::Method::POST {
                        count.fetch_add(1, Ordering::SeqCst);
                    }
                    StatusCode::NOT_FOUND
                }
            }),
    )
    .await;
    let mut cp = ImageCheckpoint {
        idempotency_key: "stable-operation-key".into(),
        ..Default::default()
    };
    assert!(
        client(&base)
            .await
            .execute_recoverable(request(), &mut cp, |_| Ok(()), &CancellationToken::new())
            .await
            .is_err()
    );
    assert_eq!(posts.load(Ordering::SeqCst), 0);
    server.abort();
}

#[tokio::test]
async fn sync_status_errors_preserve_reason_status_and_submission_knowledge() {
    let cases = [
        (502, json!({"error":{"code":"a2e_upload_failed","stage":"reference_upload","generation_state":"not_started"}}).to_string(), "reference_upload", "not_started"),
        (502, json!({"error":{"code":"a2e_generation_failed","stage":"poll","generation_state":"submitted"}}).to_string(), "generation_failed", "submitted"),
        (502, "<html>bad gateway private prompt</html>".into(), "upstream", "unknown"),
        (403, "<html>quota private token</html>".into(), "permission", "unknown"),
        (404, json!({"error":{"code":"model_not_found"}}).to_string(), "model", "unknown"),
        (404, "missing route".into(), "route", "unknown"),
        (400, json!({"error":{"message":"Image generation rejected"}}).to_string(), "rejected", "unknown"),
        (429, json!({"error":{"code":"insufficient_balance"}}).to_string(), "balance", "unknown"),
        (502, "<html>ERR_NGROK_725 private URL</html>".into(), "route", "unknown"),
        (500, "x".repeat(40000), "upstream", "unknown"),
    ];
    for (status, body, category, generation) in cases {
        let (base, server) = serve(Router::new().route(
            "/v1/images/generations",
            post(move || {
                let body = body.clone();
                async move {
                    (
                        StatusCode::from_u16(status).unwrap(),
                        [("x-request-id", "safe-request-id")],
                        body,
                    )
                }
            }),
        ))
        .await;
        let error = client(&base)
            .await
            .generate(
                ImageGenerationRequest {
                    model: "seedream-5.0-pro".into(),
                    prompt: "private prompt".into(),
                    size: Some("1024x1024".into()),
                    resolution: None,
                },
                &CancellationToken::new(),
            )
            .await
            .unwrap_err();
        let detail = error.detail();
        assert_eq!(detail.category, category);
        assert_eq!(detail.generation_state, generation);
        assert_eq!(detail.http_status, Some(status));
        assert_eq!(detail.request_id.as_deref(), Some("safe-request-id"));
        assert!(detail.received_bytes <= 16384);
        assert!(!serde_json::to_string(&detail).unwrap().contains("private"));
        server.abort();
    }
}

#[tokio::test]
async fn legacy_result_download_recovery_never_repeats_sync_generation() {
    let posts = Arc::new(AtomicUsize::new(0));
    let count = posts.clone();
    let fail = Arc::new(AtomicBool::new(true));
    let fail_result = fail.clone();
    let route_base = Arc::new(Mutex::new(String::new()));
    let base_for_result = route_base.clone();
    let (base, server) = serve(
        Router::new()
            .route(
                "/v1/image-jobs/capabilities",
                get(|| async {
                    let mut value = capabilities("gateway-one");
                    value["models"] = json!([]);
                    Json(value)
                }),
            )
            .route(
                "/v1/images/generations",
                post(move || {
                    let count = count.clone();
                    let base = base_for_result.clone();
                    async move {
                        count.fetch_add(1, Ordering::SeqCst);
                        Json(json!({"data":[{"url":format!("{}/result",base.lock().unwrap())}]}))
                    }
                }),
            )
            .route(
                "/v1/result",
                get(move || {
                    let fail = fail_result.clone();
                    async move {
                        if fail.load(Ordering::SeqCst) {
                            StatusCode::NOT_FOUND.into_response()
                        } else {
                            png().into_response()
                        }
                    }
                }),
            ),
    )
    .await;
    *route_base.lock().unwrap() = base.clone();
    let journal = Mutex::new(ImageCheckpoint {
        idempotency_key: "stable-operation-key".into(),
        ..Default::default()
    });
    let mut cp = journal.lock().unwrap().clone();
    let error = client(&base)
        .await
        .execute_recoverable(
            request(),
            &mut cp,
            |cp| {
                *journal.lock().unwrap() = cp.clone();
                Ok(())
            },
            &CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(error.detail().category, "download");
    fail.store(false, Ordering::SeqCst);
    let mut reopened = journal.lock().unwrap().clone();
    assert_eq!(
        client(&base)
            .await
            .execute_recoverable(
                request(),
                &mut reopened,
                |_| Ok(()),
                &CancellationToken::new()
            )
            .await
            .unwrap()
            .images[0]
            .bytes,
        png()
    );
    assert_eq!(posts.load(Ordering::SeqCst), 1);
    server.abort();
}
