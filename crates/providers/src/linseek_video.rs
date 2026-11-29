//! LinSeek project-key transport for MiniMax H3 monthly video jobs.
use reqwest::{Client, Response, StatusCode, header, multipart};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};
use tokio::io::AsyncWriteExt;

use super::SecretValue;

pub const PROVIDER: &str = "linseek_video";
pub const MODEL: &str = "minimax-h3";
pub const BASE_URL: &str = "https://www.linseekai.com/v1";
pub const MAX_FRAME_BYTES: usize = 20 * 1024 * 1024;
pub const FRAME_MAX_EDGE: u32 = 2048;
const MAX_VIDEO_BYTES: u64 = 150 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct VideoInput {
    pub mode: VideoMode,
    pub prompt: String,
    pub resolution: &'static str,
    pub duration: u8,
    pub aspect_ratio: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_frame: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum VideoMode {
    #[serde(rename = "t2v")]
    Text,
    #[serde(rename = "i2v")]
    FirstFrame,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("LinSeek 连接中断或超时")]
    Transport,
    #[error("LinSeek 响应缺少有效的 {0}")]
    Response(&'static str),
    #[error("LinSeek {status} {code}")]
    Http {
        status: StatusCode,
        code: String,
        retry_after: Option<u64>,
    },
    #[error("本次请求的 LinSeek 报价未确认为零费用包月")]
    NotMonthly,
    #[error("LinSeek 成片不是有效的 MP4 或超过保存限制")]
    InvalidVideo,
    #[error("无法写入视频文件：{0}")]
    File(#[from] std::io::Error),
}

impl Error {
    pub fn slot_delay(&self) -> Option<Option<u64>> {
        match self {
            Self::Http {
                status: StatusCode::TOO_MANY_REQUESTS,
                code,
                retry_after,
            } if code == "H3_MONTHLY_SLOT_BUSY" => Some(*retry_after),
            _ => None,
        }
    }

    pub fn indeterminate_submission(&self) -> bool {
        matches!(self, Self::Transport | Self::Response(_))
            || matches!(self, Self::Http { status, .. } if status.is_server_error())
    }

    pub fn retryable_read(&self) -> bool {
        self.indeterminate_submission()
            || matches!(
                self,
                Self::Http {
                    status: StatusCode::TOO_MANY_REQUESTS,
                    ..
                }
            )
    }
}

#[derive(Debug)]
pub struct RemoteTask {
    pub status: String,
    pub error_code: Option<String>,
}

pub struct LinSeekVideo {
    http: Client,
    key: SecretValue,
    base: String,
}

impl LinSeekVideo {
    pub fn new(key: SecretValue) -> Result<Self, Error> {
        Self::with_base(key, BASE_URL.to_owned())
    }

    fn with_base(key: SecretValue, base: String) -> Result<Self, Error> {
        let http = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(90))
            .build()
            .map_err(|_| Error::Transport)?;
        Ok(Self { http, key, base })
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(self.key.as_str())
    }

    pub async fn project_id(&self) -> Result<String, Error> {
        let data =
            response_json(self.request(reqwest::Method::GET, "/whoami").send().await).await?;
        data["project_id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
            .ok_or(Error::Response("project_id"))
    }

    pub async fn check_monthly(&self) -> Result<(), Error> {
        self.project_id().await?;
        self.quote(&VideoInput {
            mode: VideoMode::Text,
            prompt: "湖面的晨雾缓慢散开，镜头平稳向前。".into(),
            resolution: "480p",
            duration: 5,
            aspect_ratio: "16:9".into(),
            first_frame: None,
        })
        .await
    }

    pub async fn upload_frame(&self, jpeg: Vec<u8>) -> Result<String, Error> {
        if !jpeg.starts_with(b"\xff\xd8\xff") || jpeg.len() > MAX_FRAME_BYTES {
            return Err(Error::Response("首帧媒体类型"));
        }
        let file = multipart::Part::bytes(jpeg)
            .file_name("first-frame.jpg")
            .mime_str("image/jpeg")
            .map_err(|_| Error::Response("首帧媒体类型"))?;
        let data = response_json(
            self.request(reqwest::Method::POST, "/assets?kind=image&profile=h3")
                .multipart(multipart::Form::new().part("file", file))
                .send()
                .await,
        )
        .await?;
        verified_id(&data["asset"]["id"], "asset_", "asset.id")
    }

    pub async fn quote(&self, input: &VideoInput) -> Result<(), Error> {
        let data = response_json(
            self.request(reqwest::Method::POST, "/billing/quote")
                .json(&json!({"model_id": MODEL, "billing_mode": "monthly", "input": input}))
                .send()
                .await,
        )
        .await?;
        if data["mode"] == "monthly" && data["quote"]["upper_bound_mu"].as_i64() == Some(0) {
            Ok(())
        } else {
            Err(Error::NotMonthly)
        }
    }

    pub async fn submit(&self, key: &str, input: &VideoInput) -> Result<String, Error> {
        let response = self
            .request(reqwest::Method::POST, "/queue/minimax-h3")
            .header("Idempotency-Key", key)
            .json(&json!({"billing_mode": "monthly", "input": input}))
            .send()
            .await
            .map_err(|_| Error::Transport)?;
        let data = response_json(Ok(response)).await?;
        verified_id(&data["request_id"], "req_", "request_id")
    }

    pub async fn status(&self, id: &str) -> Result<RemoteTask, Error> {
        let id = verified_id(&json!(id), "req_", "request_id")?;
        let data = response_json(
            self.request(reqwest::Method::GET, &format!("/requests/{id}"))
                .send()
                .await,
        )
        .await?;
        let request = &data["request"];
        let status = safe_code(&request["status"]).ok_or(Error::Response("request.status"))?;
        Ok(RemoteTask {
            status,
            error_code: safe_code(&request["error_code"]),
        })
    }

    pub async fn download(&self, id: &str, path: &Path) -> Result<(), Error> {
        let id = verified_id(&json!(id), "req_", "request_id")?;
        let response = self
            .request(reqwest::Method::GET, &format!("/requests/{id}/video"))
            .send()
            .await
            .map_err(|_| Error::Transport)?;
        let mut response = successful(response).await?;
        if response
            .content_length()
            .is_some_and(|len| len > MAX_VIDEO_BYTES)
        {
            return Err(Error::InvalidVideo);
        }
        let mut file = tokio::fs::File::create(path).await?;
        let mut len = 0_u64;
        let mut header = Vec::with_capacity(12);
        while let Some(chunk) = response.chunk().await.map_err(|_| Error::Transport)? {
            len += chunk.len() as u64;
            if len > MAX_VIDEO_BYTES {
                return Err(Error::InvalidVideo);
            }
            let remaining = 12 - header.len();
            header.extend_from_slice(&chunk[..remaining.min(chunk.len())]);
            file.write_all(&chunk).await?;
        }
        if header.get(4..8) != Some(b"ftyp") {
            return Err(Error::InvalidVideo);
        }
        file.sync_all().await?;
        Ok(())
    }
}

fn verified_id(value: &Value, prefix: &str, label: &'static str) -> Result<String, Error> {
    safe_code(value)
        .filter(|id| id.starts_with(prefix))
        .ok_or(Error::Response(label))
}

fn safe_code(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| {
            !text.is_empty()
                && text.len() <= 128
                && text
                    .bytes()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'_' | b'-'))
        })
        .map(str::to_owned)
}

