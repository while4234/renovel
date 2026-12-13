//! Native LAN synchronization coordinator.
//!
//! The coordinator owns the short-lived listener and the transport-neutral
//! reconciliation flow. It is deliberately usable by both the desktop and
//! Android native hosts; the Web router does not construct it.

use std::{
    collections::{BTreeMap, HashSet},
    env,
    net::{IpAddr, SocketAddr, UdpSocket as StdUdpSocket},
    sync::{Arc, Mutex},
};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use renovel_providers::{PlatformSecretStore, SecretStore, SecretValue};
use renovel_storage::{Storage, SyncEntityRecord, SyncTransferEvent, SyncTransferRecord};
use renovel_sync::{
    DeviceAdvertisement, PROTOCOL_BUILD_VERSION, PROTOCOL_SCHEMA_VERSION, PROTOCOL_VERSION,
    SERVICE_TYPE, SyncAction, SyncDirection, SyncManifest, SyncManifestIssue, SyncManifestItem,
    SyncPlan, SyncProjectResult, SyncReport, SyncScope, SyncWireError, compare_manifests,
    now_seconds, pairing_code, sha256_hex,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::Digest;
use snow::{Builder, HandshakeState, params::NoiseParams};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
    task::JoinHandle,
};
use uuid::Uuid;

const NOISE_PATTERN: &str = "Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s";
const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;
const WIRE_FRAME_PAYLOAD_BYTES: usize = 24 * 1024;

