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
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use renovel_providers::{PlatformSecretStore, SecretStore, SecretValue};
use renovel_storage::{Storage, SyncEntityRecord};
use renovel_sync::{
    DeviceAdvertisement, PROTOCOL_VERSION, SERVICE_TYPE, SyncAction, SyncDirection, SyncManifest,
    SyncManifestItem, SyncPlan, SyncProjectResult, SyncReport, SyncScope, compare_manifests,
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
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncExecuteResponse {
    pub peer: DeviceAdvertisement,
    pub report: SyncReport,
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
        Ok(SyncStateView {
            protocol_version: PROTOCOL_VERSION.to_owned(),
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
        for port in preferred
            .into_iter()
            .chain(std::iter::once(derived))
            .chain(derived.saturating_add(1)..derived.saturating_add(16))
        {
            if let Ok(candidate) = TcpListener::bind(("0.0.0.0", port)).await {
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
        let (mdns, mdns_task) = self.start_mdns(address).unwrap_or((None, None));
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
        let mut endpoints = Vec::new();
        if let (Some(host), Some(port)) = (
            request.address.clone().or(device.last_host),
            request.port.or(device.last_port),
        ) {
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
        Ok(SyncPreviewResponse {
            peer,
            manifest: peer_manifest,
            plan,
        })
    }

    pub async fn execute(
        &self,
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
            .collect::<Vec<_>>();
        let manifest_json =
            serde_json::to_string(&request.plan).map_err(|error| error.to_string())?;
        let transfer_id = self
            .storage
            .begin_sync_transfer(&peer.device_id, request.direction.as_str(), &manifest_json)
            .map_err(|error| error.to_string())?;
        let outcome: Result<SyncReport, String> = match request.direction {
            SyncDirection::SendToPeer => {
                async {
                    let local = self
                        .storage
                        .list_sync_entities(&scopes)
                        .map_err(|error| error.to_string())?;
                    let ids = actions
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
                                && let Some(item) = actions.iter().find(|item| {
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
                    self.send_apply(
                        &address,
                        port,
                        code,
                        request.peer_device_id.as_deref(),
                        request.grant_id.as_deref(),
                        entities,
                    )
                    .await
                }
                .await
            }
            SyncDirection::ReceiveFromPeer => {
                async {
                    let keys = actions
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
                            &address,
                            port,
                            code,
                            request.peer_device_id.as_deref(),
                            request.grant_id.as_deref(),
                            keys,
                        )
                        .await?;
                    let mut entities = entities;
                    for entity in &mut entities {
                        if let Some(item) = actions.iter().find(|item| {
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
        let mut report = match outcome {
            Ok(report) => report,
            Err(error) => {
                let _ =
                    self.storage
                        .update_sync_transfer(&transfer_id, "failed", r#"{"chunks":[]}"#);
                return Err(error);
            }
        };
        report.transfer_id = Some(transfer_id.clone());
        self.storage
            .update_sync_transfer(&transfer_id, "completed", r#"{"chunks":[]}"#)
            .map_err(|error| error.to_string())?;
        Ok(SyncExecuteResponse { peer, report })
    }

    fn manifest(
        &self,
        scopes: &[SyncScope],
    ) -> Result<SyncManifest, renovel_storage::StorageError> {
        let records = self.storage.list_sync_entities(scopes)?;
        Ok(manifest_from_records(&self.device_id, scopes, &records))
    }

    fn resolve_endpoint(
        &self,
        peer_device_id: Option<&str>,
        address: &str,
        port: u16,
    ) -> Result<(String, u16), String> {
        if !address.trim().is_empty() && port != 0 {
            return Ok((address.to_owned(), port));
        }
        let peer = peer_device_id
            .ok_or_else(|| "peer device is required when no endpoint is supplied".to_owned())?;
        let device = self
            .storage
            .list_sync_devices()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|item| item.device_id == peer)
            .ok_or_else(|| "trusted device endpoint is unavailable".to_owned())?;
        match (device.last_host, device.last_port) {
            (Some(host), Some(port)) => Ok((host, port)),
            _ => self
                .state
                .lock()
                .map_err(|_| "sync state unavailable".to_owned())?
                .nearby_devices
                .iter()
                .find(|item| item.device_id == peer)
                .map(|item| (item.host.clone(), item.port))
                .ok_or_else(|| {
                    "trusted device endpoint is unavailable; discover it or pair again".to_owned()
                }),
        }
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
        let remote_host = stream
            .peer_addr()
            .map_err(|e| e.to_string())?
            .ip()
            .to_string();
        let mut stream = stream;
        let preamble = serde_json::from_slice::<WirePreamble>(&read_frame(&mut stream).await?)
            .map_err(|error| error.to_string())?;
        if preamble.protocol_version != PROTOCOL_VERSION {
            write_frame(
                &mut stream,
                b"SYNC_UPGRADE_REQUIRED: both devices must upgrade to sync.v2",
            )
            .await?;
            return Err("SYNC_UPGRADE_REQUIRED".to_owned());
        }
        self.validate_pairing_code(&preamble.code, Some(&preamble.device_id), None)?;
        let psk = if preamble.code.is_empty() {
            trusted_psk(&self.device_id, &preamble.device_id, &self.storage)?
        } else {
            pairing_psk(&preamble.code)
        };
        let mut noise = self.build_responder_psk(&psk)?;
        let first = read_frame(&mut stream).await?;
        let mut payload = vec![0_u8; MAX_FRAME_BYTES.min(65_535)];
        noise
            .read_message(&first, &mut payload)
            .map_err(|error| format!("noise handshake: {error}"))?;
        let mut handshake_frame = vec![0_u8; 65_535];
        let length = noise
            .write_message(&[], &mut handshake_frame)
            .map_err(|error| format!("noise handshake: {error}"))?;
        write_frame(&mut stream, &handshake_frame[..length]).await?;
        let third = read_frame(&mut stream).await?;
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
        let encrypted = read_frame(&mut stream).await?;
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
        if preamble.code.is_empty() {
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
                if !code.is_empty() {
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
                if !code.is_empty() {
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
                if !code.is_empty() {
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
                if !code.is_empty() {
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
                self.send_entity_chunks(&mut stream, &mut transport, &code, entities)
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
                if !code.is_empty() {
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
                    if preamble.code.is_empty() {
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
                    let encrypted = read_frame(&mut stream).await?;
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
        write_frame(&mut stream, &encrypted[..length]).await?;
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
        self.send_entity_chunks(&mut stream, &mut transport, code, entities)
            .await?;
        let encrypted = read_frame(&mut stream).await?;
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
        entities: Vec<SyncEntityRecord>,
    ) -> Result<(), String> {
        let secrets = self.collect_sync_secrets(&entities).await;
        let transfer_id = Uuid::new_v4().to_string();
        for entity in entities {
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
                    },
                )
                .await?;
                continue;
            }
            for (chunk_index, chunk) in payload
                .expect("payload exists when chunk count is non-zero")
                .chunks(WIRE_FRAME_PAYLOAD_BYTES)
                .enumerate()
            {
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
                    },
                )
                .await?;
            }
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
        let preamble = serde_json::to_vec(&WirePreamble {
            protocol_version: PROTOCOL_VERSION.to_owned(),
            device_id: self.device_id.clone(),
            code: code.to_owned(),
            grant_id: grant_id.map(str::to_owned),
        })
        .map_err(|error| error.to_string())?;
        write_frame(stream, &preamble).await?;
        let psk = self.connection_psk(code, peer_device_id)?;
        let mut noise = self.build_initiator_psk(&psk)?;
        let mut frame = vec![0_u8; 65_535];
        let length = noise
            .write_message(&[], &mut frame)
            .map_err(|error| format!("noise handshake: {error}"))?;
        write_frame(stream, &frame[..length]).await?;
        let response = read_frame(stream).await?;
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

    fn connection_psk(&self, code: &str, peer_device_id: Option<&str>) -> Result<[u8; 32], String> {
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
                code: code.to_owned(),
                keys,
            },
        )
        .await?;
        let mut chunks = std::collections::BTreeMap::<String, ChunkedEntity>::new();
        let mut transfer = None;
        loop {
            let encrypted = read_frame(&mut stream).await?;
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
                    ..
                } => {
                    if transfer.as_ref().is_some_and(|id| id != &transfer_id) {
                        return Err("sync chunk transfer id mismatch".to_owned());
                    }
                    transfer = Some(transfer_id);
                    let key = format!("{scope}/{entity_kind}/{entity_id}");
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
        self.send_encrypted(&mut stream, &mut transport, &message)
            .await?;
        let encrypted = read_frame(&mut stream).await?;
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
        if code.is_empty() {
            if let (Some(grant_id), Some(peer_device_id)) =
                (grant_id.filter(|id| !id.is_empty()), peer_device_id)
            {
                let valid = state.grants.get(grant_id).is_some_and(|grant| {
                    grant.peer_device_id == peer_device_id && grant.expires_at > now_seconds()
                });
                if valid {
                    return Ok(());
                }
            }
            let trusted = peer_device_id
                .and_then(|device_id| {
                    self.storage
                        .list_sync_devices()
                        .ok()?
                        .into_iter()
                        .find(|device| device.device_id == device_id)
                })
                .is_some_and(|device| device.trusted && device.revoked_at.is_none());
            if trusted && grant_id.is_none() {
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
            .ok_or("CONNECTION_REQUIRED: 请点击连接并等待对端确认")?;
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

        assert!(coordinator.connection_psk("", None).is_err());
        assert!(coordinator.connection_psk("", Some("peer-b")).is_ok());

        storage.revoke_sync_device("peer-b").expect("revoke peer b");
        assert!(coordinator.connection_psk("", Some("peer-b")).is_err());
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
