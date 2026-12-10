//! Durable, bounded outgoing intent queue. No paths, descriptors or peer cards are stored.
use crate::Result;
use rusqlite::{Connection, OpenFlags, TransactionBehavior, params};
use sendnear_domain::transfer::{TransferId, TransferState};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::Duration,
};

const MAX_PENDING: i64 = 32;
const MAX_HISTORY: i64 = 128;
const NAME: &str = "transfer-queue-v1.sqlite3";
static GATE: Mutex<()> = Mutex::new(());

fn gate() -> Result<MutexGuard<'static, ()>> {
    GATE.try_lock().map_err(|_| "Transfer queue busy".into())
}
fn path(root: &Path) -> Result<PathBuf> {
    if !root.is_absolute()
        || !root.is_dir()
        || root.as_os_str().len() > crate::config::MAX_ROOT_BYTES
    {
        return Err("Invalid application directory".into());
    }
    let root = std::fs::canonicalize(root)?;
    for name in [
        NAME,
        "transfer-queue-v1.sqlite3-journal",
        "transfer-queue-v1.sqlite3-wal",
        "transfer-queue-v1.sqlite3-shm",
    ] {
        match std::fs::symlink_metadata(root.join(name)) {
            Ok(m) => {
                if !m.is_file() || m.file_type().is_symlink() {
                    return Err("Invalid queue file".into());
                }
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if m.file_attributes() & 0x400 != 0 {
                        return Err("Invalid queue file".into());
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(root.join(NAME))
}
fn open(root: &Path, create: bool) -> Result<Option<Connection>> {
    let path = path(root)?;
    if !create && !path.exists() {
        return Ok(None);
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | if create {
            OpenFlags::SQLITE_OPEN_CREATE
        } else {
            OpenFlags::empty()
        };
    let mut db = Connection::open_with_flags(path, flags)?;
    db.busy_timeout(Duration::from_millis(250))?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA synchronous=FULL;")?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    match version{
        0 if create=>tx.execute_batch("CREATE TABLE queued_transfer(
            ordinal INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, intent TEXT NOT NULL,
            state TEXT NOT NULL CHECK(state IN ('queued','running','completed','failed','cancelled','interrupted')),
            created INTEGER NOT NULL, finished INTEGER);
            CREATE UNIQUE INDEX queue_pending_intent ON queued_transfer(intent) WHERE state IN ('queued','running');
            PRAGMA user_version=1;")?,
        1=>{},
        _=>return Err("Unsupported transfer queue schema".into()),
    }
    tx.commit()?;
    Ok(Some(db))
}
pub(crate) fn enqueue(root: &Path, intent: &str) -> Result<Value> {
    let _guard = gate()?;
    let mut db = open(root, true)?.ok_or("Queue unavailable")?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM queued_transfer WHERE state IN ('queued','running')",
        [],
        |r| r.get(0),
    )?;
    if count >= MAX_PENDING {
        return Err("Transfer queue is full".into());
    }
    let duplicate:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM queued_transfer WHERE intent=?1 AND state IN ('queued','running'))",[intent],|r|r.get(0))?;
    if duplicate {
        return Err("Matching transfer already queued".into());
    }
    let id = crate::app_session::nonce()?;
    tx.execute(
        "INSERT INTO queued_transfer(id,intent,state,created) VALUES(?1,?2,'queued',unixepoch())",
        params![id, intent],
    )?;
    tx.execute("DELETE FROM queued_transfer WHERE ordinal IN (SELECT ordinal FROM queued_transfer WHERE state NOT IN ('queued','running') ORDER BY ordinal DESC LIMIT -1 OFFSET ?1)",[MAX_HISTORY])?;
    tx.commit()?;
    Ok(json!({"id":id,"state":"queued"}))
}
pub(crate) fn list(root: &Path) -> Result<Value> {
    let _guard = gate()?;
    let Some(db) = open(root, false)? else {
        return Ok(json!({"jobs":[],"capacity":MAX_PENDING}));
    };
    let mut stmt =
        db.prepare("SELECT id,state,created,finished FROM queued_transfer ORDER BY ordinal")?;
    let jobs = stmt
        .query_map([], |r| {
            Ok(
                json!({"id":r.get::<_,String>(0)?,"state":r.get::<_,String>(1)?,
        "created":r.get::<_,i64>(2)?,"finished":r.get::<_,Option<i64>>(3)?}),
            )
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!({"jobs":jobs,"capacity":MAX_PENDING}))
}
pub(crate) fn cancel(root: &Path, id: &TransferId) -> Result<Value> {
    let _guard = gate()?;
    let Some(db) = open(root, false)? else {
        return Ok(json!({"cancelled":false}));
    };
    let changed=db.execute("UPDATE queued_transfer SET state='cancelled',finished=unixepoch() WHERE id=?1 AND state='queued'",[id.as_str()])?;
    Ok(json!({"cancelled":changed==1}))
}
/// Caller must hold the lifecycle writer lease for the entire execution.
pub(crate) fn claim(root: &Path, id: &TransferId, intent: &str) -> Result<()> {
    let _guard = gate()?;
    let mut db = open(root, false)?.ok_or("Queue unavailable")?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let running: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM queued_transfer WHERE state='running')",
        [],
        |r| r.get(0),
    )?;
    if running {
        return Err("Recover interrupted queue job before dispatch".into());
    }
    let changed=tx.execute("UPDATE queued_transfer SET state='running' WHERE id=?1 AND intent=?2 AND state='queued' AND ordinal=(SELECT min(ordinal) FROM queued_transfer WHERE state='queued')",params![id.as_str(),intent])?;
    if changed != 1 {
        return Err("Job is not next in queue or selection changed".into());
    }
    tx.commit()?;
    Ok(())
}
pub(crate) fn finish(root: &Path, id: &TransferId, state: TransferState) -> Result<()> {
    if !TransferState::Running.can_transition_to(state) {
        return Err("Invalid queue transition".into());
    }
    // Finalization must not lose the race with an ordinary list/enqueue call.
    let _guard = GATE.lock().map_err(|_| "Transfer queue unavailable")?;
    let Some(db) = open(root, false)? else {
        return Err("Queue unavailable".into());
    };
    if db.execute(
        "UPDATE queued_transfer SET state=?1,finished=unixepoch() WHERE id=?2 AND state='running'",
        params![state.as_str(), id.as_str()],
    )? != 1
    {
        return Err("Queue state conflict".into());
    }
    Ok(())
}
/// Caller holds the exclusive lifecycle writer lease, so no active owner can be stolen.
pub(crate) fn recover(
    root: &Path,
    lookup: impl Fn(&str) -> Result<Option<TransferState>>,
) -> Result<Value> {
    let _guard = gate()?;
    let Some(mut db) = open(root, false)? else {
        return Ok(json!({"interrupted":0,"reconciled":0}));
    };
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let ids: Vec<String> = {
        let mut stmt = tx.prepare("SELECT id FROM queued_transfer WHERE state='running'")?;
        stmt.query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?
    };
    let mut interrupted = 0;
    let mut reconciled = 0;
    for id in ids {
        let state = match lookup(&id)? {
            Some(s)
                if s != TransferState::Paused && TransferState::Running.can_transition_to(s) =>
            {
                s
            }
            _ => TransferState::Interrupted,
        };
        tx.execute("UPDATE queued_transfer SET state=?1,finished=unixepoch() WHERE id=?2 AND state='running'",params![state.as_str(),id])?;
        if state == TransferState::Interrupted {
            interrupted += 1;
        } else {
            reconciled += 1;
        }
    }
    tx.commit()?;
    Ok(json!({"interrupted":interrupted,"reconciled":reconciled}))
}