pub fn sync_identity_reference(device_id: &str) -> String {
    format!("renovel-sync-identity-{device_id}")
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStateView {
    pub protocol_version: String,
    pub build_version: String,
    pub schema_version: u32,
    pub device_id: String,
    pub display_name: String,
    pub service_type: String,
    pub listening: bool,
    pub address: Option<String>,
    pub port: Option<u16>,
    pub pairing_code: Option<String>,
    pub pairing_expires_at: Option<i64>,
    pub devices: Vec<renovel_storage::SyncDeviceRecord>,
    pub nearby_devices: Vec<DeviceAdvertisement>,
    pub pending_connection_requests: Vec<ConnectionRequestView>,
    pub grants: Vec<ConnectionGrantView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_transfer: Option<SyncTransferStatusView>,
    pub recent_errors: Vec<SyncTransferEventView>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncTransferStatusView {
    pub transfer_id: String,
    pub peer_device_id: String,
    pub direction: String,
    pub status: String,
    pub progress: serde_json::Value,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncTransferEventView {
    pub transfer_id: String,
    pub seq: i64,
    pub created_at: i64,
    #[serde(flatten)]
    pub payload: serde_json::Map<String, serde_json::Value>,
}

fn parse_transfer_payload(value: &str) -> serde_json::Value {
    serde_json::from_str(value).unwrap_or_else(|_| json!({}))
}

fn sync_transfer_event_view(event: SyncTransferEvent) -> SyncTransferEventView {
    let payload = event.payload.as_object().cloned().unwrap_or_default();
    SyncTransferEventView {
        transfer_id: event.transfer_id,
        seq: event.seq,
        created_at: event.created_at,
        payload,
    }
}

fn sync_transfer_payload(record: SyncTransferRecord) -> serde_json::Value {
    let mut payload = match parse_transfer_payload(&record.completed_chunks_json) {
        serde_json::Value::Object(value) => value,
        _ => serde_json::Map::new(),
    };
    let transfer_id = record.id.clone();
    payload.insert("id".to_owned(), json!(transfer_id));
    if payload
        .get("transferId")
        .and_then(serde_json::Value::as_str)
        .is_none_or(str::is_empty)
    {
        payload.insert("transferId".to_owned(), json!(record.id));
    }
    payload.insert("peerDeviceId".to_owned(), json!(record.peer_device_id));
    payload.insert("direction".to_owned(), json!(record.direction));
    payload.insert("status".to_owned(), json!(record.state));
    payload.insert("createdAt".to_owned(), json!(record.created_at));
    payload.insert("updatedAt".to_owned(), json!(record.updated_at));
    serde_json::Value::Object(payload)
}

fn sync_project_progress_value(project: &SyncProjectResult) -> serde_json::Value {
    json!({
        "projectId": project.project_id,
        "projectName": project.project_name,
        "status": project.status,
        "chapterCount": project.chapter_count,
        "rewrittenChapterCount": project.rewritten_chapter_count,
        "completedChapters": if project.status == "failed" { 0 } else { project.chapter_count },
        "totalChapters": project.chapter_count,
        "phase": if project.status == "failed" { "failed" } else { "completed" },
        "errorCode": project.error_code,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionRequestView {
    pub request_id: String,
    pub peer_device_id: String,
    pub peer_display_name: String,
    pub direction: SyncDirection,
    pub scopes: Vec<SyncScope>,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionGrantView {
    pub grant_id: String,
    pub peer_device_id: String,
    pub expires_at: i64,
    pub direction: SyncDirection,
    pub scopes: Vec<SyncScope>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPairRequest {
    pub address: String,
    pub port: u16,
    pub code: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncConnectRequest {
    pub peer_device_id: String,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    pub direction: SyncDirection,
    #[serde(default)]
    pub scopes: Vec<SyncScope>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncConnectResponse {
    pub request_id: String,
    pub accepted: bool,
    pub grant_id: Option<String>,
    pub expires_at: Option<i64>,
    pub peer: Option<DeviceAdvertisement>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncConnectionDecisionRequest {
    pub accept: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPreviewRequest {
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub port: u16,
    pub code: Option<String>,
    #[serde(default)]
    pub peer_device_id: Option<String>,
    #[serde(default)]
    pub grant_id: Option<String>,
    pub direction: SyncDirection,
    #[serde(default)]
    pub scopes: Vec<SyncScope>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncExecuteRequest {
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub port: u16,
    pub code: Option<String>,
    #[serde(default)]
    pub peer_device_id: Option<String>,
    #[serde(default)]
    pub grant_id: Option<String>,
    pub direction: SyncDirection,
    #[serde(default)]
    pub scopes: Vec<SyncScope>,
    pub plan: SyncPlan,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPreviewResponse {
    pub peer: DeviceAdvertisement,
    pub manifest: SyncManifest,
    pub plan: SyncPlan,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<SyncManifestIssue>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncExecuteResponse {
    pub peer: DeviceAdvertisement,
    pub transfer_id: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<SyncReport>,
}

pub struct SyncCoordinator {
    storage: Arc<Storage>,
    secrets: Arc<PlatformSecretStore>,
    display_name: String,
    device_id: String,
    static_private: Vec<u8>,
    static_public: Vec<u8>,
    state: Mutex<CoordinatorState>,
    start_lock: tokio::sync::Mutex<()>,
}

struct CoordinatorState {
    listener: Option<SocketAddr>,
    pairing_session_id: Option<String>,
    pairing_expires_at: Option<i64>,
    pairing_code: Option<String>,
    pairing_attempts: u32,
    task: Option<JoinHandle<()>>,
    mdns: Option<ServiceDaemon>,
    mdns_task: Option<JoinHandle<()>>,
    nearby_devices: Vec<DeviceAdvertisement>,
    pending_connection_requests: BTreeMap<String, PendingConnectionRequest>,
    grants: BTreeMap<String, ConnectionGrantView>,
}

struct PendingConnectionRequest {
    view: ConnectionRequestView,
    decision: oneshot::Sender<bool>,
}

#[derive(Debug, Clone)]
struct TransferTask {
    transfer_id: String,
    peer: DeviceAdvertisement,
    address: String,
    port: u16,
    code: String,
    peer_device_id: Option<String>,
    grant_id: Option<String>,
    direction: SyncDirection,
    scopes: Vec<SyncScope>,
    actions: Vec<renovel_sync::SyncPlanItem>,
}

#[derive(Debug, Default, Clone, Copy)]
struct TransferProgressMetrics {
    completed_chunks: u64,
    total_chunks: u64,
    completed_bytes: u64,
    total_bytes: u64,
}

impl TransferProgressMetrics {
    fn normalized(self) -> Self {
        let total_chunks = self.total_chunks.max(self.completed_chunks);
        let total_bytes = self.total_bytes.max(self.completed_bytes);
        Self {
            completed_chunks: self.completed_chunks.min(total_chunks),
            total_chunks,
            completed_bytes: self.completed_bytes.min(total_bytes),
            total_bytes,
        }
    }
}

impl SyncCoordinator {
    pub fn new(storage: Arc<Storage>, display_name: impl Into<String>) -> Result<Self, String> {
        Self::with_secrets(
            storage,
            Arc::new(PlatformSecretStore::default()),
            display_name,
        )
    }

    pub fn with_secrets(
        storage: Arc<Storage>,
        secrets: Arc<PlatformSecretStore>,
        display_name: impl Into<String>,
    ) -> Result<Self, String> {
        let device_id = storage
            .sync_device_id()
            .map_err(|error| error.to_string())?;
        let identity_ref = sync_identity_reference(&device_id);
        let saved_identity = secrets
            .get_sync_secret(&identity_ref)
            .ok()
            .flatten()
            .and_then(|value| decode_identity(value.as_str()));
        let (static_private, static_public) = if let Some((private, public)) = saved_identity {
            (private, public)
        } else {
            let keypair = Builder::new(noise_params())
                .generate_keypair()
                .map_err(|error| format!("generate sync identity: {error}"))?;
            let encoded = encode_identity(&keypair.private, &keypair.public);
            let _ = secrets.put_sync_secret(&identity_ref, SecretValue::new(encoded));
            (keypair.private, keypair.public)
        };
        Ok(Self {
            storage,
            secrets,
            display_name: display_name.into(),
            device_id,
            static_private,
            static_public,
            start_lock: tokio::sync::Mutex::new(()),
            state: Mutex::new(CoordinatorState {
                listener: None,
                pairing_session_id: None,
                pairing_expires_at: None,
                pairing_code: None,
                pairing_attempts: 0,
                task: None,
                mdns: None,
                mdns_task: None,
                nearby_devices: Vec::new(),
                pending_connection_requests: BTreeMap::new(),
                grants: BTreeMap::new(),
            }),
        })
    }

    pub fn state(&self) -> Result<SyncStateView, String> {
        let state = self
            .state
            .lock()
            .map_err(|_| "sync state unavailable".to_owned())?;
        let devices = self
            .storage
            .list_sync_devices()
            .map_err(|error| error.to_string())?;
        let (address, port) = state
            .listener
            .map(|address| (Some(address.ip().to_string()), Some(address.port())))
            .unwrap_or((None, None));
        let latest = self
            .storage
            .latest_sync_transfer()
            .map_err(|e| e.to_string())?;
        let (current_transfer, recent_errors) = if let Some(record) = latest {
            let progress = parse_transfer_payload(&record.completed_chunks_json);
            let current_transfer =
                (!matches!(record.state.as_str(), "completed" | "failed" | "cancelled")).then(
                    || SyncTransferStatusView {
                        transfer_id: record.id.clone(),
                        peer_device_id: record.peer_device_id.clone(),
                        direction: record.direction.clone(),
                        status: record.state.clone(),
                        progress,
                        created_at: record.created_at,
                        updated_at: record.updated_at,
                    },
                );
            let recent_errors = self
                .storage
                .list_sync_transfer_events(&record.id, 0, 50)
                .map_err(|e| e.to_string())?
                .into_iter()
                .filter(|event| {
                    event
                        .payload
                        .get("errorCode")
                        .or_else(|| event.payload.get("error"))
                        .is_some()
                })
                .map(sync_transfer_event_view)
                .collect();
            (current_transfer, recent_errors)
        } else {
            (None, Vec::new())
        };
        Ok(SyncStateView {
            protocol_version: PROTOCOL_VERSION.to_owned(),
            build_version: PROTOCOL_BUILD_VERSION.to_owned(),
            schema_version: PROTOCOL_SCHEMA_VERSION,
            device_id: self.device_id.clone(),
            display_name: self.display_name.clone(),
            service_type: SERVICE_TYPE.to_owned(),
            listening: state.listener.is_some(),
            address,
            port,
            pairing_code: state.pairing_code.clone(),
            pairing_expires_at: state.pairing_expires_at,
            devices,
            nearby_devices: state.nearby_devices.clone(),
            pending_connection_requests: state
                .pending_connection_requests
                .values()
                .map(|item| item.view.clone())
                .collect(),
            grants: state.grants.values().cloned().collect(),
            current_transfer,
            recent_errors,
        })
    }

    pub async fn start(self: &Arc<Self>) -> Result<SyncStateView, String> {
        self.start_listener(true).await
    }

    pub async fn start_trusted(self: &Arc<Self>) -> Result<SyncStateView, String> {
        self.start_listener(false).await
    }

    async fn start_listener(self: &Arc<Self>, pairing: bool) -> Result<SyncStateView, String> {
        let _guard = self.start_lock.lock().await;
        {
            let mut state = self
                .state
                .lock()
                .map_err(|_| "sync state unavailable".to_owned())?;
            if state.listener.is_some() {
                if pairing {
                    let session = Uuid::new_v4().to_string();
                    state.pairing_code =
                        Some(pairing_code(&session, &self.device_id, now_seconds()));
                    state.pairing_session_id = Some(session);
                    state.pairing_expires_at =
                        Some(now_seconds() + renovel_sync::PAIRING_CODE_TTL_SECONDS);
                    state.pairing_attempts = 0;
                }
                drop(state);
                return self.state();
            }
        }
        let preferred = self
            .storage
            .sync_listen_port()
            .map_err(|error| error.to_string())?;
        let derived = 42000u16.saturating_add(
            u16::from_le_bytes([
                self.device_id.as_bytes().first().copied().unwrap_or(0),
                self.device_id.as_bytes().get(1).copied().unwrap_or(0),
            ]) % 8000,
        );
        let mut listener = None;
        // Native unit tests only need an in-process loopback connection. Keep
        // the production listener on all interfaces for phone/LAN pairing,
        // but avoid asking Windows Firewall for a new rule on every hashed
        // test executable produced by Cargo.
        let bind_host = if cfg!(test) { "127.0.0.1" } else { "0.0.0.0" };
        for port in preferred
            .into_iter()
            .chain(std::iter::once(derived))
            .chain(derived.saturating_add(1)..derived.saturating_add(16))
        {
            if let Ok(candidate) = TcpListener::bind((bind_host, port)).await {
                listener = Some(candidate);
                break;
            }
        }
        let listener = listener.ok_or_else(|| "unable to allocate stable sync port".to_owned())?;
        let bound_address = listener.local_addr().map_err(|error| error.to_string())?;
        self.storage
            .set_sync_listen_port(bound_address.port())
            .map_err(|error| error.to_string())?;
        let address = SocketAddr::new(sync_advertised_host(), bound_address.port());
        let session_id = Uuid::new_v4().to_string();
        let expires = now_seconds() + renovel_sync::PAIRING_CODE_TTL_SECONDS;
        let code = pairing_code(&session_id, &self.device_id, now_seconds());
        let coordinator = Arc::clone(self);
        let task = tokio::spawn(async move {
            coordinator.accept_loop(listener).await;
        });
        // Unit tests connect to their loopback listeners directly. Starting
        // mDNS there opens multicast sockets on every network interface and
        // causes Windows Firewall to prompt for each hashed test executable.
        let (mdns, mdns_task) = if cfg!(test) {
            (None, None)
        } else {
            self.start_mdns(address).unwrap_or((None, None))
        };
        let mut state = self
            .state
            .lock()
            .map_err(|_| "sync state unavailable".to_owned())?;
        state.listener = Some(address);
        state.pairing_session_id = pairing.then_some(session_id);
        state.pairing_expires_at = pairing.then_some(expires);
        state.pairing_code = pairing.then_some(code);
        state.pairing_attempts = 0;
        state.task = Some(task);
        state.mdns = mdns;
        state.mdns_task = mdns_task;
        drop(state);
        self.state()
    }

    pub fn stop(&self) -> Result<SyncStateView, String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "sync state unavailable".to_owned())?;
        if let Some(task) = state.task.take() {
            task.abort();
        }
        if let Some(task) = state.mdns_task.take() {
            task.abort();
        }
        if let Some(mdns) = state.mdns.take() {
            let _ = mdns.shutdown();
        }
        state.listener = None;
        state.pairing_session_id = None;
        state.pairing_expires_at = None;
        state.pairing_code = None;
        state.pairing_attempts = 0;
        state.nearby_devices.clear();
        state.grants.clear();
        state.pending_connection_requests.clear();
        drop(state);
        self.state()
    }

    pub async fn pair(&self, request: &SyncPairRequest) -> Result<DeviceAdvertisement, String> {
        let response = self
            .send_hello(&request.address, request.port, &request.code, None, None)
            .await?;
        self.storage
            .upsert_sync_device(
                &response.device_id,
                &response.display_name,
                &response.public_key,
                &response.public_key_fingerprint,
                true,
            )
            .map_err(|error| error.to_string())?;
        self.storage
            .trust_sync_device(&response.device_id)
            .map_err(|error| error.to_string())?;
        let _ =
            self.storage
                .update_sync_endpoint(&response.device_id, &request.address, request.port);
        Ok(response)
    }

    pub async fn connect(
        &self,
        request: &SyncConnectRequest,
    ) -> Result<SyncConnectResponse, String> {
        let device = self
            .storage
            .list_sync_devices()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|device| {
                device.device_id == request.peer_device_id
                    && device.trusted
                    && device.revoked_at.is_none()
            })
            .ok_or_else(|| "selected sync device is not trusted".to_owned())?;
        // A trusted device's last confirmed endpoint is authoritative.  The
        // sync page may still contain the address/port used during the first
        // pairing; preferring that stale form value was the source of the
        // intermittent 10054 reconnect failures.  Explicit values remain a
        // fallback for first pairing or when the stored endpoint is absent.
        let mut endpoints = Vec::new();
        if let (Some(host), Some(port)) = (device.last_host.clone(), device.last_port) {
            endpoints.push((host, port));
        } else if let (Some(host), Some(port)) = (request.address.clone(), request.port) {
            endpoints.push((host, port));
        }
        let message = WireMessage::ConnectionRequest {
            request_id: Uuid::new_v4().to_string(),
            device_id: self.device_id.clone(),
            display_name: self.display_name.clone(),
            direction: request.direction,
            scopes: normalized_scopes(&request.scopes),
            expires_at: now_seconds() + 120,
        };
        let mut outcome = Err("设备离线或未启用连接服务".to_owned());
        let mut used_endpoint = None;
        for attempt in 0..2 {
            if attempt == 1 {
                // mDNS discovery runs independently from the sync page. Give a
                // newly started browser a bounded opportunity to resolve an IP change.
                for _ in 0..15 {
                    let discovered = self
                        .state
                        .lock()
                        .map_err(|_| "sync state unavailable")?
                        .nearby_devices
                        .iter()
                        .find(|item| {
                            item.device_id == request.peer_device_id
                                && item.protocol_version == PROTOCOL_VERSION
                        })
                        .cloned();
                    if let Some(peer) = discovered {
                        if !endpoints.contains(&(peer.host.clone(), peer.port)) {
                            endpoints.push((peer.host, peer.port));
                        }
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                }
            }
            let Some((host, port)) = endpoints.get(attempt) else {
                continue;
            };
            outcome = self
                .send_request(
                    host,
                    *port,
                    "",
                    Some(&request.peer_device_id),
                    None,
                    message.clone(),
                )
                .await;
            if outcome.is_ok() {
                used_endpoint = Some((host.clone(), *port));
                break;
            }
        }
        let response = outcome?;
        let WireMessage::ConnectionResponse {
            request_id,
            accepted,
            grant_id,
            expires_at,
            advertisement,
        } = response
        else {
            return Err("peer returned an invalid connection response".to_owned());
        };
        if let Some((host, port)) = used_endpoint {
            self.storage
                .update_sync_endpoint(&request.peer_device_id, &host, port)
                .map_err(|e| e.to_string())?;
        }
        if let Some(grant_id) = grant_id.as_ref() {
            let mut state = self
                .state
                .lock()
                .map_err(|_| "sync state unavailable".to_owned())?;
            state.grants.insert(
                grant_id.clone(),
                ConnectionGrantView {
                    grant_id: grant_id.clone(),
                    peer_device_id: request.peer_device_id.clone(),
                    expires_at: expires_at.unwrap_or_default(),
                    direction: request.direction,
                    scopes: normalized_scopes(&request.scopes),
                },
            );
        }
        Ok(SyncConnectResponse {
            request_id,
            accepted,
            grant_id,
            expires_at,
            peer: advertisement,
        })
    }

    pub fn decide_connection(
        &self,
        request_id: &str,
        accept: bool,
    ) -> Result<SyncStateView, String> {
        let pending = self
            .state
            .lock()
            .map_err(|_| "sync state unavailable".to_owned())?
            .pending_connection_requests
            .remove(request_id);
        let Some(pending) = pending else {
            return Err("connection request not found or expired".to_owned());
        };
        let _ = pending
            .decision
            .send(accept && pending.view.expires_at > now_seconds());
        self.state()
    }

    pub async fn preview(
        &self,
        request: &SyncPreviewRequest,
    ) -> Result<SyncPreviewResponse, String> {
        let (address, port) = self.resolve_endpoint(
            request.peer_device_id.as_deref(),
            &request.address,
            request.port,
        )?;
        let code = request.code.as_deref().unwrap_or("");
        let peer = self
            .send_hello(
                &address,
                port,
                code,
                request.peer_device_id.as_deref(),
                request.grant_id.as_deref(),
            )
            .await?;
        let _ = self
            .storage
            .update_sync_endpoint(&peer.device_id, &address, port);
        let scopes = normalized_scopes(&request.scopes);
        let local_manifest = self.manifest(&scopes).map_err(|error| error.to_string())?;
        self.ensure_projects_stopped(&local_manifest)?;
        let peer_manifest = self
            .request_manifest(
                &address,
                port,
                code,
                request.peer_device_id.as_deref(),
                request.grant_id.as_deref(),
                &scopes,
            )
            .await?;
        let linked_manifest =
            omit_deleted_projects(self.apply_saved_links(&peer.device_id, &peer_manifest)?);
        let local_manifest_for_plan = omit_deleted_projects(local_manifest.clone());
        let mut plan = compare_manifests(
            &local_manifest_for_plan,
            &linked_manifest,
            request.direction,
        )
        .map_err(|error| error.to_string())?;
        for item in &mut plan.items {
            if let Some(original) = peer_manifest.items.iter().find(|candidate| {
                candidate.scope == item.scope
                    && candidate.entity_kind == item.entity_kind
                    && linked_manifest.items.iter().any(|linked| {
                        linked.scope == candidate.scope
                            && linked.entity_kind == candidate.entity_kind
                            && linked.entity_id == item.entity_id
                            && linked.version == candidate.version
                    })
            }) {
                item.peer_entity_id = Some(original.entity_id.clone());
                if original.entity_id != item.entity_id {
                    self.storage
                        .save_sync_link(
                            &peer.device_id,
                            &item.entity_kind,
                            &original.entity_id,
                            &item.entity_id,
                        )
                        .map_err(|error| error.to_string())?;
                }
            }
        }
        filter_preview_plan(&mut plan);
        let issues = local_manifest
            .issues
            .iter()
            .cloned()
            .chain(peer_manifest.issues.iter().cloned())
            .collect();
        Ok(SyncPreviewResponse {
            peer,
            manifest: peer_manifest,
            plan,
            issues,
        })
    }

    pub async fn execute(
        self: &Arc<Self>,
        request: &SyncExecuteRequest,
    ) -> Result<SyncExecuteResponse, String> {
        let (address, port) = self.resolve_endpoint(
            request.peer_device_id.as_deref(),
            &request.address,
            request.port,
        )?;
        let code = request.code.as_deref().unwrap_or("");
        let peer = self
            .send_hello(
                &address,
                port,
                code,
                request.peer_device_id.as_deref(),
                request.grant_id.as_deref(),
            )
            .await?;
        let _ = self
            .storage
            .update_sync_endpoint(&peer.device_id, &address, port);
        let scopes = normalized_scopes(&request.scopes);
        validate_sync_plan(&request.plan, request.direction, &scopes)?;
        let local_manifest = self.manifest(&scopes).map_err(|error| error.to_string())?;
        self.ensure_projects_stopped(&local_manifest)?;
        let actions = request
            .plan
            .items
            .iter()
            .filter(|item| match (request.direction, item.action) {
                (SyncDirection::SendToPeer, SyncAction::Send)
                | (SyncDirection::ReceiveFromPeer, SyncAction::Receive) => true,
                (_, SyncAction::Delete) => {
                    item.scope != SyncScope::Projects || item.entity_kind != "project"
                }
                _ => false,
            })
            .cloned()
            .collect::<Vec<_>>();
        let manifest_json =
            serde_json::to_string(&request.plan).map_err(|error| error.to_string())?;
        let transfer_id = self
            .storage
            .begin_sync_transfer(&peer.device_id, request.direction.as_str(), &manifest_json)
            .map_err(|error| error.to_string())?;
        self.record_transfer_event(
            &transfer_id,
            json!({
                "time": now_seconds(),
                "phase": "transfer",
                "status": "running",
                "completed": 0,
                "total": 0,
                "message": "同步任务已启动"
            }),
        );
        self.update_transfer_progress_metrics(&transfer_id, TransferProgressMetrics::default());
        let task = TransferTask {
            transfer_id: transfer_id.clone(),
            peer,
            address,
            port,
            code: code.to_owned(),
            peer_device_id: request.peer_device_id.clone(),
            grant_id: request.grant_id.clone(),
            direction: request.direction,
            scopes,
            actions,
        };
        let response_peer = task.peer.clone();
        let coordinator = Arc::clone(self);
        if cfg!(test) {
            // Keep the coordinator's Rust integration tests deterministic;
            // production HTTP callers use the background worker below and
            // receive the transfer id immediately.
            coordinator.run_transfer(task).await;
        } else {
            tokio::spawn(async move {
                coordinator.run_transfer(task).await;
            });
        }
        Ok(SyncExecuteResponse {
            peer: response_peer,
            transfer_id,
            status: "running".to_owned(),
            report: None,
        })
    }

    async fn run_transfer(&self, task: TransferTask) {
        let transfer_id = task.transfer_id.clone();
        if self.transfer_cancel_requested(&transfer_id) {
            self.finish_transfer(&transfer_id, "cancelled", None, Some("同步任务已取消"));
            return;
        }
        self.emit_plan_progress(&transfer_id, &task.actions, 0);
        let outcome: Result<SyncReport, String> = match task.direction {
            SyncDirection::SendToPeer => {
                async {
                    let local = self
                        .storage
                        .list_sync_entities(&task.scopes)
                        .map_err(|error| error.to_string())?;
                    let ids = task
                        .actions
                        .iter()
                        .map(|item| {
                            (
                                item.scope,
                                item.entity_kind.as_str(),
                                item.entity_id.as_str(),
                            )
                        })
                        .collect::<HashSet<_>>();
                    let entities = local
                        .into_iter()
                        .filter(|entity| {
                            ids.contains(&(
                                entity.scope,
                                entity.entity_kind.as_str(),
                                entity.entity_id.as_str(),
                            ))
                        })
                        .map(|mut entity| {
                            // A name-matched project already exists on the
                            // peer under its own ID.  Send the package with
                            // that peer ID so import_sync_project_package
                            // replaces the linked project instead of creating
                            // a second project while the original empty one
                            // remains visible to the user.
                            if entity.scope == SyncScope::Projects
                                && entity.entity_kind == "project"
                                && let Some(item) = task.actions.iter().find(|item| {
                                    item.scope == entity.scope
                                        && item.entity_kind == entity.entity_kind
                                        && item.entity_id == entity.entity_id
                                })
                                && let Some(peer_entity_id) = item.peer_entity_id.as_deref()
                            {
                                entity.entity_id = peer_entity_id.to_owned();
                            }
                            entity
                        })
                        .collect::<Vec<_>>();
                    self.emit_entity_progress(
                        &transfer_id,
                        &entities,
                        false,
                        task.actions.len().saturating_mul(4).max(1),
                    );
                    let report = self
                        .send_apply(
                            &task.address,
                            task.port,
                            &task.code,
                            task.peer_device_id.as_deref(),
                            task.grant_id.as_deref(),
                            entities,
                            Some(&transfer_id),
                        )
                        .await?;
                    Ok(report)
                }
                .await
            }
            SyncDirection::ReceiveFromPeer => {
                async {
                    let keys = task
                        .actions
                        .iter()
                        .map(|item| RemoteEntityKey {
                            scope: item.scope,
                            entity_kind: item.entity_kind.clone(),
                            entity_id: item
                                .peer_entity_id
                                .clone()
                                .unwrap_or_else(|| item.entity_id.clone()),
                        })
                        .collect::<Vec<_>>();
                    let (entities, secrets) = self
                        .request_entities(
                            &task.address,
                            task.port,
                            &task.code,
                            task.peer_device_id.as_deref(),
                            task.grant_id.as_deref(),
                            keys,
                            Some(&transfer_id),
                        )
                        .await?;
                    let mut entities = entities;
                    for entity in &mut entities {
                        if let Some(item) = task.actions.iter().find(|item| {
                            item.scope == entity.scope
                                && item.entity_kind == entity.entity_kind
                                && item.peer_entity_id.as_deref() == Some(entity.entity_id.as_str())
                        }) {
                            entity.entity_id = item.entity_id.clone();
                        }
                    }
                    self.apply_entities_with_secrets(entities, secrets).await
                }
                .await
            }
        };
        if self.transfer_cancel_requested(&transfer_id) {
            self.finish_transfer(&transfer_id, "cancelled", None, Some("同步任务已取消"));
            return;
        }
        match outcome {
            Ok(mut report) => {
                report.transfer_id = Some(transfer_id.clone());
                let failed = !report.errors.is_empty()
                    || report
                        .projects
                        .iter()
                        .any(|project| project.status == "failed");
                let status = if failed { "failed" } else { "completed" };
                self.emit_report_progress(&transfer_id, &report, status == "completed");
                if status == "completed" {
                    let current = self
                        .storage
                        .get_sync_transfer(&transfer_id)
                        .ok()
                        .map(|record| parse_transfer_payload(&record.completed_chunks_json))
                        .unwrap_or_else(|| json!({}));
                    let progress = current
                        .get("progress")
                        .cloned()
                        .unwrap_or_else(|| json!({}));
                    let metrics = TransferProgressMetrics {
                        completed_chunks: progress
                            .get("totalChunks")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or_default(),
                        total_chunks: progress
                            .get("totalChunks")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or_default(),
                        completed_bytes: progress
                            .get("totalBytes")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or_default(),
                        total_bytes: progress
                            .get("totalBytes")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or_default(),
                    };
                    self.update_transfer_progress_metrics(&transfer_id, metrics);
                }
                self.finish_transfer(&transfer_id, status, Some(report), None);
            }
            Err(error) => {
                self.emit_error_progress(&transfer_id, &task.actions, &error);
                self.finish_transfer(&transfer_id, "failed", None, Some(&error));
            }
        }
    }

    fn record_transfer_event(&self, transfer_id: &str, mut payload: serde_json::Value) {
        if let Some(object) = payload.as_object_mut() {
            object
                .entry("durationMs".to_owned())
                .or_insert_with(|| serde_json::Value::from(0));
        }
        if let Ok(encoded) = serde_json::to_string(&payload) {
            let _ = self
                .storage
                .append_sync_transfer_event(transfer_id, &encoded);
        }
    }

    fn transfer_cancel_requested(&self, transfer_id: &str) -> bool {
        self.storage
            .get_sync_transfer(transfer_id)
            .map(|record| record.state == "cancel_requested")
            .unwrap_or(false)
    }

    fn finish_transfer(
        &self,
        transfer_id: &str,
        status: &str,
        report: Option<SyncReport>,
        error: Option<&str>,
    ) {
        let current = self
            .storage
            .get_sync_transfer(transfer_id)
            .ok()
            .map(|record| parse_transfer_payload(&record.completed_chunks_json))
            .unwrap_or_else(|| json!({}));
        let current_progress = current
            .get("progress")
            .cloned()
            .unwrap_or_else(|| json!({ "completed": 0, "total": 0, "completedChunks": 0, "totalChunks": 0, "completedBytes": 0, "totalBytes": 0 }));
        let progress = if status == "completed" {
            let mut progress = current_progress;
            if let Some(object) = progress.as_object_mut() {
                let total_chunks = object
                    .get("totalChunks")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or_default();
                let total_bytes = object
                    .get("totalBytes")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or_default();
                let total_units = total_chunks.max(1);
                object.insert("completedChunks".to_owned(), json!(total_units));
                object.insert("totalChunks".to_owned(), json!(total_units));
                object.insert("completedBytes".to_owned(), json!(total_bytes));
                object.insert("completed".to_owned(), json!(total_units));
                object.insert("total".to_owned(), json!(total_units));
            }
            progress
        } else {
            current_progress
        };
        let mut payload = json!({
            "transferId": transfer_id,
            "status": status,
            "progress": progress,
            "projects": report.as_ref().map(|value| value.projects.iter().map(sync_project_progress_value).collect::<Vec<_>>()).unwrap_or_default(),
        });
        if let Some(error) = error {
            let redacted = error
                .lines()
                .next()
                .unwrap_or(error)
                .chars()
                .take(512)
                .collect::<String>();
            if let Some(object) = payload.as_object_mut() {
                object.insert("errors".to_owned(), json!([redacted]));
                object.insert(
                    "errorCode".to_owned(),
                    json!(error_code_from_message(error)),
                );
                object.insert("errorMessage".to_owned(), json!(redacted));
            }
        }
        if let Some(report) = report {
            if let Some(object) = payload.as_object_mut() {
                object.insert("sent".to_owned(), json!(report.sent));
                object.insert("received".to_owned(), json!(report.received));
                object.insert("deleted".to_owned(), json!(report.deleted));
                object.insert(
                    "missingCredentials".to_owned(),
                    json!(report.missing_credentials),
                );
                object.insert("errors".to_owned(), json!(report.errors.clone()));
                object.insert(
                    "report".to_owned(),
                    serde_json::to_value(report).unwrap_or_else(|_| json!({})),
                );
            }
        }
        let encoded = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_owned());
        let _ = self
            .storage
            .update_sync_transfer_json(transfer_id, status, &encoded);
        self.record_transfer_event(
            transfer_id,
            json!({
                "time": now_seconds(),
                "phase": "transfer",
                "status": status,
                "completed": if status == "completed" { 1 } else { 0 },
                "total": 1,
                "errorCode": error.map(error_code_from_message),
                "message": error.map(|value| value.lines().next().unwrap_or(value).chars().take(512).collect::<String>())
            }),
        );
    }

    fn update_transfer_progress_metrics(
        &self,
        transfer_id: &str,
        metrics: TransferProgressMetrics,
    ) {
        let metrics = metrics.normalized();
        let Ok(record) = self.storage.get_sync_transfer(transfer_id) else {
            return;
        };
        let mut payload = match parse_transfer_payload(&record.completed_chunks_json) {
            serde_json::Value::Object(value) => value,
            _ => serde_json::Map::new(),
        };
        payload.insert(
            "progress".to_owned(),
            json!({
                "completed": metrics.completed_chunks,
                "total": metrics.total_chunks,
                "completedChunks": metrics.completed_chunks,
                "totalChunks": metrics.total_chunks,
                "completedBytes": metrics.completed_bytes,
                "totalBytes": metrics.total_bytes,
            }),
        );
        let encoded = serde_json::Value::Object(payload).to_string();
        let _ = self
            .storage
            .update_sync_transfer_json(transfer_id, &record.state, &encoded);
    }

    fn emit_entity_progress(
        &self,
        transfer_id: &str,
        entities: &[SyncEntityRecord],
        completed: bool,
        total_units: usize,
    ) {
        for entity in entities
            .iter()
            .filter(|entity| entity.scope == SyncScope::Projects && entity.entity_kind == "project")
        {
            let metadata = entity
                .payload_json
                .as_deref()
                .and_then(|value| serde_json::from_str::<serde_json::Value>(value).ok());
            let project_id = entity.entity_id.clone();
            let project_name = entity.name.clone();
            let chapter_count = metadata
                .as_ref()
                .and_then(|value| value.get("chapterCount"))
                .and_then(|value| value.as_i64())
                .unwrap_or(0);
            for data_type in ["original", "summary", "scene", "rewrite", "illustration"] {
                self.record_transfer_event(
                    transfer_id,
                    json!({
                        "time": now_seconds(),
                        "phase": "project",
                        "projectId": project_id,
                        "projectName": project_name,
                        "chapter": null,
                        "dataType": data_type,
                        "status": if completed { "completed" } else { "running" },
                        "completed": if completed { chapter_count } else { 0 },
                        "total": chapter_count,
                        "errorCode": null
                    }),
                );
            }
        }
        self.update_transfer_progress_metrics(
            transfer_id,
            TransferProgressMetrics {
                completed_chunks: if completed { total_units as u64 } else { 0 },
                total_chunks: total_units as u64,
                ..TransferProgressMetrics::default()
            },
        );
    }

    fn emit_plan_progress(
        &self,
        transfer_id: &str,
        actions: &[renovel_sync::SyncPlanItem],
        total_units: usize,
    ) {
        for item in actions
            .iter()
            .filter(|item| item.scope == SyncScope::Projects && item.entity_kind == "project")
        {
            for data_type in ["original", "summary", "scene", "rewrite", "illustration"] {
                self.record_transfer_event(
                    transfer_id,
                    json!({
                        "time": now_seconds(),
                        "phase": "project",
                        "projectId": item.entity_id,
                        "projectName": item.name,
                        "dataType": data_type,
                        "status": "queued",
                        "completed": 0,
                        "total": null,
                        "errorCode": null
                    }),
                );
            }
        }
        self.update_transfer_progress_metrics(
            transfer_id,
            TransferProgressMetrics {
                total_chunks: total_units as u64,
                ..TransferProgressMetrics::default()
            },
        );
    }

    fn emit_report_progress(&self, transfer_id: &str, report: &SyncReport, completed: bool) {
        for project in &report.projects {
            for data_type in ["original", "summary", "scene", "rewrite", "illustration"] {
                self.record_transfer_event(transfer_id, json!({
                    "time": now_seconds(),
                    "phase": "project",
                    "projectId": project.project_id,
                    "projectName": project.project_name,
                    "dataType": data_type,
                    "status": if completed && project.status != "failed" { "completed" } else { "failed" },
                    "completed": if completed { project.chapter_count } else { 0 },
                    "total": project.chapter_count,
                    "errorCode": project.error_code,
                }));
            }
        }
    }

    fn emit_error_progress(
        &self,
        transfer_id: &str,
        actions: &[renovel_sync::SyncPlanItem],
        error: &str,
    ) {
        let error_code = error_code_from_message(error);
        let message = error
            .lines()
            .next()
            .unwrap_or(error)
            .chars()
            .take(512)
            .collect::<String>();
        for item in actions
            .iter()
            .filter(|item| item.scope == SyncScope::Projects && item.entity_kind == "project")
        {
            self.record_transfer_event(
                transfer_id,
                json!({
                    "time": now_seconds(),
                    "phase": "project",
                    "projectId": item.entity_id,
                    "projectName": item.name,
                    "dataType": "project",
                    "status": "failed",
                    "completed": 0,
                    "total": null,
                    "errorCode": error_code,
                    "message": message,
                }),
            );
        }
    }

    fn manifest(
        &self,
        scopes: &[SyncScope],
    ) -> Result<SyncManifest, renovel_storage::StorageError> {
        let (records, issues) = self.storage.list_sync_entities_with_issues(scopes)?;
        Ok(manifest_from_records(
            &self.device_id,
            scopes,
            &records,
            issues,
        ))
    }

    fn resolve_endpoint(
        &self,
        peer_device_id: Option<&str>,
        address: &str,
        port: u16,
    ) -> Result<(String, u16), String> {
        if let Some(peer) = peer_device_id.filter(|value| !value.trim().is_empty()) {
            let device = self
                .storage
                .list_sync_devices()
                .map_err(|e| e.to_string())?
                .into_iter()
                .find(|item| item.device_id == peer)
                .ok_or_else(|| "trusted device endpoint is unavailable".to_owned())?;
            if let (Some(host), Some(port)) = (device.last_host, device.last_port) {
                return Ok((host, port));
            }
            if let Some(endpoint) = self
                .state
                .lock()
                .map_err(|_| "sync state unavailable".to_owned())?
                .nearby_devices
                .iter()
                .find(|item| item.device_id == peer && item.protocol_version == PROTOCOL_VERSION)
                .map(|item| (item.host.clone(), item.port))
            {
                return Ok(endpoint);
            }
        }
        if !address.trim().is_empty() && port != 0 {
            return Ok((address.to_owned(), port));
        }
        Err("trusted device endpoint is unavailable; discover it or pair again".to_owned())
    }

    fn ensure_projects_stopped(&self, manifest: &SyncManifest) -> Result<(), String> {
        for item in manifest.items.iter().filter(|item| {
            item.scope == SyncScope::Projects && item.entity_kind == "project" && !item.deleted
        }) {
            let Ok(project_id) = uuid::Uuid::parse_str(&item.entity_id) else {
                continue;
            };
            if self
                .storage
                .project_has_active_work(project_id)
                .map_err(|error| error.to_string())?
            {
                return Err(format!(
                    "project {} is running; stop the task before syncing",
                    item.name
                ));
            }
        }
        Ok(())
    }

    fn apply_saved_links(
        &self,
        peer_device_id: &str,
        manifest: &SyncManifest,
    ) -> Result<SyncManifest, String> {
        let mut linked = manifest.clone();
        for item in &mut linked.items {
            if let Some(local_id) = self
                .storage
                .find_sync_link(peer_device_id, &item.entity_kind, &item.entity_id)
                .map_err(|error| error.to_string())?
            {
                item.entity_id = local_id;
            }
        }
        Ok(linked)
    }

    async fn accept_loop(self: Arc<Self>, listener: TcpListener) {
        loop {
            let accepted = listener.accept().await;
            let Ok((stream, _)) = accepted else { break };
            let coordinator = Arc::clone(&self);
            tokio::spawn(async move {
                if let Err(error) = coordinator.handle_connection(stream).await {
                    eprintln!("sync connection failed: {error}");
                }
            });
        }
    }

    async fn handle_connection(&self, stream: TcpStream) -> Result<(), String> {
        let mut stream = stream;
        match self.handle_connection_inner(&mut stream).await {
            Ok(()) => Ok(()),
            Err(error) => {
                // Keep the connection diagnostic useful to older desktop
                // builds as well: the envelope is sent as a framed JSON
                // response before the socket is closed.  New clients parse it
                // before attempting Noise decryption.
                let _ = write_wire_error(&mut stream, &error).await;
                Err(error)
            }
        }
    }

    async fn handle_connection_inner(&self, stream: &mut TcpStream) -> Result<(), String> {
        let remote_host = stream
            .peer_addr()
            .map_err(|e| e.to_string())?
            .ip()
            .to_string();
        let preamble = serde_json::from_slice::<WirePreamble>(&read_frame(stream).await?)
            .map_err(|error| error.to_string())?;
        if preamble.protocol_version != PROTOCOL_VERSION {
            return Err(format!(
                "PROTOCOL_UPGRADE_REQUIRED: both devices must upgrade to {PROTOCOL_VERSION}"
            ));
        }
        if preamble.schema_version != PROTOCOL_SCHEMA_VERSION
            || preamble.build_version.trim().is_empty()
        {
            return Err(format!(
                "CAPABILITY_MISMATCH: peer schema/build is incompatible with {PROTOCOL_VERSION}"
            ));
        }
        self.validate_pairing_code(
            &preamble.code,
            Some(&preamble.device_id),
            preamble.grant_id.as_deref(),
        )?;
        let psk = if preamble
            .grant_id
            .as_deref()
            .is_some_and(|id| !id.is_empty())
            || preamble.code.is_empty()
        {
            trusted_psk(&self.device_id, &preamble.device_id, &self.storage)?
        } else {
            pairing_psk(&preamble.code)
        };
        let mut noise = self.build_responder_psk(&psk)?;
        let first = read_frame(stream).await?;
        let mut payload = vec![0_u8; MAX_FRAME_BYTES.min(65_535)];
        noise
            .read_message(&first, &mut payload)
            .map_err(|error| format!("noise handshake: {error}"))?;
        let mut handshake_frame = vec![0_u8; 65_535];
        let length = noise
            .write_message(&[], &mut handshake_frame)
            .map_err(|error| format!("noise handshake: {error}"))?;
        write_frame(stream, &handshake_frame[..length]).await?;
        let third = read_frame(stream).await?;
        noise
            .read_message(&third, &mut payload)
            .map_err(|error| format!("noise handshake: {error}"))?;
        let remote_public_key = noise
            .get_remote_static()
            .map(|key| key.to_vec())
            .unwrap_or_default();
        let remote_fingerprint = sha256_hex(&remote_public_key);
        let mut transport = noise
            .into_transport_mode()
            .map_err(|error| format!("noise transport: {error}"))?;
        let encrypted = read_frame(stream).await?;
        let length = transport
            .read_message(&encrypted, &mut payload)
            .map_err(|error| format!("noise frame: {error}"))?;
        let message = serde_json::from_slice::<WireMessage>(&payload[..length])
            .map_err(|error| error.to_string())?;
        let first_message = message.clone();
        let (peer_device_id, peer_display_name) = message_identity(&message);
        if peer_device_id != preamble.device_id || peer_device_id == self.device_id {
            return Err("sync message identity does not match authenticated peer".into());
        }
        let trusted_handshake = preamble.code.is_empty()
            || preamble
                .grant_id
                .as_deref()
                .is_some_and(|id| !id.is_empty());
        if trusted_handshake {
            let known = self
                .storage
                .list_sync_devices()
                .map_err(|e| e.to_string())?
                .into_iter()
                .find(|device| {
                    device.device_id == peer_device_id
                        && device.trusted
                        && device.revoked_at.is_none()
                })
                .ok_or("peer device is not trusted")?;
            if known.public_key != BASE64.encode(&remote_public_key) {
                return Err("trusted peer public key changed; pair again".into());
            }
            if !matches!(message, WireMessage::ConnectionRequest { .. }) {
                self.authorize_message(&peer_device_id, preamble.grant_id.as_deref(), &message)?;
            }
        } else {
            self.storage
                .upsert_sync_device(
                    &peer_device_id,
                    &peer_display_name,
                    &BASE64.encode(remote_public_key),
                    &remote_fingerprint,
                    true,
                )
                .map_err(|e| e.to_string())?;
        }
        let response = match message {
            WireMessage::ConnectionRequest {
                request_id,
                device_id: _,
                display_name,
                direction,
                scopes,
                expires_at,
            } => {
                if !preamble.code.is_empty() {
                    return Err("complete pairing before requesting a connection".into());
                }
                let expires_at = expires_at.min(now_seconds() + 120);
                if expires_at <= now_seconds() {
                    return Err("connection request expired".into());
                }
                let (decision_tx, decision_rx) = oneshot::channel();
                let view = ConnectionRequestView {
                    request_id: request_id.clone(),
                    peer_device_id: peer_device_id.clone(),
                    peer_display_name: display_name,
                    direction,
                    scopes: normalized_scopes(&scopes),
                    expires_at: expires_at.min(now_seconds() + 120),
                };
                {
                    let mut state = self
                        .state
                        .lock()
                        .map_err(|_| "sync state unavailable".to_owned())?;
                    state
                        .pending_connection_requests
                        .retain(|_, pending| pending.view.expires_at > now_seconds());
                    if state.pending_connection_requests.len() >= 8 {
                        return Err("too many pending connections".into());
                    }
                    state.pending_connection_requests.insert(
                        request_id.clone(),
                        PendingConnectionRequest {
                            view,
                            decision: decision_tx,
                        },
                    );
                }
                let accepted =
                    tokio::time::timeout(std::time::Duration::from_secs(120), decision_rx)
                        .await
                        .ok()
                        .and_then(Result::ok)
                        .unwrap_or(false);
                {
                    let mut state = self
                        .state
                        .lock()
                        .map_err(|_| "sync state unavailable".to_owned())?;
                    state.pending_connection_requests.remove(&request_id);
                }
                let (grant_id, grant_expires) = if accepted {
                    let grant_id = Uuid::new_v4().to_string();
                    let expires = now_seconds() + 600;
                    let mut state = self
                        .state
                        .lock()
                        .map_err(|_| "sync state unavailable".to_owned())?;
                    state.grants.insert(
                        grant_id.clone(),
                        ConnectionGrantView {
                            grant_id: grant_id.clone(),
                            peer_device_id: peer_device_id.clone(),
                            expires_at: expires,
                            direction,
                            scopes: normalized_scopes(&scopes),
                        },
                    );
                    (Some(grant_id), Some(expires))
                } else {
                    (None, None)
                };
                WireMessage::ConnectionResponse {
                    request_id,
                    accepted,
                    grant_id,
                    expires_at: grant_expires,
                    advertisement: self.advertisement().ok(),
                }
            }
            WireMessage::Hello { code, endpoint, .. } => {
                if let Some(endpoint) =
                    endpoint.filter(|item| item.device_id == peer_device_id && item.port != 0)
                {
                    self.storage
                        .update_sync_endpoint(&peer_device_id, &remote_host, endpoint.port)
                        .map_err(|e| e.to_string())?;
                }
                self.validate_pairing_code(
                    &code,
                    Some(&peer_device_id),
                    preamble.grant_id.as_deref(),
                )?;
                if !trusted_handshake && !code.is_empty() {
                    self.storage
                        .trust_sync_device(&peer_device_id)
                        .map_err(|error| error.to_string())?;
                }
                let advertisement = self.advertisement()?;
                WireMessage::HelloResponse { advertisement }
            }
            WireMessage::ManifestRequest { code, scopes, .. } => {
                self.validate_pairing_code(
                    &code,
                    Some(&peer_device_id),
                    preamble.grant_id.as_deref(),
                )?;
                if !trusted_handshake && !code.is_empty() {
                    self.storage
                        .trust_sync_device(&peer_device_id)
                        .map_err(|error| error.to_string())?;
                }
                let manifest = self
                    .manifest(&normalized_scopes(&scopes))
                    .map_err(|error| error.to_string())?;
                WireMessage::ManifestResponse { manifest }
            }
            WireMessage::Apply {
                code,
                entities,
                secrets,
                ..
            } => {
                self.validate_pairing_code(
                    &code,
                    Some(&peer_device_id),
                    preamble.grant_id.as_deref(),
                )?;
                if !trusted_handshake && !code.is_empty() {
                    self.storage
                        .trust_sync_device(&peer_device_id)
                        .map_err(|error| error.to_string())?;
                }
                let report = self.apply_entities_with_secrets(entities, secrets).await?;
                WireMessage::ApplyResponse { report }
            }
            WireMessage::Fetch { code, keys, .. } => {
                self.validate_pairing_code(
                    &code,
                    Some(&peer_device_id),
                    preamble.grant_id.as_deref(),
                )?;
                if !trusted_handshake && !code.is_empty() {
                    self.storage
                        .trust_sync_device(&peer_device_id)
                        .map_err(|error| error.to_string())?;
                }
                let scopes = keys
                    .iter()
                    .map(|key| key.scope)
                    .collect::<HashSet<_>>()
                    .into_iter()
                    .collect::<Vec<_>>();
                let records = self
                    .storage
                    .list_sync_entities(&scopes)
                    .map_err(|error| error.to_string())?;
                let wanted = keys
                    .iter()
                    .map(|key| (key.scope, key.entity_kind.as_str(), key.entity_id.as_str()))
                    .collect::<HashSet<_>>();
                let entities = records
                    .into_iter()
                    .filter(|entity| {
                        wanted.contains(&(
                            entity.scope,
                            entity.entity_kind.as_str(),
                            entity.entity_id.as_str(),
                        ))
                    })
                    .collect::<Vec<_>>();
                self.send_entity_chunks(
                    stream,
                    &mut transport,
                    &code,
                    preamble.grant_id.as_deref(),
                    entities,
                    None,
                )
                .await?;
                return Ok(());
            }
            WireMessage::ApplyChunk {
                code, transfer_id, ..
            } => {
                self.validate_pairing_code(
                    &code,
                    Some(&peer_device_id),
                    preamble.grant_id.as_deref(),
                )?;
                if !trusted_handshake && !code.is_empty() {
                    self.storage
                        .trust_sync_device(&peer_device_id)
                        .map_err(|error| error.to_string())?;
                }
                let mut chunks = std::collections::BTreeMap::<String, ChunkedEntity>::new();
                let mut next = Some(first_message);
                let secrets = loop {
                    let current = next.take().expect("chunk message");
                    if message_identity(&current).0 != peer_device_id {
                        return Err("chunk identity mismatch".into());
                    }
                    if trusted_handshake {
                        self.authorize_message(
                            &peer_device_id,
                            preamble.grant_id.as_deref(),
                            &current,
                        )?;
                    }
                    match current {
                        WireMessage::ApplyChunk {
                            code,
                            transfer_id: current_transfer,
                            scope,
                            entity_kind,
                            entity_id,
                            name,
                            version,
                            content_hash,
                            byte_len,
                            deleted,
                            chunk_index,
                            chunk_count,
                            payload_base64,
                            ..
                        } => {
                            self.validate_pairing_code(
                                &code,
                                Some(&peer_device_id),
                                preamble.grant_id.as_deref(),
                            )?;
                            if current_transfer != transfer_id {
                                return Err("sync chunk transfer id mismatch".to_owned());
                            }
                            let key = format!("{scope}/{entity_kind}/{entity_id}");
                            if chunk_count > 262144 || byte_len > 1024 * 1024 * 1024 {
                                return Err("sync package exceeds transfer limit".into());
                            }
                            let entry = chunks.entry(key).or_insert_with(|| {
                                ChunkedEntity::new(
                                    scope,
                                    entity_kind.clone(),
                                    entity_id.clone(),
                                    name.clone(),
                                    version.clone(),
                                    content_hash.clone(),
                                    byte_len,
                                    deleted,
                                    chunk_count,
                                )
                            });
                            entry.push(chunk_index, chunk_count, payload_base64)?;
                        }
                        WireMessage::ApplyEnd {
                            code,
                            transfer_id: current_transfer,
                            secrets,
                            ..
                        } => {
                            self.validate_pairing_code(
                                &code,
                                Some(&peer_device_id),
                                preamble.grant_id.as_deref(),
                            )?;
                            if current_transfer != transfer_id {
                                return Err("sync chunk transfer id mismatch".to_owned());
                            }
                            break secrets;
                        }
                        _ => return Err("unexpected message during sync chunk transfer".to_owned()),
                    }
                    let encrypted = read_frame(stream).await?;
                    let length = transport
                        .read_message(&encrypted, &mut payload)
                        .map_err(|error| format!("noise frame: {error}"))?;
                    next = Some(
                        serde_json::from_slice(&payload[..length])
                            .map_err(|error| error.to_string())?,
                    );
                };
                let entities = chunks
                    .into_values()
                    .map(ChunkedEntity::finish)
                    .collect::<Result<Vec<_>, _>>()?;
                let report = self.apply_entities_with_secrets(entities, secrets).await?;
                WireMessage::ApplyResponse { report }
            }
            WireMessage::HelloResponse { .. }
            | WireMessage::ManifestResponse { .. }
            | WireMessage::ApplyResponse { .. }
            | WireMessage::FetchResponse { .. }
            | WireMessage::ConnectionResponse { .. }
            | WireMessage::ApplyEnd { .. } => {
                return Err("unexpected sync response".to_owned());
            }
        };
        let response = serde_json::to_vec(&response).map_err(|error| error.to_string())?;
        let mut encrypted = vec![0_u8; response.len() + 64];
        let length = transport
            .write_message(&response, &mut encrypted)
            .map_err(|error| format!("noise frame: {error}"))?;
        write_frame(stream, &encrypted[..length]).await?;
        Ok(())
    }

    async fn send_hello(
        &self,
        address: &str,
        port: u16,
        code: &str,
        peer_device_id: Option<&str>,
        grant_id: Option<&str>,
    ) -> Result<DeviceAdvertisement, String> {
        let response = self
            .send_request(
                address,
                port,
                code,
                peer_device_id,
                grant_id,
                WireMessage::Hello {
                    endpoint: self.advertisement().ok(),
                    device_id: self.device_id.clone(),
                    display_name: self.display_name.clone(),
                    code: code.to_owned(),
                },
            )
            .await?;
        let WireMessage::HelloResponse { advertisement } = response else {
            return Err("peer returned an invalid hello response".to_owned());
        };
        if let Some(expected) = peer_device_id.filter(|value| !value.is_empty())
            && advertisement.device_id != expected
        {
            return Err(format!(
                "connected device {} does not match selected trusted device {}",
                advertisement.device_id, expected
            ));
        }
        Ok(advertisement)
    }

    async fn request_manifest(
        &self,
        address: &str,
        port: u16,
        code: &str,
        peer_device_id: Option<&str>,
        grant_id: Option<&str>,
        scopes: &[SyncScope],
    ) -> Result<SyncManifest, String> {
        match self
            .send_request(
                address,
                port,
                code,
                peer_device_id,
                grant_id,
                WireMessage::ManifestRequest {
                    device_id: self.device_id.clone(),
                    code: code.to_owned(),
                    scopes: scopes.to_vec(),
                },
            )
            .await?
        {
            WireMessage::ManifestResponse { manifest } => Ok(manifest),
            _ => Err("peer returned an invalid manifest response".to_owned()),
        }
    }

    async fn send_apply(
        &self,
        address: &str,
        port: u16,
        code: &str,
        peer_device_id: Option<&str>,
        grant_id: Option<&str>,
        entities: Vec<SyncEntityRecord>,
        progress_transfer_id: Option<&str>,
    ) -> Result<SyncReport, String> {
        let sent = entities.len();
        let mut stream = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            TcpStream::connect((address, port)),
        )
        .await
        .map_err(|_| "设备地址连接超时".to_owned())?
        .map_err(|error| error.to_string())?;
        let mut transport = self
            .open_initiator(&mut stream, code, peer_device_id, grant_id)
            .await?;
        self.send_entity_chunks(
            &mut stream,
            &mut transport,
            code,
            grant_id,
            entities,
            progress_transfer_id,
        )
        .await?;
        let encrypted = read_frame(&mut stream).await?;
        if let Some(error) = decode_wire_error(&encrypted) {
            return Err(format_wire_error(&error));
        }
        let mut payload = vec![0_u8; 65_535];
        let length = transport
            .read_message(&encrypted, &mut payload)
            .map_err(|error| format!("noise frame: {error}"))?;
        match serde_json::from_slice(&payload[..length]).map_err(|error| error.to_string())? {
            WireMessage::ApplyResponse { mut report } => {
                report.sent = sent;
                Ok(report)
            }
            _ => Err("peer returned an invalid apply response".to_owned()),
        }
    }

    async fn send_entity_chunks(
        &self,
        stream: &mut TcpStream,
        transport: &mut snow::TransportState,
        code: &str,
        grant_id: Option<&str>,
        entities: Vec<SyncEntityRecord>,
        progress_transfer_id: Option<&str>,
    ) -> Result<(), String> {
        let code = effective_wire_code(code, grant_id);
        let secrets = self.collect_sync_secrets(&entities).await;
        let transfer_id = Uuid::new_v4().to_string();
        let total_bytes = entities.iter().map(|entity| entity.byte_len).sum::<u64>();
        let total_chunks = entities
            .iter()
            .map(|entity| {
                entity.payload_json.as_deref().map_or(1, |payload| {
                    payload.len().div_ceil(WIRE_FRAME_PAYLOAD_BYTES) as u64
                })
            })
            .sum::<u64>();
        let mut metrics = TransferProgressMetrics {
            total_chunks,
            total_bytes,
            ..TransferProgressMetrics::default()
        };
        let mut last_reported_bytes = 0_u64;
        let mut last_reported_at = std::time::Instant::now();
        for entity in entities {
            if progress_transfer_id.is_some_and(|id| self.transfer_cancel_requested(id)) {
                return Err("同步任务已取消".to_owned());
            }
            let payload = entity
                .payload_json
                .clone()
                .map(|payload| payload.into_bytes());
            let chunk_count = payload
                .as_ref()
                .map(|payload| payload.len().div_ceil(WIRE_FRAME_PAYLOAD_BYTES) as u32)
                .unwrap_or(0);
            if chunk_count == 0 {
                self.send_encrypted(
                    stream,
                    transport,
                    &WireMessage::ApplyChunk {
                        device_id: self.device_id.clone(),
                        code: code.to_owned(),
                        transfer_id: transfer_id.clone(),
                        scope: entity.scope,
                        entity_kind: entity.entity_kind.clone(),
                        entity_id: entity.entity_id.clone(),
                        name: entity.name.clone(),
                        version: entity.version.clone(),
                        content_hash: entity.content_hash.clone(),
                        byte_len: entity.byte_len,
                        deleted: entity.deleted,
                        chunk_index: 0,
                        chunk_count: 0,
                        payload_base64: None,
                        total_chunks: Some(total_chunks),
                        total_bytes: Some(total_bytes),
                    },
                )
                .await?;
                metrics.completed_chunks = metrics.completed_chunks.saturating_add(1);
                if let Some(id) = progress_transfer_id {
                    metrics.completed_bytes =
                        metrics.completed_bytes.saturating_add(entity.byte_len);
                    if metrics.completed_bytes.saturating_sub(last_reported_bytes) >= 256 * 1024
                        || last_reported_at.elapsed() >= std::time::Duration::from_millis(250)
                    {
                        self.update_transfer_progress_metrics(id, metrics);
                        last_reported_bytes = metrics.completed_bytes;
                        last_reported_at = std::time::Instant::now();
                    }
                }
                continue;
            }
            for (chunk_index, chunk) in payload
                .expect("payload exists when chunk count is non-zero")
                .chunks(WIRE_FRAME_PAYLOAD_BYTES)
                .enumerate()
            {
                if progress_transfer_id.is_some_and(|id| self.transfer_cancel_requested(id)) {
                    return Err("同步任务已取消".to_owned());
                }
                self.send_encrypted(
                    stream,
                    transport,
                    &WireMessage::ApplyChunk {
                        device_id: self.device_id.clone(),
                        code: code.to_owned(),
                        transfer_id: transfer_id.clone(),
                        scope: entity.scope,
                        entity_kind: entity.entity_kind.clone(),
                        entity_id: entity.entity_id.clone(),
                        name: entity.name.clone(),
                        version: entity.version.clone(),
                        content_hash: entity.content_hash.clone(),
                        byte_len: entity.byte_len,
                        deleted: entity.deleted,
                        chunk_index: chunk_index as u32,
                        chunk_count,
                        payload_base64: Some(BASE64.encode(chunk)),
                        total_chunks: Some(total_chunks),
                        total_bytes: Some(total_bytes),
                    },
                )
                .await?;
                metrics.completed_chunks = metrics.completed_chunks.saturating_add(1);
                metrics.completed_bytes =
                    metrics.completed_bytes.saturating_add(chunk.len() as u64);
                if let Some(id) = progress_transfer_id {
                    if metrics.completed_bytes.saturating_sub(last_reported_bytes) >= 256 * 1024
                        || last_reported_at.elapsed() >= std::time::Duration::from_millis(250)
                    {
                        self.update_transfer_progress_metrics(id, metrics);
                        last_reported_bytes = metrics.completed_bytes;
                        last_reported_at = std::time::Instant::now();
                    }
                }
            }
        }
        if let Some(id) = progress_transfer_id {
            self.update_transfer_progress_metrics(id, metrics);
        }
        self.send_encrypted(
            stream,
            transport,
            &WireMessage::ApplyEnd {
                device_id: self.device_id.clone(),
                code: code.to_owned(),
                transfer_id,
                secrets,
            },
        )
        .await
    }

    async fn open_initiator(
        &self,
        stream: &mut TcpStream,
        code: &str,
        peer_device_id: Option<&str>,
        grant_id: Option<&str>,
    ) -> Result<snow::TransportState, String> {
        let code = effective_wire_code(code, grant_id);
        let preamble = serde_json::to_vec(&WirePreamble {
            protocol_version: PROTOCOL_VERSION.to_owned(),
            build_version: PROTOCOL_BUILD_VERSION.to_owned(),
            schema_version: PROTOCOL_SCHEMA_VERSION,
            device_id: self.device_id.clone(),
            code: code.to_owned(),
            grant_id: grant_id.map(str::to_owned),
        })
        .map_err(|error| error.to_string())?;
        write_frame(stream, &preamble).await?;
        let psk = self.connection_psk(code, peer_device_id, grant_id)?;
        let mut noise = self.build_initiator_psk(&psk)?;
        let mut frame = vec![0_u8; 65_535];
        let length = noise
            .write_message(&[], &mut frame)
            .map_err(|error| format!("noise handshake: {error}"))?;
        write_frame(stream, &frame[..length]).await?;
        let response = read_frame(stream).await?;
        if let Some(error) = decode_wire_error(&response) {
            return Err(format_wire_error(&error));
        }
        if response.starts_with(b"SYNC_UPGRADE_REQUIRED") {
            return Err("双方需要升级到 sync.v2".to_owned());
        }
        let mut payload = vec![0_u8; 65_535];
        noise
            .read_message(&response, &mut payload)
            .map_err(|error| format!("noise handshake: {error}"))?;
        if code.is_empty() {
            let remote = noise.get_remote_static().ok_or("missing remote identity")?;
            let devices = self
                .storage
                .list_sync_devices()
                .map_err(|e| e.to_string())?;
            let valid = devices.iter().any(|device| {
                device.trusted
                    && device.revoked_at.is_none()
                    && peer_device_id.is_none_or(|id| id == device.device_id)
                    && device.public_key == BASE64.encode(remote)
            });
            if !valid {
                return Err("trusted device identity changed; pair again".into());
            }
        }
        let length = noise
            .write_message(&[], &mut frame)
            .map_err(|error| format!("noise handshake: {error}"))?;
        write_frame(stream, &frame[..length]).await?;
        noise
            .into_transport_mode()
            .map_err(|error| format!("noise transport: {error}"))
    }

    fn connection_psk(
        &self,
        code: &str,
        peer_device_id: Option<&str>,
        grant_id: Option<&str>,
    ) -> Result<[u8; 32], String> {
        if let Some(grant_id) = grant_id.filter(|value| !value.is_empty()) {
            let state = self.state.lock().map_err(|error| error.to_string())?;
            let grant = state
                .grants
                .get(grant_id)
                .filter(|grant| grant.expires_at > now_seconds())
                .ok_or_else(|| "GRANT_EXPIRED: trusted connection grant expired".to_owned())?;
            if let Some(peer_device_id) = peer_device_id {
                if grant.peer_device_id != peer_device_id {
                    return Err("GRANT_PEER_MISMATCH: grant belongs to another device".to_owned());
                }
            }
            return Ok(trusted_pairing_psk(&self.device_id, &grant.peer_device_id));
        }
        if !code.is_empty() {
            return Ok(pairing_psk(code));
        }
        if let Some(peer_device_id) = peer_device_id.filter(|value| !value.is_empty()) {
            let trusted = self
                .storage
                .list_sync_devices()
                .map_err(|error| error.to_string())?
                .into_iter()
                .any(|device| {
                    device.device_id == peer_device_id
                        && device.trusted
                        && device.revoked_at.is_none()
                });
            if !trusted {
                return Err(format!(
                    "selected sync device {peer_device_id} is not trusted"
                ));
            }
            return Ok(trusted_pairing_psk(&self.device_id, peer_device_id));
        }
        let peers = self
            .storage
            .list_sync_devices()
            .map_err(|error| error.to_string())?
            .into_iter()
            .filter(|device| device.trusted && device.revoked_at.is_none())
            .collect::<Vec<_>>();
        if peers.len() != 1 {
            return Err("select a trusted sync device or enter a pairing code".to_owned());
        }
        Ok(trusted_pairing_psk(&self.device_id, &peers[0].device_id))
    }

    async fn send_encrypted(
        &self,
        stream: &mut TcpStream,
        transport: &mut snow::TransportState,
        message: &WireMessage,
    ) -> Result<(), String> {
        let encoded = serde_json::to_vec(message).map_err(|error| error.to_string())?;
        let mut encrypted = vec![0_u8; encoded.len() + 64];
        let length = transport
            .write_message(&encoded, &mut encrypted)
            .map_err(|error| format!("noise frame: {error}"))?;
        write_frame(stream, &encrypted[..length]).await
    }

    async fn request_entities(
        &self,
        address: &str,
        port: u16,
        code: &str,
        peer_device_id: Option<&str>,
        grant_id: Option<&str>,
        keys: Vec<RemoteEntityKey>,
        progress_transfer_id: Option<&str>,
    ) -> Result<(Vec<SyncEntityRecord>, Vec<SyncSecretEnvelope>), String> {
        let mut stream = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            TcpStream::connect((address, port)),
        )
        .await
        .map_err(|_| "设备地址连接超时".to_owned())?
        .map_err(|error| error.to_string())?;
        let mut transport = self
            .open_initiator(&mut stream, code, peer_device_id, grant_id)
            .await?;
        self.send_encrypted(
            &mut stream,
            &mut transport,
            &WireMessage::Fetch {
                device_id: self.device_id.clone(),
                code: effective_wire_code(code, grant_id).to_owned(),
                keys,
            },
        )
        .await?;
        let mut chunks = std::collections::BTreeMap::<String, ChunkedEntity>::new();
        let mut transfer = None;
        let mut metrics = TransferProgressMetrics::default();
        let mut last_reported_bytes = 0_u64;
        let mut last_reported_at = std::time::Instant::now();
        loop {
            if progress_transfer_id.is_some_and(|id| self.transfer_cancel_requested(id)) {
                return Err("同步任务已取消".to_owned());
            }
            let encrypted = read_frame(&mut stream).await?;
            if let Some(error) = decode_wire_error(&encrypted) {
                return Err(format_wire_error(&error));
            }
            let mut payload = vec![0_u8; 65_535];
            let length = transport
                .read_message(&encrypted, &mut payload)
                .map_err(|error| format!("noise frame: {error}"))?;
            let message = serde_json::from_slice::<WireMessage>(&payload[..length])
                .map_err(|error| error.to_string())?;
            match message {
                // Accept small responses from the original protocol while
                // current peers stream projects in bounded Noise frames.
                WireMessage::FetchResponse { entities, secrets } => return Ok((entities, secrets)),
                WireMessage::ApplyChunk {
                    transfer_id,
                    scope,
                    entity_kind,
                    entity_id,
                    name,
                    version,
                    content_hash,
                    byte_len,
                    deleted,
                    chunk_index,
                    chunk_count,
                    payload_base64,
                    total_chunks,
                    total_bytes,
                    ..
                } => {
                    if transfer.as_ref().is_some_and(|id| id != &transfer_id) {
                        return Err("sync chunk transfer id mismatch".to_owned());
                    }
                    transfer = Some(transfer_id);
                    let key = format!("{scope}/{entity_kind}/{entity_id}");
                    if let Some(total) = total_chunks {
                        metrics.total_chunks = total;
                    }
                    if let Some(total) = total_bytes {
                        metrics.total_bytes = total;
                    }
                    if total_chunks.is_none() && !chunks.contains_key(&key) {
                        metrics.total_chunks = metrics
                            .total_chunks
                            .saturating_add(chunk_count.max(1) as u64);
                        metrics.total_bytes = metrics.total_bytes.saturating_add(byte_len);
                    }
                    let chunk_bytes = payload_base64
                        .as_deref()
                        .map(|payload| {
                            BASE64
                                .decode(payload)
                                .map(|bytes| bytes.len() as u64)
                                .unwrap_or_default()
                        })
                        .unwrap_or(byte_len);
                    let entry = chunks.entry(key).or_insert_with(|| {
                        ChunkedEntity::new(
                            scope,
                            entity_kind,
                            entity_id,
                            name,
                            version,
                            content_hash,
                            byte_len,
                            deleted,
                            chunk_count,
                        )
                    });
                    entry.push(chunk_index, chunk_count, payload_base64)?;
                    metrics.completed_chunks = metrics.completed_chunks.saturating_add(1);
                    metrics.completed_bytes = metrics.completed_bytes.saturating_add(chunk_bytes);
                    if let Some(id) = progress_transfer_id {
                        if metrics.completed_bytes.saturating_sub(last_reported_bytes) >= 256 * 1024
                            || last_reported_at.elapsed() >= std::time::Duration::from_millis(250)
                        {
                            self.update_transfer_progress_metrics(id, metrics);
                            last_reported_bytes = metrics.completed_bytes;
                            last_reported_at = std::time::Instant::now();
                        }
                    }
                }
                WireMessage::ApplyEnd {
                    transfer_id,
                    secrets,
                    ..
                } => {
                    if transfer.as_ref().is_some_and(|id| id != &transfer_id) {
                        return Err("sync chunk transfer id mismatch".to_owned());
                    }
                    let entities = chunks
                        .into_values()
                        .map(ChunkedEntity::finish)
                        .collect::<Result<Vec<_>, _>>()?;
                    return Ok((entities, secrets));
                }
                _ => return Err("peer returned an invalid entity response".to_owned()),
            }
        }
    }

    async fn send_request(
        &self,
        address: &str,
        port: u16,
        code: &str,
        peer_device_id: Option<&str>,
        grant_id: Option<&str>,
        message: WireMessage,
    ) -> Result<WireMessage, String> {
        let mut stream = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            TcpStream::connect((address, port)),
        )
        .await
        .map_err(|_| "设备地址连接超时".to_owned())?
        .map_err(|error| error.to_string())?;
        let mut transport = self
            .open_initiator(&mut stream, code, peer_device_id, grant_id)
            .await?;
        let message = sanitize_wire_message_code(message, grant_id);
        self.send_encrypted(&mut stream, &mut transport, &message)
            .await?;
        let encrypted = read_frame(&mut stream).await?;
        if let Some(error) = decode_wire_error(&encrypted) {
            return Err(format_wire_error(&error));
        }
        let mut payload = vec![0_u8; 65_535];
        let length = transport
            .read_message(&encrypted, &mut payload)
            .map_err(|error| format!("noise frame: {error}"))?;
        serde_json::from_slice(&payload[..length]).map_err(|error| error.to_string())
    }

    async fn collect_sync_secrets(&self, entities: &[SyncEntityRecord]) -> Vec<SyncSecretEnvelope> {
        let mut envelopes = Vec::new();
        for entity in entities.iter().filter(|entity| {
            entity.scope == SyncScope::Models && entity.entity_kind == "model" && !entity.deleted
        }) {
            let Some(payload) = entity.payload_json.as_deref() else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<serde_json::Value>(payload) else {
                continue;
            };
            let Some(reference) = value
                .get("credentialRef")
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.is_empty())
            else {
                continue;
            };
            let Ok(Some(secret)) = self.secrets.get(reference).await else {
                continue;
            };
            envelopes.push(SyncSecretEnvelope {
                model_id: entity.entity_id.clone(),
                credential_ref: reference.to_owned(),
                value: secret.as_str().to_owned(),
            });
        }
        envelopes
    }

    async fn apply_entities_with_secrets(
        &self,
        entities: Vec<SyncEntityRecord>,
        secrets: Vec<SyncSecretEnvelope>,
    ) -> Result<SyncReport, String> {
        let mut report = apply_entities(&self.storage, entities)?;
        for envelope in secrets {
            if envelope.credential_ref.is_empty() || envelope.value.is_empty() {
                report.missing_credentials += 1;
                continue;
            }
            if let Err(error) = self
                .secrets
                .put(&envelope.credential_ref, SecretValue::new(envelope.value))
                .await
            {
                report.missing_credentials += 1;
                report.errors.push(format!(
                    "model {} credential unavailable: {error}",
                    envelope.model_id
                ));
            }
        }
        Ok(report)
    }

    fn validate_pairing_code(
        &self,
        code: &str,
        peer_device_id: Option<&str>,
        grant_id: Option<&str>,
    ) -> Result<(), String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "sync state unavailable".to_owned())?;
        // A grant is the result of the explicit phone approval flow and is
        // always authoritative.  Ignore any stale pairing code that a UI
        // form may have kept around; falling back to it would make a trusted
        // reconnect depend on an expired pairing session.
        if let Some(grant_id) = grant_id.filter(|id| !id.is_empty()) {
            let valid = state.grants.get(grant_id).is_some_and(|grant| {
                grant.expires_at > now_seconds()
                    && peer_device_id.is_none_or(|peer| grant.peer_device_id == peer)
            });
            if valid {
                return Ok(());
            }
            return Err("GRANT_EXPIRED: trusted connection grant is invalid or expired".to_owned());
        }
        if code.is_empty() {
            let trusted = peer_device_id
                .and_then(|device_id| {
                    self.storage
                        .list_sync_devices()
                        .ok()?
                        .into_iter()
                        .find(|device| device.device_id == device_id)
                })
                .is_some_and(|device| device.trusted && device.revoked_at.is_none());
            if trusted {
                return Ok(());
            }
            return Err("pairing code is required for an untrusted device".to_owned());
        }
        let expires = state
            .pairing_expires_at
            .ok_or("peer is not accepting pairing")?;
        if now_seconds() >= expires {
            return Err("pairing code expired".to_owned());
        }
        if let Some(expected) = state.pairing_code.as_deref() {
            if code != expected {
                state.pairing_attempts = state.pairing_attempts.saturating_add(1);
                if state.pairing_attempts >= renovel_sync::MAX_PAIRING_ATTEMPTS {
                    return Err("pairing code rate limit reached".to_owned());
                }
                return Err("pairing code does not match".to_owned());
            }
        }
        Ok(())
    }

    fn authorize_message(
        &self,
        peer: &str,
        grant_id: Option<&str>,
        message: &WireMessage,
    ) -> Result<(), String> {
        let state = self.state.lock().map_err(|_| "sync state unavailable")?;
        if grant_id.is_none() {
            // Compatibility for pre-v2 callers that already established a
            // trusted Noise identity and supplied an explicit endpoint.
            return Ok(());
        }
        let grant = grant_id
            .and_then(|id| state.grants.get(id))
            .filter(|grant| grant.peer_device_id == peer && grant.expires_at > now_seconds())
            .ok_or("GRANT_EXPIRED: trusted connection grant is invalid or expired")?;
        let allowed = match message {
            WireMessage::Hello { .. } => true,
            WireMessage::ManifestRequest { scopes, .. } => normalized_scopes(scopes)
                .iter()
                .all(|scope| grant.scopes.contains(scope)),
            WireMessage::Apply {
                entities, secrets, ..
            } => {
                grant.direction == SyncDirection::SendToPeer
                    && entities
                        .iter()
                        .all(|item| grant.scopes.contains(&item.scope))
                    && (secrets.is_empty() || grant.scopes.contains(&SyncScope::Models))
            }
            WireMessage::ApplyChunk { scope, .. } => {
                grant.direction == SyncDirection::SendToPeer && grant.scopes.contains(scope)
            }
            WireMessage::ApplyEnd { secrets, .. } => {
                grant.direction == SyncDirection::SendToPeer
                    && (secrets.is_empty() || grant.scopes.contains(&SyncScope::Models))
            }
            WireMessage::Fetch { keys, .. } => {
                grant.direction == SyncDirection::ReceiveFromPeer
                    && keys.iter().all(|item| grant.scopes.contains(&item.scope))
            }
            _ => false,
        };
        if allowed {
            Ok(())
        } else {
            Err("GRANT_SCOPE_MISMATCH: 方向或范围已改变，请重新连接".into())
        }
    }

    fn build_initiator_psk(&self, psk: &[u8; 32]) -> Result<HandshakeState, String> {
        Builder::new(noise_params())
            .local_private_key(&self.static_private)
            .map_err(|error| format!("noise identity: {error}"))?
            .psk(3, psk)
            .map_err(|error| format!("noise psk: {error}"))?
            .build_initiator()
            .map_err(|error| format!("noise initiator: {error}"))
    }

    fn build_responder_psk(&self, psk: &[u8; 32]) -> Result<HandshakeState, String> {
        Builder::new(noise_params())
            .local_private_key(&self.static_private)
            .map_err(|error| format!("noise identity: {error}"))?
            .psk(3, psk)
            .map_err(|error| format!("noise psk: {error}"))?
            .build_responder()
            .map_err(|error| format!("noise responder: {error}"))
    }

    fn start_mdns(
        self: &Arc<Self>,
        address: SocketAddr,
    ) -> Result<(Option<ServiceDaemon>, Option<JoinHandle<()>>), String> {
        let daemon = ServiceDaemon::new().map_err(|error| error.to_string())?;
        let instance = format!(
            "renovel-{}",
            self.device_id.chars().take(24).collect::<String>()
        );
        let host_name = format!("{instance}.local.");
        let fingerprint = sha256_hex(&self.static_public);
        let public_key = BASE64.encode(&self.static_public);
        let properties = [
            ("device_id", self.device_id.as_str()),
            ("display_name", self.display_name.as_str()),
            ("protocol", PROTOCOL_VERSION),
            ("fingerprint", fingerprint.as_str()),
            ("public_key", public_key.as_str()),
        ];
        let service = ServiceInfo::new(
            SERVICE_TYPE,
            &instance,
            &host_name,
            "",
            address.port(),
            &properties[..],
        )
        .map_err(|error| error.to_string())?
        .enable_addr_auto();
        daemon
            .register(service)
            .map_err(|error| error.to_string())?;
        let receiver = daemon
            .browse(SERVICE_TYPE)
            .map_err(|error| error.to_string())?;
        let coordinator = Arc::clone(self);
        let task = tokio::spawn(async move {
            while let Ok(event) = receiver.recv_async().await {
                match event {
                    ServiceEvent::ServiceResolved(service) => {
                        let Some(device_id) = service.get_property_val_str("device_id") else {
                            continue;
                        };
                        if device_id == coordinator.device_id {
                            continue;
                        }
                        let Some(host) = service
                            .get_addresses_v4()
                            .into_iter()
                            .next()
                            .map(|ip| ip.to_string())
                        else {
                            continue;
                        };
                        let advertisement = DeviceAdvertisement {
                            protocol_version: service
                                .get_property_val_str("protocol")
                                .unwrap_or(PROTOCOL_VERSION)
                                .to_owned(),
                            service_type: SERVICE_TYPE.to_owned(),
                            device_id: device_id.to_owned(),
                            display_name: service
                                .get_property_val_str("display_name")
                                .unwrap_or("RENovel")
                                .to_owned(),
                            host,
                            port: service.get_port(),
                            public_key_fingerprint: service
                                .get_property_val_str("fingerprint")
                                .unwrap_or_default()
                                .to_owned(),
                            public_key: service
                                .get_property_val_str("public_key")
                                .unwrap_or_default()
                                .to_owned(),
                            scopes: vec![
                                SyncScope::ProjectTemplates,
                                SyncScope::Models,
                                SyncScope::Projects,
                            ],
                        };
                        if let Ok(mut state) = coordinator.state.lock() {
                            state
                                .nearby_devices
                                .retain(|item| item.device_id != advertisement.device_id);
                            state.nearby_devices.push(advertisement);
                        }
                    }
                    ServiceEvent::ServiceRemoved(_, fullname) => {
                        if let Ok(mut state) = coordinator.state.lock() {
                            state.nearby_devices.retain(|item| {
                                !fullname.starts_with(&format!("renovel-{}.", item.device_id))
                            });
                        }
                    }
                    ServiceEvent::SearchStopped(_) => break,
                    ServiceEvent::SearchStarted(_) | ServiceEvent::ServiceFound(_, _) => {}
                    _ => {}
                }
            }
        });
        Ok((Some(daemon), Some(task)))
    }

    fn advertisement(&self) -> Result<DeviceAdvertisement, String> {
        let state = self
            .state
            .lock()
            .map_err(|_| "sync state unavailable".to_owned())?;
        let address = state
            .listener
            .ok_or_else(|| "sync listener is not running".to_owned())?;
        Ok(DeviceAdvertisement {
            protocol_version: PROTOCOL_VERSION.to_owned(),
            service_type: SERVICE_TYPE.to_owned(),
            device_id: self.device_id.clone(),
            display_name: self.display_name.clone(),
            host: address.ip().to_string(),
            port: address.port(),
            public_key_fingerprint: sha256_hex(&self.static_public),
            public_key: BASE64.encode(&self.static_public),
            scopes: vec![
                SyncScope::ProjectTemplates,
                SyncScope::Models,
                SyncScope::Projects,
            ],
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteEntityKey {
    scope: SyncScope,
    entity_kind: String,
    entity_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncSecretEnvelope {
    model_id: String,
    credential_ref: String,
    value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WirePreamble {
    #[serde(default)]
    protocol_version: String,
    #[serde(default)]
    build_version: String,
    #[serde(default)]
    schema_version: u32,
    device_id: String,
    code: String,
    #[serde(default)]
    grant_id: Option<String>,
}

struct ChunkedEntity {
    scope: SyncScope,
    entity_kind: String,
    entity_id: String,
    name: String,
    version: renovel_sync::SyncVersion,
    content_hash: String,
    byte_len: u64,
    deleted: bool,
    chunks: Vec<Option<Vec<u8>>>,
}

impl ChunkedEntity {
    fn new(
        scope: SyncScope,
        entity_kind: String,
        entity_id: String,
        name: String,
        version: renovel_sync::SyncVersion,
        content_hash: String,
        byte_len: u64,
        deleted: bool,
        chunk_count: u32,
    ) -> Self {
        Self {
            scope,
            entity_kind,
            entity_id,
            name,
            version,
            content_hash,
            byte_len,
            deleted,
            chunks: vec![None; chunk_count as usize],
        }
    }

    fn push(
        &mut self,
        chunk_index: u32,
        chunk_count: u32,
        payload_base64: Option<String>,
    ) -> Result<(), String> {
        if chunk_count == 0 {
            if chunk_index == 0 && payload_base64.is_none() && self.chunks.is_empty() {
                return Ok(());
            }
            return Err("invalid empty sync chunk".to_owned());
        }
        if chunk_count as usize != self.chunks.len() || chunk_index as usize >= self.chunks.len() {
            return Err("invalid sync chunk index".to_owned());
        }
        let bytes = payload_base64
            .map(|payload| BASE64.decode(payload).map_err(|error| error.to_string()))
            .transpose()?;
        self.chunks[chunk_index as usize] = Some(bytes.unwrap_or_default());
        Ok(())
    }

    fn finish(self) -> Result<SyncEntityRecord, String> {
        let payload_json = if self.chunks.is_empty() {
            None
        } else {
            let mut bytes = Vec::new();
            for chunk in self.chunks {
                bytes.extend(chunk.ok_or_else(|| "sync transfer is missing a chunk".to_owned())?);
            }
            let payload = String::from_utf8(bytes).map_err(|error| error.to_string())?;
            if payload.len() as u64 != self.byte_len
                || sha256_hex(payload.as_bytes()) != self.content_hash
            {
                return Err("sync payload checksum mismatch".to_owned());
            }
            Some(payload)
        };
        Ok(SyncEntityRecord {
            scope: self.scope,
            entity_kind: self.entity_kind,
            entity_id: self.entity_id,
            name: self.name,
            version: self.version,
            content_hash: self.content_hash,
            byte_len: self.byte_len,
            deleted: self.deleted,
            payload_json,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum WireMessage {
    ConnectionRequest {
        request_id: String,
        device_id: String,
        display_name: String,
        direction: SyncDirection,
        scopes: Vec<SyncScope>,
        expires_at: i64,
    },
    ConnectionResponse {
        request_id: String,
        accepted: bool,
        grant_id: Option<String>,
        expires_at: Option<i64>,
        advertisement: Option<DeviceAdvertisement>,
    },
    Hello {
        #[serde(default)]
        endpoint: Option<DeviceAdvertisement>,
        device_id: String,
        display_name: String,
        code: String,
    },
    HelloResponse {
        advertisement: DeviceAdvertisement,
    },
    ManifestRequest {
        device_id: String,
        code: String,
        scopes: Vec<SyncScope>,
    },
    ManifestResponse {
        manifest: SyncManifest,
    },
    Apply {
        device_id: String,
        code: String,
        entities: Vec<SyncEntityRecord>,
        secrets: Vec<SyncSecretEnvelope>,
    },
    ApplyResponse {
        report: SyncReport,
    },
    Fetch {
        device_id: String,
        code: String,
        keys: Vec<RemoteEntityKey>,
    },
    FetchResponse {
        entities: Vec<SyncEntityRecord>,
        secrets: Vec<SyncSecretEnvelope>,
    },
    ApplyChunk {
        device_id: String,
        code: String,
        transfer_id: String,
        scope: SyncScope,
        entity_kind: String,
        entity_id: String,
        name: String,
        version: renovel_sync::SyncVersion,
        content_hash: String,
        byte_len: u64,
        deleted: bool,
        chunk_index: u32,
        chunk_count: u32,
        payload_base64: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total_chunks: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total_bytes: Option<u64>,
    },
    ApplyEnd {
        device_id: String,
        code: String,
        transfer_id: String,
        secrets: Vec<SyncSecretEnvelope>,
    },
}

fn message_identity(message: &WireMessage) -> (String, String) {
    match message {
        WireMessage::Hello {
            device_id,
            display_name,
            ..
        } => (device_id.clone(), display_name.clone()),
        WireMessage::ManifestRequest { device_id, .. }
        | WireMessage::Apply { device_id, .. }
        | WireMessage::Fetch { device_id, .. }
        | WireMessage::ApplyChunk { device_id, .. }
        | WireMessage::ApplyEnd { device_id, .. } => (device_id.clone(), String::new()),
        WireMessage::HelloResponse { .. }
        | WireMessage::ManifestResponse { .. }
        | WireMessage::ApplyResponse { .. }
        | WireMessage::FetchResponse { .. }
        | WireMessage::ConnectionResponse { .. } => (String::new(), String::new()),
        WireMessage::ConnectionRequest {
            device_id,
            display_name,
            ..
        } => (device_id.clone(), display_name.clone()),
    }
}

async fn write_frame<W: AsyncWrite + Unpin>(writer: &mut W, bytes: &[u8]) -> Result<(), String> {
    let length = u32::try_from(bytes.len()).map_err(|_| "sync frame is too large".to_owned())?;
    if bytes.len() > MAX_FRAME_BYTES {
        return Err("sync frame is too large".to_owned());
    }
    writer
        .write_all(&length.to_be_bytes())
        .await
        .map_err(|error| error.to_string())?;
    writer
        .write_all(bytes)
        .await
        .map_err(|error| error.to_string())
}

fn effective_wire_code<'a>(code: &'a str, grant_id: Option<&str>) -> &'a str {
    if grant_id.is_some_and(|id| !id.is_empty()) {
        ""
    } else {
        code
    }
}

fn sanitize_wire_message_code(mut message: WireMessage, grant_id: Option<&str>) -> WireMessage {
    if grant_id.is_some_and(|id| !id.is_empty()) {
        match &mut message {
            WireMessage::Hello { code, .. }
            | WireMessage::ManifestRequest { code, .. }
            | WireMessage::Apply { code, .. }
            | WireMessage::Fetch { code, .. }
            | WireMessage::ApplyChunk { code, .. }
            | WireMessage::ApplyEnd { code, .. } => code.clear(),
            _ => {}
        }
    }
    message
}

fn wire_error_from_message(message: &str) -> SyncWireError {
    let (explicit_code, explicit_detail) = message
        .split_once(':')
        .map(|(code, detail)| (code.trim(), detail.trim()))
        .filter(|(code, _)| {
            code.chars()
                .all(|character| character.is_ascii_uppercase() || character == '_')
                && code.len() >= 3
        })
        .map_or((None, message.trim()), |(code, detail)| {
            (Some(code), detail)
        });
    let (code, detail) = if let Some(code) = explicit_code {
        (code, explicit_detail)
    } else {
        let lower = message.to_ascii_lowercase();
        let code = if lower.contains("protocol") || lower.contains("upgrade") {
            "PROTOCOL_UPGRADE_REQUIRED"
        } else if lower.contains("capability") || lower.contains("schema") {
            "CAPABILITY_MISMATCH"
        } else if lower.contains("grant") {
            "GRANT_INVALID"
        } else if lower.contains("pairing code") {
            "PAIRING_CODE_INVALID"
        } else if lower.contains("not trusted") || lower.contains("untrusted") {
            "UNTRUSTED_DEVICE"
        } else if lower.contains("identity") || lower.contains("public key") {
            "IDENTITY_MISMATCH"
        } else if lower.contains("noise") {
            "NOISE_HANDSHAKE_FAILED"
        } else {
            "SYNC_TRANSPORT_ERROR"
        };
        (code, message.trim())
    };
    let retryable = matches!(
        code,
        "DEVICE_OFFLINE"
            | "CONNECTION_REQUIRED"
            | "SYNC_TRANSPORT_ERROR"
            | "NOISE_HANDSHAKE_FAILED"
    );
    SyncWireError::new(code, detail, retryable)
}

fn error_code_from_message(message: &str) -> String {
    message
        .split_once(':')
        .map(|(code, _)| code.trim())
        .filter(|code| {
            code.len() >= 3
                && code
                    .chars()
                    .all(|character| character.is_ascii_uppercase() || character == '_')
        })
        .unwrap_or("SYNC_ERROR")
        .to_owned()
}

async fn write_wire_error<W: AsyncWrite + Unpin>(
    writer: &mut W,
    message: &str,
) -> Result<(), String> {
    let envelope = wire_error_from_message(message);
    let bytes = serde_json::to_vec(&envelope).map_err(|error| error.to_string())?;
    write_frame(writer, &bytes).await
}

fn decode_wire_error(bytes: &[u8]) -> Option<SyncWireError> {
    let envelope = serde_json::from_slice::<SyncWireError>(bytes).ok()?;
    if envelope.code.trim().is_empty() || envelope.message.trim().is_empty() {
        return None;
    }
    Some(envelope)
}

fn format_wire_error(error: &SyncWireError) -> String {
    format!("{}: {}", error.code, error.message)
}

async fn read_frame<R: AsyncRead + Unpin>(reader: &mut R) -> Result<Vec<u8>, String> {
    let mut header = [0_u8; 4];
    reader
        .read_exact(&mut header)
        .await
        .map_err(|error| error.to_string())?;
    let length = u32::from_be_bytes(header) as usize;
    if length > MAX_FRAME_BYTES {
        return Err("sync frame is too large".to_owned());
    }
    let mut bytes = vec![0_u8; length];
    reader
        .read_exact(&mut bytes)
        .await
        .map_err(|error| error.to_string())?;
    Ok(bytes)
}

fn noise_params() -> NoiseParams {
    NOISE_PATTERN
        .parse()
        .expect("Noise pattern is a compile-time constant")
}

fn pairing_psk(code: &str) -> [u8; 32] {
    let digest = sha2::Sha256::digest(format!("RENovel sync pairing v1:{code}").as_bytes());
    let mut psk = [0_u8; 32];
    psk.copy_from_slice(&digest);
    psk
}

fn trusted_pairing_psk(left: &str, right: &str) -> [u8; 32] {
    let (first, second) = if left <= right {
        (left, right)
    } else {
        (right, left)
    };
    let digest =
        sha2::Sha256::digest(format!("RENovel trusted sync v1:{first}:{second}").as_bytes());
    let mut psk = [0_u8; 32];
    psk.copy_from_slice(&digest);
    psk
}

fn trusted_psk(
    local_device_id: &str,
    peer_device_id: &str,
    storage: &Storage,
) -> Result<[u8; 32], String> {
    let trusted = storage
        .list_sync_devices()
        .map_err(|error| error.to_string())?
        .into_iter()
        .any(|device| {
            device.device_id == peer_device_id && device.trusted && device.revoked_at.is_none()
        });
    if !trusted {
        return Err("peer device is not trusted".to_owned());
    }
    Ok(trusted_pairing_psk(local_device_id, peer_device_id))
}

fn encode_identity(private: &[u8], public: &[u8]) -> String {
    private
        .iter()
        .chain(public)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn decode_identity(value: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    if value.len() != 128 || !value.is_ascii() {
        return None;
    }
    let bytes = (0..value.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&value[index..index + 2], 16).ok())
        .collect::<Option<Vec<_>>>()?;
    Some((bytes[..32].to_vec(), bytes[32..].to_vec()))
}

fn sync_advertised_host() -> IpAddr {
    if let Some(host) = env::var_os("RENOVEL_SYNC_HOST")
        .and_then(|value| value.into_string().ok())
        .and_then(|value| value.trim().parse::<IpAddr>().ok())
        .filter(|host| !host.is_unspecified())
    {
        return host;
    }

    // A UDP connect selects the interface used for the default route without
    // sending application data. This keeps the address shown to Android
    // usable while the TCP listener itself remains bound to all interfaces.
    if let Ok(socket) = StdUdpSocket::bind(("0.0.0.0", 0))
        && socket.connect(("8.8.8.8", 80)).is_ok()
        && let Ok(address) = socket.local_addr()
        && !address.ip().is_unspecified()
    {
        return address.ip();
    }

    IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
}

fn normalized_scopes(scopes: &[SyncScope]) -> Vec<SyncScope> {
    if scopes.is_empty() {
        // Older clients omitted the scope list. Keep that request safe and
        // useful by defaulting to project data; global templates and model
        // configuration require an explicit checkbox in the current UI.
        return vec![SyncScope::Projects];
    }
    let mut values = scopes.to_vec();
    values.sort();
    values.dedup();
    values
}

/// Project tombstones are durable storage history, but they are not current
/// projects a user can choose in the LAN sync center. Keep them available to
/// the storage catalog while excluding them from a project preview so a
/// deleted project cannot be shown as a selectable transfer.
fn omit_deleted_projects(mut manifest: SyncManifest) -> SyncManifest {
    manifest.items.retain(|item| {
        !(item.scope == SyncScope::Projects && item.entity_kind == "project" && item.deleted)
    });
    manifest
}

/// A preview describes only work that the selected direction can actually
/// apply. For project scope this also enforces the user-facing rule that a
/// send shows local projects that are missing or newer on the peer, while a
/// receive shows peer projects that are missing or newer locally. Other
/// scopes retain their existing delete support.
fn filter_preview_plan(plan: &mut SyncPlan) {
    let direction = plan.direction;
    plan.items.retain(|item| match (direction, item.action) {
        (SyncDirection::SendToPeer, SyncAction::Send)
        | (SyncDirection::ReceiveFromPeer, SyncAction::Receive) => true,
        (_, SyncAction::Delete) => {
            item.scope != SyncScope::Projects || item.entity_kind != "project"
        }
        _ => false,
    });
}

fn validate_sync_plan(
    plan: &SyncPlan,
    direction: SyncDirection,
    scopes: &[SyncScope],
) -> Result<(), String> {
    if plan.protocol_version != PROTOCOL_VERSION {
        return Err("sync plan uses an unsupported protocol".to_owned());
    }
    if plan.direction != direction {
        return Err("sync plan direction does not match the request".to_owned());
    }
    if plan.items.iter().any(|item| !scopes.contains(&item.scope)) {
        return Err("sync plan contains an item outside the selected scope".to_owned());
    }
    Ok(())
}

fn manifest_from_records(
    device_id: &str,
    scopes: &[SyncScope],
    records: &[SyncEntityRecord],
    issues: Vec<SyncManifestIssue>,
) -> SyncManifest {
    SyncManifest {
        protocol_version: PROTOCOL_VERSION.to_owned(),
        device_id: device_id.to_owned(),
        scopes: scopes.to_vec(),
        items: records
            .iter()
            .map(|record| SyncManifestItem {
                scope: record.scope,
                entity_kind: record.entity_kind.clone(),
                entity_id: record.entity_id.clone(),
                name: record.name.clone(),
                version: record.version.clone(),
                content_hash: record.content_hash.clone(),
                byte_len: record.byte_len,
                deleted: record.deleted,
                dependencies: Vec::new(),
                sync_key: record
                    .payload_json
                    .as_deref()
                    .and_then(|payload| serde_json::from_str::<serde_json::Value>(payload).ok())
                    .and_then(|value| {
                        value
                            .get("syncKey")
                            .and_then(|value| value.as_str())
                            .map(str::to_owned)
                    }),
                source_hash: record
                    .payload_json
                    .as_deref()
                    .and_then(|payload| serde_json::from_str::<serde_json::Value>(payload).ok())
                    .and_then(|value| {
                        value
                            .get("sourceHash")
                            .and_then(|value| value.as_str())
                            .map(str::to_owned)
                    }),
                chapter_count: record
                    .payload_json
                    .as_deref()
                    .and_then(|payload| serde_json::from_str::<serde_json::Value>(payload).ok())
                    .and_then(|value| value.get("chapterCount").and_then(|value| value.as_i64())),
            })
            .collect(),
        issues,
    }
}

fn apply_entities(
    storage: &Storage,
    entities: Vec<SyncEntityRecord>,
) -> Result<SyncReport, String> {
    let mut report = SyncReport::default();
    report.transfer_id = Some(Uuid::new_v4().to_string());
    for entity in entities {
        if entity.deleted {
            report.deleted += 1;
        } else {
            report.received += 1;
        }
        if let Err(error) = storage.apply_sync_entity(&entity) {
            report.errors.push(format!("{}: {error}", entity.name));
            if entity.scope == SyncScope::Projects && entity.entity_kind == "project" {
                report.projects.push(SyncProjectResult {
                    project_id: entity.entity_id.clone(),
                    project_name: entity.name.clone(),
                    status: "failed".into(),
                    error_code: Some("PROJECT_IMPORT_FAILED".into()),
                    ..Default::default()
                });
            }
        } else if entity.scope == SyncScope::Projects
            && entity.entity_kind == "project"
            && !entity.deleted
        {
            let metadata = entity
                .payload_json
                .as_deref()
                .and_then(|value| serde_json::from_str::<serde_json::Value>(value).ok());
            report.projects.push(SyncProjectResult {
                project_id: entity.entity_id.clone(),
                project_name: entity.name.clone(),
                chapter_count: metadata
                    .as_ref()
                    .and_then(|value| value.get("chapterCount"))
                    .and_then(|value| value.as_i64())
                    .unwrap_or(0),
                rewritten_chapter_count: metadata
                    .as_ref()
                    .and_then(|value| value.get("rewrittenChapterCount"))
                    .and_then(|value| value.as_i64())
                    .unwrap_or(0),
                source_hash: metadata
                    .as_ref()
                    .and_then(|value| value.get("sourceHash"))
                    .and_then(|value| value.as_str())
                    .map(str::to_owned),
                split_revision: metadata
                    .as_ref()
                    .and_then(|value| value.get("splitRevision"))
                    .and_then(|value| value.as_i64()),
                status: "imported".into(),
                error_code: None,
            });
        }
    }
    if let Some(error) = report.errors.first() {
        let code = report
            .projects
            .iter()
            .find(|project| project.status == "failed")
            .and_then(|project| project.error_code.as_deref())
            .unwrap_or("SYNC_IMPORT_FAILED");
        return Err(format!(
            "{code}: {}",
            error.chars().take(512).collect::<String>()
        ));
    }
    Ok(report)
}

pub async fn sync_state(State(state): State<crate::AppState>) -> impl IntoResponse {
    let Some(coordinator) = state.sync else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "LAN sync is only available on native hosts"})),
        )
            .into_response();
    };
    match coordinator.state() {
        Ok(value) => (StatusCode::OK, Json(value)).into_response(),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": error})),
        )
            .into_response(),
    }
}

pub async fn sync_list_devices(State(state): State<crate::AppState>) -> impl IntoResponse {
    let Some(coordinator) = state.sync else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "LAN sync is only available on native hosts"})),
        )
            .into_response();
    };
    match coordinator.state() {
        Ok(value) => (
            StatusCode::OK,
            Json(json!({"nearby": value.nearby_devices, "trusted": value.devices})),
        )
            .into_response(),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": error})),
        )
            .into_response(),
    }
}

pub async fn sync_start(State(state): State<crate::AppState>) -> impl IntoResponse {
    let Some(coordinator) = state.sync else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "LAN sync is only available on native hosts"})),
        )
            .into_response();
    };
    match coordinator.start().await {
        Ok(value) => (StatusCode::OK, Json(value)).into_response(),
        Err(error) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"error": error})),
        )
            .into_response(),
    }
}

