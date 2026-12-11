//! Additive SQLite journal for the v2 coordinator. Uses the existing exclusive
//! lifecycle connection. No peer-supplied paths, keys or file names stored.
use super::SqliteTransferStore;
use crate::protocol::batch_v2::{Binding, Digest, Role, state_code, state_from_code};
use rusqlite::{OptionalExtension, Transaction, params};
use sendnear_application::granular::{Coordinator, Failure, Journal};
use sendnear_domain::{
    granular::{Batch, CHECKPOINT_BYTES, Command, Event, Lease, State},
    transfer::TransferId,
};
use std::{fmt, path::Path};

const MAX_BATCHES: i64 = 16;
const INTERRUPTED: u8 = 11;
#[derive(Debug)]
pub struct JournalError(Box<dyn std::error::Error + Send + Sync>);
impl fmt::Display for JournalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Granular batch journal error")
    }
}
impl std::error::Error for JournalError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.0.as_ref())
    }
}
impl From<Box<dyn std::error::Error + Send + Sync>> for JournalError {
    fn from(e: Box<dyn std::error::Error + Send + Sync>) -> Self {
        Self(e)
    }
}
type Result<T> = crate::Result<T>;
struct SqliteJournal {
    store: SqliteTransferStore,
    binding: Binding,
}
fn schema(store: &SqliteTransferStore) -> Result<()> {
    store.db.execute_batch(
        "CREATE TABLE IF NOT EXISTS live_batch_v2(
        id TEXT PRIMARY KEY, binding BLOB NOT NULL CHECK(length(binding)=32),
        role INTEGER NOT NULL CHECK(role IN (0,1)),
        sequence INTEGER NOT NULL CHECK(sequence>=0),
        abandoned INTEGER NOT NULL CHECK(abandoned IN (0,1)),
        count INTEGER NOT NULL CHECK(count BETWEEN 1 AND 128));
        CREATE TABLE IF NOT EXISTS live_batch_file_v2(
        batch_id TEXT NOT NULL, ordinal INTEGER NOT NULL CHECK(ordinal BETWEEN 0 AND 127),
        size INTEGER NOT NULL CHECK(size BETWEEN 0 AND 68719476736),
        durable INTEGER NOT NULL CHECK(durable BETWEEN 0 AND size),
        generation INTEGER NOT NULL CHECK(generation>=0),
        revision INTEGER NOT NULL CHECK(revision>=0),
        state INTEGER NOT NULL CHECK(state BETWEEN 0 AND 11),
        PRIMARY KEY(batch_id,ordinal));",
    )?;
    Ok(())
}
fn role_code(role: Role) -> u8 {
    match role {
        Role::Sender => 0,
        Role::Receiver => 1,
    }
}
fn number(n: u64) -> Result<i64> {
    Ok(i64::try_from(n).map_err(|_| "Journal counter exhausted")?)
}
fn insert(tx: &Transaction<'_>, binding: &Binding, role: Role) -> Result<()> {
    let count: i64 = tx.query_row("SELECT count(*) FROM live_batch_v2", [], |r| r.get(0))?;
    if count >= MAX_BATCHES {
        return Err("Granular journal capacity reached; review retained batches".into());
    }
    tx.execute("INSERT INTO live_batch_v2(id,binding,role,sequence,abandoned,count) VALUES(?1,?2,?3,0,0,?4)",
        params![binding.batch().as_str(),binding.tag().as_slice(),role_code(role),binding.manifest().files().len() as i64])?;
    for (index, file) in binding.manifest().files().iter().enumerate() {
        tx.execute("INSERT INTO live_batch_file_v2(batch_id,ordinal,size,durable,generation,revision,state) VALUES(?1,?2,?3,0,0,0,0)",
            params![binding.batch().as_str(),index as i64,number(file.size)?])?;
    }
    Ok(())
}
impl SqliteJournal {
    fn write(&mut self, expected: u64, next: &Batch) -> Result<()> {
        if next.id() != self.binding.batch() || next.manifest() != self.binding.manifest() {
            return Err("Journal binding mismatch".into());
        }
        let sequence = number(
            expected
                .checked_add(1)
                .ok_or("Journal sequence exhausted")?,
        )?;
        let tx = self.store.db.transaction()?;
        if tx.execute("UPDATE live_batch_v2 SET sequence=?1 WHERE id=?2 AND binding=?3 AND sequence=?4 AND abandoned=0",
            params![sequence,next.id().as_str(),self.binding.tag().as_slice(),number(expected)?])?!=1{return Err("Journal sequence conflict".into())}
        // One small transaction per state transition, not per payload chunk.
        for (index, row) in next.rows().iter().enumerate() {
            if tx.execute(
                "UPDATE live_batch_file_v2 SET durable=?1,generation=?2,revision=?3,state=?4
                WHERE batch_id=?5 AND ordinal=?6 AND size=?7",
                params![
                    number(row.durable())?,
                    number(row.generation())?,
                    number(row.revision())?,
                    state_code(row.state()),
                    next.id().as_str(),
                    index as i64,
                    number(row.size())?
                ],
            )? != 1
            {
                return Err("Missing journal file row".into());
            }
        }
        tx.commit()?;
        Ok(())
    }
}
impl Journal for SqliteJournal {
    type Error = JournalError;
    fn commit(&mut self, expected: u64, next: &Batch) -> std::result::Result<(), Self::Error> {
        self.write(expected, next).map_err(Into::into)
    }
}

