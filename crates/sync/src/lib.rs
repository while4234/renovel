//! Shared, transport-neutral contracts and reconciliation rules for local
//! RENovel device synchronization.
//!
//! The crate deliberately does not know about SQLite, Tauri, Android, or
//! HTTP. Hosts provide manifests and payloads and use the deterministic plan
//! produced here before committing any data.

use std::{
    cmp::Ordering,
    collections::BTreeMap,
    fmt,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;

pub const PROTOCOL_VERSION: &str = "sync.v2";
/// Monotonic schema version for the framed LAN sync handshake.
///
/// Keep this separate from `PROTOCOL_VERSION`: a compatible build may keep
/// the wire protocol name while adding optional fields, whereas a schema
/// change must produce an actionable upgrade error.
pub const PROTOCOL_SCHEMA_VERSION: u32 = 2;
/// Build identifier advertised by native hosts during the handshake.
pub const PROTOCOL_BUILD_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const SERVICE_TYPE: &str = "_renovel-sync._tcp.local.";
pub const PAIRING_CODE_TTL_SECONDS: i64 = 5 * 60;
pub const MAX_PAIRING_ATTEMPTS: u32 = 5;
pub const CHUNK_SIZE_BYTES: usize = 1024 * 1024;
pub const INTERNAL_HELLO_PATH: &str = "/sync/v1/hello";
pub const INTERNAL_SESSION_PATH: &str = "/sync/v1/session";
pub const INTERNAL_MANIFEST_PATH: &str = "/sync/v1/manifest";
pub const INTERNAL_TRANSFERS_PATH: &str = "/sync/v1/transfers";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncScope {
    ProjectTemplates,
    Models,
    Projects,
}

impl SyncScope {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ProjectTemplates => "project_templates",
            Self::Models => "models",
            Self::Projects => "projects",
        }
    }
}

impl SyncDirection {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SendToPeer => "send_to_peer",
            Self::ReceiveFromPeer => "receive_from_peer",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncDirection {
    SendToPeer,
    ReceiveFromPeer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncAction {
    Send,
    Receive,
    Unchanged,
    SkipPeerNewer,
    Conflict,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncVersion {
    pub updated_at_ms: i64,
    pub logical_counter: u64,
    pub device_id: String,
}

impl SyncVersion {
    pub fn new(updated_at_ms: i64, logical_counter: u64, device_id: impl Into<String>) -> Self {
        Self {
            updated_at_ms,
            logical_counter,
            device_id: device_id.into(),
        }
    }

    pub fn now(device_id: impl Into<String>, logical_counter: u64) -> Self {
        let updated_at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis().min(i64::MAX as u128) as i64)
            .unwrap_or_default();
        Self::new(updated_at_ms, logical_counter, device_id)
    }
}

impl Ord for SyncVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        self.updated_at_ms
            .cmp(&other.updated_at_ms)
            .then_with(|| self.logical_counter.cmp(&other.logical_counter))
            .then_with(|| self.device_id.cmp(&other.device_id))
    }
}

impl PartialOrd for SyncVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAdvertisement {
    pub protocol_version: String,
    pub service_type: String,
    pub device_id: String,
    pub display_name: String,
    pub host: String,
    pub port: u16,
    pub public_key_fingerprint: String,
    #[serde(default)]
    pub public_key: String,
    pub scopes: Vec<SyncScope>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingSession {
    pub session_id: String,
    pub peer_device_id: String,
    pub code_expires_at: i64,
    pub attempts: u32,
    pub confirmed: bool,
}

impl PairingSession {
    pub fn new(peer_device_id: impl Into<String>, now_seconds: i64) -> Self {
        Self {
            session_id: Uuid::new_v4().to_string(),
            peer_device_id: peer_device_id.into(),
            code_expires_at: now_seconds + PAIRING_CODE_TTL_SECONDS,
            attempts: 0,
            confirmed: false,
        }
    }

    pub fn expired(&self, now_seconds: i64) -> bool {
        now_seconds >= self.code_expires_at
    }

