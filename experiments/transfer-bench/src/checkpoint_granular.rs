//! Granular data lane using the production checkpoint storage primitives.
//! Only for a previously approved, authenticated batch. The offer/FFI
//! dispatcher does not enable this transport yet.
use super::{CHUNK, Point, Recovery, Spec, hash_prefix, network};
use crate::granular::{Binding, Frame, HEADER_BYTES, Message, PersistentBatch, Role};
use crate::{Result, verify};
use sendnear_domain::granular::{Event, Lease, State};
use std::io::SeekFrom;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite, AsyncWriteExt};

pub const ALPN: &[u8] = b"sendnear-batch/2";
const DEADLINE: Duration = Duration::from_secs(3600);
pub type SharedBatch = Arc<Mutex<PersistentBatch>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaneOutcome {
    pub state: State,
    pub offset: u64,
    pub transmitted: u64,
    pub private_path: Option<PathBuf>,
}

fn lock(batch: &SharedBatch) -> Result<MutexGuard<'_, PersistentBatch>> {
    batch
        .lock()
        .map_err(|_| "Granular coordinator unavailable".into())
}
fn spec(binding: &Binding, index: usize) -> Result<Spec> {
    let entry = binding
        .manifest()
        .files()
        .get(index)
        .ok_or("Unknown file")?;
    // Existing checkpoint publication is a private, flat file allocation.
    // Nested relative names must be mapped by the future destination adapter.
    if entry.name.contains('/') || entry.name.starts_with('.') {
        return Err("Granular lane requires flat file names".into());
    }
    let mut h = blake3::Hasher::new_derive_key("SendNear granular recovery id v2");
    h.update(&binding.tag());
    h.update(&(index as u16).to_be_bytes());
    let id = h.finalize().to_hex().to_string()[..32].to_owned();
    Spec::new(
        &serde_json::json!({"recovery_id":id,"name":entry.name,"size":entry.size,"hash":blake3::Hash::from_bytes(entry.hash).to_hex().to_string()}),
    )
}
fn cert_hash(certs: Option<&[rustls::pki_types::CertificateDer<'_>]>) -> Result<[u8; 32]> {
    Ok(*blake3::hash(
        certs
            .and_then(|c| c.first())
            .ok_or("Missing authenticated peer certificate")?
            .as_ref(),
    )
    .as_bytes())
}
fn local_hash(root: &Path) -> Result<[u8; 32]> {
    let (cert, _) = super::super::identity(root)?;
    Ok(*blake3::hash(cert.as_ref()).as_bytes())
}
fn status(batch: &PersistentBatch, lease: Lease) -> Result<Frame> {
    let row = batch
        .batch()
        .rows()
        .get(lease.index())
        .ok_or("Unknown file")?;
    if row.generation() != lease.generation() {
        return Err("Stale lane".into());
    }
    Ok(Frame {
        index: lease.index() as u16,
        message: Message::Status {
            generation: row.generation(),
            revision: row.revision(),
            offset: row.durable(),
            state: row.state(),
        },
    })
}
async fn write_status<W: AsyncWrite + Unpin>(
    w: &mut W,
    binding: &Binding,
    frame: Frame,
) -> Result<()> {
    network(w.write_all(&binding.encode(frame)?)).await?;
    network(w.flush()).await
}
#[derive(Clone, Copy)]
struct Grant {
    index: usize,
    generation: u64,
    offset: u64,
}
impl Grant {
    fn index(self) -> usize {
        self.index
    }
    fn generation(self) -> u64 {
        self.generation
    }
    fn offset(self) -> u64 {
        self.offset
    }
}
impl From<Lease> for Grant {
    fn from(l: Lease) -> Self {
        Self {
            index: l.index(),
            generation: l.generation(),
            offset: l.offset(),
        }
    }
}
async fn read_status<R: AsyncRead + Unpin>(
    r: &mut R,
    binding: &Binding,
    lease: impl Into<Grant>,
    offset: u64,
) -> Result<State> {
    let lease = lease.into();
    let mut header = [0; HEADER_BYTES];
    network(r.read_exact(&mut header)).await?;
    let f = binding.decode(&header)?;
    let Message::Status {
        generation,
        offset: actual,
        state,
        ..
    } = f.message
    else {
        return Err("Expected lane status".into());
    };
    if f.index as usize != lease.index()
        || generation != lease.generation()
        || actual != offset
        || !matches!(
            state,
            State::Running | State::Paused | State::Cancelled | State::Completed
        )
    {
        return Err("Unexpected lane status".into());
    }
    Ok(state)
}
/// Send only on a mutually authenticated TLS stream configured for the new
/// ALPN. Source path is local selection, never obtained from the peer.
pub async fn send_lane(
    root: &Path,
    binding: &Binding,
    lease: Lease,
    path: &Path,
    stream: tokio_rustls::client::TlsStream<tokio::net::TcpStream>,
) -> Result<LaneOutcome> {
    send_granted_lane(
        root,
        binding,
        Frame {
            index: lease.index() as u16,
            message: Message::Open {
                generation: lease.generation(),
                offset: lease.offset(),
            },
        },
        path,
        stream,
    )
    .await
}
/// Sender accepts a grant only from the authenticated batch control connection.
pub(crate) async fn send_granted_lane(
    root: &Path,
    binding: &Binding,
    grant: Frame,
    path: &Path,
    mut stream: tokio_rustls::client::TlsStream<tokio::net::TcpStream>,
) -> Result<LaneOutcome> {
    binding.encode(grant)?;
    let Message::Open { generation, offset } = grant.message else {
        return Err("Expected receiver lane grant".into());
    };
    let lease = Grant {
        index: grant.index as usize,
        generation,
        offset,
    };
    let local = local_hash(root)?;
    let connection = stream.get_ref().1;
    if connection.alpn_protocol() != Some(ALPN) {
        return Err("Granular ALPN mismatch".into());
    }
    binding.authenticate(
        Role::Sender,
        local,
        cert_hash(connection.peer_certificates())?,
    )?;
    let spec = spec(binding, lease.index())?;
    let file = super::granular_source(root, path)?;
    if file.metadata()?.len() != spec.size {
        return Err("Source length changed".into());
    }
    tokio::time::timeout(
        DEADLINE,
        send_inner(
            &mut stream,
            binding,
            lease,
            &spec,
            tokio::fs::File::from_std(file),
        ),
    )
    .await?
}
async fn send_inner<S: AsyncRead + AsyncWrite + Unpin>(
    s: &mut S,
    binding: &Binding,
    lease: Grant,
    spec: &Spec,
    mut file: tokio::fs::File,
) -> Result<LaneOutcome> {
    let open = Frame {
        index: lease.index() as u16,
        message: Message::Open {
            generation: lease.generation(),
            offset: lease.offset(),
        },
    };
    write_status(s, binding, open).await?;
    let mut prefix = [0; 32];
    network(s.read_exact(&mut prefix)).await?;
    let mut buf = vec![0; CHUNK as usize];
    let mut whole = hash_prefix(&mut file, lease.offset(), &mut buf).await?;
    verify(prefix, *whole.finalize().as_bytes())?;
    let mut offset = lease.offset();
    let mut state = read_status(s, binding, lease, offset).await?;
    while state == State::Running && offset < spec.size {
        let n = (spec.size - offset).min(CHUNK) as usize;
        file.read_exact(&mut buf[..n]).await?;
        whole.update(&buf[..n]);
        network(s.write_all(blake3::hash(&buf[..n]).as_bytes())).await?;
        network(s.write_all(&buf[..n])).await?;
        network(s.flush()).await?;
        offset += n as u64;
        state = read_status(s, binding, lease, offset).await?;
        if state == State::Completed {
            return Err("Premature publication receipt".into());
        }
    }
    if state == State::Completed {
        return Err("Premature publication receipt".into());
    }
    if state == State::Running {
        verify(spec.hash, *whole.finalize().as_bytes())?;
        if file.read(&mut buf[..1]).await? != 0 {
            return Err("Source grew".into());
        }
        network(s.write_all(&spec.hash)).await?;
        network(s.flush()).await?;
        state = read_status(s, binding, lease, offset).await?;
    }
    if !matches!(state, State::Paused | State::Cancelled | State::Completed)
        || state == State::Completed && offset != spec.size
    {
        return Err("Invalid final lane status".into());
    }
    Ok(LaneOutcome {
        state,
        offset,
        transmitted: offset - lease.offset(),
        private_path: None,
    })
}
/// Receiver-side lane ownership is claimed exactly once from the authenticated
/// header. All disk paths derive from the approved manifest and local root.
pub async fn receive_lane(
    batch: SharedBatch,
    mut stream: tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
) -> Result<LaneOutcome> {
    let (root, binding) = {
        let b = lock(&batch)?;
        (b.root().to_owned(), b.binding().clone())
    };
    let local = local_hash(&root)?;
    let connection = stream.get_ref().1;
    if connection.alpn_protocol() != Some(ALPN) {
        return Err("Granular ALPN mismatch".into());
    }
    let peer = cert_hash(connection.peer_certificates())?;
    binding.authenticate(Role::Receiver, local, peer)?;
    let mut header = [0; HEADER_BYTES];
    network(stream.read_exact(&mut header)).await?;
    let lease = { lock(&batch)?.claim_remote_lane(local, peer, &header)? };
    let result = match tokio::time::timeout(
        DEADLINE,
        receive_inner(&mut stream, &batch, &root, &binding, lease),
    )
    .await
    {
        Ok(result) => result,
        Err(error) => Err(error.into()),
    };
    if result.is_err() {
        let mut b = lock(&batch)?;
        let row = &b.batch().rows()[lease.index()];
        if row.generation() == lease.generation() && !row.state().terminal() && !b.poisoned() {
            b.event(lease, Event::Failed)?;
        }
    }
    result
}
/// At a durable boundary close all owned handles before acknowledging pause
/// or cancel. A pending cancellation wins over a pending pause. The lock
/// serializes this decision with control commands; no awaits under the lock.
fn settle(
    batch: &SharedBatch,
    lease: Lease,
    recovery: &mut Option<Recovery>,
    file: &mut Option<tokio::fs::File>,
    start_verify: bool,
    seal: bool,
) -> Result<Frame> {
    let mut b = lock(batch)?;
    let row = &b.batch().rows()[lease.index()];
    if row.generation() != lease.generation() {
        return Err("Stale lane".into());
    }
    let offset = row.durable();
    match row.state() {
        State::PauseRequested => {
            drop(file.take());
            drop(recovery.take());
            b.event(lease, Event::Paused(offset))?;
        }
        State::CancelRequested => {
            drop(file.take());
            recovery.take().ok_or("Missing owned recovery")?.discard()?;
            b.event(lease, Event::Cancelled)?;
        }
        State::Running if start_verify => b.event(lease, Event::VerificationStarted)?,
        State::Verifying if seal => b.event(lease, Event::PublicationSealed)?,
        State::Running if !seal => {}
        _ => return Err("Unexpected lane lifecycle".into()),
    }
    status(&b, lease)
}
fn frame_state(frame: Frame) -> Result<State> {
    if let Message::Status { state, .. } = frame.message {
        Ok(state)
    } else {
        Err("Expected lane state".into())
    }
}
fn outcome(state: State, offset: u64, lease: Lease, path: Option<PathBuf>) -> LaneOutcome {
    LaneOutcome {
        state,
        offset,
        transmitted: offset - lease.offset(),
        private_path: path,
    }
}
async fn receive_inner<S: AsyncRead + AsyncWrite + Unpin>(
    s: &mut S,
    batch: &SharedBatch,
    root: &Path,
    binding: &Binding,
    lease: Lease,
) -> Result<LaneOutcome> {
    let spec = spec(binding, lease.index())?;
    let mut recovery = Some(
        Recovery::open_in(
            root,
            &spec,
            binding.tag(),
            lease.generation() > 1,
            false,
            true,
        )
        .await?,
    );
    let r = recovery.as_ref().ok_or("Missing recovery")?;
    if r.ledger.point.offset != lease.offset() {
        return Err("Checkpoint differs from admitted offset; reconcile first".into());
    }
    let mut file = Some(tokio::fs::File::from_std(r.stage.try_clone()?));
    let mut buf = vec![0; CHUNK as usize];
    let f = file.as_mut().ok_or("Missing stage")?;
    let mut offset = lease.offset();
    let mut whole = hash_prefix(f, offset, &mut buf).await?;
    verify(r.ledger.point.hash, *whole.finalize().as_bytes())?;
    f.set_len(offset).await?;
    f.seek(SeekFrom::Start(offset)).await?;
    network(s.write_all(whole.finalize().as_bytes())).await?;
    let mut frame = settle(batch, lease, &mut recovery, &mut file, false, false)?;
    write_status(s, binding, frame).await?;
    if frame_state(frame)? != State::Running {
        return Ok(outcome(frame_state(frame)?, offset, lease, None));
    }
    while offset < spec.size {
        let n = (spec.size - offset).min(CHUNK) as usize;
        let mut digest = [0; 32];
        network(s.read_exact(&mut digest)).await?;
        network(s.read_exact(&mut buf[..n])).await?;
        verify(digest, *blake3::hash(&buf[..n]).as_bytes())?;
        let f = file.as_mut().ok_or("Missing stage")?;
        f.write_all(&buf[..n]).await?;
        f.flush().await?;
        f.sync_all().await?;
        whole.update(&buf[..n]);
        offset += n as u64;
        recovery
            .as_mut()
            .ok_or("Missing recovery")?
            .ledger
            .commit(Point {
                offset,
                hash: *whole.finalize().as_bytes(),
            })?;
        {
            lock(batch)?.event(lease, Event::Checkpoint(offset))?;
        }
        frame = settle(batch, lease, &mut recovery, &mut file, false, false)?;
        write_status(s, binding, frame).await?;
        if frame_state(frame)? != State::Running {
            return Ok(outcome(frame_state(frame)?, offset, lease, None));
        }
    }
    let mut sender_digest = [0; 32];
    network(s.read_exact(&mut sender_digest)).await?;
    verify(spec.hash, sender_digest)?;
    verify(spec.hash, *whole.finalize().as_bytes())?;
    frame = settle(batch, lease, &mut recovery, &mut file, true, false)?;
    if frame_state(frame)? != State::Verifying {
        write_status(s, binding, frame).await?;
        return Ok(outcome(frame_state(frame)?, offset, lease, None));
    }
    let f = file.as_mut().ok_or("Missing stage")?;
    f.sync_all().await?;
    f.seek(SeekFrom::Start(0)).await?;
    let mut actual = blake3::Hasher::new();
    let mut left = spec.size;
    while left > 0 {
        let n = left.min(CHUNK) as usize;
        f.read_exact(&mut buf[..n]).await?;
        actual.update(&buf[..n]);
        left -= n as u64;
        if lock(batch)?.batch().rows()[lease.index()].state() == State::CancelRequested {
            frame = settle(batch, lease, &mut recovery, &mut file, false, true)?;
            write_status(s, binding, frame).await?;
            return Ok(outcome(frame_state(frame)?, offset, lease, None));
        }
    }
    verify(spec.hash, *actual.finalize().as_bytes())?;
    if f.read(&mut buf[..1]).await? != 0 {
        return Err("Stage grew".into());
    }
    drop(file.take());
    frame = settle(batch, lease, &mut recovery, &mut file, false, true)?;
    if frame_state(frame)? != State::Publishing {
        write_status(s, binding, frame).await?;
        return Ok(outcome(frame_state(frame)?, offset, lease, None));
    }
    let r = recovery.take().ok_or("Missing recovery")?;
    let dest = r.dest.clone();
    #[cfg(windows)]
    {
        super::identity(&r.stage, true)?;
        crate::owned_stage::rename_handle(&r.stage, &dest)?;
    }
    #[cfg(target_os = "android")]
    r.publish()?;
    drop(r);
    {
        lock(batch)?.event(lease, Event::Published)?;
    }
    let frame = {
        let b = lock(batch)?;
        status(&b, lease)?
    };
    write_status(s, binding, frame).await?;
    Ok(outcome(State::Completed, offset, lease, Some(dest)))
}
/// Cancel an already paused/queued retained file, using the exclusive cleanup
/// lease and the original checkpoint identity. No path-based removal.
pub async fn discard_paused(batch: SharedBatch, index: usize) -> Result<()> {
    let (root, binding, lease) = {
        let mut b = lock(&batch)?;
        let lease = b.cleanup_lease(index)?;
        (b.root().to_owned(), b.binding().clone(), lease)
    };
    let result: Result<()> = async {
        let spec = spec(&binding, index)?;
        let recovery = Recovery::open_in(&root, &spec, binding.tag(), true, true, true).await?;
        if recovery.ledger.point.offset != lease.offset() {
            return Err("Checkpoint differs from cleanup lease".into());
        }
        recovery.discard()?;
        Ok(())
    }
    .await;
    match result {
        Ok(()) => {
            lock(&batch)?.event(lease, Event::Cancelled)?;
            Ok(())
        }
        Err(error) => {
            lock(&batch)?.event(lease, Event::Failed)?;
            Err(error)
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use rustls::pki_types::ServerName;
    use sendnear_domain::{
        granular::Command,
        manifest::{Manifest, ManifestEntry},
        transfer::TransferId,
    };
    use tokio::net::{TcpListener, TcpStream};
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Result<Self> {
            let path = std::env::temp_dir()
                .join(format!("sendnear-rc27-{}", super::super::super::nonce()?));
            std::fs::create_dir(&path)?;
            Ok(Self(path))
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            if let Err(e) = std::fs::remove_dir_all(&self.0) {
                eprintln!("Fixture cleanup: {e}")
            }
        }
    }
    struct TlsPair {
        client: tokio_rustls::TlsConnector,
        server: tokio_rustls::TlsAcceptor,
    }
    impl TlsPair {
        fn new(sender: &Path, receiver: &Path) -> Result<Self> {
            let (sc, _) = super::super::super::identity(sender)?;
            let (rc, _) = super::super::super::identity(receiver)?;
            let (mut client, _, _) = super::super::super::tls_for(sender, rc)?;
            let (_, mut server, _) = super::super::super::tls_for(receiver, sc)?;
            client.alpn_protocols = vec![ALPN.to_vec()];
            server.alpn_protocols = vec![ALPN.to_vec()];
            Ok(Self {
                client: tokio_rustls::TlsConnector::from(Arc::new(client)),
                server: tokio_rustls::TlsAcceptor::from(Arc::new(server)),
            })
        }
        async fn connect(
            &self,
        ) -> Result<(
            tokio_rustls::client::TlsStream<TcpStream>,
            tokio_rustls::server::TlsStream<TcpStream>,
        )> {
            let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
            let addr = listener.local_addr()?;
            let client = async {
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(
                    self.client
                        .connect(
                            ServerName::try_from("localhost")?,
                            TcpStream::connect(addr).await?,
                        )
                        .await?,
                )
            };
            let server = async {
                let (socket, _) = listener.accept().await?;
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(self.server.accept(socket).await?)
            };
            tokio::time::timeout(Duration::from_secs(10), async {
                tokio::try_join!(client, server)
            })
            .await?
        }
    }
    async fn full(
        pair: &TlsPair,
        batch: &SharedBatch,
        binding: &Binding,
        sender: &Path,
        lease: Lease,
    ) -> Result<LaneOutcome> {
        let (client, server) = pair.connect().await?;
        let path = sender.join(&binding.manifest().files()[lease.index()].name);
        let (sent, received) = tokio::try_join!(
            send_lane(sender, binding, lease, &path, client),
            receive_lane(batch.clone(), server)
        )?;
        assert_eq!(sent.state, received.state);
        assert_eq!(sent.transmitted, received.transmitted);
        assert_eq!(sent.offset, received.offset);
        Ok(received)
    }
    async fn stop_after_chunk(
        pair: &TlsPair,
        batch: &SharedBatch,
        binding: &Binding,
        sender: &Path,
        lease: Lease,
        command: Command,
    ) -> Result<LaneOutcome> {
        let (mut client, server) = pair.connect().await?;
        let tx = async {
            write_status(
                &mut client,
                binding,
                Frame {
                    index: lease.index() as u16,
                    message: Message::Open {
                        generation: lease.generation(),
                        offset: lease.offset(),
                    },
                },
            )
            .await?;
            let mut prefix = [0; 32];
            network(client.read_exact(&mut prefix)).await?;
            verify(prefix, *blake3::hash(&[]).as_bytes())?;
            assert_eq!(
                read_status(&mut client, binding, lease, 0).await?,
                State::Running
            );
            // Independent local receiver command while a real data lane is open.
            {
                let mut b = lock(batch)?;
                let rev = b.batch().rows()[lease.index()].revision();
                b.command(lease.index(), lease.generation(), rev, command)?;
            }
            let file =
                tokio::fs::read(sender.join(&binding.manifest().files()[lease.index()].name))
                    .await?;
            let data = &file[..CHUNK as usize];
            network(client.write_all(blake3::hash(data).as_bytes())).await?;
            network(client.write_all(data)).await?;
            network(client.flush()).await?;
            let state = read_status(&mut client, binding, lease, CHUNK).await?;
            assert_eq!(
                state,
                if command == Command::Pause {
                    State::Paused
                } else {
                    State::Cancelled
                }
            );
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        };
        let (_, rx) = tokio::try_join!(tx, receive_lane(batch.clone(), server))?;
        Ok(rx)
    }
    #[tokio::test]
    async fn production_checkpoint_lanes_pause_resume_cancel() -> Result<()> {
        let fixture = Fixture::new()?;
        let sender = fixture.0.join("sender");
        let receiver = fixture.0.join("receiver");
        std::fs::create_dir(&sender)?;
        std::fs::create_dir(&receiver)?;
        let mut entries = Vec::new();
        let size = CHUNK * 2 + 123;
        for i in 0..5 {
            let name = format!("{i}.bin");
            let data: Vec<u8> = (0..size)
                .map(|n| ((n % 251 + i * 17) % 256) as u8)
                .collect();
            tokio::fs::write(sender.join(&name), &data).await?;
            entries.push(ManifestEntry {
                name,
                size,
                hash: *blake3::hash(&data).as_bytes(),
            });
        }
        let manifest = Manifest::new(entries)?;
        let binding = Binding::new(
            TransferId::parse(&"a".repeat(32)).unwrap(),
            TransferId::parse(&"b".repeat(32)).unwrap(),
            local_hash(&sender)?,
            local_hash(&receiver)?,
            manifest,
        )?;
        let batch = Arc::new(Mutex::new(PersistentBatch::create(
            &receiver,
            binding.clone(),
            Role::Receiver,
            local_hash(&receiver)?,
            local_hash(&sender)?,
        )?));
        let pair = TlsPair::new(&sender, &receiver)?;
        let admit = || -> Result<Lease> { Ok(lock(&batch)?.admit()?.ok_or("Missing lane")?) };
        let a = admit()?;
        let b = admit()?;
        assert!(lock(&batch)?.admit()?.is_none());
        let (paused, completed) = tokio::try_join!(
            stop_after_chunk(&pair, &batch, &binding, &sender, a, Command::Pause),
            full(&pair, &batch, &binding, &sender, b)
        )?;
        assert_eq!(paused.offset, CHUNK);
        assert_eq!(paused.state, State::Paused);
        assert_eq!(completed.state, State::Completed);
        let recovery_id = spec(&binding, a.index())?.id;
        let stage = receiver
            .join("checkpoint-v2")
            .join(&recovery_id)
            .join("payload.partial");
        assert_eq!(tokio::fs::metadata(&stage).await?.len(), CHUNK);
        let c = admit()?;
        let d = admit()?;
        let (third, cancelled) = tokio::try_join!(
            full(&pair, &batch, &binding, &sender, c),
            stop_after_chunk(&pair, &batch, &binding, &sender, d, Command::Cancel)
        )?;
        assert_eq!(cancelled.state, State::Cancelled);
        assert_eq!(third.state, State::Completed);
        let cancelled_id = spec(&binding, d.index())?.id;
        assert!(
            !receiver
                .join("checkpoint-v2")
                .join(&cancelled_id)
                .join("payload.partial")
                .exists()
        );
        assert!(
            !receiver
                .join("received")
                .join(&cancelled_id)
                .join("3.bin")
                .exists()
        );
        {
            let mut guard = lock(&batch)?;
            let row = &guard.batch().rows()[0];
            let (g, r) = (row.generation(), row.revision());
            guard.command(0, g, r, Command::Resume)?;
        }
        let resumed = admit()?;
        let e = admit()?;
        assert_eq!(resumed.offset(), CHUNK);
        assert_eq!(resumed.index(), 0);
        assert_ne!(resumed.generation(), a.generation());
        let (first, fifth) = tokio::try_join!(
            full(&pair, &batch, &binding, &sender, resumed),
            stop_after_chunk(&pair, &batch, &binding, &sender, e, Command::Pause)
        )?;
        assert_eq!(first.transmitted, size - CHUNK);
        assert_eq!(first.state, State::Completed);
        assert_eq!(fifth.state, State::Paused);
        {
            let mut guard = lock(&batch)?;
            let row = &guard.batch().rows()[4];
            let (g, r) = (row.generation(), row.revision());
            guard.command(4, g, r, Command::Cancel)?;
        }
        discard_paused(batch.clone(), 4).await?;
        let last_id = spec(&binding, 4)?.id;
        assert!(
            !receiver
                .join("checkpoint-v2")
                .join(&last_id)
                .join("payload.partial")
                .exists()
        );
        for (index, result) in [(0, first), (1, completed), (2, third)] {
            assert_eq!(
                tokio::fs::read(result.private_path.ok_or("Missing private publication")?).await?,
                tokio::fs::read(sender.join(format!("{index}.bin"))).await?
            );
        }
        assert!(!stage.exists());
        let summary = lock(&batch)?.batch().summary();
        assert_eq!(summary.completed, 3);
        assert_eq!(summary.cancelled, 2);
        assert!(summary.terminal);
        // A replayed old lease cannot be admitted, even with valid certificates.
        let (client, server) = pair.connect().await?;
        let replay = async {
            let mut client = client;
            write_status(
                &mut client,
                &binding,
                Frame {
                    index: 0,
                    message: Message::Open {
                        generation: a.generation(),
                        offset: 0,
                    },
                },
            )
            .await
        };
        let (sent, rejected) = tokio::join!(replay, receive_lane(batch.clone(), server));
        sent?;
        assert!(rejected.is_err());
        assert!(!receiver.join("checkpoint-v1").exists());
        drop(batch);
        let report = crate::granular::inspect_abandoned(
            &receiver,
            &binding,
            Role::Receiver,
            local_hash(&receiver)?,
            local_hash(&sender)?,
        )?;
        assert_eq!(
            report.rows[0].state,
            crate::granular::RecoveryState::Known(State::Completed)
        );
        assert_eq!(
            report.rows[3].state,
            crate::granular::RecoveryState::Known(State::Cancelled)
        );
        eprintln!(
            "PASS real production checkpoint storage: 3 exact files, 2 independently cancelled, 4 MiB retained, suffix-only resume, replay rejected"
        );
        Ok(())
    }

    #[tokio::test]
    async fn corrupt_checkpoint_and_empty_file_are_isolated() -> Result<()> {
        let fixture = Fixture::new()?;
        let sender = fixture.0.join("sender");
        let receiver = fixture.0.join("receiver");
        std::fs::create_dir(&sender)?;
        std::fs::create_dir(&receiver)?;
        let data = vec![7u8; (CHUNK * 2) as usize];
        tokio::fs::write(sender.join("payload.bin"), &data).await?;
        tokio::fs::write(sender.join("empty.bin"), []).await?;
        let manifest = Manifest::new(vec![
            ManifestEntry {
                name: "payload.bin".into(),
                size: data.len() as u64,
                hash: *blake3::hash(&data).as_bytes(),
            },
            ManifestEntry {
                name: "empty.bin".into(),
                size: 0,
                hash: *blake3::hash(&[]).as_bytes(),
            },
        ])?;
        let binding = Binding::new(
            TransferId::parse(&"c".repeat(32)).unwrap(),
            TransferId::parse(&"d".repeat(32)).unwrap(),
            local_hash(&sender)?,
            local_hash(&receiver)?,
            manifest,
        )?;
        let batch = Arc::new(Mutex::new(PersistentBatch::create(
            &receiver,
            binding.clone(),
            Role::Receiver,
            local_hash(&receiver)?,
            local_hash(&sender)?,
        )?));
        let pair = TlsPair::new(&sender, &receiver)?;
        let a = lock(&batch)?.admit()?.ok_or("Missing first lease")?;
        let b = lock(&batch)?.admit()?.ok_or("Missing second lease")?;
        let (paused, empty) = tokio::try_join!(
            stop_after_chunk(&pair, &batch, &binding, &sender, a, Command::Pause),
            full(&pair, &batch, &binding, &sender, b)
        )?;
        assert_eq!(paused.state, State::Paused);
        assert_eq!(empty.state, State::Completed);
        let saved = empty.private_path.ok_or("Empty file was not published")?;
        assert_eq!(tokio::fs::metadata(&saved).await?.len(), 0);
        let recovery_id = spec(&binding, 0)?.id;
        let stage = receiver
            .join("checkpoint-v2")
            .join(&recovery_id)
            .join("payload.partial");
        // Fault injection only into the isolated synthetic stage, with the
        // checkpoint ledger untouched. Retained length remains valid.
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .open(&stage)
            .await?;
        file.write_all(&[99]).await?;
        file.flush().await?;
        file.sync_all().await?;
        drop(file);
        {
            let mut guard = lock(&batch)?;
            let row = &guard.batch().rows()[0];
            let (g, r) = (row.generation(), row.revision());
            guard.command(0, g, r, Command::Resume)?;
        }
        let resumed = lock(&batch)?.admit()?.ok_or("Missing resumed lease")?;
        let (client, server) = pair.connect().await?;
        let source_path = sender.join("payload.bin");
        let (tx, rx) = tokio::join!(
            send_lane(&sender, &binding, resumed, &source_path, client),
            receive_lane(batch.clone(), server)
        );
        assert!(tx.is_err());
        assert!(rx.is_err());
        assert_eq!(lock(&batch)?.batch().rows()[0].state(), State::Failed);
        assert!(
            !receiver
                .join("received")
                .join(&recovery_id)
                .join("payload.bin")
                .exists()
        );
        assert_eq!(tokio::fs::metadata(&saved).await?.len(), 0);
        assert_eq!(lock(&batch)?.batch().summary().completed, 1);
        eprintln!("PASS corrupted retained prefix rejected; empty file verified and preserved");
        Ok(())
    }
}