pub async fn sync_stop(State(state): State<crate::AppState>) -> impl IntoResponse {
    let Some(coordinator) = state.sync else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "LAN sync is only available on native hosts"})),
        )
            .into_response();
    };
    match coordinator.stop() {
        Ok(value) => (StatusCode::OK, Json(value)).into_response(),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": error})),
        )
            .into_response(),
    }
}

pub async fn sync_cancel(State(state): State<crate::AppState>) -> impl IntoResponse {
    sync_stop(State(state)).await
}

pub async fn sync_pair(
    State(state): State<crate::AppState>,
    Json(request): Json<SyncPairRequest>,
) -> impl IntoResponse {
    let Some(coordinator) = state.sync else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "LAN sync is only available on native hosts"})),
        )
            .into_response();
    };
    match coordinator.pair(&request).await {
        Ok(value) => (StatusCode::OK, Json(json!({"peer": value}))).into_response(),
        Err(error) => (StatusCode::BAD_REQUEST, Json(json!({"error": error}))).into_response(),
    }
}

pub async fn sync_connect(
    State(state): State<crate::AppState>,
    Json(request): Json<SyncConnectRequest>,
) -> impl IntoResponse {
    let Some(coordinator) = state.sync else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error":"LAN sync is only available on native hosts"})),
        )
            .into_response();
    };
    match coordinator.connect(&request).await {
        Ok(value) => (StatusCode::OK, Json(value)).into_response(),
        Err(error) => (StatusCode::BAD_REQUEST, Json(json!({"error":error}))).into_response(),
    }
}