async fn response_json(response: reqwest::Result<Response>) -> Result<Value, Error> {
    successful(response.map_err(|_| Error::Transport)?)
        .await?
        .json()
        .await
        .map_err(|_| Error::Response("JSON"))
}

async fn successful(response: Response) -> Result<Response, Error> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let retry_after = response
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok());
    let body = response.json::<Value>().await.unwrap_or_default();
    let code = safe_code(&body["error"]["code"]).unwrap_or_else(|| match status {
        StatusCode::UNAUTHORIZED => "项目密钥无效".into(),
        StatusCode::FORBIDDEN => "项目或模型授权不足".into(),
        _ => "供应商请求失败".into(),
    });
    Err(Error::Http {
        status,
        code,
        retry_after,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Json, Router,
        body::Bytes,
        extract::Request,
        http::HeaderMap,
        routing::{get, post},
    };

    #[tokio::test]
    async fn monthly_h3_transport_probes_uploads_quotes_and_downloads() {
        let router = Router::new()
            .route(
                "/whoami",
                get(|| async { Json(json!({"project_id":"project-fixture"})) }),
            )
            .route(
                "/assets",
                post(|request: Request| async move {
                    assert_eq!(request.uri().query(), Some("kind=image&profile=h3"));
                    assert_eq!(request.headers()[header::AUTHORIZATION], "Bearer fixture");
                    assert!(
                        request.headers()[header::CONTENT_TYPE]
                            .to_str()
                            .unwrap()
                            .starts_with("multipart/form-data;")
                    );
                    let bytes = axum::body::to_bytes(request.into_body(), 10000)
                        .await
                        .unwrap();
                    let headers = String::from_utf8_lossy(&bytes);
                    assert!(headers.contains("name=\"file\"; filename=\"first-frame.jpg\""));
                    assert!(
                        headers
                            .to_ascii_lowercase()
                            .contains("content-type: image/jpeg")
                    );
                    assert!(bytes.windows(3).any(|window| window == b"\xff\xd8\xff"));
                    (
                        StatusCode::CREATED,
                        Json(json!({"asset":{"id":"asset_fixture"}})),
                    )
                }),
            )
            .route(
                "/billing/quote",
                post(|Json(body): Json<Value>| async move {
                    assert_eq!(body["model_id"], MODEL);
                    assert_eq!(body["billing_mode"], "monthly");
                    if body["input"]["prompt"] == "invalid quote" {
                        return Json(json!({"mode":"paid","quote":{"upper_bound_mu":42}}));
                    }
                    Json(json!({"mode":"monthly","quote":{"upper_bound_mu":0}}))
                }),
            )
            .route(
                "/queue/minimax-h3",
                post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                    assert_eq!(headers["idempotency-key"], "idempotent-fixture");
                    assert_eq!(body["billing_mode"], "monthly");
                    assert_eq!(body["input"]["duration"], 12);
                    assert_eq!(body["input"]["first_frame"], "asset_fixture");
                    assert!(
                        body.get("max_cost_mu").is_none() && body.get("cost_currency").is_none()
                    );
                    (
                        StatusCode::ACCEPTED,
                        Json(json!({"request_id":"req_fixture"})),
                    )
                }),
            )
            .route(
                "/requests/req_fixture",
                get(|| async { Json(json!({"request":{"status":"SUCCEEDED"}})) }),
            )
            .route(
                "/requests/req_fixture/video",
                get(|| async { Bytes::from_static(b"\0\0\0\x10ftypisom0000") }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        let client = LinSeekVideo::with_base(SecretValue::new("fixture"), base).unwrap();
        client.check_monthly().await.unwrap();
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(40, 30)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let jpeg = crate::video_frame_jpeg(png.get_ref(), FRAME_MAX_EDGE).unwrap();
        assert_eq!(
            crate::inspect_image(&jpeg).unwrap().media_type,
            "image/jpeg"
        );
        let frame = client.upload_frame(jpeg).await.unwrap();
        let mut input = VideoInput {
            mode: VideoMode::FirstFrame,
            prompt: "animate water".into(),
            resolution: "480p",
            duration: 12,
            aspect_ratio: "16:9".into(),
            first_frame: Some(frame),
        };
        client.quote(&input).await.unwrap();
        let id = client.submit("idempotent-fixture", &input).await.unwrap();
        assert_eq!(client.status(&id).await.unwrap().status, "SUCCEEDED");
        let file =
            std::env::temp_dir().join(format!("renovel-linseek-{}.mp4", uuid::Uuid::new_v4()));
        client.download(&id, &file).await.unwrap();
        assert_eq!(&tokio::fs::read(&file).await.unwrap()[4..8], b"ftyp");
        tokio::fs::remove_file(file).await.unwrap();
        input.prompt = "invalid quote".into();
        assert!(matches!(client.quote(&input).await, Err(Error::NotMonthly)));
        server.abort();
    }
}