    pub fn can_attempt(&self, now_seconds: i64) -> bool {
        !self.expired(now_seconds) && self.attempts < MAX_PAIRING_ATTEMPTS
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncManifestItem {
    pub scope: SyncScope,
    pub entity_kind: String,
    pub entity_id: String,
    pub name: String,
    pub version: SyncVersion,
    pub content_hash: String,
    pub byte_len: u64,
    pub deleted: bool,
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chapter_count: Option<i64>,
}

/// A catalog item that could not be materialized into a transferable
/// manifest entry.  The issue is carried with the manifest so a preview can
/// continue for healthy projects while identifying the exact damaged item.
/// Messages must never contain source text, prompts, credentials, or keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncManifestIssue {
    pub scope: SyncScope,
    pub entity_kind: String,
    pub entity_id: String,
    pub name: String,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncManifest {
    pub protocol_version: String,
    pub device_id: String,
    pub scopes: Vec<SyncScope>,
    pub items: Vec<SyncManifestItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<SyncManifestIssue>,
}

impl SyncManifest {
    pub fn empty(device_id: impl Into<String>, scopes: Vec<SyncScope>) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION.to_owned(),
            device_id: device_id.into(),
            scopes,
            items: Vec::new(),
            issues: Vec::new(),
        }
    }