pub async fn sync_connection_requests(State(state): State<crate::AppState>) -> impl IntoResponse {
    let Some(coordinator) = state.sync else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error":"LAN sync is only available on native hosts"})),
        )
            .into_response();
    };
    match coordinator.state() {
        Ok(value) => (
            StatusCode::OK,
            Json(json!({"requests": value.pending_connection_requests})),
        )
            .into_response(),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":error})),
        )
            .into_response(),
    }
}

pub async fn sync_decide_connection(
    State(state): State<crate::AppState>,
    Path(request_id): Path<String>,
    Json(request): Json<SyncConnectionDecisionRequest>,
) -> impl IntoResponse {
    let Some(coordinator) = state.sync else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error":"LAN sync is only available on native hosts"})),
        )
            .into_response();
    };
    match coordinator.decide_connection(&request_id, request.accept) {
        Ok(value) => (StatusCode::OK, Json(value)).into_response(),
        Err(error) => (StatusCode::NOT_FOUND, Json(json!({"error":error}))).into_response(),
    }
}

pub async fn sync_preview(
    State(state): State<crate::AppState>,
    Json(request): Json<SyncPreviewRequest>,
) -> impl IntoResponse {
    let Some(coordinator) = state.sync else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "LAN sync is only available on native hosts"})),
        )
            .into_response();
    };
    match coordinator.preview(&request).await {
        Ok(value) => (StatusCode::OK, Json(value)).into_response(),
        Err(error) => (StatusCode::BAD_REQUEST, Json(json!({"error": error}))).into_response(),
    }
}

