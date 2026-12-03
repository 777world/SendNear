//! Controlled per-destination recovery journal. SQLite owns the single-writer lock.
//! Only local test paths; production OS-handle confinement is a separate gate.
use super::{Result, verify};
use rusqlite::{Connection, OptionalExtension, params};
use std::{path::Path, time::Duration};
type Digest = [u8; 32];

#[derive(Debug, Clone, Copy)]
pub(super) struct Checkpoint {
    pub offset: u64,
    pub hash: Digest,
}
pub(super) struct Journal {
    db: Connection,
    size: u64,
    current: Checkpoint,
}

impl Journal {
    pub(super) fn open(path: &Path, size: u64, expected: Digest, peer: Digest) -> Result<Self> {
        if size > i64::MAX as u64 {
            return Err("manifest too large".into());
        }
        let db = Connection::open(path)?;
        db.busy_timeout(Duration::ZERO)?;
        db.execute_batch("PRAGMA locking_mode=EXCLUSIVE; PRAGMA journal_mode=DELETE; PRAGMA synchronous=EXTRA; BEGIN EXCLUSIVE;
            CREATE TABLE IF NOT EXISTS checkpoint(
                id INTEGER PRIMARY KEY CHECK(id=1), version INTEGER NOT NULL CHECK(version=1),
                size INTEGER NOT NULL CHECK(size>=0), expected BLOB NOT NULL CHECK(length(expected)=32),
                peer BLOB NOT NULL CHECK(length(peer)=32), offset INTEGER NOT NULL CHECK(offset>=0 AND offset<=size),
                prefix BLOB NOT NULL CHECK(length(prefix)=32));")?;
        let row = db
            .query_row(
                "SELECT size,expected,peer,offset,prefix FROM checkpoint WHERE id=1",
                [],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Vec<u8>>(1)?,
                        r.get::<_, Vec<u8>>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, Vec<u8>>(4)?,
                    ))
                },
            )
            .optional()?;
        let current = match row {
            Some((s, h, p, o, prefix)) => {
                if s != size as i64 || h != expected || p != peer || o < 0 || o > s {
                    return Err("journal manifest/peer mismatch".into());
                }
                Checkpoint {
                    offset: o as u64,
                    hash: prefix.try_into().map_err(|_| "invalid checkpoint digest")?,
                }
            }
            None => {
                let hash = *blake3::hash(&[]).as_bytes();
                db.execute(
                    "INSERT INTO checkpoint VALUES(1,1,?1,?2,?3,0,?4)",
                    params![size as i64, &expected[..], &peer[..], &hash[..]],
                )?;
                Checkpoint { offset: 0, hash }
            }
        };
        db.execute_batch("COMMIT;")?;
        Ok(Self { db, size, current })
    }
    pub(super) fn checkpoint(&self) -> Checkpoint {
        self.current
    }
    /// Call only after the corresponding file bytes have been synchronized.
    pub(super) fn commit(&mut self, next: Checkpoint) -> Result<()> {
        if next.offset <= self.current.offset || next.offset > self.size {
            return Err("invalid checkpoint transition".into());
        }
        let tx = self.db.transaction()?;
        let updated = tx.execute(
            "UPDATE checkpoint SET offset=?1,prefix=?2 WHERE id=1 AND offset=?3 AND prefix=?4",
            params![
                next.offset as i64,
                &next.hash[..],
                self.current.offset as i64,
                &self.current.hash[..]
            ],
        )?;
        if updated != 1 {
            return Err("checkpoint compare-and-swap failed".into());
        }
        tx.commit()?;
        self.current = next;
        Ok(())
    }
    pub(super) fn validate(&self, offset: u64, actual: Digest) -> Result<()> {
        if offset != self.current.offset {
            return Err("checkpoint length mismatch".into());
        }
        verify(self.current.hash, actual).map_err(|_| "checkpoint content mismatch".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Temp(std::path::PathBuf);
    impl Temp {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let p = std::env::temp_dir().join(format!(
                "sendnear-journal-{}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn reopen_and_bind() {
        let t = Temp::new();
        let p = t.0.join("db");
        let h = [1; 32];
        let peer = [2; 32];
        let mut j = Journal::open(&p, 100, h, peer).unwrap();
        let cp = Checkpoint {
            offset: 50,
            hash: [3; 32],
        };
        j.commit(cp).unwrap();
        assert!(j.commit(cp).is_err());
        assert!(Journal::open(&p, 100, h, peer).is_err());
        drop(j);
        assert!(Journal::open(&p, 100, h, [9; 32]).is_err());
        assert!(Journal::open(&p, 101, h, peer).is_err());
        assert!(Journal::open(&p, 100, [9; 32], peer).is_err());
        let j = Journal::open(&p, 100, h, peer).unwrap();
        assert_eq!(j.checkpoint().offset, 50);
        j.validate(50, [3; 32]).unwrap();
        assert!(j.validate(50, [4; 32]).is_err());
        assert!(j.validate(51, [3; 32]).is_err());
    }
}
