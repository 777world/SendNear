//! Local, typed native command bridge for the explicitly enabled granular path.
use crate::granular_offer::{PreparedSend, SelectedFile, SenderControl};
use crate::{
    Result, app_session as app,
    granular::{Frame, Message},
    granular_offer::{self, ApprovedReceive, BatchResult, ReceiverAvailability, ReceiverControl},
    progress::GranularGuard,
};
use sendnear_domain::{
    granular::{Command, State},
    manifest::Manifest,
    transfer::TransferId,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Mutex,
};
const PAGE: usize = 16;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    path: PathBuf,
    name: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Pause,
    Resume,
    Cancel,
}
impl From<Action> for Command {
    fn from(a: Action) -> Self {
        match a {
            Action::Pause => Self::Pause,
            Action::Resume => Self::Resume,
            Action::Cancel => Self::Cancel,
        }
    }
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    #[serde(rename = "granular_enable")]
    Enable {},
    #[serde(rename = "granular_disable")]
    Disable {},
    #[serde(rename = "granular_pending")]
    Pending {},
    #[serde(rename = "granular_decline")]
    Decline { session: String, review: String },
    #[serde(rename = "granular_accept")]
    Accept {
        session: String,
        review: String,
        #[serde(default)]
        destination: Option<PathBuf>,
    },
    #[serde(rename = "granular_send")]
    Send {
        card: String,
        address: SocketAddr,
        name: String,
        files: Vec<Source>,
    },
    #[serde(rename = "granular_view")]
    View { offset: usize },
    #[serde(rename = "granular_action")]
    Action {
        id: String,
        index: u16,
        generation: u64,
        revision: u64,
        action: Action,
    },
}
#[derive(Clone)]
enum Control {
    Receive(ReceiverControl),
    Send(Box<SenderControl>),
    Closed,
}
#[derive(Clone)]
struct Session {
    id: String,
    manifest: Manifest,
    control: Control,
    direction: &'static str,
    final_rows: Option<Vec<Frame>>,
    failed: bool,
}
struct Slot {
    root: PathBuf,
    available: Option<ReceiverAvailability>,
    session: Option<Session>,
}
static SLOTS: Mutex<Vec<Slot>> = Mutex::new(Vec::new());
fn slots() -> Result<std::sync::MutexGuard<'static, Vec<Slot>>> {
    SLOTS
        .lock()
        .map_err(|_| "Granular command registry unavailable".into())
}
fn slot<'a>(s: &'a mut Vec<Slot>, root: &Path) -> Result<&'a mut Slot> {
    if let Some(i) = s.iter().position(|v| v.root == root) {
        return Ok(&mut s[i]);
    }
    if s.len() >= 16 {
        return Err("Granular profile capacity reached".into());
    }
    s.push(Slot {
        root: root.to_owned(),
        available: None,
        session: None,
    });
    Ok(s.last_mut().ok_or("Granular registry unavailable")?)
}
fn review_token(v: &Value) -> Result<String> {
    Ok(blake3::hash(&serde_json::to_vec(v)?).to_hex().to_string())
}
fn reviewed(root: &Path, session: &str, review: &str) -> Result<Value> {
    if TransferId::parse(session).is_none() || review.len() != 64 {
        return Err("Invalid granular review".into());
    }
    for v in granular_offer::pending(root)? {
        if v["session"] == session && review_token(&v)? == review {
            return Ok(v);
        }
    }
    Err("Offer changed or expired; review it again".into())
}
fn manifest(v: &Value) -> Result<Manifest> {
    crate::protocol::manifest::decode(&serde_json::to_vec(&v["granular"]["manifest"])?)
}
fn session(root: &Path) -> Result<Option<Session>> {
    Ok(slots()?
        .iter()
        .find(|s| s.root == root)
        .and_then(|s| s.session.clone()))
}
fn install(root: &Path, v: &Value, control: Control, direction: &'static str) -> Result<String> {
    let id = v["granular"]["batch"]
        .as_str()
        .ok_or("Invalid batch")?
        .to_owned();
    let m = manifest(v)?;
    let mut all = slots()?;
    slot(&mut all, root)?.session = Some(Session {
        id: id.clone(),
        manifest: m,
        control,
        direction,
        final_rows: None,
        failed: false,
    });
    Ok(id)
}
fn verified_publications(
    root: &Path,
    manifest: &Manifest,
    result: &BatchResult,
    direction: &str,
) -> Result<Vec<Value>> {
    if direction != "receive" {
        if !result.private_files.is_empty() {
            return Err("Unexpected sender publication paths".into());
        }
        return Ok(vec![]);
    }
    let completed = result
        .statuses
        .iter()
        .filter(|f| {
            matches!(
                f.message,
                Message::Status {
                    state: State::Completed,
                    ..
                }
            )
        })
        .count();
    if result.private_files.len() != completed {
        return Err("Incomplete verified publication receipts".into());
    }
    let mut seen = std::collections::HashSet::new();
    let mut rows = Vec::with_capacity(completed);
    for (index, path) in &result.private_files {
        let entry = manifest
            .files()
            .get(*index)
            .ok_or("Unknown publication index")?;
        if !seen.insert(*index)||!result.statuses.iter().any(|f|f.index as usize==*index&&matches!(f.message,Message::Status{state:State::Completed,offset,..} if offset==entry.size)){
            return Err("Invalid verified publication receipt".into())
        }
        let relative = path
            .strip_prefix(root.join("received"))
            .map_err(|_| "Publication is outside the verified inbox")?;
        let mut components = relative.components();
        let Some(std::path::Component::Normal(group)) = components.next() else {
            return Err("Invalid publication directory".into());
        };
        let Some(std::path::Component::Normal(name)) = components.next() else {
            return Err("Invalid publication filename".into());
        };
        let group = group.to_str().ok_or("Invalid publication directory")?;
        if TransferId::parse(group).is_none()
            || name.to_str() != Some(entry.name.as_str())
            || components.next().is_some()
        {
            return Err("Publication does not match manifest".into());
        }
        rows.push(json!({"index":index,"relative":format!("{group}/{}",entry.name),"name":entry.name,"size":entry.size}));
    }
    rows.sort_by_key(|row| row["index"].as_u64().unwrap_or(u64::MAX));
    Ok(rows)
}
fn finish(root: &Path, id: &str, result: Result<BatchResult>) -> Result<Value> {
    let mut all = slots()?;
    let entry = slot(&mut all, root)?
        .session
        .as_mut()
        .ok_or("Granular session missing")?;
    if entry.id != id {
        return Err("Granular session changed".into());
    }
    entry.control = Control::Closed;
    match result {
        Ok(r) => {
            let completed = r
                .statuses
                .iter()
                .filter(|f| {
                    matches!(
                        f.message,
                        Message::Status {
                            state: State::Completed,
                            ..
                        }
                    )
                })
                .count();
            let publication = verified_publications(root, &entry.manifest, &r, entry.direction);
            entry.final_rows = Some(r.statuses);
            let verified_files = match publication {
                Ok(rows) => rows,
                Err(error) => {
                    entry.failed = true;
                    return Err(error);
                }
            };
            Ok(
                json!({"id":id,"completed":completed,"failed_lanes":r.failed_lanes,"private_only":true,"verified_files":verified_files}),
            )
        }
        Err(_) => {
            entry.failed = true;
            Err("Granular transfer interrupted; retained data requires reconciliation".into())
        }
    }
}
fn state(s: State) -> &'static str {
    match s {
        State::Queued => "queued",
        State::Running => "transferring",
        State::PauseRequested => "pause_requested",
        State::Paused => "paused",
        State::CancelRequested => "cancel_requested",
        State::Verifying => "verifying",
        State::Publishing => "publishing",
        State::Completed => "private_verified",
        State::Cancelled => "cancelled",
        State::Failed => "failed",
        State::PublicationUnknown => "publication_unknown",
    }
}
async fn view(root: &Path, offset: usize) -> Result<Value> {
    if offset >= 128 || !offset.is_multiple_of(PAGE) {
        return Err("Invalid granular page".into());
    }
    let Some(s) = session(root)? else {
        return Ok(json!({"active":false,"id":null,"files":[]}));
    };
    let count = s.manifest.files().len();
    if offset >= count {
        return Err("Invalid granular page".into());
    }
    let active = !matches!(s.control, Control::Closed);
    let frames: Option<Vec<Frame>> = match &s.control {
        Control::Receive(c) => c
            .statuses()
            .ok()
            .map(|v| v.into_iter().skip(offset).take(PAGE).collect()),
        Control::Send(c) => c.page(offset).await.ok(),
        Control::Closed => s
            .final_rows
            .clone()
            .map(|v| v.into_iter().skip(offset).take(PAGE).collect()),
    };
    let mut rows = Vec::new();
    for (i, f) in s
        .manifest
        .files()
        .iter()
        .enumerate()
        .skip(offset)
        .take(PAGE)
    {
        let observed = frames
            .as_ref()
            .and_then(|v| v.get(i - offset))
            .filter(|x| x.index as usize == i);
        let (generation, revision, durable, label, pause, resume, cancel) =
            match observed.map(|x| x.message) {
                Some(Message::Status {
                    generation,
                    revision,
                    offset,
                    state: s,
                }) => (
                    generation,
                    revision,
                    offset,
                    state(s),
                    active && matches!(s, State::Queued | State::Running),
                    active && s == State::Paused,
                    active
                        && matches!(
                            s,
                            State::Queued
                                | State::Running
                                | State::Paused
                                | State::PauseRequested
                                | State::Verifying
                        ),
                ),
                _ => (
                    0,
                    0,
                    0,
                    if active {
                        "awaiting_status"
                    } else {
                        "interrupted"
                    },
                    false,
                    false,
                    false,
                ),
            };
        rows.push(json!({"index":i,"name":f.name,"size":f.size,"durable":durable,"state":label,"generation":generation,"revision":revision,"pause":pause,"resume":resume,"cancel":cancel}));
    }
    Ok(
        json!({"id":s.id,"active":active,"failed":s.failed,"direction":s.direction,"offset":offset,"total":count,"files":rows,"private_only":true}),
    )
}
async fn run(root: &Path, req: Request) -> Result<Value> {
    match req {
        Request::Enable {} => {
            let mut all = slots()?;
            let entry = slot(&mut all, root)?;
            if entry.available.is_none() {
                entry.available = Some(ReceiverAvailability::enable(root)?)
            }
            Ok(json!({"enabled":true}))
        }
        Request::Disable {} => {
            let mut all = slots()?;
            if let Some(s) = all.iter_mut().find(|s| s.root == root) {
                s.available.take();
            }
            Ok(json!({"enabled":false}))
        }
        Request::Pending {} => {
            let enabled = slots()?
                .iter()
                .any(|s| s.root == root && s.available.is_some());
            let mut offers = Vec::new();
            if enabled {
                for v in granular_offer::pending(root)? {
                    let m = manifest(&v)?;
                    offers.push(json!({"session":v["session"],"review":review_token(&v)?,"name":v["name"],"sender":v["sender"],"code":v["code"],"bytes":m.total(),"files":m.files().iter().map(|f|json!({"name":f.name,"size":f.size})).collect::<Vec<_>>() }));
                }
            }
            Ok(json!({"enabled":enabled,"offers":offers,"can_send":true}))
        }
        Request::Decline { session, review } => {
            let v = reviewed(root, &session, &review)?;
            let (cert, _) = app::identity(root)?;
            crate::control::decline_local(&app::fingerprint(&cert), &v)?;
            Ok(json!({"declined":true}))
        }
        Request::Accept {
            session,
            review,
            destination,
        } => {
            let _guard = GranularGuard::acquire()?;
            let v = reviewed(root, &session, &review)?;
            #[cfg(not(windows))]
            if destination.is_some() {
                return Err("Use the native Android destination adapter".into());
            }
            #[cfg(windows)]
            let destination = match destination {
                Some(p) => {
                    Some(app::checkpoint::public_destination::Destination::prepare(root, &p).await?)
                }
                None => None,
            };
            #[cfg(windows)]
            let approved_manifest = manifest(&v)?;
            let approved = ApprovedReceive::approve(root, &v).await?;
            let id = install(root, &v, Control::Receive(approved.controls()), "receive")?;
            #[allow(unused_mut)]
            let mut result = finish(root, &id, approved.run().await)?;
            #[cfg(windows)]
            if let Some(destination) = destination {
                let mut saved = Vec::new();
                let receipts = result["verified_files"]
                    .as_array()
                    .ok_or("Missing verified receipts")?;
                if !receipts.is_empty()
                    && let Ok(folder) = destination.allocate(&id).await
                {
                    for receipt in receipts {
                        let index =
                            receipt["index"].as_u64().ok_or("Invalid receipt index")? as usize;
                        let entry = approved_manifest
                            .files()
                            .get(index)
                            .ok_or("Invalid receipt index")?;
                        let relative = receipt["relative"]
                            .as_str()
                            .ok_or("Missing private receipt")?;
                        if let Ok(file) = folder.publish(root, relative, entry).await {
                            saved.push(json!({"index":index,"path":file.path,"private_retained":file.private_retained}));
                        }
                    }
                }
                result["private_only"] = json!(saved.is_empty());
                result["saved_files"] = json!(saved);
            }
            Ok(result)
        }
        Request::Send {
            card,
            address,
            name,
            files,
        } => {
            let _guard = GranularGuard::acquire()?;
            if card.len() > 2048
                || name.len() > 64
                || files
                    .iter()
                    .any(|f| !f.path.is_absolute() || f.path.as_os_str().len() > 4096)
            {
                return Err("Invalid granular selection".into());
            }
            let prepared = PreparedSend::prepare(
                root,
                &card,
                address,
                &name,
                files
                    .into_iter()
                    .map(|f| SelectedFile {
                        name: f.name,
                        path: f.path,
                    })
                    .collect(),
            )
            .await?;
            let id = install(
                root,
                prepared.review(),
                Control::Send(Box::new(prepared.controls())),
                "send",
            )?;
            finish(root, &id, prepared.send().await)
        }
        Request::View { offset } => view(root, offset).await,
        Request::Action {
            id,
            index,
            generation,
            revision,
            action,
        } => {
            let s = session(root)?.ok_or("No granular session")?;
            if s.id != id || index as usize >= s.manifest.files().len() {
                return Err("Invalid granular file identity".into());
            }
            let action = action.into();
            match s.control {
                Control::Receive(c) => c.command(index as usize, generation, revision, action)?,
                Control::Send(c) => {
                    let status = c.status(index).await?;
                    if !matches!(status.message,Message::Status{generation:g,revision:r,..} if g==generation&&r==revision)
                    {
                        return Err("File state changed; refresh and retry".into());
                    }
                    c.command(status, action).await?;
                }
                Control::Closed => return Err("Granular session closed".into()),
            }
            Ok(json!({"accepted":true}))
        }
    }
}
/// Only these local commands may bypass the native transfer busy flag.
/// Starting a transfer and enabling a receiver still use the exclusive ABI guard.
pub(crate) fn concurrent(root: &Path, raw: &str) -> Option<String> {
    if raw.len() > crate::config::MAX_REQUEST_BYTES {
        return None;
    }
    let v: Value = serde_json::from_str(raw).ok()?;
    let op = v["op"].as_str()?;
    static VIEW: Mutex<()> = Mutex::new(());
    static ACTION: Mutex<()> = Mutex::new(());
    static MAILBOX: Mutex<()> = Mutex::new(());
    let gate = match op {
        "granular_view" => &VIEW,
        "granular_action" => &ACTION,
        "granular_pending" | "granular_disable" => &MAILBOX,
        _ => return None,
    };
    let result = (|| -> Result<Value> {
        if !root.is_absolute()
            || !root.is_dir()
            || root.as_os_str().len() > crate::config::MAX_ROOT_BYTES
        {
            return Err("invalid application directory".into());
        }
        let _lease = gate
            .try_lock()
            .map_err(|_| "Granular control busy; refresh and retry")?;
        dispatch(root, raw).ok_or("Invalid granular command")?
    })();
    Some(crate::application::service::envelope(result))
}
pub(super) fn dispatch(root: &Path, raw: &str) -> Option<Result<Value>> {
    // Only claim explicitly named bridge operations. Deserialize again into a
    // deny-unknown-fields enum; duplicate op/fields are rejected by serde.
    if raw.len() > crate::config::MAX_REQUEST_BYTES {
        return None;
    }
    let v: Value = serde_json::from_str(raw).ok()?;
    if !v["op"]
        .as_str()
        .is_some_and(|op| op.starts_with("granular_"))
    {
        return None;
    }
    Some((|| {
        let req: Request =
            serde_json::from_str(raw).map_err(|_| "Invalid granular command schema")?;
        let root = std::fs::canonicalize(root)?;
        let config = crate::config::EngineConfig::load()?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(config.workers)
            .enable_all()
            .build()?;
        runtime.block_on(run(&root, req))
    })())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_receipts_reject_unverified_paths_and_duplicates() {
        use sendnear_domain::manifest::ManifestEntry;
        let root = std::env::temp_dir().join("granular-receipt-test");
        let manifest = Manifest::new(vec![
            ManifestEntry {
                name: "a.bin".into(),
                size: 3,
                hash: [0; 32],
            },
            ManifestEntry {
                name: "b.bin".into(),
                size: 4,
                hash: [1; 32],
            },
        ])
        .unwrap();
        let group = "a".repeat(32);
        let good = root.join("received").join(&group).join("a.bin");
        let statuses = vec![
            Frame {
                index: 0,
                message: Message::Status {
                    generation: 1,
                    revision: 4,
                    offset: 3,
                    state: State::Completed,
                },
            },
            Frame {
                index: 1,
                message: Message::Status {
                    generation: 0,
                    revision: 1,
                    offset: 0,
                    state: State::Cancelled,
                },
            },
        ];
        let mut result = BatchResult {
            statuses,
            private_files: vec![(0, good.clone())],
            payload_bytes: 3,
            failed_lanes: 0,
        };
        let rows = verified_publications(&root, &manifest, &result, "receive").unwrap();
        assert_eq!(rows[0]["relative"], format!("{group}/a.bin"));
        assert_eq!(rows[0]["size"], 3);
        assert!(verified_publications(&root, &manifest, &result, "send").is_err());
        result.private_files.push((0, good.clone()));
        assert!(verified_publications(&root, &manifest, &result, "receive").is_err());
        result.private_files = vec![(1, root.join("received").join(&group).join("b.bin"))];
        assert!(verified_publications(&root, &manifest, &result, "receive").is_err());
        result.private_files = vec![(0, root.join("outside").join("a.bin"))];
        assert!(verified_publications(&root, &manifest, &result, "receive").is_err());
        result.private_files = vec![(0, root.join("received").join(&group).join("wrong.bin"))];
        assert!(verified_publications(&root, &manifest, &result, "receive").is_err());
    }
    #[test]
    fn strict_native_schema() {
        for raw in [
            r#"{"op":"granular_view","offset":0,"extra":true}"#,
            r#"{"op":"granular_action","id":"x","index":1,"generation":1,"revision":2,"action":"delete"}"#,
            r#"{"op":"granular_view","op":"granular_enable","offset":0}"#,
            r#"{"op":"granular_view","offset":-1}"#,
        ] {
            assert!(serde_json::from_str::<Request>(raw).is_err())
        }
        assert!(serde_json::from_str::<Request>(r#"{"op":"granular_view","offset":0}"#).is_ok());
    }
    #[test]
    fn bridge_root_and_capability_lifecycle() {
        let root = std::env::temp_dir().join(format!("sendnear-bridge-{}", app::nonce().unwrap()));
        std::fs::create_dir(&root).unwrap();
        let call = |raw| {
            let v = crate::application::service::request(&root, raw);
            serde_json::from_str::<Value>(&v).unwrap()
        };
        assert_eq!(
            call(r#"{"op":"granular_pending"}"#)["data"]["enabled"],
            false
        );
        assert_eq!(call(r#"{"op":"granular_enable"}"#)["ok"], true);
        assert_eq!(
            call(r#"{"op":"granular_pending"}"#)["data"]["enabled"],
            true
        );
        assert_eq!(call(r#"{"op":"granular_view","offset":128}"#)["ok"], false);
        assert_eq!(
            call(
                r#"{"op":"granular_action","id":"x","index":0,"generation":0,"revision":0,"action":"cancel"}"#
            )["ok"],
            false
        );
        assert_eq!(call(r#"{"op":"granular_disable"}"#)["ok"], true);
        assert_eq!(
            call(r#"{"op":"granular_pending"}"#)["data"]["enabled"],
            false
        );
        let canonical = std::fs::canonicalize(&root).unwrap();
        slots().unwrap().retain(|s| s.root != canonical);
        std::fs::remove_dir_all(root).unwrap();
    }
}