/// Rust-only internal integration boundary. The caller must have authenticated
/// the peer and obtained explicit approval of this exact manifest. This is not
/// wired to FFI, discovery or the current production transfer path.
pub struct PersistentBatch {
    coordinator: Coordinator<SqliteJournal>,
    binding: Binding,
    role: Role,
    lanes: Vec<Option<(Lease, bool)>>,
    root: std::path::PathBuf,
}
impl PersistentBatch {
    pub fn create(
        root: &Path,
        binding: Binding,
        role: Role,
        local: Digest,
        peer: Digest,
    ) -> Result<Self> {
        binding.authenticate(role, local, peer)?;
        let root = std::fs::canonicalize(root)?;
        let mut store = SqliteTransferStore::open(&root)?;
        schema(&store)?;
        let tx = store.db.transaction()?;
        insert(&tx, &binding, role)?;
        tx.commit()?;
        let batch = Batch::new(binding.batch().clone(), binding.manifest().clone());
        let lanes = vec![None; batch.rows().len()];
        Ok(Self {
            coordinator: Coordinator::new(
                batch,
                SqliteJournal {
                    store,
                    binding: binding.clone(),
                },
            ),
            binding,
            role,
            lanes,
            root,
        })
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn binding(&self) -> &Binding {
        &self.binding
    }
    pub fn batch(&self) -> &Batch {
        self.coordinator.batch()
    }
    pub fn sequence(&self) -> u64 {
        self.coordinator.sequence()
    }
    pub fn poisoned(&self) -> bool {
        self.coordinator.poisoned()
    }
    pub fn admit(&mut self) -> std::result::Result<Option<Lease>, Failure<JournalError>> {
        let lease = self.coordinator.admit()?;
        if let Some(lease) = lease {
            self.lanes[lease.index()] = Some((lease, false));
        }
        Ok(lease)
    }
    /// A receiver admits a data lane exactly once for the locally issued lease.
    /// The hashes must come from the authenticated TLS connection, never the header.
    pub fn claim_remote_lane(
        &mut self,
        local: Digest,
        peer: Digest,
        header: &[u8],
    ) -> Result<Lease> {
        use crate::protocol::batch_v2::Message;
        if self.role != Role::Receiver || self.poisoned() {
            return Err("Granular lane unavailable".into());
        }
        self.binding.authenticate(self.role, local, peer)?;
        let frame = self.binding.decode(header)?;
        let Message::Open { generation, offset } = frame.message else {
            return Err("Expected lane open".into());
        };
        let index = frame.index as usize;
        let row = &self.batch().rows()[index];
        if !matches!(
            row.state(),
            State::Running | State::PauseRequested | State::CancelRequested
        ) || row.generation() != generation
            || row.durable() != offset
        {
            return Err("Granular lane state mismatch".into());
        }
        let Some((lease, claimed)) = self.lanes[index].as_mut() else {
            return Err("No admitted granular lane".into());
        };
        if *claimed || lease.generation() != generation || lease.offset() != offset {
            return Err("Duplicate or stale granular lane".into());
        }
        *claimed = true;
        Ok(*lease)
    }
    pub fn command(
        &mut self,
        index: usize,
        generation: u64,
        revision: u64,
        command: Command,
    ) -> std::result::Result<(), Failure<JournalError>> {
        self.coordinator
            .command(self.binding.batch(), index, generation, revision, command)
    }
    /// Parse an authenticated incoming control. Lane-open and status are not
    /// commands, and cannot advance a local lifecycle state.
    pub fn remote_control(
        &mut self,
        local: Digest,
        peer: Digest,
        header: &[u8],
    ) -> Result<crate::protocol::batch_v2::Frame> {
        use crate::protocol::batch_v2::{Frame, Message};
        self.binding.authenticate(self.role, local, peer)?;
        let frame = self.binding.decode(header)?;
        let Message::Control {
            generation,
            revision,
            command,
        } = frame.message
        else {
            return Err("Expected granular control".into());
        };
        self.command(frame.index as usize, generation, revision, command)?;
        let r = &self.batch().rows()[frame.index as usize];
        Ok(Frame {
            index: frame.index,
            message: Message::Status {
                generation: r.generation(),
                revision: r.revision(),
                offset: r.durable(),
                state: r.state(),
            },
        })
    }
    pub fn cleanup_lease(
        &mut self,
        index: usize,
    ) -> std::result::Result<Lease, Failure<JournalError>> {
        self.coordinator.cleanup_lease(index)
    }
    pub fn event(
        &mut self,
        lease: Lease,
        event: Event,
    ) -> std::result::Result<(), Failure<JournalError>> {
        self.coordinator.event(lease, event)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryState {
    Known(State),
    Interrupted,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryRow {
    pub index: usize,
    pub size: u64,
    pub durable: u64,
    pub generation: u64,
    pub revision: u64,
    pub state: RecoveryState,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryReport {
    pub id: TransferId,
    pub sequence: u64,
    pub rows: Vec<RecoveryRow>,
}
/// Acquires the same exclusive owner as live transfers. Converts stale active
/// work to interrupted and sealed publication to unknown. Does NOT authorize
/// re-admission: retained prefixes, source and publication receipts must be
/// reconciled with the real storage adapter first.
pub fn inspect_abandoned(
    root: &Path,
    binding: &Binding,
    role: Role,
    local: Digest,
    peer: Digest,
) -> Result<RecoveryReport> {
    binding.authenticate(role, local, peer)?;
    let mut store = SqliteTransferStore::open(root)?;
    schema(&store)?;
    let tx = store.db.transaction()?;
    let info: Option<(Vec<u8>, u8, i64, u8, i64)> = tx
        .query_row(
            "SELECT binding,role,sequence,abandoned,count FROM live_batch_v2 WHERE id=?1",
            [binding.batch().as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((tag, stored_role, sequence, abandoned, count)) = info else {
        return Err("Unknown granular batch".into());
    };
    let mut sequence = u64::try_from(sequence)?;
    let count = usize::try_from(count)?;
    if tag != binding.tag()
        || stored_role != role_code(role)
        || count != binding.manifest().files().len()
        || abandoned > 1
    {
        return Err("Granular recovery binding mismatch".into());
    }
    if abandoned == 0 {
        // Validate the existing sequence before committing recovery.
        sequence = sequence
            .checked_add(1)
            .ok_or("Journal sequence exhausted")?;
        if tx.execute(
            "UPDATE live_batch_v2 SET abandoned=1,sequence=?1 WHERE id=?2 AND abandoned=0",
            params![number(sequence)?, binding.batch().as_str()],
        )? != 1
        {
            return Err("Recovery sequence conflict".into());
        }
        tx.execute("UPDATE live_batch_file_v2 SET state=CASE WHEN state=6 THEN 10 ELSE 11 END,revision=revision+1
            WHERE batch_id=?1 AND state IN (1,2,4,5,6)",[binding.batch().as_str()])?;
    }
    let rows = {
        let mut query=tx.prepare("SELECT ordinal,size,durable,generation,revision,state FROM live_batch_file_v2 WHERE batch_id=?1 ORDER BY ordinal")?;
        let raw = query
            .query_map([binding.batch().as_str()], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, u8>(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if raw.len() != count {
            return Err("Incomplete granular recovery rows".into());
        }
        let mut rows = Vec::with_capacity(count);
        for (i, (index, size, durable, generation, revision, code)) in raw.into_iter().enumerate() {
            let index = usize::try_from(index)?;
            let size = u64::try_from(size)?;
            let durable = u64::try_from(durable)?;
            let generation = u64::try_from(generation)?;
            let revision = u64::try_from(revision)?;
            if index != i
                || size != binding.manifest().files()[i].size
                || durable > size
                || (durable != size && !durable.is_multiple_of(CHECKPOINT_BYTES))
                || generation > revision
                || generation == 0 && durable != 0
            {
                return Err("Invalid granular recovery row".into());
            }
            let state = if code == INTERRUPTED {
                RecoveryState::Interrupted
            } else {
                RecoveryState::Known(state_from_code(code).ok_or("Invalid journal state")?)
            };
            if matches!(
                state,
                RecoveryState::Known(State::Completed | State::PublicationUnknown)
            ) && (durable != size || generation == 0)
            {
                return Err("Invalid publication record".into());
            }
            rows.push(RecoveryRow {
                index,
                size,
                durable,
                generation,
                revision,
                state,
            });
        }
        rows
    };
    tx.commit()?;
    Ok(RecoveryReport {
        id: binding.batch().clone(),
        sequence,
        rows,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::batch_v2::{Frame, Message};
    use sendnear_domain::manifest::{Manifest, ManifestEntry};
    struct Fixture(std::path::PathBuf);
    impl Fixture {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "sendnear-live-batch-{}",
                crate::app_session::nonce().unwrap()
            ));
            std::fs::create_dir(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            if let Err(e) = std::fs::remove_dir_all(&self.0) {
                eprintln!("Fixture cleanup: {e}")
            }
        }
    }
    fn binding() -> Binding {
        Binding::new(
            TransferId::parse(&"a".repeat(32)).unwrap(),
            TransferId::parse(&"b".repeat(32)).unwrap(),
            [1; 32],
            [2; 32],
            Manifest::new(
                (0..4)
                    .map(|i| ManifestEntry {
                        name: format!("{i}.bin"),
                        size: 2 * CHECKPOINT_BYTES,
                        hash: [i; 32],
                    })
                    .collect(),
            )
            .unwrap(),
        )
        .unwrap()
    }
    fn create(root: &Fixture, b: &Binding) -> PersistentBatch {
        PersistentBatch::create(&root.0, b.clone(), Role::Receiver, [2; 32], [1; 32]).unwrap()
    }
    fn recovery(root: &Fixture, b: &Binding) -> Result<RecoveryReport> {
        inspect_abandoned(&root.0, b, Role::Receiver, [2; 32], [1; 32])
    }
    #[tokio::test]
    async fn authenticated_control_exchange_and_lane_replay() -> Result<()> {
        use crate::protocol::batch_v2::HEADER_BYTES;
        use rustls::pki_types::ServerName;
        use std::{sync::Arc, time::Duration};
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::{TcpListener, TcpStream},
        };
        let root = Fixture::new();
        let (client_cfg, server_cfg) = crate::tls_configs()?;
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let address = listener.local_addr()?;
        let connector = tokio_rustls::TlsConnector::from(Arc::new(client_cfg));
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(server_cfg));
        let pair = async {
            let client = async {
                let socket = TcpStream::connect(address).await?;
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(
                    connector
                        .connect(ServerName::try_from("localhost")?, socket)
                        .await?,
                )
            };
            let server = async {
                let (socket, _) = listener.accept().await?;
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(acceptor.accept(socket).await?)
            };
            tokio::try_join!(client, server)
        };
        let (mut client, mut server) =
            tokio::time::timeout(Duration::from_secs(10), pair).await??;
        let sender = *blake3::hash(
            server
                .get_ref()
                .1
                .peer_certificates()
                .ok_or("Missing sender cert")?
                .first()
                .ok_or("Missing sender leaf")?
                .as_ref(),
        )
        .as_bytes();
        let receiver = *blake3::hash(
            client
                .get_ref()
                .1
                .peer_certificates()
                .ok_or("Missing receiver cert")?
                .first()
                .ok_or("Missing receiver leaf")?
                .as_ref(),
        )
        .as_bytes();
        let fixture = binding();
        let b = Binding::new(
            fixture.batch().clone(),
            fixture.session().clone(),
            sender,
            receiver,
            fixture.manifest().clone(),
        )?;
        let mut live =
            PersistentBatch::create(&root.0, b.clone(), Role::Receiver, receiver, sender)?;
        let a = live.admit()?.ok_or("Missing first lease")?;
        let other = live.admit()?.ok_or("Missing second lease")?;
        assert!(live.admit()?.is_none());
        let open = Frame {
            index: 0,
            message: Message::Open {
                generation: a.generation(),
                offset: 0,
            },
        };
        let command = Frame {
            index: 0,
            message: Message::Control {
                generation: a.generation(),
                revision: live.batch().rows()[0].revision(),
                command: Command::Pause,
            },
        };
        let client_work = async {
            b.write(&mut client, open).await?;
            b.write(&mut client, open).await?;
            b.write(&mut client, command).await?;
            let status = b.read(&mut client).await?;
            assert!(matches!(
                status.message,
                Message::Status {
                    state: State::PauseRequested,
                    revision: 2,
                    ..
                }
            ));
            b.write(&mut client, command).await?;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        };
        let server_work = async {
            let mut header = [0; HEADER_BYTES];
            server.read_exact(&mut header).await?;
            assert_eq!(live.claim_remote_lane(receiver, sender, &header)?, a);
            server.read_exact(&mut header).await?;
            assert!(live.claim_remote_lane(receiver, sender, &header).is_err());
            server.read_exact(&mut header).await?;
            let reply = live.remote_control(receiver, sender, &header)?;
            server.write_all(&b.encode(reply)?).await?;
            server.flush().await?;
            server.read_exact(&mut header).await?;
            assert!(live.remote_control(receiver, sender, &header).is_err());
            assert_eq!(live.sequence(), 3);
            assert_eq!(live.batch().rows()[other.index()].state(), State::Running);
            live.event(a, Event::Checkpoint(CHECKPOINT_BYTES))?;
            live.event(a, Event::Paused(CHECKPOINT_BYTES))?;
            let new = live
                .admit()?
                .ok_or("Paused lane did not release capacity")?;
            assert_eq!(new.index(), 2);
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        };
        tokio::time::timeout(Duration::from_secs(10), async {
            tokio::try_join!(client_work, server_work)
        })
        .await??;
        drop(live);
        let recovered = inspect_abandoned(&root.0, &b, Role::Receiver, receiver, sender)?;
        assert_eq!(recovered.rows[0].state, RecoveryState::Known(State::Paused));
        assert_eq!(recovered.rows[0].durable, CHECKPOINT_BYTES);
        assert_eq!(recovered.rows[1].state, RecoveryState::Interrupted);
        Ok(())
    }
    #[test]
    fn persisted_controls_reject_stale_and_wrong_peer() {
        let root = Fixture::new();
        let b = binding();
        let mut live = create(&root, &b);
        let lease = live.admit().unwrap().unwrap();
        live.event(lease, Event::Checkpoint(CHECKPOINT_BYTES))
            .unwrap();
        let frame = Frame {
            index: 0,
            message: Message::Control {
                generation: lease.generation(),
                revision: live.batch().rows()[0].revision(),
                command: Command::Pause,
            },
        };
        let header = b.encode(frame).unwrap();
        assert!(live.remote_control([2; 32], [8; 32], &header).is_err());
        assert_eq!(live.sequence(), 1);
        let response = live.remote_control([2; 32], [1; 32], &header).unwrap();
        assert!(matches!(
            response.message,
            Message::Status {
                state: State::PauseRequested,
                offset: CHECKPOINT_BYTES,
                ..
            }
        ));
        assert!(live.remote_control([2; 32], [1; 32], &header).is_err());
        live.event(lease, Event::Paused(CHECKPOINT_BYTES)).unwrap();
        assert_eq!(live.sequence(), 3);
        assert!(recovery(&root, &b).is_err());
        drop(live);
        let report = recovery(&root, &b).unwrap();
        assert_eq!(report.rows[0].state, RecoveryState::Known(State::Paused));
        assert_eq!(report.rows[0].durable, CHECKPOINT_BYTES);
        assert_eq!(recovery(&root, &b).unwrap(), report);
        assert!(PersistentBatch::create(&root.0, b, Role::Receiver, [2; 32], [1; 32]).is_err());
    }
    #[test]
    fn abandoned_publication_is_unknown_and_unsealed_work_interrupted() {
        let root = Fixture::new();
        let b = binding();
        let mut live = create(&root, &b);
        let a = live.admit().unwrap().unwrap();
        let c = live.admit().unwrap().unwrap();
        live.event(a, Event::Checkpoint(2 * CHECKPOINT_BYTES))
            .unwrap();
        live.event(a, Event::VerificationStarted).unwrap();
        live.event(a, Event::PublicationSealed).unwrap();
        live.event(c, Event::Checkpoint(CHECKPOINT_BYTES)).unwrap();
        drop(live);
        let report = recovery(&root, &b).unwrap();
        assert_eq!(
            report.rows[0].state,
            RecoveryState::Known(State::PublicationUnknown)
        );
        assert_eq!(report.rows[1].state, RecoveryState::Interrupted);
        assert_eq!(report.rows[1].durable, 0); // actual checkpoint ledger may be ahead
        assert_eq!(report.rows[2].state, RecoveryState::Known(State::Queued));
    }
    #[test]
    fn transaction_failure_does_not_return_lane() {
        let root = Fixture::new();
        let b = binding();
        let live = create(&root, &b);
        // Inject a SQLite trigger via the coordinator's own exclusive connection
        // is not possible through the public API. Use a separate writer instance
        // before handing it to the coordinator.
        drop(live);
        let store = SqliteTransferStore::open(&root.0).unwrap();
        store.db.execute_batch("CREATE TRIGGER fail_batch_update BEFORE UPDATE ON live_batch_file_v2 BEGIN SELECT RAISE(ABORT,'QA failure'); END;").unwrap();
        let batch = Batch::new(b.batch().clone(), b.manifest().clone());
        let mut coordinator = Coordinator::new(
            batch,
            SqliteJournal {
                store,
                binding: b.clone(),
            },
        );
        assert!(matches!(coordinator.admit(), Err(Failure::Journal(_))));
        assert!(coordinator.poisoned());
        assert_eq!(coordinator.sequence(), 0);
        assert_eq!(coordinator.batch().rows()[0].state(), State::Queued);
        drop(coordinator);
        let store = SqliteTransferStore::open(&root.0).unwrap();
        let seq: i64 = store
            .db
            .query_row(
                "SELECT sequence FROM live_batch_v2 WHERE id=?1",
                [b.batch().as_str()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(seq, 0);
    }
}