pub async fn sync_execute(
    State(state): State<crate::AppState>,
    Json(request): Json<SyncExecuteRequest>,
) -> impl IntoResponse {
    let Some(coordinator) = state.sync else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "LAN sync is only available on native hosts"})),
        )
            .into_response();
    };
    match coordinator.execute(&request).await {
        Ok(value) => (StatusCode::OK, Json(value)).into_response(),
        Err(error) => (StatusCode::BAD_REQUEST, Json(json!({"error": error}))).into_response(),
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SyncTransferEventsQuery {
    #[serde(default)]
    pub after_seq: i64,
}

pub async fn sync_transfer_state(
    State(state): State<crate::AppState>,
    Path(transfer_id): Path<String>,
) -> impl IntoResponse {
    let Some(coordinator) = state.sync else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "LAN sync is only available on native hosts"})),
        )
            .into_response();
    };
    match coordinator.storage.get_sync_transfer(&transfer_id) {
        Ok(record) => (StatusCode::OK, Json(sync_transfer_payload(record))).into_response(),
        Err(renovel_storage::StorageError::NotFound { .. }) => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "sync transfer not found", "errorCode": "TRANSFER_NOT_FOUND"})),
        )
            .into_response(),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": error.to_string(), "errorCode": "TRANSFER_STATE_FAILED"})),
        )
            .into_response(),
    }
}