    pub fn by_key(&self) -> BTreeMap<(SyncScope, String, String), &SyncManifestItem> {
        self.items
            .iter()
            .map(|item| {
                (
                    (item.scope, item.entity_kind.clone(), item.entity_id.clone()),
                    item,
                )
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPlanItem {
    pub scope: SyncScope,
    pub entity_kind: String,
    pub entity_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer_entity_id: Option<String>,
    pub name: String,
    pub action: SyncAction,
    pub local_version: Option<SyncVersion>,
    pub peer_version: Option<SyncVersion>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPlan {
    pub protocol_version: String,
    pub direction: SyncDirection,
    pub items: Vec<SyncPlanItem>,
}

impl SyncPlan {
    pub fn counts(&self) -> SyncPlanCounts {
        let mut counts = SyncPlanCounts::default();
        for item in &self.items {
            match item.action {
                SyncAction::Send => counts.send += 1,
                SyncAction::Receive => counts.receive += 1,
                SyncAction::Unchanged => counts.unchanged += 1,
                SyncAction::SkipPeerNewer => counts.skip_peer_newer += 1,
                SyncAction::Conflict => counts.conflict += 1,
                SyncAction::Delete => counts.delete += 1,
            }
        }
        counts
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPlanCounts {
    pub send: usize,
    pub receive: usize,
    pub unchanged: usize,
    pub skip_peer_newer: usize,
    pub conflict: usize,
    pub delete: usize,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub transfer_id: Option<String>,
    pub sent: usize,
    pub received: usize,
    pub unchanged: usize,
    pub skipped_peer_newer: usize,
    pub deleted: usize,
    pub missing_credentials: usize,
    pub resumed_chunks: usize,
    pub errors: Vec<String>,
    #[serde(default)]
    pub projects: Vec<SyncProjectResult>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncProjectResult {
    pub project_id: String,
    pub project_name: String,
    pub chapter_count: i64,
    pub rewritten_chapter_count: i64,
    pub source_hash: Option<String>,
    pub split_revision: Option<i64>,
    pub status: String,
    pub error_code: Option<String>,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SyncError {
    #[error("unsupported sync protocol {0}")]
    UnsupportedProtocol(String),
    #[error("pairing session expired or rate limited")]
    PairingUnavailable,
    #[error("peer device is not trusted")]
    UntrustedDevice,
    #[error("project {0} is running and cannot be synchronized")]
    ProjectRunning(String),
    #[error("sync item {0} has invalid content hash")]
    InvalidContentHash(String),
    #[error("sync item {0} has an unresolved dependency")]
    MissingDependency(String),
    #[error("sync transport failed: {0}")]
    Transport(String),
    #[error("sync storage failed: {0}")]
    Storage(String),
}

/// A machine-readable error exchanged by native sync peers.
///
/// The envelope is intentionally transport-neutral so desktop and Android
/// clients can display the same actionable error even when the TCP peer has
/// to close the connection after reporting it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncWireError {
    pub code: String,
    pub message: String,
    pub retryable: bool,
    pub protocol_version: String,
    pub build_version: String,
    pub schema_version: u32,
}

impl SyncWireError {
    pub fn new(code: impl Into<String>, message: impl Into<String>, retryable: bool) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            retryable,
            protocol_version: PROTOCOL_VERSION.to_owned(),
            build_version: PROTOCOL_BUILD_VERSION.to_owned(),
            schema_version: PROTOCOL_SCHEMA_VERSION,
        }
    }
}

pub fn compare_manifests(
    local: &SyncManifest,
    peer: &SyncManifest,
    direction: SyncDirection,
) -> Result<SyncPlan, SyncError> {
    if local.protocol_version != PROTOCOL_VERSION {
        return Err(SyncError::UnsupportedProtocol(
            local.protocol_version.clone(),
        ));
    }
    if peer.protocol_version != PROTOCOL_VERSION {
        return Err(SyncError::UnsupportedProtocol(
            peer.protocol_version.clone(),
        ));
    }

    let local_items = local.by_key();
    let peer_items = peer.by_key();
    let mut pairs = Vec::new();
    let mut local_used = std::collections::BTreeSet::new();
    let mut peer_used = std::collections::BTreeSet::new();
    let mut ambiguous_keys = std::collections::BTreeSet::new();
    for key in local_items
        .keys()
        .filter(|key| peer_items.contains_key(*key))
    {
        local_used.insert(key.clone());
        peer_used.insert(key.clone());
        pairs.push((
            local_items.get(key).copied(),
            peer_items.get(key).copied(),
            key.2.clone(),
            Some(key.2.clone()),
        ));
    }
    for (local_key, local_item) in &local_items {
        if local_used.contains(local_key) {
            continue;
        }
        let candidates = peer_items
            .iter()
            .filter(|(peer_key, peer_item)| {
                !peer_used.contains(*peer_key)
                    && peer_key.0 == local_key.0
                    && peer_key.1 == local_key.1
                    && normalized_name(&peer_item.name) == normalized_name(&local_item.name)
                    && identity_compatible(local_item, peer_item)
            })
            .collect::<Vec<_>>();
        if candidates.is_empty() {
            let same_name = peer_items
                .iter()
                .filter(|(peer_key, peer_item)| {
                    !peer_used.contains(*peer_key)
                        && peer_key.0 == local_key.0
                        && peer_key.1 == local_key.1
                        && normalized_name(&peer_item.name) == normalized_name(&local_item.name)
                })
                .map(|(peer_key, _)| peer_key.clone())
                .collect::<Vec<_>>();
            if !same_name.is_empty() {
                ambiguous_keys.insert(local_key.clone());
                ambiguous_keys.extend(same_name);
            }
        }
        if candidates.len() == 1 {
            let (peer_key, peer_item) = candidates[0];
            local_used.insert(local_key.clone());
            peer_used.insert(peer_key.clone());
            pairs.push((
                Some(*local_item),
                Some(*peer_item),
                local_key.2.clone(),
                Some(peer_key.2.clone()),
            ));
        } else if candidates.len() > 1 {
            ambiguous_keys.insert(local_key.clone());
            for (peer_key, _) in candidates {
                ambiguous_keys.insert(peer_key.clone());
            }
        }
    }
    for (key, item) in &local_items {
        if !local_used.contains(key) {
            pairs.push((Some(*item), None, key.2.clone(), None));
        }
    }
    for (key, item) in &peer_items {
        if !peer_used.contains(key) {
            pairs.push((None, Some(*item), key.2.clone(), Some(key.2.clone())));
        }
    }
    pairs.sort_by(|left, right| {
        let left_key = (
            left.0
                .map(|item| item.scope)
                .or_else(|| left.1.map(|item| item.scope)),
            left.0
                .map(|item| item.entity_kind.as_str())
                .or_else(|| left.1.map(|item| item.entity_kind.as_str())),
            left.2.as_str(),
        );
        let right_key = (
            right
                .0
                .map(|item| item.scope)
                .or_else(|| right.1.map(|item| item.scope)),
            right
                .0
                .map(|item| item.entity_kind.as_str())
                .or_else(|| right.1.map(|item| item.entity_kind.as_str())),
            right.2.as_str(),
        );
        left_key.cmp(&right_key)
    });

    let mut items = Vec::with_capacity(pairs.len());
    for (local_item, peer_item, entity_id, peer_entity_id) in pairs {
        let scope = local_item
            .map(|item| item.scope)
            .or_else(|| peer_item.map(|item| item.scope))
            .expect("manifest pair scope");
        let entity_kind = local_item
            .map(|item| item.entity_kind.clone())
            .or_else(|| peer_item.map(|item| item.entity_kind.clone()))
            .unwrap_or_default();
        let (mut action, mut reason) = match (local_item, peer_item) {
            (Some(local_item), Some(peer_item))
                if local_item.content_hash == peer_item.content_hash
                    && local_item.deleted == peer_item.deleted =>
            {
                (SyncAction::Unchanged, "两端内容哈希一致".to_owned())
            }
            (Some(local_item), Some(peer_item)) => {
                let local_is_newer = local_item.version > peer_item.version;
                match direction {
                    SyncDirection::SendToPeer if local_is_newer => (
                        if local_item.deleted {
                            SyncAction::Delete
                        } else {
                            SyncAction::Send
                        },
                        "本机版本更新".to_owned(),
                    ),
                    SyncDirection::SendToPeer => (
                        SyncAction::SkipPeerNewer,
                        "对端版本更新，保留对端".to_owned(),
                    ),
                    SyncDirection::ReceiveFromPeer if !local_is_newer => (
                        if peer_item.deleted {
                            SyncAction::Delete
                        } else {
                            SyncAction::Receive
                        },
                        "对端版本更新".to_owned(),
                    ),
                    SyncDirection::ReceiveFromPeer => (
                        SyncAction::SkipPeerNewer,
                        "本机版本更新，保留本机".to_owned(),
                    ),
                }
            }
            (Some(local_item), None) => match direction {
                SyncDirection::SendToPeer => (
                    if local_item.deleted {
                        SyncAction::Delete
                    } else {
                        SyncAction::Send
                    },
                    "对端缺少本机条目".to_owned(),
                ),
                SyncDirection::ReceiveFromPeer => {
                    (SyncAction::SkipPeerNewer, "对端没有该条目".to_owned())
                }
            },
            (None, Some(peer_item)) => match direction {
                SyncDirection::SendToPeer => {
                    (SyncAction::SkipPeerNewer, "本机没有该条目".to_owned())
                }
                SyncDirection::ReceiveFromPeer => (
                    if peer_item.deleted {
                        SyncAction::Delete
                    } else {
                        SyncAction::Receive
                    },
                    "本机缺少对端条目".to_owned(),
                ),
            },
            (None, None) => unreachable!("manifest key must exist on one side"),
        };
        let local_key = (scope, entity_kind.clone(), entity_id.clone());
        if ambiguous_keys.contains(&local_key) {
            action = SyncAction::Conflict;
            reason = "同名实体不唯一，需要用户选择关联".to_owned();
        }
        let name = local_item
            .map(|item| item.name.clone())
            .or_else(|| peer_item.map(|item| item.name.clone()))
            .unwrap_or_default();
        items.push(SyncPlanItem {
            scope,
            entity_kind,
            entity_id,
            peer_entity_id,
            name,
            action,
            local_version: local_item.map(|item| item.version.clone()),
            peer_version: peer_item.map(|item| item.version.clone()),
            reason,
        });
    }
    Ok(SyncPlan {
        protocol_version: PROTOCOL_VERSION.to_owned(),
        direction,
        items,
    })
}

fn identity_compatible(local: &SyncManifestItem, peer: &SyncManifestItem) -> bool {
    if local.entity_kind != "project" || peer.entity_kind != "project" {
        return true;
    }
    if let (Some(left), Some(right)) = (&local.sync_key, &peer.sync_key) {
        if left == right {
            return true;
        }
    }
    local.source_hash.is_some()
        && local.source_hash == peer.source_hash
        && local.chapter_count == peer.chapter_count
}

fn normalized_name(name: &str) -> String {
    name.trim().to_lowercase()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn pairing_code(session_id: &str, device_id: &str, now_seconds: i64) -> String {
    let bucket = now_seconds.div_euclid(PAIRING_CODE_TTL_SECONDS);
    let mut hasher = Sha256::new();
    hasher.update(session_id.as_bytes());
    hasher.update(device_id.as_bytes());
    hasher.update(bucket.to_le_bytes());
    let bytes = hasher.finalize();
    let value = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) % 1_000_000;
    format!("{value:06}")
}

pub fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs().min(i64::MAX as u64) as i64)
        .unwrap_or_default()
}

impl fmt::Display for SyncScope {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(
        scope: SyncScope,
        id: &str,
        updated: i64,
        hash: &str,
        deleted: bool,
    ) -> SyncManifestItem {
        SyncManifestItem {
            scope,
            entity_kind: "project".to_owned(),
            entity_id: id.to_owned(),
            name: id.to_owned(),
            version: SyncVersion::new(updated, 0, "device-a"),
            content_hash: hash.to_owned(),
            byte_len: hash.len() as u64,
            deleted,
            dependencies: Vec::new(),
            sync_key: None,
            source_hash: None,
            chapter_count: None,
        }
    }

    #[test]
    fn newer_local_item_is_sent_and_newer_peer_is_skipped() {
        let mut local = SyncManifest::empty("device-a", vec![SyncScope::Projects]);
        local
            .items
            .push(item(SyncScope::Projects, "p", 20, "new", false));
        let mut peer = SyncManifest::empty("device-b", vec![SyncScope::Projects]);
        peer.items
            .push(item(SyncScope::Projects, "p", 10, "old", false));
        let plan = compare_manifests(&local, &peer, SyncDirection::SendToPeer).expect("plan");
        assert_eq!(plan.items[0].action, SyncAction::Send);

        let reverse = compare_manifests(&peer, &local, SyncDirection::SendToPeer).expect("reverse");
        assert_eq!(reverse.items[0].action, SyncAction::SkipPeerNewer);
    }

    #[test]
    fn delete_is_a_first_class_action() {
        let mut local = SyncManifest::empty("device-a", vec![SyncScope::Projects]);
        local
            .items
            .push(item(SyncScope::Projects, "p", 20, "tombstone", true));
        let mut peer = SyncManifest::empty("device-b", vec![SyncScope::Projects]);
        peer.items
            .push(item(SyncScope::Projects, "p", 10, "old", false));
        let plan = compare_manifests(&local, &peer, SyncDirection::SendToPeer).expect("plan");
        assert_eq!(plan.items[0].action, SyncAction::Delete);
    }

    #[test]
    fn same_timestamp_uses_logical_counter_and_device_id() {
        let left = SyncVersion::new(1, 1, "a");
        let right = SyncVersion::new(1, 1, "b");
        assert!(right > left);
    }

    #[test]
    fn unique_same_name_entities_are_linked_deterministically() {
        let mut local = SyncManifest::empty("device-a", vec![SyncScope::Projects]);
        let mut left = item(SyncScope::Projects, "local-id", 10, "same", false);
        left.name = "同名项目".to_owned();
        left.source_hash = Some("source".to_owned());
        left.chapter_count = Some(1);
        local.items.push(left);
        let mut peer = SyncManifest::empty("device-b", vec![SyncScope::Projects]);
        let mut right = item(SyncScope::Projects, "peer-id", 1, "old", false);
        right.name = "同名项目".to_owned();
        right.source_hash = Some("source".to_owned());
        right.chapter_count = Some(1);
        peer.items.push(right);
        let plan = compare_manifests(&local, &peer, SyncDirection::SendToPeer).expect("plan");
        assert_eq!(plan.items[0].entity_id, "local-id");
        assert_eq!(plan.items[0].peer_entity_id.as_deref(), Some("peer-id"));
        assert_eq!(plan.items[0].action, SyncAction::Send);
    }

    #[test]
    fn ambiguous_same_name_entities_are_not_silently_merged() {
        let mut local = SyncManifest::empty("device-a", vec![SyncScope::Projects]);
        let mut local_item = item(SyncScope::Projects, "local-id", 10, "same", false);
        local_item.name = "重复名称".to_owned();
        local.items.push(local_item);
        let mut peer = SyncManifest::empty("device-b", vec![SyncScope::Projects]);
        for id in ["peer-a", "peer-b"] {
            let mut peer_item = item(SyncScope::Projects, id, 1, id, false);
            peer_item.name = "重复名称".to_owned();
            peer.items.push(peer_item);
        }
        let plan = compare_manifests(&local, &peer, SyncDirection::SendToPeer).expect("plan");
        assert!(
            plan.items
                .iter()
                .all(|item| item.action == SyncAction::Conflict)
        );
    }

    #[test]
    fn pairing_codes_are_six_digits_and_stable_within_bucket() {
        let first = pairing_code("session", "device", 301);
        let second = pairing_code("session", "device", 599);
        assert_eq!(first.len(), 6);
        assert!(first.chars().all(|character| character.is_ascii_digit()));
        assert_eq!(first, second);
        assert_ne!(first, pairing_code("session", "device", 600));
    }
}
