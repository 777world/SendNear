//! Scoped per-attempt progress and cancellation. Legacy ABI is single-session only.
use super::Result;
use crate::domain::progress::{Phase, Progress};
use sendnear_domain::batch::{BatchProgress, FileEvent};
use sendnear_domain::transfer::{Direction, TransferId};
use std::{
    future::Future,
    path::{Path, PathBuf},
    sync::Mutex,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Running,
    Cancelled,
    PauseRequested,
    Rejected,
    Sealed,
}
#[derive(Clone)]
pub(super) struct OfferBinding {
    pub(super) session: String,
    pub(super) peer: String,
}
struct Active {
    id: TransferId,
    root: PathBuf,
    direction: Direction,
    offer: Option<OfferBinding>,
    status: Status,
    progress: Progress,
    files: Option<BatchProgress>,
    files_invalid: bool,
    legacy: bool,
    recovery: Option<TransferId>,
    reconnects: u8,
    reconnecting: bool,
    folder_done: usize,
    folder_total: usize,
    stream_parallel: bool,
    stream_rate: usize,
    stream_block: usize,
    stream_buffers: usize,
    stream_next: Option<tokio::time::Instant>,
}
static ACTIVE: Mutex<Vec<Active>> = Mutex::new(Vec::new());
#[cfg(any(windows,target_os="android"))]
static GRANULAR:Mutex<bool>=Mutex::new(false);
fn granular_busy()->bool{
    #[cfg(any(windows,target_os="android"))]
    {GRANULAR.lock().map(|v|*v).unwrap_or(true)}
    #[cfg(not(any(windows,target_os="android")))]
    {false}
}
#[cfg(any(windows,target_os="android"))]
pub(super) struct GranularGuard;
#[cfg(any(windows,target_os="android"))]
impl GranularGuard{
    pub(super) fn acquire()->Result<Self>{let active=ACTIVE.lock().map_err(|_|"Transfer lease unavailable")?;let mut g=GRANULAR.lock().map_err(|_|"Transfer lease unavailable")?;if !active.is_empty()||*g{return Err("Another transfer is active".into())}*g=true;Ok(Self)}
}
#[cfg(any(windows,target_os="android"))]
impl Drop for GranularGuard{fn drop(&mut self){if let Ok(mut g)=GRANULAR.lock(){*g=false;}}}
tokio::task_local! {static CURRENT:TransferId;}
pub(super) async fn scope<F: Future>(id: TransferId, future: F) -> F::Output {
    CURRENT.scope(id, future).await
}
fn canonical_root(root: &Path) -> Result<PathBuf> {
    if !root.is_absolute()
        || !root.is_dir()
        || root.as_os_str().len() > crate::config::MAX_ROOT_BYTES
    {
        return Err("invalid application directory".into());
    }
    Ok(std::fs::canonicalize(root)?)
}
pub(super) struct CancelGuard {
    id: TransferId,
}
impl CancelGuard {
    pub(super) fn acquire(
        root: &Path,
        id: TransferId,
        direction: Direction,
        offer: Option<OfferBinding>,
    ) -> Result<Self> {
        let root = canonical_root(root)?;
        let mut active = ACTIVE.lock().map_err(|_| "Transfer lease unavailable")?;
        if !active.is_empty() || granular_busy() {
            return Err("Another transfer is active".into());
        }
        active.push(Active {
            id: id.clone(),
            root,
            direction,
            offer,
            status: Status::Running,
            progress: Progress::idle(),
            files: None,
            files_invalid: false,
            legacy: true,
            recovery: None,
            reconnects: 0,
            reconnecting: false,
            folder_done: 0,
            folder_total: 0,
            stream_parallel: false,
            stream_rate: 0,
            stream_block: 0,
            stream_buffers: 0,
            stream_next: None,
        });
        Ok(Self { id })
    }
    pub(super) fn configure_stream(&self, kib: usize) -> Result<()> {
        let mut active = ACTIVE.lock().map_err(|_| "Transfer lease unavailable")?;
        let a = active
            .iter_mut()
            .find(|a| a.id == self.id)
            .ok_or("Transfer ownership unavailable")?;
        a.stream_rate = if a.direction == Direction::Send {
            kib * 1024 / if a.stream_parallel { 2 } else { 1 }
        } else {
            0
        };
        Ok(())
    }
    pub(super) fn enable_pause(&self, recovery: TransferId) -> Result<()> {
        let mut active = ACTIVE.lock().map_err(|_| "Transfer lease unavailable")?;
        let a = active
            .iter_mut()
            .find(|a| a.id == self.id)
            .ok_or("Transfer ownership unavailable")?;
        a.recovery = Some(recovery);
        Ok(())
    }
    pub(super) fn acquire_pair(
        root: &Path,
        [(a, ab, ad), (b, bb, bd)]: [(TransferId, OfferBinding, Direction); 2],
    ) -> Result<(Self, Self)> {
        let root = canonical_root(root)?;
        let mut active = ACTIVE.lock().map_err(|_| "Transfer lease unavailable")?;
        if !active.is_empty() || granular_busy() || a == b || ab.peer == bb.peer || ab.session == bb.session {
            return Err("Parallel admission rejected".into());
        }
        for (id, offer, direction) in [(&a, ab, ad), (&b, bb, bd)] {
            active.push(Active {
                id: id.clone(),
                root: root.clone(),
                direction,
                offer: Some(offer),
                status: Status::Running,
                progress: Progress::idle(),
            files: None,
            files_invalid: false,
                legacy: false,
                recovery: None,
                reconnects: 0,
                reconnecting: false,
                folder_done: 0,
                folder_total: 0,
                stream_parallel: true,
                stream_rate: 0,
                stream_block: 0,
                stream_buffers: 0,
                stream_next: None,
            });
        }
        Ok((Self { id: a }, Self { id: b }))
    }
}
impl Drop for CancelGuard {
    fn drop(&mut self) {
        if let Ok(mut active) = ACTIVE.lock() {
            active.retain(|a| a.id != self.id);
        }
    }
}
fn change_status(predicate: impl Fn(&Active) -> bool, next: Status) -> bool {
    let Ok(mut active) = ACTIVE.lock() else {
        return false;
    };
    let Some(a) = active.iter_mut().find(|a| predicate(a)) else {
        return false;
    };
    if a.status != Status::Running {
        return false;
    }
    a.status = next;
    true
}
pub(super) fn cancel() -> bool {
    change_status(|a| a.legacy, Status::Cancelled)
}
pub(super) fn cancel_id(root: &Path, id: &TransferId) -> Result<bool> {
    let root = canonical_root(root)?;
    Ok(change_status(
        |a| a.root == root && &a.id == id,
        Status::Cancelled,
    ))
}
pub(super) fn pause_id(root: &Path, id: &TransferId) -> Result<bool> {
    let root = canonical_root(root)?;
    Ok(change_status(
        |a| a.root == root && &a.id == id && a.recovery.is_some(),
        Status::PauseRequested,
    ))
}
#[cfg(any(windows, target_os = "android"))]
pub(super) fn seal() -> Result<()> {
    if CURRENT
        .try_with(|id| change_status(|a| &a.id == id, Status::Sealed))
        .unwrap_or(false)
    {
        Ok(())
    } else {
        let paused = CURRENT
            .try_with(|id| {
                ACTIVE.lock().ok().is_some_and(|a| {
                    a.iter()
                        .any(|v| &v.id == id && v.status == Status::PauseRequested)
                })
            })
            .unwrap_or(false);
        Err(if paused {
            "Transfer paused"
        } else {
            "Transfer cancelled before publication"
        }
        .into())
    }
}
/// Mixed receive cancellation ends before its first irreversible publication.
pub(super) fn before_publication() -> Result<()> {
    CURRENT
        .try_with(|id| {
            let mut active = ACTIVE.lock().map_err(|_| "Transfer lease unavailable")?;
            let a = active
                .iter_mut()
                .find(|a| &a.id == id)
                .ok_or("Transfer ownership unavailable")?;
            // The legacy paths retain their existing per-file behavior.
            if a.legacy || a.direction != Direction::Receive {
                return Ok(());
            }
            match a.status {
                Status::Running => {
                    a.status = Status::Sealed;
                    Ok(())
                }
                Status::Sealed => Ok(()),
                Status::Cancelled => Err("Transfer cancelled".into()),
                Status::PauseRequested => Err("Transfer paused".into()),
                Status::Rejected => Err("Receiver declined transfer".into()),
            }
        })
        .unwrap_or(Ok(()))
}
pub(super) fn reject(root: &Path, session: &str, peer: &str) -> bool {
    let Ok(root) = canonical_root(root) else {
        return false;
    };
    change_status(
        |a| {
            a.root == root
                && a.direction == Direction::Send
                && a.offer
                    .as_ref()
                    .is_some_and(|b| b.session == session && b.peer == peer)
        },
        Status::Rejected,
    )
}
pub(super) async fn cancelled() -> &'static str {
    loop {
        let status = CURRENT
            .try_with(|id| {
                ACTIVE
                    .lock()
                    .ok()
                    .and_then(|a| a.iter().find(|v| &v.id == id).map(|v| v.status))
            })
            .ok()
            .flatten();
        match status {
            Some(Status::Cancelled) => return "Transfer cancelled",
            Some(Status::PauseRequested) => return "Transfer paused",
            Some(Status::Rejected) => return "Receiver declined transfer",
            None => return "Transfer ownership unavailable",
            _ => tokio::time::sleep(std::time::Duration::from_millis(40)).await,
        }
    }
}
#[cfg(any(windows, target_os = "android"))]
pub(super) fn retry_allowed() -> Result<bool> {
    CURRENT.try_with(|id| {
        let active = ACTIVE.lock().map_err(|_| "Transfer lease unavailable")?;
        let a = active
            .iter()
            .find(|a| &a.id == id)
            .ok_or("Transfer ownership unavailable")?;
        match a.status {
            Status::Running => Ok(a.recovery.is_some()),
            Status::Sealed => Ok(false),
            Status::PauseRequested => Err("Transfer paused".into()),
            Status::Cancelled => Err("Transfer cancelled".into()),
            Status::Rejected => Err("Receiver declined transfer".into()),
        }
    })?
}
#[cfg(any(windows, target_os = "android"))]
pub(super) fn reconnect_state(count: u8, waiting: bool, total: u64) {
    let _ = CURRENT.try_with(|id| {
        if let Ok(mut active) = ACTIVE.lock()
            && let Some(a) = active.iter_mut().find(|a| &a.id == id)
        {
            a.reconnects = count;
            a.reconnecting = waiting;
            if !waiting {
                a.progress = Progress::start(total);
                a.progress.phase(Phase::Preparing);
            }
        }
    });
}
#[cfg(windows)]
pub(super) fn folder_entries(done: usize, total: usize) {
    let _ = CURRENT.try_with(|id| {
        if let Ok(mut active) = ACTIVE.lock()
            && let Some(a) = active.iter_mut().find(|a| &a.id == id)
        {
            a.folder_done = done;
            a.folder_total = total;
        }
    });
}
pub(super) fn stream_parallel() -> bool {
    CURRENT
        .try_with(|id| {
            ACTIVE
                .lock()
                .ok()
                .is_some_and(|a| a.iter().any(|v| &v.id == id && v.stream_parallel))
        })
        .unwrap_or(false)
}
pub(super) fn stream_resources(block: usize, buffers: usize) {
    let _ = CURRENT.try_with(|id| {
        if let Ok(mut active) = ACTIVE.lock()
            && let Some(a) = active.iter_mut().find(|a| &a.id == id)
        {
            a.stream_block = block;
            a.stream_buffers = buffers;
        }
    });
}
/// Per-attempt outgoing pacing, with an immutable equal share for a two-job
/// admission. Never hold the registry lock while sleeping or doing I/O.
pub(super) async fn pace_stream(bytes: usize) {
    let deadline = CURRENT
        .try_with(|id| {
            let mut active = ACTIVE.lock().ok()?;
            let a = active.iter_mut().find(|a| &a.id == id)?;
            if a.stream_rate == 0 {
                return None;
            }
            let now = tokio::time::Instant::now();
            let cost = std::time::Duration::from_secs_f64(bytes as f64 / a.stream_rate as f64);
            let end = a.stream_next.unwrap_or(now).max(now) + cost;
            a.stream_next = Some(end);
            Some(end)
        })
        .ok()
        .flatten();
    if let Some(end) = deadline {
        tokio::time::sleep_until(end).await;
    }
}
pub(super) fn track_manifest(manifest: &sendnear_domain::manifest::Manifest) {
    let _ = CURRENT.try_with(|id| {
        if let Ok(mut active) = ACTIVE.lock()
            && let Some(a) = active.iter_mut().find(|a| &a.id == id)
        {
            a.files = Some(BatchProgress::new(manifest));
        }
    });
}
pub(super) fn file_event(index: usize, event: FileEvent) {
    let _ = CURRENT.try_with(|id| {
        if let Ok(mut active) = ACTIVE.lock()
            && let Some(a) = active.iter_mut().find(|a| &a.id == id)
            && let Some(files) = &mut a.files
        {
            // Invalid telemetry fails closed at the read boundary; it never
            // changes wire, publication, or cancellation semantics.
            if files.valid() && files.apply(index, event).is_err() {
                a.files_invalid = true;
            }
        }
    });
}
pub(super) fn file_advance(index: usize, bytes: u64) {
    let _ = CURRENT.try_with(|id| {
        if let Ok(mut active) = ACTIVE.lock()
            && let Some(a) = active.iter_mut().find(|a| &a.id == id)
        {
            a.progress.advance(bytes);
            if let Some(files) = &mut a.files
                && files.valid() && files.apply(index, FileEvent::Payload(bytes)).is_err()
            {
                a.files_invalid = true;
            }
        }
    });
}
pub(super) fn file_list(root: &Path, id: &TransferId, offset: usize, limit: usize) -> Result<serde_json::Value> {
    let root = canonical_root(root)?;
    let active = ACTIVE.lock().map_err(|_| "Transfer lease unavailable")?;
    let a = active.iter().find(|a| a.root == root && &a.id == id)
        .ok_or("Transfer is no longer active")?;
    if a.files_invalid { return Err("File progress unavailable".into()); }
    let Some(batch) = &a.files else {
        return Ok(serde_json::json!({"id":id.as_str(),"total":0,"offset":offset,"files":[],"individual_controls":false}));
    };
    let files = batch.files();
    let rows: Vec<_> = files.iter().enumerate().skip(offset).take(limit)
        .map(|(i,f)| serde_json::json!({"index":i,"name":f.name,"size":f.size,"payload_bytes":f.payload_bytes,
            "verification_bytes":f.verification_bytes,"state":f.phase.as_str()})).collect();
    Ok(serde_json::json!({"id":id.as_str(),"total":files.len(),"offset":offset,"files":rows,"individual_controls":false}))
}
fn row(a: &Active) -> serde_json::Value {
    let [phase, done, total] = a.progress.snapshot();
    serde_json::json!({"id":a.id.as_str(),"direction":a.direction.as_str(),"phase":phase,"completed_bytes":done,"total_bytes":total,
        "file_count":a.files.as_ref().map_or(0,|f|f.files().len()),"file_tracking_available":a.files.is_some()&&!a.files_invalid,
        "cancel_requested":a.status==Status::Cancelled,"can_cancel":a.status==Status::Running,
        "recovery_id":a.recovery.as_ref().map(TransferId::as_str),"pause_requested":a.status==Status::PauseRequested,"can_pause":a.recovery.is_some()&&a.status==Status::Running,
        "reconnects":a.reconnects,"reconnecting":a.reconnecting,
        "folder_entries_completed":a.folder_done,"folder_entries_total":a.folder_total,
        "stream_block_bytes":a.stream_block,"stream_buffer_bytes":a.stream_buffers,"stream_rate_bytes_per_second":a.stream_rate,
        "peer":a.offer.as_ref().map(|o|o.peer.as_str()),"session":a.offer.as_ref().map(|o|o.session.as_str())})
}
pub(super) fn active_snapshot(root: &Path) -> Result<serde_json::Value> {
    let root = canonical_root(root)?;
    let active = ACTIVE.lock().map_err(|_| "Transfer lease unavailable")?;
    let transfer = active.iter().find(|a| a.root == root && a.legacy).map(row);
    Ok(serde_json::json!({"transfer":transfer}))
}
pub(super) fn active_list(root: &Path) -> Result<serde_json::Value> {
    let root = canonical_root(root)?;
    let active = ACTIVE.lock().map_err(|_| "Transfer lease unavailable")?;
    Ok(
        serde_json::json!({"transfers":active.iter().filter(|a|a.root==root).map(row).collect::<Vec<_>>()}),
    )
}
fn update(id: &TransferId, f: impl FnOnce(&mut Progress)) {
    if let Ok(mut active) = ACTIVE.lock()
        && let Some(a) = active.iter_mut().find(|a| &a.id == id)
    {
        f(&mut a.progress);
    }
}
fn current(f: impl FnOnce(&mut Progress)) {
    let _ = CURRENT.try_with(|id| update(id, f));
}
pub(super) struct Guard(Option<TransferId>);
pub(super) fn start(total: u64) -> Guard {
    let id = CURRENT.try_with(Clone::clone).ok();
    if let Some(id) = &id {
        update(id, |p| *p = Progress::start(total));
    }
    Guard(id)
}
impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(id) = &self.0 {
            update(id, |p| *p = Progress::idle());
        }
    }
}
pub(super) fn phase(phase: Phase) {
    current(|p| p.phase(phase));
}
pub(super) fn advance(bytes: u64) {
    current(|p| p.advance(bytes));
}
pub(super) fn verify_start(total: u64) {
    current(|p| p.verify_start(total));
}
pub(super) fn verify_advance(bytes: u64) {
    current(|p| p.verify_advance(bytes));
}
pub(super) fn snapshot() -> [u64; 3] {
    ACTIVE
        .lock()
        .ok()
        .and_then(|a| a.iter().find(|a| a.legacy).map(|a| a.progress.snapshot()))
        .unwrap_or([0; 3])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mixed_publication_seals_only_receiver() {
        let root = std::env::temp_dir().join(format!(
            "sendnear-progress-{}",
            crate::app_session::nonce().unwrap()
        ));
        std::fs::create_dir(&root).unwrap();
        let send = TransferId::parse(&"a".repeat(32)).unwrap();
        let receive = TransferId::parse(&"b".repeat(32)).unwrap();
        let pair = || {
            [
                (
                    send.clone(),
                    OfferBinding {
                        peer: "a".repeat(64),
                        session: "1".repeat(32),
                    },
                    Direction::Send,
                ),
                (
                    receive.clone(),
                    OfferBinding {
                        peer: "b".repeat(64),
                        session: "2".repeat(32),
                    },
                    Direction::Receive,
                ),
            ]
        };
        {
            let (_send, _receive) = CancelGuard::acquire_pair(&root, pair()).unwrap();
            scope(receive.clone(), async {
                before_publication().unwrap();
                before_publication().unwrap();
                assert!(!cancel_id(&root, &receive).unwrap());
                assert!(cancel_id(&root, &send).unwrap());
            })
            .await;
            assert_eq!(scope(send.clone(), cancelled()).await, "Transfer cancelled");
        }
        {
            let (_send, _receive) = CancelGuard::acquire_pair(&root, pair()).unwrap();
            assert!(cancel_id(&root, &receive).unwrap());
            scope(receive.clone(), async {
                assert_eq!(
                    before_publication().unwrap_err().to_string(),
                    "Transfer cancelled"
                );
            })
            .await;
            assert!(cancel_id(&root, &send).unwrap());
        }
        assert_eq!(
            active_list(&root).unwrap()["transfers"],
            serde_json::json!([])
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
