//! Local FFI/JNI request schema. The original JSON is retained for exact offer
//! equality checks in the legacy transport adapter. No network message uses it.
use crate::config::MAX_REQUEST_BYTES;
use sendnear_domain::{
    manifest,
    transfer::{Direction, TransferId},
};
use serde::Deserialize;
use serde_json::Value;
use std::{fmt, net::SocketAddr};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommandError {
    TooLarge,
    InvalidSchema,
    InvalidInput,
}
impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "request too large",
            Self::InvalidSchema => "invalid application command schema",
            Self::InvalidInput => "invalid application command input",
        })
    }
}
impl std::error::Error for CommandError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    path: String,
    name: String,
    document_fd: Option<u32>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Offer {
    session: String,
    sender: String,
    target: String,
    name: String,
    mode: Role,
    count: usize,
    bytes: u64,
    card: String,
    address: SocketAddr,
    code: String,
    direct: Option<bool>,
    control_port: Option<u16>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Peer {
    id: String,
    name: String,
    card: String,
    addresses: Vec<SocketAddr>,
    control: Option<bool>,
    platform: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Role {
    Listen,
    Connect,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum DiscoveryRole {
    Send,
    Receive,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchFile {
    recovery_id: String,
    name: String,
    size: u64,
    hash: String,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    FolderPlan {
        path: String,
    },
    FolderSend {
        path: String,
        address: SocketAddr,
        folder_id: String,
        entries: u32,
        bytes: u64,
        hash: String,
    },
    FolderReceive {
        address: SocketAddr,
        folder_id: String,
        entries: u32,
        bytes: u64,
        hash: String,
        resume: Option<bool>,
    },
    BatchCreate {
        direction: String,
        files: Vec<BatchFile>,
    },
    BatchStatus {
        id: String,
    },
    BatchRecover {
        id: String,
    },
    BatchFileRun {
        id: String,
        request_json: String,
    },
    CheckpointPlan {
        path: String,
        name: String,
    },
    CheckpointSend {
        address: SocketAddr,
        recovery_id: String,
        path: String,
        name: String,
        size: u64,
        hash: String,
        reconnect_attempts: Option<u8>,
        fallback_addresses: Option<Vec<SocketAddr>>,
    },
    CheckpointStatus {
        recovery_id: String,
        name: String,
        size: u64,
        hash: String,
    },
    CheckpointResumeReceive {
        address: SocketAddr,
        recovery_id: String,
        name: String,
        size: u64,
        hash: String,
        reconnect_attempts: Option<u8>,
    },
    CheckpointReceive {
        address: SocketAddr,
        recovery_id: String,
        name: String,
        size: u64,
        hash: String,
        reconnect_attempts: Option<u8>,
    },
    QueueEnqueue {
        request_json: String,
    },
    QueueList {},
    QueueCancel {
        id: String,
    },
    QueueRun {
        id: String,
        request_json: String,
    },
    QueueRecover {},
    ParallelSend {
        requests: Vec<String>,
    },
    ParallelExchange {
        requests: Vec<String>,
    },
    TransferFileList { id: String, offset: usize, limit: usize },
    TransferActiveList {},
    TransferActive {},
    TransferPause {
        id: String,
    },
    TransferCancel {
        id: String,
    },
    TransferHistory {
        limit: Option<usize>,
    },
    Identity {},
    IdentityQr {},
    InspectCard {
        card: String,
    },
    Pair {
        card: String,
    },
    Forget {},
    PresenceStart {
        name: String,
        port: Option<u16>,
    },
    PresenceStop {},
    Nearby {},
    LocalAddresses {},
    FetchIdentity {
        address: SocketAddr,
        id: Option<String>,
    },
    Discover {
        role: DiscoveryRole,
    },
    DeviceProbe {
        card: String,
        addresses: Vec<SocketAddr>,
    },
    QrOpen {
        name: String,
        receive_next: Option<bool>,
    },
    QrStatus {
        token: String,
    },
    QrClose {
        token: String,
    },
    QrConnect {
        name: String,
        port: u16,
        code: String,
        receive_next: Option<bool>,
    },
    OfferPrepare {
        card: String,
        files: Vec<Source>,
    },
    OfferInbox {},
    OfferList {
        peers: Option<Vec<Peer>>,
    },
    OfferSend {
        card: String,
        address: SocketAddr,
        name: String,
        session: String,
        files: Vec<Source>,
        direct: Option<bool>,
    },
    OfferAccept {
        offer: Offer,
        quick: Option<bool>,
        qr_auto: Option<bool>,
        receive_dir: Option<String>,
        receive_durability: Option<String>,
    },
    OfferDecline {
        offer: Offer,
    },
    Send {
        address: SocketAddr,
        listen: Option<bool>,
        files: Vec<Source>,
    },
    Receive {
        address: SocketAddr,
        listen: Option<bool>,
        receive_dir: Option<String>,
        approved_count: Option<u64>,
        approved_bytes: Option<u64>,
    },
}

pub(crate) struct Request {
    command: Command,
    value: Value,
}

fn bounded(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && !s.contains('\0')
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn port(p: u16) -> bool {
    p >= 1024
}
fn address(a: &SocketAddr) -> bool {
    port(a.port())
}
fn device_name(s: &str) -> bool {
    crate::offer::safe_name(s)
}
fn card(s: &str) -> bool {
    bounded(s, 8196)
}
fn receive_dir(p: &Option<String>) -> bool {
    p.as_ref().is_none_or(|p| bounded(p, 4096))
}
fn files(f: &[Source]) -> bool {
    manifest::validate_count(f.len()).is_ok()
        && manifest::validate_relative_paths(f.iter().map(|s| s.name.as_str())).is_ok()
        && f.iter().all(|s| {
            bounded(&s.path, 4096)
                && s.document_fd.is_none_or(|fd| {
                    cfg!(target_os = "android")
                        && (3..=i32::MAX as u32).contains(&fd)
                        && s.path == format!("/proc/self/fd/{fd}")
                })
        })
}
fn offer(o: &Offer) -> bool {
    let (Role::Listen | Role::Connect) = o.mode;
    let _ = o.direct;
    hex(&o.session, 32)
        && hex(&o.sender, 64)
        && hex(&o.target, 64)
        && device_name(&o.name)
        && manifest::validate_count(o.count).is_ok()
        && o.bytes <= manifest::MAX_TOTAL
        && card(&o.card)
        && address(&o.address)
        && bounded(&o.code, 64)
        && o.control_port.is_none_or(port)
}

impl Request {
    pub(crate) fn parse(raw: &str) -> Result<Self, CommandError> {
        if raw.len() > MAX_REQUEST_BYTES {
            return Err(CommandError::TooLarge);
        }
        let command: Command =
            serde_json::from_str(raw).map_err(|_| CommandError::InvalidSchema)?;
        let value: Value = serde_json::from_str(raw).map_err(|_| CommandError::InvalidSchema)?;
        // Serde structs also support positional sequences; the local v1 schema
        // explicitly requires nested objects to preserve legacy field semantics.
        if value.get("offer").is_some_and(|v| !v.is_object())
            || ["files", "peers"].iter().any(|k| {
                value
                    .get(*k)
                    .and_then(Value::as_array)
                    .is_some_and(|a| a.iter().any(|v| !v.is_object()))
            })
        {
            return Err(CommandError::InvalidSchema);
        }
        // A present null descriptor was previously treated as a descriptor.
        if value
            .get("files")
            .and_then(Value::as_array)
            .is_some_and(|a| {
                a.iter()
                    .any(|v| v.get("document_fd").is_some_and(Value::is_null))
            })
        {
            return Err(CommandError::InvalidSchema);
        }
        let valid = match &command {
            Command::FolderPlan { path } => {
                bounded(path, 4096) && std::path::Path::new(path).is_absolute()
            }
            Command::FolderSend {
                path,
                address: a,
                folder_id,
                entries,
                bytes,
                hash,
            } => {
                bounded(path, 4096)
                    && std::path::Path::new(path).is_absolute()
                    && address(a)
                    && TransferId::parse(folder_id).is_some()
                    && *entries <= 4096
                    && *bytes <= manifest::MAX_TOTAL
                    && hex(hash, 64)
            }
            Command::FolderReceive {
                address: a,
                folder_id,
                entries,
                bytes,
                hash,
                resume,
            } => {
                let _ = resume;
                address(a)
                    && TransferId::parse(folder_id).is_some()
                    && *entries <= 4096
                    && *bytes <= manifest::MAX_TOTAL
                    && hex(hash, 64)
            }

            Command::BatchCreate { direction, files } => {
                matches!(direction.as_str(), "send" | "receive")
                    && (1..=manifest::MAX_FILES).contains(&files.len())
                    && files.iter().all(|f| {
                        TransferId::parse(&f.recovery_id).is_some()
                            && manifest::valid_relative_path(&f.name)
                            && !f.name.contains('/')
                            && !f.name.starts_with('.')
                            && f.size <= manifest::MAX_FILE
                            && hex(&f.hash, 64)
                    })
            }
            Command::BatchStatus { id } | Command::BatchRecover { id } => {
                TransferId::parse(id).is_some()
            }
            Command::BatchFileRun { id, request_json } => {
                TransferId::parse(id).is_some() && bounded(request_json, MAX_REQUEST_BYTES)
            }
            Command::CheckpointPlan { path, name } => {
                bounded(path, 4096)
                    && std::path::Path::new(path).is_absolute()
                    && manifest::valid_relative_path(name)
                    && !name.contains('/')
                    && !name.starts_with('.')
            }
            Command::CheckpointSend {
                address: a,
                recovery_id,
                path,
                name,
                size,
                hash,
                reconnect_attempts,
                fallback_addresses,
            } => {
                address(a)
                    && reconnect_attempts.is_none_or(|n| n <= 3)
                    && fallback_addresses.as_ref().is_none_or(|routes| {
                        reconnect_attempts.unwrap_or(0) > 0
                            && routes.len() <= 3
                            && routes
                                .iter()
                                .enumerate()
                                .all(|(i, x)| address(x) && x != a && !routes[..i].contains(x))
                    })
                    && TransferId::parse(recovery_id).is_some()
                    && bounded(path, 4096)
                    && std::path::Path::new(path).is_absolute()
                    && manifest::valid_relative_path(name)
                    && !name.contains('/')
                    && !name.starts_with('.')
                    && *size <= manifest::MAX_FILE
                    && hex(hash, 64)
            }
            Command::CheckpointStatus {
                recovery_id,
                name,
                size,
                hash,
            } => {
                TransferId::parse(recovery_id).is_some()
                    && manifest::valid_relative_path(name)
                    && !name.contains('/')
                    && !name.starts_with('.')
                    && *size <= manifest::MAX_FILE
                    && hex(hash, 64)
            }
            Command::CheckpointResumeReceive {
                address: a,
                recovery_id,
                name,
                size,
                hash,
                reconnect_attempts,
            }
            | Command::CheckpointReceive {
                address: a,
                recovery_id,
                name,
                size,
                hash,
                reconnect_attempts,
            } => {
                address(a)
                    && reconnect_attempts.is_none_or(|n| n <= 3)
                    && TransferId::parse(recovery_id).is_some()
                    && manifest::valid_relative_path(name)
                    && !name.contains('/')
                    && !name.starts_with('.')
                    && *size <= manifest::MAX_FILE
                    && hex(hash, 64)
            }
            Command::QueueEnqueue { request_json } => bounded(request_json, MAX_REQUEST_BYTES),
            Command::QueueRun { id, request_json } => {
                TransferId::parse(id).is_some() && bounded(request_json, MAX_REQUEST_BYTES)
            }
            Command::QueueCancel { id } => TransferId::parse(id).is_some(),
            Command::ParallelSend { requests } | Command::ParallelExchange { requests } => {
                requests.len() == 2 && requests.iter().all(|s| bounded(s, MAX_REQUEST_BYTES))
            }
            Command::TransferFileList { id, offset, limit } => TransferId::parse(id).is_some() && *offset < manifest::MAX_FILES && (1..=32).contains(limit),
            Command::TransferActiveList {}
            | Command::QueueList {}
            | Command::QueueRecover {}
            | Command::TransferActive {} => true,
            Command::TransferPause { id } | Command::TransferCancel { id } => {
                TransferId::parse(id).is_some()
            }
            Command::TransferHistory { limit } => limit.is_none_or(|n| (1..=100).contains(&n)),
            Command::Identity {}
            | Command::IdentityQr {}
            | Command::Forget {}
            | Command::PresenceStop {}
            | Command::Nearby {}
            | Command::LocalAddresses {}
            | Command::OfferInbox {} => true,
            Command::InspectCard { card: c } | Command::Pair { card: c } => card(c),
            Command::PresenceStart { name, port: p } => device_name(name) && p.is_none_or(port),
            Command::FetchIdentity { address: a, id } => {
                address(a) && id.as_ref().is_none_or(|s| s.is_empty() || hex(s, 64))
            }
            Command::Discover { role } => {
                matches!(role, DiscoveryRole::Send | DiscoveryRole::Receive)
            }
            Command::DeviceProbe { card: c, addresses } => card(c) && addresses.iter().all(address),
            Command::QrOpen { name, receive_next } => {
                let _ = receive_next;
                device_name(name)
            }
            Command::QrStatus { token } | Command::QrClose { token } => hex(token, 32),
            Command::QrConnect {
                name,
                port: p,
                code,
                receive_next,
            } => {
                let _ = receive_next;
                device_name(name) && port(*p) && bounded(code, 2300)
            }
            Command::OfferPrepare { card: c, files: f } => card(c) && files(f),
            Command::OfferList { peers } => peers.as_ref().is_none_or(|p| {
                p.iter().all(|p| {
                    let _ = p.control;
                    hex(&p.id, 64)
                        && bounded(&p.name, 64)
                        && card(&p.card)
                        && p.addresses.iter().all(address)
                        && p.platform.as_ref().is_none_or(|s| bounded(s, 32))
                })
            }),
            Command::OfferSend {
                card: c,
                address: a,
                name,
                session,
                files: f,
                direct,
            } => {
                let _ = direct;
                card(c) && address(a) && device_name(name) && hex(session, 32) && files(f)
            }
            Command::OfferAccept {
                offer: o,
                quick,
                qr_auto,
                receive_dir: p,
                receive_durability,
            } => {
                let _ = (quick, qr_auto, receive_durability);
                offer(o) && receive_dir(p)
            }
            Command::OfferDecline { offer: o } => offer(o),
            Command::Send {
                address: a,
                listen,
                files: f,
            } => {
                let _ = listen;
                address(a) && files(f)
            }
            Command::Receive {
                address: a,
                listen,
                receive_dir: p,
                approved_count,
                approved_bytes,
            } => {
                let _ = listen;
                address(a)
                    && receive_dir(p)
                    && approved_count.is_none_or(|n| (1..=manifest::MAX_FILES as u64).contains(&n))
                    && approved_bytes.is_none_or(|n| n <= manifest::MAX_TOTAL)
            }
        };
        if !valid {
            return Err(CommandError::InvalidInput);
        }
        Ok(Self { command, value })
    }
    /// A fresh, explicit request is required at dispatch. Persist only a digest of
    /// the selected files and peer, never the paths or transient file descriptors.
    pub(crate) fn queue_intent(&self) -> crate::Result<String> {
        let mut value = self.value.clone();
        match &self.command {
            Command::OfferSend { files, card, .. } => {
                crate::offer::cert(card)?;
                if files.iter().any(|f| {
                    f.document_fd.is_some()
                        || !std::path::Path::new(&f.path).is_absolute()
                        || f.path.starts_with("/proc/")
                        || f.path.starts_with("/dev/")
                }) {
                    return Err("Queue requires durable local file selections".into());
                }
            }
            _ => return Err("Only certificate-bound outgoing offers can be queued".into()),
        }
        // Offers can use a freshly discovered endpoint and session at dispatch.
        if value["op"] == "offer_send" {
            let map = value.as_object_mut().ok_or("Invalid queue request")?;
            map.remove("session");
            map.remove("address");
        }
        let bytes = serde_json::to_vec(&value)?;
        Ok(blake3::hash(&bytes).to_hex().to_string())
    }
    pub(crate) fn batch_dispatch(&self) -> crate::Result<Option<(TransferId, Request)>> {
        match &self.command {
            Command::BatchFileRun { id, request_json } => {
                if !cfg!(windows) {
                    return Err("Checkpoint batches are currently Windows-only".into());
                }
                let request = Request::parse(request_json)?;
                if request.recovery_id().is_none() {
                    return Err("Batch dispatch requires a checkpoint transfer".into());
                }
                Ok(Some((
                    TransferId::parse(id).ok_or("Invalid batch id")?,
                    request,
                )))
            }
            _ => Ok(None),
        }
    }
    pub(crate) fn batch_admin(&self, root: &std::path::Path) -> Option<crate::Result<Value>> {
        use crate::infrastructure::transfer_store::batch;
        match &self.command {
            Command::BatchCreate { direction, .. } => Some(batch::create(
                root,
                direction,
                self.value["files"].as_array().expect("validated array"),
            )),
            Command::BatchStatus { id } => Some(
                TransferId::parse(id)
                    .ok_or_else(|| "Invalid batch id".into())
                    .and_then(|id| batch::status(root, &id)),
            ),
            Command::BatchRecover { id } => Some(
                TransferId::parse(id)
                    .ok_or_else(|| "Invalid batch id".into())
                    .and_then(|id| batch::recover(root, &id)),
            ),
            _ => None,
        }
    }
    pub(crate) fn queue_run(&self) -> crate::Result<Option<(TransferId, Request, String)>> {
        match &self.command {
            Command::QueueRun { id, request_json } => {
                let id = TransferId::parse(id).ok_or("Invalid queue id")?;
                let request = Request::parse(request_json)?;
                let intent = request.queue_intent()?;
                Ok(Some((id, request, intent)))
            }
            _ => Ok(None),
        }
    }
    pub(crate) fn parallel_requests(&self) -> Option<(&[String], bool)> {
        match &self.command {
            Command::ParallelSend { requests } => Some((requests, false)),
            Command::ParallelExchange { requests } => Some((requests, true)),
            _ => None,
        }
    }
    pub(crate) fn queue_recover(&self) -> bool {
        matches!(self.command, Command::QueueRecover {})
    }
    pub(crate) fn local_control(&self, root: &std::path::Path) -> Option<crate::Result<Value>> {
        match &self.command {
            Command::QueueList {} => Some(crate::infrastructure::queue_store::list(root)),
            Command::QueueCancel { id } => Some((|| {
                let id = TransferId::parse(id).ok_or("Invalid queue id")?;
                crate::infrastructure::queue_store::cancel(root, &id)
            })()),
            Command::QueueEnqueue { request_json } => Some((|| {
                let nested = Request::parse(request_json)?;
                crate::infrastructure::queue_store::enqueue(root, &nested.queue_intent()?)
            })()),
            Command::TransferFileList { id, offset, limit } => Some((|| {
                let id = TransferId::parse(id).ok_or("Invalid transfer id")?;
                crate::progress::file_list(root, &id, *offset, *limit)
            })()),
            Command::TransferActiveList {} => Some(crate::progress::active_list(root)),
            Command::TransferActive {} => Some(crate::progress::active_snapshot(root)),
            Command::TransferPause { id } => Some((|| {
                let id = TransferId::parse(id).ok_or("Invalid transfer id")?;
                Ok(serde_json::json!({"pause_requested":crate::progress::pause_id(root,&id)?}))
            })()),
            Command::TransferCancel { id } => Some((|| {
                let id = TransferId::parse(id).ok_or("Invalid transfer id")?;
                Ok(serde_json::json!({"cancel_requested":crate::progress::cancel_id(root,&id)?}))
            })()),
            _ => None,
        }
    }
    pub(crate) fn history_limit(&self) -> Option<usize> {
        match self.command {
            Command::TransferHistory { limit } => Some(limit.unwrap_or(50)),
            _ => None,
        }
    }
    pub(crate) fn value(&self) -> &Value {
        &self.value
    }
    pub(crate) fn read_only(&self) -> bool {
        matches!(
            self.command,
            Command::Nearby {}
                | Command::DeviceProbe { .. }
                | Command::OfferInbox {}
                | Command::OfferList { .. }
        )
    }
    #[cfg(any(test, target_os = "android"))]
    pub(crate) fn destination_allowed(&self) -> bool {
        matches!(self.command, Command::OfferAccept { .. })
    }
    pub(crate) fn recovery_id(&self) -> Option<TransferId> {
        match &self.command {
            Command::CheckpointSend { recovery_id, .. }
                if cfg!(any(windows, target_os = "android")) =>
            {
                TransferId::parse(recovery_id)
            }
            Command::CheckpointReceive { recovery_id, .. }
            | Command::CheckpointResumeReceive { recovery_id, .. }
                if cfg!(any(windows, target_os = "android")) =>
            {
                TransferId::parse(recovery_id)
            }
            _ => None,
        }
    }
    pub(crate) fn direction(&self) -> Option<Direction> {
        match self.command {
            Command::FolderSend { .. }
            | Command::CheckpointSend { .. }
            | Command::OfferSend { .. }
            | Command::Send { .. } => Some(Direction::Send),
            Command::FolderReceive { .. }
            | Command::CheckpointResumeReceive { .. }
            | Command::CheckpointReceive { .. }
            | Command::OfferAccept { .. }
            | Command::Receive { .. } => Some(Direction::Receive),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_ambiguous_and_invalid_commands() {
        for raw in [
            r#"{"op":"identity","op":"forget"}"#,
            r#"{"op":"identity","extra":true}"#,
            r#"{"op":"unknown"}"#,
            r#"{"op":"presence_start","name":"x","port":2}"#,
            r#"{"op":"receive","address":"127.0.0.1:45842","listen":"true"}"#,
            r#"{"op":"send","address":"127.0.0.1:45842","files":[{"name":"../x","path":"x"}]}"#,
            r#"{"op":"send","address":"127.0.0.1:45842","files":[["x","x",null]]}"#,
            r#"{"op":"send","address":"127.0.0.1:45842","files":[{"name":"x","path":"x","document_fd":null}]}"#,
            r#"{"op":"offer_accept","offer":{}}"#,
            r#"{"op":"receive","address":"127.0.0.1:45842","receive_durability":"fast_transfer"}"#,
            r#"{"op":"send","address":"127.0.0.1:45842","files":[],"receive_durability":"fast_transfer"}"#,
        ] {
            assert!(Request::parse(raw).is_err(), "{raw}");
        }
    }
    #[test]
    fn routes_legacy_commands() {
        let r = Request::parse(r#"{"op":"receive","address":"127.0.0.1:45842","listen":true}"#)
            .unwrap();
        assert_eq!(r.direction(), Some(Direction::Receive));
        assert!(!r.destination_allowed());
        assert!(
            Request::parse(r#"{"op":"offer_inbox"}"#)
                .unwrap()
                .read_only()
        );
        assert!(
            Request::parse(r#"{"op":"identity"}"#)
                .unwrap()
                .direction()
                .is_none()
        );
    }
}
