//! SQLite lifecycle adapter. Only attempt metadata is stored, never file paths or keys.
use rusqlite::{Connection, OpenFlags, params};
use sendnear_application::TransferStore;
use sendnear_domain::transfer::{Direction, TransferId, TransferState};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

pub(crate) mod batch;

pub(crate) struct SqliteTransferStore {
    db: Connection,
    active: Option<i64>,
    recovery: Option<TransferId>,
    batch: Option<batch::Binding>,
}

impl SqliteTransferStore {
    pub(crate) fn open(root: &Path) -> crate::Result<Self> {
        let path = checked_path(root)?;
        let db = Connection::open(path)?;
        db.busy_timeout(Duration::from_millis(250))?;
        // The exclusive locking mode retains the writer lock across commits.
        // A second live engine cannot mark the first engine interrupted.
        db.execute_batch("PRAGMA locking_mode=EXCLUSIVE; PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL; BEGIN EXCLUSIVE;")?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        match version {
            0 => {
                db.execute_batch("CREATE TABLE IF NOT EXISTS transfer_attempt(
                    id INTEGER PRIMARY KEY, direction TEXT NOT NULL CHECK(direction IN ('send','receive')),
                    state TEXT NOT NULL CHECK(state IN ('running','completed','failed','cancelled','interrupted')),
                    started INTEGER NOT NULL, finished INTEGER);
                    ALTER TABLE transfer_attempt ADD COLUMN attempt_id TEXT;
                    UPDATE transfer_attempt SET attempt_id=lower(hex(randomblob(16))) WHERE attempt_id IS NULL;
                    CREATE UNIQUE INDEX transfer_attempt_identity ON transfer_attempt(attempt_id);
                    PRAGMA user_version=1;")?;
            }
            1 => {}
            _ => return Err("Unsupported transfer journal schema".into()),
        }
        // Previous local builds insert attempts without an ID. Preserve their
        // records across rollback/upgrade rather than rejecting the older ABI.
        db.execute_batch("UPDATE transfer_attempt SET attempt_id=lower(hex(randomblob(16))) WHERE attempt_id IS NULL;
            CREATE TRIGGER IF NOT EXISTS transfer_attempt_legacy_identity
            AFTER INSERT ON transfer_attempt WHEN NEW.attempt_id IS NULL
            BEGIN UPDATE transfer_attempt SET attempt_id=lower(hex(randomblob(16))) WHERE id=NEW.id; END;
            CREATE TABLE IF NOT EXISTS checkpoint_attempt(
                attempt_id TEXT PRIMARY KEY, recovery_id TEXT NOT NULL,
                paused INTEGER NOT NULL DEFAULT 0 CHECK(paused IN (0,1)));
            DELETE FROM checkpoint_attempt WHERE attempt_id NOT IN (SELECT attempt_id FROM transfer_attempt);")?;
        batch::schema(&db)?;
        db.execute_batch("COMMIT;")?;
        Ok(Self {
            db,
            active: None,
            recovery: None,
            batch: None,
        })
    }
    pub(crate) fn bind_batch(&mut self, binding: batch::Binding) {
        self.batch = Some(binding);
    }
    pub(crate) fn bind_recovery(&mut self, id: TransferId) {
        self.recovery = Some(id);
    }
    /// Admit the complete batch atomically under the exclusive process lease.
    pub(crate) fn begin_parallel(
        &mut self,
        attempts: [(&TransferId, Direction); 2],
    ) -> crate::Result<()> {
        if self.active.is_some() || attempts[0].0 == attempts[1].0 {
            return Err("Invalid parallel admission".into());
        }
        let tx = self.db.transaction()?;
        tx.execute("UPDATE transfer_attempt SET state='interrupted',finished=unixepoch() WHERE state='running'",[])?;
        for (id, direction) in attempts {
            tx.execute("INSERT INTO transfer_attempt(direction,state,started,attempt_id) VALUES(?1,'running',unixepoch(),?2)",params![direction.as_str(),id.as_str()])?;
        }
        tx.execute("DELETE FROM transfer_attempt WHERE id IN (SELECT id FROM transfer_attempt WHERE state!='running' ORDER BY id DESC LIMIT -1 OFFSET 998)",[])?;
        tx.commit()?;
        Ok(())
    }
    pub(crate) fn finish_parallel(
        &mut self,
        id: &TransferId,
        state: TransferState,
    ) -> crate::Result<()> {
        if self.active.is_some()
            || state == TransferState::Paused
            || !TransferState::Running.can_transition_to(state)
        {
            return Err("Invalid parallel transition".into());
        }
        let tx = self.db.transaction()?;
        if tx.execute("UPDATE transfer_attempt SET state=?1,finished=unixepoch() WHERE attempt_id=?2 AND state='running'",params![state.as_str(),id.as_str()])?!=1{return Err("Parallel attempt state conflict".into());}
        tx.commit()?;
        Ok(())
    }
    /// Reconciliation uses the same exclusive connection as the transfer writer.
    pub(crate) fn state_for(&self, id: &str) -> crate::Result<Option<TransferState>> {
        use rusqlite::OptionalExtension;
        let state: Option<String> = self
            .db
            .query_row(
                "SELECT state FROM transfer_attempt WHERE attempt_id=?1",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(match state.as_deref() {
            Some("running") => Some(TransferState::Running),
            Some("completed") => Some(TransferState::Completed),
            Some("failed") => Some(TransferState::Failed),
            Some("cancelled") => Some(TransferState::Cancelled),
            Some("interrupted") => Some(TransferState::Interrupted),
            None => None,
            _ => return Err("Invalid lifecycle state".into()),
        })
    }
}

fn checked_path(root: &Path) -> crate::Result<PathBuf> {
    if !root.is_absolute() || !root.is_dir() {
        return Err("invalid application directory".into());
    }
    let path = root.join("transfer-lifecycle-v1.sqlite3");
    match std::fs::symlink_metadata(&path) {
        Ok(m) => {
            if !m.is_file() || m.file_type().is_symlink() {
                return Err("Invalid transfer journal".into());
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if m.file_attributes() & 0x400 != 0 {
                    return Err("Invalid transfer journal".into());
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    Ok(path)
}

/// Idle history query; read-only, never initializes an absent journal.
pub(crate) fn history(root: &Path, limit: usize) -> crate::Result<Value> {
    let path = checked_path(root)?;
    if !path.exists() {
        return Ok(json!({"attempts":[]}));
    }
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(Duration::from_millis(250))?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version != 1 {
        return Err("Transfer history requires journal migration on next transfer".into());
    }
    let extension:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='checkpoint_attempt')",[],|r|r.get(0))?;
    let sql = if extension {
        "SELECT a.attempt_id,a.direction,CASE WHEN c.paused=1 AND a.state='interrupted' THEN 'paused' ELSE a.state END,a.started,a.finished,c.recovery_id FROM transfer_attempt a LEFT JOIN checkpoint_attempt c ON a.attempt_id=c.attempt_id ORDER BY a.id DESC LIMIT ?1"
    } else {
        "SELECT attempt_id,direction,state,started,finished,NULL FROM transfer_attempt ORDER BY id DESC LIMIT ?1"
    };
    let mut query = db.prepare(sql)?;
    let rows=query.query_map([limit as i64],|r|{
        Ok(json!({"id":r.get::<_,String>(0)?,"direction":r.get::<_,String>(1)?,
            "state":r.get::<_,String>(2)?,"started":r.get::<_,i64>(3)?,"finished":r.get::<_,Option<i64>>(4)?,"recovery_id":r.get::<_,Option<String>>(5)?}))
    })?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!({"attempts":rows}))
}

impl TransferStore for SqliteTransferStore {
    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn begin(&mut self, id: &TransferId, direction: Direction) -> crate::Result<()> {
        if self.active.is_some() {
            return Err("Transfer attempt already active".into());
        }
        let tx = self.db.transaction()?;
        tx.execute("UPDATE transfer_attempt SET state='interrupted', finished=unixepoch() WHERE state='running'", [])?;
        tx.execute("INSERT INTO transfer_attempt(direction,state,started,attempt_id) VALUES(?1,'running',unixepoch(),?2)", params![direction.as_str(),id.as_str()])?;
        let rowid = tx.last_insert_rowid();
        batch::claim(
            &tx,
            self.batch.as_ref(),
            self.recovery.as_ref(),
            id,
            direction,
        )?;
        if let Some(recovery) = &self.recovery {
            tx.execute(
                "INSERT INTO checkpoint_attempt(attempt_id,recovery_id) VALUES(?1,?2)",
                params![id.as_str(), recovery.as_str()],
            )?;
        }
        tx.execute("DELETE FROM transfer_attempt WHERE id IN
            (SELECT id FROM transfer_attempt WHERE state!='running' ORDER BY id DESC LIMIT -1 OFFSET 999)", [])?;
        tx.commit()?;
        self.active = Some(rowid);
        Ok(())
    }

    fn finish(&mut self, state: TransferState) -> crate::Result<()> {
        if !TransferState::Running.can_transition_to(state) {
            return Err("Invalid transfer state transition".into());
        }
        let id = self.active.ok_or("No active transfer attempt")?;
        let tx = self.db.transaction()?;
        // Preserve compatibility: older binaries see a paused attempt as interrupted.
        let persisted = if state == TransferState::Paused {
            if self.recovery.is_none() || tx.execute("UPDATE checkpoint_attempt SET paused=1 WHERE attempt_id=(SELECT attempt_id FROM transfer_attempt WHERE id=?1)",[id])?!=1{return Err("Pause metadata unavailable".into());}
            TransferState::Interrupted
        } else {
            state
        };
        if tx.execute("UPDATE transfer_attempt SET state=?1,finished=unixepoch() WHERE id=?2 AND state='running'",
            params![persisted.as_str(),id])? != 1 { return Err("Transfer state conflict".into()); }
        if let Some(binding) = &self.batch {
            batch::finish(&tx, binding, id, state)?;
        }
        tx.commit()?;
        self.active = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persists_and_recovers_only_after_exclusive_owner_releases() {
        let root = std::env::temp_dir().join(format!(
            "sendnear-lifecycle-{}",
            crate::app_session::nonce().unwrap()
        ));
        std::fs::create_dir(&root).unwrap();
        {
            let mut store = SqliteTransferStore::open(&root).unwrap();
            store
                .begin(
                    &TransferId::parse(&"a".repeat(32)).unwrap(),
                    Direction::Send,
                )
                .unwrap();
            assert!(SqliteTransferStore::open(&root).is_err());
            // Simulated abandoned attempt: committed running record, no finish.
        }
        {
            let mut store = SqliteTransferStore::open(&root).unwrap();
            store
                .begin(
                    &TransferId::parse(&"b".repeat(32)).unwrap(),
                    Direction::Receive,
                )
                .unwrap();
            store.finish(TransferState::Completed).unwrap();
            assert!(store.finish(TransferState::Completed).is_err());
            let states: Vec<String> = store
                .db
                .prepare("SELECT state FROM transfer_attempt ORDER BY id")
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            assert_eq!(states, ["interrupted", "completed"]);
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

pub(crate) mod live_batch;