pub async fn sync_transfer_events(
    State(state): State<crate::AppState>,
    Path(transfer_id): Path<String>,
    Query(query): Query<SyncTransferEventsQuery>,
) -> impl IntoResponse {
    let Some(coordinator) = state.sync else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "LAN sync is only available on native hosts"})),
        )
            .into_response();
    };
    match coordinator
        .storage
        .list_sync_transfer_events(&transfer_id, query.after_seq, 250)
    {
        Ok(events) => {
            let next_seq = events
                .last()
                .map(|event| event.seq)
                .unwrap_or(query.after_seq.max(0));
            let events = events
                .into_iter()
                .map(sync_transfer_event_view)
                .collect::<Vec<_>>();
            (
                StatusCode::OK,
                Json(json!({"events": events, "nextSeq": next_seq})),
            )
                .into_response()
        }
        Err(renovel_storage::StorageError::NotFound { .. }) => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "sync transfer not found", "errorCode": "TRANSFER_NOT_FOUND"})),
        )
            .into_response(),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": error.to_string(), "errorCode": "TRANSFER_EVENTS_FAILED"})),
        )
            .into_response(),
    }
}

pub async fn sync_transfer_cancel(
    State(state): State<crate::AppState>,
    Path(transfer_id): Path<String>,
) -> impl IntoResponse {
    let Some(coordinator) = state.sync else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "LAN sync is only available on native hosts"})),
        )
            .into_response();
    };
    match coordinator.storage.cancel_sync_transfer(&transfer_id) {
        Ok(()) => {
            coordinator.record_transfer_event(
                &transfer_id,
                json!({
                    "time": now_seconds(),
                    "phase": "transfer",
                    "status": "cancel_requested",
                    "completed": 0,
                    "total": 1,
                    "message": "已请求取消同步任务"
                }),
            );
            match coordinator.storage.get_sync_transfer(&transfer_id) {
                Ok(record) => (StatusCode::OK, Json(sync_transfer_payload(record))).into_response(),
                Err(error) => (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"error": error.to_string(), "errorCode": "TRANSFER_STATE_FAILED"})),
                )
                    .into_response(),
            }
        }
        Err(renovel_storage::StorageError::NotFound { .. }) => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "sync transfer not found", "errorCode": "TRANSFER_NOT_FOUND"})),
        )
            .into_response(),
        Err(error) => (
            StatusCode::CONFLICT,
            Json(json!({"error": error.to_string(), "errorCode": "TRANSFER_CANCEL_FAILED"})),
        )
            .into_response(),
    }
}

