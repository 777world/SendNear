//! Local durable batch intent and per-file retry admission; no network paths.
use super::{SqliteTransferStore, checked_path};
use crate::Result;
use rusqlite::{Connection, OpenFlags, Transaction, params};
use sendnear_domain::{
    manifest::{Manifest, ManifestEntry},
    transfer::{Direction, TransferId, TransferState},
};
use serde_json::{Value, json};
use std::{io::Read, path::Path, time::Duration};

const MAX_BATCHES: i64 = 16;
const MAX_FILES: usize = sendnear_domain::manifest::MAX_FILES;
const MAX_ATTEMPTS: i64 = 4;

pub(crate) struct Binding {
    pub(crate) batch_id: TransferId,
    pub(crate) recovery_id: TransferId,
    pub(crate) descriptor: String,
    pub(crate) peer: String,
}

fn enabled() -> Result<()> {
    if cfg!(windows) {
        Ok(())
    } else {
        Err("Checkpoint batches are currently Windows-only".into())
    }
}
fn bounded_cert(path: &Path) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    std::fs::File::open(path)?
        .take(32769)
        .read_to_end(&mut buf)?;
    if buf.is_empty() || buf.len() > 32768 {
        return Err("Invalid local pairing identity".into());
    }
    Ok(buf)
}
fn peer(root: &Path) -> Result<String> {
    let local = bounded_cert(&root.join("identity").join("cert"))?;
    let remote = bounded_cert(&root.join("peer.cert"))?;
    let mut h = blake3::Hasher::new();
    h.update(blake3::hash(&local).as_bytes());
    h.update(blake3::hash(&remote).as_bytes());
    Ok(h.finalize().to_hex().to_string())
}
fn descriptor(v: &Value) -> Result<String> {
    let id = v["recovery_id"].as_str().ok_or("Missing recovery id")?;
    let name = v["name"].as_str().ok_or("Missing file name")?;
    let size = v["size"].as_u64().ok_or("Missing file size")?;
    let hash =
        *blake3::Hash::from_hex(v["hash"].as_str().ok_or("Missing file digest")?)?.as_bytes();
    let mut h = blake3::Hasher::new();
    h.update(b"sendnear-batch-file/1");
    h.update(id.as_bytes());
    h.update(&size.to_be_bytes());
    h.update(&hash);
    h.update(name.as_bytes());
    Ok(h.finalize().to_hex().to_string())
}
pub(super) fn schema(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS checkpoint_batch(
        id TEXT PRIMARY KEY, direction TEXT NOT NULL CHECK(direction IN ('send','receive')),
        peer TEXT NOT NULL, created INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS checkpoint_batch_file(
        recovery_id TEXT PRIMARY KEY, batch_id TEXT NOT NULL, ordinal INTEGER NOT NULL,
        descriptor TEXT NOT NULL, name TEXT NOT NULL, size INTEGER NOT NULL,
        state TEXT NOT NULL CHECK(state IN ('pending','running','completed','failed','paused','cancelled','interrupted')),
        attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts BETWEEN 0 AND 4),
        last_attempt TEXT, reason TEXT,
        UNIQUE(batch_id,ordinal));")?;
    Ok(())
}
pub(crate) fn create(root: &Path, direction: &str, files: &[Value]) -> Result<Value> {
    enabled()?;
    if !matches!(direction, "send" | "receive") || files.is_empty() || files.len() > MAX_FILES {
        return Err("Invalid checkpoint batch".into());
    }
    let mut entries = Vec::with_capacity(files.len());
    let mut ids = std::collections::HashSet::new();
    for f in files {
        let id = f["recovery_id"].as_str().ok_or("Missing recovery id")?;
        if TransferId::parse(id).is_none() || !ids.insert(id) {
            return Err("Duplicate or invalid recovery id".into());
        }
        let name = f["name"].as_str().ok_or("Missing file name")?;
        if name.contains('/') || name.starts_with('.') {
            return Err("Only flat file names supported".into());
        }
        entries.push(ManifestEntry {
            name: name.to_owned(),
            size: f["size"].as_u64().ok_or("Missing size")?,
            hash: *blake3::Hash::from_hex(f["hash"].as_str().ok_or("Missing digest")?)?.as_bytes(),
        });
    }
    Manifest::new(entries)?;
    let binding = peer(root)?;
    let mut store = SqliteTransferStore::open(root)?;
    let tx = store.db.transaction()?;
    let count: i64 = tx.query_row("SELECT count(*) FROM checkpoint_batch", [], |r| r.get(0))?;
    if count >= MAX_BATCHES {
        return Err("Batch storage capacity reached; inspect retained records".into());
    }
    let id = crate::app_session::nonce()?;
    tx.execute(
        "INSERT INTO checkpoint_batch(id,direction,peer,created) VALUES(?1,?2,?3,unixepoch())",
        params![id, direction, binding],
    )?;
    for (i, f) in files.iter().enumerate() {
        let recovery = f["recovery_id"].as_str().ok_or("Missing recovery id")?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM checkpoint_batch_file WHERE recovery_id=?1)",
            [recovery],
            |r| r.get(0),
        )?;
        if exists {
            return Err("Recovery ID already belongs to a batch".into());
        }
        tx.execute("INSERT INTO checkpoint_batch_file(recovery_id,batch_id,ordinal,descriptor,name,size,state) VALUES(?1,?2,?3,?4,?5,?6,'pending')",
            params![recovery,id,i as i64,descriptor(f)?,f["name"].as_str(),f["size"].as_u64().ok_or("Missing size")? as i64])?;
    }
    tx.commit()?;
    Ok(json!({"batch_id":id,"files":files.len(),"max_attempts_per_file":MAX_ATTEMPTS}))
}
pub(crate) fn binding(
    root: &Path,
    batch_id: TransferId,
    recovery_id: TransferId,
    v: &Value,
) -> Result<Binding> {
    enabled()?;
    Ok(Binding {
        batch_id,
        recovery_id,
        descriptor: descriptor(v)?,
        peer: peer(root)?,
    })
}
pub(super) fn claim(
    tx: &Transaction<'_>,
    binding: Option<&Binding>,
    recovery: Option<&TransferId>,
    id: &TransferId,
    direction: Direction,
) -> Result<()> {
    let Some(recovery) = recovery else {
        return Ok(());
    };
    let Some(b) = binding else {
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM checkpoint_batch_file WHERE recovery_id=?1)",
            [recovery.as_str()],
            |r| r.get(0),
        )?;
        if exists {
            return Err("Registered recovery requires batch_file_run".into());
        }
        return Ok(());
    };
    if b.recovery_id != *recovery {
        return Err("Batch recovery mismatch".into());
    }
    // Never silently replay an interrupted attempt: its publication outcome
    // may be ambiguous. Explicit local reconciliation is required first.
    let changed=tx.execute("UPDATE checkpoint_batch_file SET state='running',attempts=attempts+1,last_attempt=?1,reason=NULL
        WHERE batch_id=?2 AND recovery_id=?3 AND descriptor=?4 AND state IN ('pending','failed','paused')
        AND attempts<?5 AND EXISTS(SELECT 1 FROM checkpoint_batch b WHERE b.id=?2 AND b.peer=?6 AND b.direction=?7)",
        params![id.as_str(),b.batch_id.as_str(),recovery.as_str(),b.descriptor,MAX_ATTEMPTS,b.peer,direction.as_str()])?;
    if changed != 1 {
        return Err(
            "Batch file not eligible, descriptor/peer mismatch, or retry budget exhausted".into(),
        );
    }
    Ok(())
}
pub(super) fn finish(
    tx: &Transaction<'_>,
    binding: &Binding,
    rowid: i64,
    state: TransferState,
) -> Result<()> {
    let reason = match state {
        TransferState::Completed => None,
        TransferState::Failed => Some("transfer_failed"),
        TransferState::Paused => Some("local_pause"),
        TransferState::Cancelled => Some("local_cancel"),
        TransferState::Interrupted => Some("interrupted"),
        TransferState::Running => return Err("Invalid batch transition".into()),
    };
    if tx.execute("UPDATE checkpoint_batch_file SET state=?1,reason=?2 WHERE batch_id=?3 AND recovery_id=?4 AND state='running'
        AND last_attempt=(SELECT attempt_id FROM transfer_attempt WHERE id=?5)",
        params![state.as_str(),reason,binding.batch_id.as_str(),binding.recovery_id.as_str(),rowid])?!=1{
        return Err("Batch outcome state conflict".into());
    }
    Ok(())
}
pub(crate) fn status(root: &Path, id: &TransferId) -> Result<Value> {
    enabled()?;
    let path = checked_path(root)?;
    if !path.exists() {
        return Err("Batch not found".into());
    }
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(Duration::from_millis(250))?;
    let direction: String = db.query_row(
        "SELECT direction FROM checkpoint_batch WHERE id=?1",
        [id.as_str()],
        |r| r.get(0),
    )?;
    let mut query=db.prepare("SELECT recovery_id,name,size,state,attempts,last_attempt,reason FROM checkpoint_batch_file WHERE batch_id=?1 ORDER BY ordinal")?;
    let files=query.query_map([id.as_str()],|row|{
        let state:String=row.get(3)?;let attempts:i64=row.get(4)?;
        Ok(json!({"recovery_id":row.get::<_,String>(0)?,"name":row.get::<_,String>(1)?,"size":row.get::<_,i64>(2)?,
            "retry_eligible":matches!(state.as_str(),"pending"|"failed"|"paused")&&attempts<MAX_ATTEMPTS,
            "state":state,"attempts":attempts,"last_attempt":row.get::<_,Option<String>>(5)?,"reason":row.get::<_,Option<String>>(6)?}))
    })?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(
        json!({"batch_id":id.as_str(),"direction":direction,"files":files,"max_attempts_per_file":MAX_ATTEMPTS}),
    )
}
pub(crate) fn recover(root: &Path, id: &TransferId) -> Result<Value> {
    enabled()?;
    let mut store = SqliteTransferStore::open(root)?;
    let tx = store.db.transaction()?;
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM checkpoint_batch WHERE id=?1)",
        [id.as_str()],
        |r| r.get(0),
    )?;
    if !exists {
        return Err("Batch not found".into());
    }
    // The exclusive lifecycle writer guarantees there is no live owner here.
    // Mark ambiguous interrupted files as non-retryable, never as successful.
    tx.execute("UPDATE transfer_attempt SET state='interrupted',finished=unixepoch() WHERE state='running' AND attempt_id IN
        (SELECT last_attempt FROM checkpoint_batch_file WHERE batch_id=?1 AND state='running')",[id.as_str()])?;
    let n=tx.execute("UPDATE checkpoint_batch_file SET state='interrupted',reason='publication_unknown' WHERE batch_id=?1 AND state='running'",[id.as_str()])?;
    tx.commit()?;
    Ok(json!({"interrupted":n,"requires_manual_review":n>0}))
}