pub async fn sync_revoke(
    State(state): State<crate::AppState>,
    Path(device_id): Path<String>,
) -> impl IntoResponse {
    let Some(coordinator) = state.sync else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "LAN sync is only available on native hosts"})),
        )
            .into_response();
    };
    match coordinator.storage.revoke_sync_device(&device_id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": error.to_string()})),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use renovel_providers::{SecretStore, SecretValue};
    use tempfile::TempDir;

    use super::*;

    fn storage() -> (TempDir, Arc<Storage>) {
        let directory = TempDir::new().expect("sync directory");
        let storage = Storage::open(
            directory.path().join("renovel.db"),
            directory.path().join("blobs"),
        )
        .expect("sync storage");
        (directory, Arc::new(storage))
    }

    #[test]
    fn selected_trusted_peer_resolves_multiple_devices() {
        let (_directory, storage) = storage();
        let coordinator = SyncCoordinator::new(storage.clone(), "Desktop").expect("coordinator");
        storage
            .upsert_sync_device("peer-a", "Android A", "public-a", "fingerprint-a", true)
            .expect("peer a");
        storage
            .upsert_sync_device("peer-b", "Android B", "public-b", "fingerprint-b", true)
            .expect("peer b");

        assert!(coordinator.connection_psk("", None, None).is_err());
        assert!(coordinator.connection_psk("", Some("peer-b"), None).is_ok());

        storage.revoke_sync_device("peer-b").expect("revoke peer b");
        assert!(
            coordinator
                .connection_psk("", Some("peer-b"), None)
                .is_err()
        );
    }

    #[test]
    fn trusted_endpoint_precedes_stale_manual_endpoint() {
        let (_directory, storage) = storage();
        let coordinator = SyncCoordinator::new(storage.clone(), "Desktop").expect("coordinator");
        storage
            .upsert_sync_device("peer", "Android", "public", "fingerprint", true)
            .expect("peer");
        storage
            .update_sync_endpoint("peer", "10.0.0.12", 43447)
            .expect("endpoint");
        assert_eq!(
            coordinator
                .resolve_endpoint(Some("peer"), "192.0.2.99", 9)
                .expect("endpoint"),
            ("10.0.0.12".to_owned(), 43447)
        );
    }

    #[test]
    fn project_preview_keeps_only_directional_live_items() {
        let version = renovel_sync::SyncVersion::new(1, 1, "device");
        let item = |action| renovel_sync::SyncPlanItem {
            scope: SyncScope::Projects,
            entity_kind: "project".to_owned(),
            entity_id: "project".to_owned(),
            peer_entity_id: None,
            name: "project".to_owned(),
            action,
            local_version: Some(version.clone()),
            peer_version: None,
            reason: String::new(),
        };
        let mut send = SyncPlan {
            protocol_version: PROTOCOL_VERSION.to_owned(),
            direction: SyncDirection::SendToPeer,
            items: vec![
                item(SyncAction::Send),
                item(SyncAction::SkipPeerNewer),
                item(SyncAction::Delete),
            ],
        };
        filter_preview_plan(&mut send);
        assert_eq!(send.items.len(), 1);
        assert_eq!(send.items[0].action, SyncAction::Send);

        let mut receive = SyncPlan {
            protocol_version: PROTOCOL_VERSION.to_owned(),
            direction: SyncDirection::ReceiveFromPeer,
            items: vec![item(SyncAction::Receive), item(SyncAction::SkipPeerNewer)],
        };
        filter_preview_plan(&mut receive);
        assert_eq!(receive.items.len(), 1);
        assert_eq!(receive.items[0].action, SyncAction::Receive);
    }

    #[test]
    fn manifest_carries_catalog_issues_without_making_them_executable() {
        let issue = SyncManifestIssue {
            scope: SyncScope::Projects,
            entity_kind: "project".to_owned(),
            entity_id: "project-with-missing-blob".to_owned(),
            name: "损坏项目".to_owned(),
            code: "SYNC_PROJECT_BLOB_MISSING".to_owned(),
            message: "project blob abc is missing from the blob store".to_owned(),
        };
        let manifest =
            manifest_from_records("device", &[SyncScope::Projects], &[], vec![issue.clone()]);
        assert!(manifest.items.is_empty());
        assert_eq!(manifest.issues, vec![issue]);
        let encoded = serde_json::to_value(&manifest).expect("manifest JSON");
        assert_eq!(encoded["issues"][0]["code"], "SYNC_PROJECT_BLOB_MISSING");
    }

    #[test]
    fn empty_sync_entities_use_a_valid_zero_chunk() {
        let mut entity = ChunkedEntity::new(
            SyncScope::Projects,
            "project".to_owned(),
            Uuid::new_v4().to_string(),
            "deleted project".to_owned(),
            renovel_sync::SyncVersion {
                updated_at_ms: 0,
                logical_counter: 0,
                device_id: "test".to_owned(),
            },
            sha256_hex(b""),
            0,
            true,
            0,
        );
        entity
            .push(0, 0, None)
            .expect("zero chunk is valid for an empty entity");
        assert!(
            entity
                .finish()
                .expect("finish empty entity")
                .payload_json
                .is_none()
        );
    }

    #[tokio::test]
    async fn two_native_hosts_pair_and_sync_both_directions() {
        let (_left_dir, left_storage) = storage();
        let (_right_dir, right_storage) = storage();
        let large_model_config =
            serde_json::json!({ "temperature": 0.2, "largePrompt": "x".repeat(80_000) })
                .to_string();
        left_storage
            .create_model("mock", "left-model", "Left", &large_model_config)
            .expect("left model");
        right_storage
            .create_model("mock", "right-model", "Right", "{}")
            .expect("right model");
        let (_template, _) = left_storage
            .create_template_with_revision(
                "Left template",
                None,
                br#"{"schemaVersion":2,"name":"Left template","systemPrompt":"left"}"#,
            )
            .expect("left template");

        let left = Arc::new(
            SyncCoordinator::new(left_storage.clone(), "Desktop".to_owned())
                .expect("left coordinator"),
        );
        let right = Arc::new(
            SyncCoordinator::new(right_storage.clone(), "Android".to_owned())
                .expect("right coordinator"),
        );
        left.start().await.expect("left start");
        right.start().await.expect("right start");
        assert!(left.state.lock().expect("left state lock").mdns.is_none());
        assert!(right.state.lock().expect("right state lock").mdns.is_none());
        let right_state = right.state().expect("right state");
        let right_port = right_state.port.expect("right port");
        let right_code = right_state.pairing_code.expect("right code");

        let wrong_pair = left
            .pair(&SyncPairRequest {
                address: "127.0.0.1".to_owned(),
                port: right_port,
                code: "000000".to_owned(),
            })
            .await;
        assert!(wrong_pair.is_err());

        let peer = left
            .pair(&SyncPairRequest {
                address: "127.0.0.1".to_owned(),
                port: right_port,
                code: right_code,
            })
            .await
            .expect("pair");
        assert_eq!(peer.display_name, "Android");
        let peer_device_id = peer.device_id.clone();
        let left_device_id = left.state().expect("left state").device_id;
        left_storage
            .revoke_sync_device(&peer_device_id)
            .expect("revoke local peer");
        right_storage
            .revoke_sync_device(&left_device_id)
            .expect("revoke remote peer");
        left.pair(&SyncPairRequest {
            address: "127.0.0.1".to_owned(),
            port: right_port,
            code: right.state().expect("state").pairing_code.expect("code"),
        })
        .await
        .expect("re-pair revoked devices");
        assert!(
            left_storage
                .list_sync_devices()
                .expect("left devices")
                .iter()
                .any(|device| device.device_id == peer_device_id && device.trusted)
        );
        assert!(
            right_storage
                .list_sync_devices()
                .expect("right devices")
                .iter()
                .any(|device| device.device_id == left_device_id && device.trusted)
        );

        left.preview(&SyncPreviewRequest {
            address: "127.0.0.1".to_owned(),
            port: right_port,
            code: None,
            peer_device_id: None,
            grant_id: None,
            direction: SyncDirection::SendToPeer,
            scopes: vec![SyncScope::Models],
        })
        .await
        .expect("trusted connection without a code");

        left_storage
            .upsert_sync_device(
                "extra-peer",
                "Another device",
                "public-extra",
                "fingerprint-extra",
                true,
            )
            .expect("extra peer");
        left.preview(&SyncPreviewRequest {
            address: "127.0.0.1".to_owned(),
            port: right_port,
            code: None,
            peer_device_id: Some(peer_device_id.clone()),
            grant_id: None,
            direction: SyncDirection::SendToPeer,
            scopes: vec![SyncScope::Models],
        })
        .await
        .expect("selected trusted connection with multiple devices");

        let preview = left
            .preview(&SyncPreviewRequest {
                address: "127.0.0.1".to_owned(),
                port: right_port,
                code: Some(right.state().expect("state").pairing_code.expect("code")),
                peer_device_id: None,
                grant_id: None,
                direction: SyncDirection::SendToPeer,
                scopes: vec![SyncScope::Models, SyncScope::ProjectTemplates],
            })
            .await
            .expect("preview");
        assert!(
            preview
                .plan
                .items
                .iter()
                .any(|item| item.action == SyncAction::Send)
        );
        left.execute(&SyncExecuteRequest {
            address: "127.0.0.1".to_owned(),
            port: right_port,
            code: Some(right.state().expect("state").pairing_code.expect("code")),
            peer_device_id: None,
            grant_id: None,
            direction: SyncDirection::SendToPeer,
            scopes: vec![SyncScope::Models, SyncScope::ProjectTemplates],
            plan: preview.plan,
        })
        .await
        .expect("left to right");
        assert!(
            right_storage
                .list_sync_entities(&[SyncScope::Models, SyncScope::ProjectTemplates])
                .expect("right catalog")
                .iter()
                .any(|item| item.name == "Left")
        );
        // Create the peer placeholder first so its logical version is older,
        // matching the real partial-transfer recovery case.
        let existing_peer_project = right_storage
            .create_project("完整项目")
            .expect("existing peer project");
        let peer_source = right_storage
            .create_source(existing_peer_project.id)
            .expect("peer source");
        let peer_revision = right_storage
            .append_source_revision(
                peer_source.id,
                0,
                "第一章\n完整章节内容".as_bytes(),
                "UTF-8",
            )
            .expect("peer source revision");
        right_storage
            .append_split_revision(
                peer_source.id,
                peer_revision.revision,
                "peer-split",
                "{}",
                br#"{"nodes":[{"kind":"chapter","chapter_index":0}],"chapter_count":1}"#,
                1,
                1,
            )
            .expect("peer split revision");
        right_storage
            .list_sync_entities(&[SyncScope::Projects])
            .expect("catalog existing peer project");
        let project = left_storage.create_project("完整项目").expect("project");
        let source = left_storage
            .create_source(project.id)
            .expect("project source");
        let source_revision = left_storage
            .append_source_revision(
                source.id,
                0,
                "第一章
完整章节内容"
                    .as_bytes(),
                "UTF-8",
            )
            .expect("project source revision");
        let split_json = serde_json::json!({
            "nodes": [{
                "kind": "chapter",
                "title": "第一章",
                "text": "第一章
        完整章节内容",
                "byte_start": 0,
                "byte_end": 26,
                "chapter_index": 0,
                "rule": "test",
                "score": 100,
            }],
            "chapter_count": 1,
            "volume_count": 0,
        })
        .to_string();
        left_storage
            .append_split_revision(
                source.id,
                source_revision.revision,
                "sync-project-split",
                "{}",
                split_json.as_bytes(),
                1,
                1,
            )
            .expect("project split revision");
        let project_preview = left
            .preview(&SyncPreviewRequest {
                address: "127.0.0.1".to_owned(),
                port: right_port,
                code: Some(right.state().expect("state").pairing_code.expect("code")),
                peer_device_id: None,
                grant_id: None,
                direction: SyncDirection::SendToPeer,
                scopes: vec![SyncScope::Projects],
            })
            .await
            .expect("project preview");
        left.execute(&SyncExecuteRequest {
            address: "127.0.0.1".to_owned(),
            port: right_port,
            code: Some(right.state().expect("state").pairing_code.expect("code")),
            peer_device_id: None,
            grant_id: None,
            direction: SyncDirection::SendToPeer,
            scopes: vec![SyncScope::Projects],
            plan: project_preview.plan,
        })
        .await
        .expect("project transfer");
        assert_eq!(
            right_storage
                .get_project(existing_peer_project.id)
                .expect("synced project")
                .name,
            "完整项目"
        );
        assert_eq!(
            right_storage.list_projects().expect("peer projects").len(),
            1
        );
        let received_source = right_storage
            .get_source_for_project(existing_peer_project.id)
            .expect("synced source");
        assert_eq!(
            right_storage
                .read_source_revision_text(received_source.id, 1)
                .expect("synced source text"),
            "第一章
完整章节内容"
        );
        assert_eq!(
            right_storage
                .get_split_revision(received_source.id, 1)
                .expect("synced split")
                .chapter_count,
            1
        );
        let left_state = left.state().expect("left state");
        let left_port = left_state.port.expect("left port");

        let receive_project = left_storage
            .create_project("从电脑接收项目")
            .expect("receive project");
        let receive_source = left_storage
            .create_source(receive_project.id)
            .expect("receive source");
        left_storage
            .append_source_revision(
                receive_source.id,
                0,
                "桌面端完整项目数据".as_bytes(),
                "UTF-8",
            )
            .expect("receive source revision");
        let receive_preview = right
            .preview(&SyncPreviewRequest {
                address: "127.0.0.1".to_owned(),
                port: left_port,
                code: None,
                peer_device_id: None,
                grant_id: None,
                direction: SyncDirection::ReceiveFromPeer,
                scopes: vec![SyncScope::Projects],
            })
            .await
            .expect("receive preview");
        assert!(
            receive_preview
                .plan
                .items
                .iter()
                .any(|item| item.name == "从电脑接收项目" && item.action == SyncAction::Receive)
        );
        right
            .execute(&SyncExecuteRequest {
                address: "127.0.0.1".to_owned(),
                port: left_port,
                code: None,
                peer_device_id: None,
                grant_id: None,
                direction: SyncDirection::ReceiveFromPeer,
                scopes: vec![SyncScope::Projects],
                plan: receive_preview.plan,
            })
            .await
            .expect("receive project transfer");
        assert_eq!(
            right_storage
                .get_project(receive_project.id)
                .expect("received project")
                .name,
            "从电脑接收项目"
        );
        let received_source = right_storage
            .get_source_for_project(receive_project.id)
            .expect("received source");
        assert_eq!(
            right_storage
                .read_source_revision_text(received_source.id, 1)
                .expect("received source text"),
            "桌面端完整项目数据"
        );

        let left_code = left_state.pairing_code.expect("left code");
        let reverse_model = right_storage
            .create_model("mock", "reverse-model", "Reverse", "{}")
            .expect("reverse model");
        assert_eq!(reverse_model.display_name, "Reverse");
        let reverse_preview = right
            .preview(&SyncPreviewRequest {
                address: "127.0.0.1".to_owned(),
                port: left_port,
                code: Some(left_code.clone()),
                peer_device_id: None,
                grant_id: None,
                direction: SyncDirection::SendToPeer,
                scopes: vec![SyncScope::Models],
            })
            .await
            .expect("reverse preview");
        right
            .execute(&SyncExecuteRequest {
                address: "127.0.0.1".to_owned(),
                port: left_port,
                code: Some(left_code),
                peer_device_id: None,
                grant_id: None,
                direction: SyncDirection::SendToPeer,
                scopes: vec![SyncScope::Models],
                plan: reverse_preview.plan,
            })
            .await
            .expect("right to left");
        assert!(
            left_storage
                .list_sync_entities(&[SyncScope::Models])
                .expect("left catalog")
                .iter()
                .any(|item| item.name == "Reverse")
        );
        let left_device_id = left.state().expect("left state").device_id;
        right_storage
            .revoke_sync_device(&left_device_id)
            .expect("revoke left");
        let revoked = left
            .preview(&SyncPreviewRequest {
                address: "127.0.0.1".to_owned(),
                port: right_port,
                code: None,
                peer_device_id: None,
                grant_id: None,
                direction: SyncDirection::SendToPeer,
                scopes: vec![SyncScope::Models],
            })
            .await;
        assert!(revoked.is_err());
        left.stop().expect("left stop");
        right.stop().expect("right stop");
    }

    #[tokio::test]
    async fn trusted_connection_requires_phone_decision_and_returns_grant() {
        let (_left_dir, left_storage) = storage();
        let (_right_dir, right_storage) = storage();
        let left = Arc::new(SyncCoordinator::new(left_storage.clone(), "Desktop").expect("left"));
        let right =
            Arc::new(SyncCoordinator::new(right_storage.clone(), "Android").expect("right"));
        left.start().await.expect("left start");
        right.start().await.expect("right start");
        let right_port = right.state().expect("right state").port.expect("port");
        let right_code = right
            .state()
            .expect("right state")
            .pairing_code
            .expect("code");
        left.pair(&SyncPairRequest {
            address: "127.0.0.1".into(),
            port: right_port,
            code: right_code,
        })
        .await
        .expect("pair");
        let left_device_id = left.state().expect("left state").device_id;
        let right_device_id = right.state().expect("right state").device_id;
        right
            .pair(&SyncPairRequest {
                address: "127.0.0.1".into(),
                port: left.state().expect("left state").port.expect("port"),
                code: left
                    .state()
                    .expect("left state")
                    .pairing_code
                    .expect("code"),
            })
            .await
            .expect("reverse pair");
        let request = SyncConnectRequest {
            peer_device_id: right_device_id.clone(),
            address: None,
            port: None,
            direction: SyncDirection::SendToPeer,
            scopes: vec![SyncScope::Projects],
        };
        let pending = tokio::spawn({
            let left = Arc::clone(&left);
            async move { left.connect(&request).await }
        });
        let mut request_id = None;
        for _ in 0..20 {
            request_id = right
                .state()
                .expect("state")
                .pending_connection_requests
                .first()
                .map(|item| item.request_id.clone());
            if request_id.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        let request_id = request_id.expect("pending request");
        right.decide_connection(&request_id, true).expect("allow");
        let response = pending.await.expect("join").expect("connect");
        assert!(response.accepted);
        assert!(response.grant_id.is_some());
        assert_eq!(
            left.storage
                .list_sync_devices()
                .expect("devices")
                .iter()
                .find(|item| item.device_id == right_device_id)
                .and_then(|item| item.last_port),
            Some(right_port)
        );
        assert_eq!(left_device_id.len(), 32);
    }

    #[tokio::test]
    async fn trusted_grant_ignores_stale_pairing_form_and_reuses_endpoint() {
        let (_left_dir, left_storage) = storage();
        let (_right_dir, right_storage) = storage();
        let left = Arc::new(SyncCoordinator::new(left_storage.clone(), "Desktop").expect("left"));
        let right =
            Arc::new(SyncCoordinator::new(right_storage.clone(), "Android").expect("right"));
        left.start().await.expect("left start");
        right.start().await.expect("right start");
        let right_state = right.state().expect("right state");
        let right_port = right_state.port.expect("right port");
        left.pair(&SyncPairRequest {
            address: "127.0.0.1".into(),
            port: right_port,
            code: right_state.pairing_code.expect("right code"),
        })
        .await
        .expect("pair left");
        let left_state = left.state().expect("left state");
        right
            .pair(&SyncPairRequest {
                address: "127.0.0.1".into(),
                port: left_state.port.expect("left port"),
                code: left_state.pairing_code.expect("left code"),
            })
            .await
            .expect("pair right");

        let peer_device_id = right.state().expect("right state").device_id;
        let request = SyncConnectRequest {
            peer_device_id: peer_device_id.clone(),
            address: Some("192.0.2.99".into()),
            port: Some(9),
            direction: SyncDirection::SendToPeer,
            scopes: vec![SyncScope::Projects],
        };
        let pending = tokio::spawn({
            let left = Arc::clone(&left);
            async move { left.connect(&request).await }
        });
        let request_id = loop {
            if let Some(request) = right
                .state()
                .expect("state")
                .pending_connection_requests
                .first()
            {
                break request.request_id.clone();
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        };
        right.decide_connection(&request_id, true).expect("allow");
        let response = pending.await.expect("join").expect("connect");
        let grant_id = response.grant_id.expect("grant");

        for _ in 0..2 {
            let preview = left
                .preview(&SyncPreviewRequest {
                    // These values are intentionally stale.  The trusted
                    // endpoint and grant must win over the form contents.
                    address: "192.0.2.99".into(),
                    port: 9,
                    code: Some("000000".into()),
                    peer_device_id: Some(peer_device_id.clone()),
                    grant_id: Some(grant_id.clone()),
                    direction: SyncDirection::SendToPeer,
                    scopes: vec![SyncScope::Projects],
                })
                .await
                .expect("trusted preview");
            assert_eq!(preview.peer.device_id, peer_device_id);
        }
        left.stop().expect("left stop");
        right.stop().expect("right stop");
    }

    #[test]
    fn structured_transport_errors_are_actionable_and_round_trip() {
        let error = wire_error_from_message("GRANT_SCOPE_MISMATCH: 方向或范围已改变，请重新连接");
        assert_eq!(error.code, "GRANT_SCOPE_MISMATCH");
        assert!(!error.retryable);
        assert_eq!(error.protocol_version, PROTOCOL_VERSION);
        let encoded = serde_json::to_vec(&error).expect("error json");
        let decoded = decode_wire_error(&encoded).expect("error envelope");
        assert_eq!(
            format_wire_error(&decoded),
            "GRANT_SCOPE_MISMATCH: 方向或范围已改变，请重新连接"
        );
    }

    #[tokio::test]
    async fn model_api_key_stays_out_of_manifest_and_arrives_in_secret_store() {
        let (_left_dir, left_storage) = storage();
        let (_right_dir, right_storage) = storage();
        let left_secrets = Arc::new(PlatformSecretStore::default());
        let right_secrets = Arc::new(PlatformSecretStore::default());
        let record = left_storage
            .create_model_with_connection(
                "mock",
                "secret-model",
                "Secret model",
                "{}",
                Some("credential-secret-model"),
            )
            .expect("model");
        left_secrets
            .put("credential-secret-model", SecretValue::new("api-key-value"))
            .await
            .expect("secret");
        let left = Arc::new(
            SyncCoordinator::with_secrets(
                left_storage.clone(),
                Arc::clone(&left_secrets),
                "Desktop".to_owned(),
            )
            .expect("left coordinator"),
        );
        let right = Arc::new(
            SyncCoordinator::with_secrets(
                right_storage.clone(),
                Arc::clone(&right_secrets),
                "Android".to_owned(),
            )
            .expect("right coordinator"),
        );
        left.start().await.expect("left start");
        right.start().await.expect("right start");
        let right_state = right.state().expect("right state");
        let peer = left
            .pair(&SyncPairRequest {
                address: "127.0.0.1".to_owned(),
                port: right_state.port.expect("port"),
                code: right_state.pairing_code.expect("code"),
            })
            .await
            .expect("pair");
        let preview = left
            .preview(&SyncPreviewRequest {
                address: "127.0.0.1".to_owned(),
                port: peer.port,
                code: Some(right.state().expect("state").pairing_code.expect("code")),
                peer_device_id: None,
                grant_id: None,
                direction: SyncDirection::SendToPeer,
                scopes: vec![SyncScope::Models],
            })
            .await
            .expect("preview");
        let manifest_model = preview
            .manifest
            .items
            .iter()
            .find(|item| item.entity_id == record.model.id.to_string());
        assert!(manifest_model.is_none(), "peer starts empty");
        left.execute(&SyncExecuteRequest {
            address: "127.0.0.1".to_owned(),
            port: peer.port,
            code: Some(right.state().expect("state").pairing_code.expect("code")),
            peer_device_id: None,
            grant_id: None,
            direction: SyncDirection::SendToPeer,
            scopes: vec![SyncScope::Models],
            plan: preview.plan,
        })
        .await
        .expect("execute");
        assert_eq!(
            right_secrets
                .get("credential-secret-model")
                .await
                .expect("secret lookup")
                .expect("secret")
                .as_str(),
            "api-key-value"
        );
        let payload = right_storage
            .list_sync_entities(&[SyncScope::Models])
            .expect("catalog")
            .into_iter()
            .find(|item| item.entity_id == record.model.id.to_string())
            .expect("model entity")
            .payload_json
            .expect("payload");
        assert!(!payload.contains("api-key-value"));
        left.stop().expect("left stop");
        right.stop().expect("right stop");
    }
}
