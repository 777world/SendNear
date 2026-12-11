//! Explicit, manifest-specific granular offers over the existing authenticated
//! direct mailbox. Not routed through legacy FFI; legacy offers remain v1.
use crate::{
    Result, app_session as app, control,
    granular::{Binding, Frame, Message, PersistentBatch, Role},
    granular_stream::{self, SharedBatch},
    offer,
};
use rustls::pki_types::{CertificateDer, ServerName};
use sendnear_domain::manifest::{MAX_FILE, ManifestEntry};
use sendnear_domain::{
    granular::{ACTIVE_LANES, Command, Event, Lease, State},
    manifest::Manifest,
    transfer::TransferId,
};
use serde_json::{Value, json};
use std::{
    net::{IpAddr, SocketAddr, UdpSocket},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, Weak},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::JoinSet,
};

const VERSION: u64 = 2;
const CONTROL_ALPN: &[u8] = b"sendnear-batch-control/2";
const MAX_OFFER_BYTES: usize = 7000; // stays below the existing 8 KiB mailbox frame
const HANDSHAKE: Duration = Duration::from_secs(8);
const APPROVAL: Duration = Duration::from_secs(60);
const IDLE: Duration = Duration::from_secs(30);
const TOTAL: Duration = Duration::from_secs(3600);
const WAIT_ROUND: u8 = 255;
type Client = tokio_rustls::client::TlsStream<TcpStream>;
type Server = tokio_rustls::server::TlsStream<TcpStream>;

fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .ok_or_else(|| "Invalid granular offer field".into())
}
fn id(v: &Value, k: &str) -> Result<TransferId> {
    TransferId::parse(field(v, k)?).ok_or_else(|| "Invalid granular identity".into())
}
fn digest(cert: &CertificateDer<'_>) -> [u8; 32] {
    *blake3::hash(cert.as_ref()).as_bytes()
}
fn local_route(a: SocketAddr) -> bool {
    a.port() >= 1024 && matches!(a.ip(),IpAddr::V4(ip) if crate::discovery::on_local_subnet(ip))
}
fn local_ip(a: SocketAddr) -> Result<IpAddr> {
    if !local_route(a) {
        return Err("Granular endpoint is not local".into());
    }
    let sock = UdpSocket::bind("0.0.0.0:0")?;
    sock.connect(a)?;
    let ip = sock.local_addr()?.ip();
    if !matches!(ip,IpAddr::V4(i) if crate::discovery::on_local_subnet(i)) {
        return Err("No local granular route".into());
    }
    Ok(ip)
}
fn manifest(v: &Value) -> Result<Manifest> {
    let g = v["granular"].as_object().ok_or("Missing granular offer")?;
    if g.len() != 3
        || g.get("version").and_then(Value::as_u64) != Some(VERSION)
        || !g.contains_key("batch")
        || !g.contains_key("manifest")
    {
        return Err("Unsupported granular offer".into());
    }
    let m = crate::protocol::manifest::decode(&serde_json::to_vec(&v["granular"]["manifest"])?)?;
    if m.files()
        .iter()
        .any(|f| f.name.contains('/') || f.name.starts_with('.'))
    {
        return Err("Granular offer requires flat filenames".into());
    }
    if m.files().len() as u64 != v["count"].as_u64().ok_or("Missing file count")?
        || m.total() != v["bytes"].as_u64().ok_or("Missing byte count")?
    {
        return Err("Granular offer summary mismatch".into());
    }
    Ok(m)
}
pub(crate) fn check_offer(v: &Value) -> Result<()> {
    if serde_json::to_vec(v)?.len() > MAX_OFFER_BYTES
        || v["direct"] != true
        || v["mode"] != "connect"
    {
        return Err("Unsupported granular offer route or size".into());
    }
    let b = id(&v["granular"], "batch")?;
    let s = id(v, "session")?;
    if b == s {
        return Err("Invalid granular session".into());
    }
    manifest(v)?;
    Ok(())
}
fn binding(
    v: &Value,
    sender: &CertificateDer<'_>,
    receiver: &CertificateDer<'_>,
) -> Result<Binding> {
    check_offer(v)?;
    if v["sender"] != app::fingerprint(sender)
        || v["target"] != app::fingerprint(receiver)
        || v["code"]
            != offer::code(
                field(v, "sender")?,
                field(v, "target")?,
                field(v, "session")?,
            )?
    {
        return Err("Granular offer identity mismatch".into());
    }
    Ok(Binding::new(
        id(&v["granular"], "batch")?,
        id(v, "session")?,
        digest(sender),
        digest(receiver),
        manifest(v)?,
    )?)
}
fn lock(b: &SharedBatch) -> Result<MutexGuard<'_, PersistentBatch>> {
    b.lock()
        .map_err(|_| "Granular coordinator unavailable".into())
}
fn open_frame(l: Lease) -> Frame {
    Frame {
        index: l.index() as u16,
        message: Message::Open {
            generation: l.generation(),
            offset: l.offset(),
        },
    }
}
fn snapshot(b: &PersistentBatch) -> Vec<Frame> {
    b.batch()
        .rows()
        .iter()
        .enumerate()
        .map(|(i, r)| Frame {
            index: i as u16,
            message: Message::Status {
                generation: r.generation(),
                revision: r.revision(),
                offset: r.durable(),
                state: r.state(),
            },
        })
        .collect()
}
async fn io<T>(f: impl std::future::Future<Output = std::io::Result<T>>) -> Result<T> {
    Ok(tokio::time::timeout(IDLE, f).await??)
}
async fn frame_read<S: tokio::io::AsyncRead + Unpin>(s: &mut S, b: &Binding) -> Result<Frame> {
    tokio::time::timeout(IDLE, b.read(s)).await?
}
async fn frame_write<S: tokio::io::AsyncWrite + Unpin>(
    s: &mut S,
    b: &Binding,
    f: Frame,
) -> Result<()> {
    tokio::time::timeout(IDLE, b.write(s, f)).await?
}
async fn connect(
    c: &tokio_rustls::TlsConnector,
    a: SocketAddr,
    alpn: &[u8],
    expected: &CertificateDer<'_>,
) -> Result<Client> {
    if !local_route(a) {
        return Err("Granular endpoint is not local".into());
    }
    tokio::time::timeout(HANDSHAKE, async {
        let socket = TcpStream::connect(a).await?;
        socket.set_nodelay(true)?;
        let stream = c
            .connect(ServerName::try_from("localhost")?, socket)
            .await?;
        let info = stream.get_ref().1;
        if info.alpn_protocol() != Some(alpn)
            || info.peer_certificates().and_then(|x| x.first()) != Some(expected)
        {
            return Err("Granular peer or protocol mismatch".into());
        }
        Ok(stream)
    })
    .await?
}
async fn accept(listener: &TcpListener, peer: IpAddr) -> Result<TcpStream> {
    // Limit unexpected connections and the total wait; no broad binding.
    tokio::time::timeout(HANDSHAKE, async {
        for _ in 0..4 {
            let (socket, a) = listener.accept().await?;
            if a.ip() == peer && local_route(a) {
                socket.set_nodelay(true)?;
                return Ok(socket);
            }
        }
        Err("Granular connection admission exhausted".into())
    })
    .await?
}
async fn tls_accept(
    a: &tokio_rustls::TlsAcceptor,
    socket: TcpStream,
    alpn: &[u8],
    expected: &CertificateDer<'_>,
) -> Result<Server> {
    let stream = tokio::time::timeout(HANDSHAKE, a.accept(socket)).await??;
    let info = stream.get_ref().1;
    if info.alpn_protocol() != Some(alpn)
        || info.peer_certificates().and_then(|x| x.first()) != Some(expected)
    {
        return Err("Granular peer or protocol mismatch".into());
    }
    Ok(stream)
}
#[derive(Debug, Clone)]
pub struct SelectedFile {
    pub name: String,
    pub path: PathBuf,
}
pub struct PreparedSend {
    root: PathBuf,
    remote: CertificateDer<'static>,
    address: SocketAddr,
    offer: Value,
    binding: Binding,
    files: Vec<SelectedFile>,
}
#[derive(Debug, Clone)]
pub struct BatchResult {
    pub statuses: Vec<Frame>,
    pub private_files: Vec<(usize, PathBuf)>,
    pub payload_bytes: u64,
    pub failed_lanes: usize,
}
impl PreparedSend {
    pub fn review(&self) -> &Value {
        &self.offer
    }
    pub fn controls(&self) -> SenderControl {
        SenderControl {
            root: self.root.clone(),
            remote: self.remote.clone(),
            address: self.address,
            binding: self.binding.clone(),
        }
    }
    pub async fn prepare(
        root: &Path,
        card: &str,
        address: SocketAddr,
        name: &str,
        files: Vec<SelectedFile>,
    ) -> Result<Self> {
        tokio::time::timeout(
            TOTAL,
            Self::prepare_bounded(root, card, address, name, files),
        )
        .await?
    }
    async fn prepare_bounded(
        root: &Path,
        card: &str,
        address: SocketAddr,
        name: &str,
        files: Vec<SelectedFile>,
    ) -> Result<Self> {
        if !offer::safe_name(name) || !local_route(address) {
            return Err("Invalid granular sender".into());
        }
        sendnear_domain::manifest::validate_count(files.len())?;
        let root = std::fs::canonicalize(root)?;
        let remote = offer::cert(card)?;
        let (local, _) = app::identity(&root)?;
        let own = app::fingerprint(&local);
        let target = app::fingerprint(&remote);
        // Capability is authenticated before any offer or source disclosure.
        let probe = control::call(
            &root,
            remote.clone(),
            &address.to_string(),
            &json!({"op":"granular_probe"}),
        )
        .await?;
        if probe["version"] != VERSION {
            return Err(
                "Peer does not support granular transfers; choose a legacy transfer explicitly"
                    .into(),
            );
        }
        let mut entries = Vec::with_capacity(files.len());
        let mut total = 0;
        for f in &files {
            if f.name.contains('/')
                || f.name.starts_with('.')
                || !sendnear_domain::manifest::valid_relative_path(&f.name)
            {
                return Err("Invalid granular filename".into());
            }
            let file = app::checkpoint::granular_source(&root, &f.path)?;
            let size = file.metadata()?.len();
            if size > MAX_FILE {
                return Err("Granular file exceeds safety limit".into());
            }
            total = sendnear_domain::manifest::add_size(total, size)?;
            let mut file = tokio::fs::File::from_std(file);
            let mut hasher = blake3::Hasher::new();
            let mut buf = vec![0; 1024 * 1024];
            let mut left = size;
            while left > 0 {
                let n = left.min(buf.len() as u64) as usize;
                file.read_exact(&mut buf[..n]).await?;
                hasher.update(&buf[..n]);
                left -= n as u64;
            }
            if file.read(&mut buf[..1]).await? != 0 {
                return Err("Granular source changed".into());
            }
            entries.push(ManifestEntry {
                name: f.name.clone(),
                size,
                hash: *hasher.finalize().as_bytes(),
            });
        }
        let m = Manifest::new(entries)?;
        let session = app::nonce()?;
        let batch = app::nonce()?;
        let value: Value = serde_json::from_slice(&crate::protocol::manifest::encode(&m)?)?;
        let local = SocketAddr::new(local_ip(address)?, crate::config::DEFAULT_CONTROL_PORT);
        let (local_cert, _) = app::identity(&root)?;
        let v = json!({"session":session,"sender":own,"target":target,"name":name,"mode":"connect","count":m.files().len(),"bytes":m.total(),"card":app::card(&local_cert),"address":local.to_string(),"code":offer::code(&own,&target,&session)?,"direct":true,"granular":{"version":VERSION,"batch":batch,"manifest":value}});
        let b = binding(&v, &local_cert, &remote)?;
        Ok(Self {
            root,
            remote,
            address,
            offer: v,
            binding: b,
            files,
        })
    }
    pub async fn send(self) -> Result<BatchResult> {
        let result = match tokio::time::timeout(TOTAL, self.send_bounded()).await {
            Ok(r) => r,
            Err(e) => Err(e.into()),
        };
        if result.is_err() {
            // A withdrawal only removes an unapproved mailbox entry. The
            // receiver's accepted journal must remain for reconciliation.
            let _cleanup = control::call(
                &self.root,
                self.remote.clone(),
                &self.address.to_string(),
                &json!({"op":"withdraw","session":self.binding.session().as_str()}),
            )
            .await;
        }
        result
    }
    async fn send_bounded(&self) -> Result<BatchResult> {
        let own = field(&self.offer, "sender")?;
        let session = field(&self.offer, "session")?;
        let _guard = control::outgoing(own, self.offer.clone())?;
        control::call(
            &self.root,
            self.remote.clone(),
            &self.address.to_string(),
            &json!({"op":"submit","offer":self.offer}),
        )
        .await?;
        let deadline = tokio::time::Instant::now() + APPROVAL;
        let route = loop {
            if tokio::time::Instant::now() >= deadline {
                return Err("Granular approval expired".into());
            }
            let r = control::call(
                &self.root,
                self.remote.clone(),
                &self.address.to_string(),
                &json!({"op":"ready","session":session}),
            )
            .await?;
            if r["pending"] == false {
                return Err("Granular offer declined or withdrawn".into());
            }
            if let Some(s) = r["address"].as_str() {
                let a: SocketAddr = s.parse()?;
                if a.ip() != self.address.ip() || !local_route(a) {
                    return Err("Invalid approved granular route".into());
                }
                break a;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        };
        let (mut c, _, expected) = app::tls_for(&self.root, self.remote.clone())?;
        c.alpn_protocols = vec![CONTROL_ALPN.to_vec()];
        let control_connector = tokio_rustls::TlsConnector::from(Arc::new(c.clone()));
        c.alpn_protocols = vec![granular_stream::ALPN.to_vec()];
        let data = tokio_rustls::TlsConnector::from(Arc::new(c));
        let mut channel = connect(&control_connector, route, CONTROL_ALPN, &expected).await?;
        io(channel.write_all(&self.binding.tag())).await?;
        io(channel.flush()).await?;
        let mut tag = [0; 32];
        io(channel.read_exact(&mut tag)).await?;
        if tag != self.binding.tag() {
            return Err("Granular approval binding mismatch".into());
        }
        let count = self.files.len();
        let mut generations = vec![0u64; count];
        let mut receipts = vec![false; count];
        let mut payload = 0u64;
        let mut failed_lanes = 0usize;
        loop {
            let n = io(channel.read_u8()).await?;
            if n == 0 {
                let mut statuses = Vec::with_capacity(count);
                for i in 0..count {
                    let f = frame_read(&mut channel, &self.binding).await?;
                    let Message::Status {
                        state, generation, ..
                    } = f.message
                    else {
                        return Err("Expected terminal granular status".into());
                    };
                    if f.index as usize != i
                        || !state.terminal()
                        || generation != generations[i]
                        || ((state == State::Completed) != receipts[i])
                    {
                        return Err("Granular terminal status could not be reconciled".into());
                    }
                    statuses.push(f);
                }
                return Ok(BatchResult {
                    statuses,
                    private_files: vec![],
                    payload_bytes: payload,
                    failed_lanes,
                });
            }
            if n == WAIT_ROUND {
                continue;
            }
            if usize::from(n) > ACTIVE_LANES {
                return Err("Invalid granular grant count".into());
            }
            let mut grants = Vec::with_capacity(n as usize);
            for _ in 0..n {
                let f = frame_read(&mut channel, &self.binding).await?;
                let i = f.index as usize;
                let Message::Open { generation, .. } = f.message else {
                    return Err("Expected granular grant".into());
                };
                if i >= count
                    || generation
                        != generations[i]
                            .checked_add(1)
                            .ok_or("Attempt counter exhausted")?
                    || receipts[i]
                    || grants.iter().any(|g: &Frame| g.index == f.index)
                {
                    return Err("Duplicate or stale granular grant".into());
                }
                generations[i] = generation;
                grants.push(f);
            }
            let mut tasks = JoinSet::new();
            for f in grants {
                let root = self.root.clone();
                let binding = self.binding.clone();
                let path = self.files[f.index as usize].path.clone();
                let data = data.clone();
                let cert = expected.clone();
                tasks.spawn(async move {
                    let result = async {
                        let s = connect(&data, route, granular_stream::ALPN, &cert).await?;
                        granular_stream::send_granted_lane(&root, &binding, f, &path, s).await
                    }
                    .await;
                    (f.index as usize, result)
                });
            }
            while let Some(job) = tasks.join_next().await {
                let (i, result) = job?;
                match result {
                    Ok(r) => {
                        payload = payload
                            .checked_add(r.transmitted)
                            .ok_or("Payload counter overflow")?;
                        receipts[i] = r.state == State::Completed;
                    }
                    Err(_) => failed_lanes += 1,
                }
            }
        }
    }
}
/// The receiver sees the exact manifest before invoking approve. These entries
/// are deliberately excluded from the legacy UI and quick/QR receive paths.
pub fn pending(root: &Path) -> Result<Vec<Value>> {
    let (local, _) = app::identity(root)?;
    let own = app::fingerprint(&local);
    when_available(root, &own, || control::granular_incoming(&own))
}
pub struct ApprovedReceive {
    batch: SharedBatch,
    binding: Binding,
    listener: TcpListener,
    peer: IpAddr,
    remote: CertificateDer<'static>,
    root: PathBuf,
    _guard: control::Guard,
    _registration: Registration,
}
#[derive(Clone)]
pub struct ReceiverControl {
    batch: Weak<Mutex<PersistentBatch>>,
}
impl ReceiverControl {
    pub fn statuses(&self) -> Result<Vec<Frame>> {
        let batch = self.batch.upgrade().ok_or("Granular session closed")?;
        Ok(snapshot(&*lock(&batch)?))
    }
    pub fn command(
        &self,
        index: usize,
        generation: u64,
        revision: u64,
        command: Command,
    ) -> Result<()> {
        let batch = self.batch.upgrade().ok_or("Granular session closed")?;
        Ok(lock(&batch)?.command(index, generation, revision, command)?)
    }
}
impl ApprovedReceive {
    pub async fn approve(root: &Path, reviewed: &Value) -> Result<Self> {
        let root = std::fs::canonicalize(root)?;
        let (local, _) = app::identity(&root)?;
        let remote = offer::cert(field(reviewed, "card")?)?;
        let b = binding(reviewed, &remote, &local)?;
        let own = app::fingerprint(&local);
        let a: SocketAddr = field(reviewed, "address")?.parse()?;
        let ip = local_ip(a)?;
        let listener = TcpListener::bind(SocketAddr::new(ip, 0)).await?;
        // Exact mailbox equality, single-use approval, no automatic grants.
        let guard = when_available(&root, &own, || {
            control::approve(&own, reviewed, listener.local_addr()?)
        })?;
        let batch = PersistentBatch::create(
            &root,
            b.clone(),
            Role::Receiver,
            digest(&local),
            digest(&remote),
        )?;
        let batch = Arc::new(Mutex::new(batch));
        let registration = Registration::new(&root, &b, digest(&remote), &batch)?;
        Ok(Self {
            batch,
            binding: b,
            listener,
            peer: a.ip(),
            remote,
            root,
            _guard: guard,
            _registration: registration,
        })
    }
    pub fn controls(&self) -> ReceiverControl {
        ReceiverControl {
            batch: Arc::downgrade(&self.batch),
        }
    }
    pub async fn run(self) -> Result<BatchResult> {
        tokio::time::timeout(TOTAL, self.run_bounded()).await?
    }
    async fn run_bounded(self) -> Result<BatchResult> {
        let (_, mut s, expected) = app::tls_for(&self.root, self.remote.clone())?;
        s.alpn_protocols = vec![CONTROL_ALPN.to_vec()];
        let control_acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(s.clone()));
        s.alpn_protocols = vec![granular_stream::ALPN.to_vec()];
        let data = tokio_rustls::TlsAcceptor::from(Arc::new(s));
        let socket = accept(&self.listener, self.peer).await?;
        let mut channel = tls_accept(&control_acceptor, socket, CONTROL_ALPN, &expected).await?;
        let mut tag = [0; 32];
        io(channel.read_exact(&mut tag)).await?;
        if tag != self.binding.tag() {
            return Err("Granular approval binding mismatch".into());
        }
        io(channel.write_all(&tag)).await?;
        io(channel.flush()).await?;
        let mut saved = Vec::new();
        let mut payload = 0u64;
        let mut failed_lanes = 0usize;
        loop {
            // A cancel of an inactive retained row must complete cleanup
            // before its state becomes terminal.
            let cleanup = {
                let b = lock(&self.batch)?;
                b.batch()
                    .rows()
                    .iter()
                    .enumerate()
                    .filter_map(|(i, r)| {
                        if r.state() == State::CancelRequested {
                            Some(i)
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>()
            };
            for i in cleanup {
                if granular_stream::discard_paused(self.batch.clone(), i)
                    .await
                    .is_err()
                    && lock(&self.batch)?.batch().rows()[i].state() != State::Failed
                {
                    return Err("Granular cleanup requires reconciliation".into());
                }
            }
            let (terminal, grants, statuses) = {
                let mut b = lock(&self.batch)?;
                if b.poisoned() {
                    return Err("Granular journal requires reconciliation".into());
                }
                let terminal = b.batch().summary().terminal;
                let mut leases = Vec::new();
                while let Some(l) = b.admit()? {
                    leases.push(l);
                }
                let statuses = if terminal { snapshot(&b) } else { vec![] };
                (terminal, leases, statuses)
            };
            if terminal {
                io(channel.write_u8(0)).await?;
                for f in &statuses {
                    frame_write(&mut channel, &self.binding, *f).await?;
                }
                io(channel.flush()).await?;
                return Ok(BatchResult {
                    statuses,
                    private_files: saved,
                    payload_bytes: payload,
                    failed_lanes,
                });
            }
            if grants.is_empty() {
                io(channel.write_u8(WAIT_ROUND)).await?;
                io(channel.flush()).await?;
                tokio::time::sleep(Duration::from_millis(250)).await;
                continue;
            }
            io(channel.write_u8(grants.len() as u8)).await?;
            for l in &grants {
                frame_write(&mut channel, &self.binding, open_frame(*l)).await?;
            }
            let mut tasks = JoinSet::new();
            for _ in &grants {
                // Each admitted slot gets at most one connection in this round.
                // Unclaimed leases fail conservatively after the round.
                let Ok(socket) = accept(&self.listener, self.peer).await else {
                    failed_lanes += 1;
                    break;
                };
                let a = data.clone();
                let cert = expected.clone();
                let b = self.batch.clone();
                tasks.spawn(async move {
                    let s = tls_accept(&a, socket, granular_stream::ALPN, &cert).await?;
                    granular_stream::receive_lane(b, s).await
                });
            }
            while let Some(job) = tasks.join_next().await {
                match job? {
                    Ok(r) => {
                        payload = payload
                            .checked_add(r.transmitted)
                            .ok_or("Payload counter overflow")?;
                        if let Some(path) = r.private_path {
                            // The private recovery ID is derived from the grant;
                            // match against the exact manifest name (unique).
                            let name = path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .ok_or("Invalid private destination")?;
                            let index = self
                                .binding
                                .manifest()
                                .files()
                                .iter()
                                .position(|f| f.name == name)
                                .ok_or("Unknown private publication")?;
                            saved.push((index, path));
                        }
                    }
                    Err(_) => failed_lanes += 1,
                }
            }
            {
                let mut b = lock(&self.batch)?;
                for l in grants {
                    let state = b.batch().rows()[l.index()].state();
                    if matches!(
                        state,
                        State::Running
                            | State::PauseRequested
                            | State::CancelRequested
                            | State::Verifying
                            | State::Publishing
                    ) {
                        b.event(l, Event::Failed)?;
                    }
                }
            }
        }
    }
}

struct Active {
    root: PathBuf,
    session: TransferId,
    tag: [u8; 32],
    peer: [u8; 32],
    batch: Weak<Mutex<PersistentBatch>>,
}
static ACTIVE: Mutex<Vec<Active>> = Mutex::new(Vec::new());
struct Registration {
    root: PathBuf,
    session: TransferId,
    tag: [u8; 32],
}
impl Registration {
    fn new(root: &Path, b: &Binding, peer: [u8; 32], batch: &SharedBatch) -> Result<Self> {
        let mut active = ACTIVE.lock().map_err(|_| "Granular registry unavailable")?;
        active.retain(|e| e.batch.strong_count() > 0);
        if active.len() >= 16 || active.iter().any(|e| e.root == root) {
            return Err("Granular receiver busy".into());
        }
        active.push(Active {
            root: root.to_owned(),
            session: b.session().clone(),
            tag: b.tag(),
            peer,
            batch: Arc::downgrade(batch),
        });
        Ok(Self {
            root: root.to_owned(),
            session: b.session().clone(),
            tag: b.tag(),
        })
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        if let Ok(mut active) = ACTIVE.lock() {
            active
                .retain(|e| e.root != self.root || e.session != self.session || e.tag != self.tag);
        }
    }
}
fn hex_digest(s: &str) -> Result<[u8; 32]> {
    Ok(*blake3::Hash::from_hex(s)?.as_bytes())
}
/// Only invoked by the existing TLS-authenticated direct control service.
pub(crate) fn remote_request(root: &Path, sender: &str, req: &Value) -> Result<Value> {
    let map = req.as_object().ok_or("Invalid granular control schema")?;
    let op = field(req, "op")?;
    let expected = if op == "granular_status" {
        "index"
    } else if op == "granular_page" {
        "offset"
    } else if op == "granular_control" {
        "header"
    } else {
        return Err("Unknown granular control".into());
    };
    if map.len() != 4
        || !map.contains_key(expected)
        || !map.contains_key("session")
        || !map.contains_key("binding")
    {
        return Err("Invalid granular control schema".into());
    }
    let root = std::fs::canonicalize(root)?;
    let session = id(req, "session")?;
    let tag = hex_digest(field(req, "binding")?)?;
    let peer = hex_digest(sender)?;
    let batch = {
        let active = ACTIVE.lock().map_err(|_| "Granular registry unavailable")?;
        active
            .iter()
            .find(|e| e.root == root && e.session == session && e.tag == tag && e.peer == peer)
            .and_then(|e| e.batch.upgrade())
            .ok_or("No approved granular session")?
    };
    let mut b = lock(&batch)?;
    if op == "granular_page" {
        let offset = req["offset"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or("Invalid page offset")?;
        let rows = snapshot(&b);
        if offset >= rows.len() {
            return Err("Invalid page offset".into());
        }
        let headers = rows
            .iter()
            .skip(offset)
            .take(16)
            .map(|f| Ok(app::hex(&b.binding().encode(*f)?)))
            .collect::<Result<Vec<String>>>()?;
        return Ok(json!({"headers":headers}));
    }
    let f = if op == "granular_status" {
        let index = req["index"]
            .as_u64()
            .and_then(|i| usize::try_from(i).ok())
            .ok_or("Invalid file index")?;
        let row = b.batch().rows().get(index).ok_or("Unknown file")?;
        Frame {
            index: index as u16,
            message: Message::Status {
                generation: row.generation(),
                revision: row.revision(),
                offset: row.durable(),
                state: row.state(),
            },
        }
    } else {
        let h = field(req, "header")?;
        if h.len() != crate::granular::HEADER_BYTES * 2 {
            return Err("Invalid granular control length".into());
        }
        let bytes = app::unhex(h)?;
        let (local, _) = app::identity(&root)?;
        b.remote_control(digest(&local), peer, &bytes)
            .map_err(|_| "Granular command rejected")?
    };
    Ok(json!({"header":app::hex(&b.binding().encode(f)?)}))
}
#[derive(Clone)]
pub struct SenderControl {
    root: PathBuf,
    remote: CertificateDer<'static>,
    address: SocketAddr,
    binding: Binding,
}
impl SenderControl {
    async fn call(&self, mut request: Value, index: u16) -> Result<Frame> {
        request["session"] = json!(self.binding.session().as_str());
        request["binding"] = json!(
            blake3::Hash::from_bytes(self.binding.tag())
                .to_hex()
                .to_string()
        );
        let response = control::call(
            &self.root,
            self.remote.clone(),
            &self.address.to_string(),
            &request,
        )
        .await?;
        let header = field(&response, "header")?;
        if header.len() != crate::granular::HEADER_BYTES * 2 {
            return Err("Invalid control response length".into());
        }
        let frame = self.binding.decode(&app::unhex(header)?)?;
        if frame.index != index || !matches!(frame.message, Message::Status { .. }) {
            return Err("Invalid control response".into());
        }
        Ok(frame)
    }
    pub async fn page(&self, offset: usize) -> Result<Vec<Frame>> {
        let count = self.binding.manifest().files().len();
        if offset >= count {
            return Err("Invalid page offset".into());
        }
        let response=control::call(&self.root,self.remote.clone(),&self.address.to_string(),&json!({"op":"granular_page","session":self.binding.session().as_str(),"binding":blake3::Hash::from_bytes(self.binding.tag()).to_hex().to_string(),"offset":offset})).await?;
        let headers = response["headers"]
            .as_array()
            .ok_or("Invalid page response")?;
        if headers.len() != 16.min(count - offset) {
            return Err("Invalid page count".into());
        }
        headers
            .iter()
            .enumerate()
            .map(|(i, h)| {
                let s = h.as_str().ok_or("Invalid status header")?;
                if s.len() != crate::granular::HEADER_BYTES * 2 {
                    return Err("Invalid status length".into());
                }
                let f = self.binding.decode(&app::unhex(s)?)?;
                if f.index as usize != offset + i || !matches!(f.message, Message::Status { .. }) {
                    return Err("Invalid status page".into());
                }
                Ok(f)
            })
            .collect()
    }
    pub async fn status(&self, index: u16) -> Result<Frame> {
        if index as usize >= self.binding.manifest().files().len() {
            return Err("Unknown file".into());
        }
        self.call(json!({"op":"granular_status","index":index}), index)
            .await
    }
    pub async fn command(&self, status: Frame, command: Command) -> Result<Frame> {
        let Message::Status {
            generation,
            revision,
            ..
        } = status.message
        else {
            return Err("Expected file status".into());
        };
        let frame = Frame {
            index: status.index,
            message: Message::Control {
                generation,
                revision,
                command,
            },
        };
        self.call(
            json!({"op":"granular_control","header":app::hex(&self.binding.encode(frame)?)}),
            status.index,
        )
        .await
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Result<Self> {
            let p = std::env::temp_dir().join(format!("sendnear-rc28-{}", app::nonce()?));
            std::fs::create_dir(&p)?;
            Ok(Self(p))
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            if let Err(e) = std::fs::remove_dir_all(&self.0) {
                eprintln!("Fixture cleanup: {e}")
            }
        }
    }
    struct ServerTask(tokio::task::JoinHandle<()>);
    impl Drop for ServerTask {
        fn drop(&mut self) {
            self.0.abort();
        }
    }
    // Same-host private LAN address; uses the production direct control
    // protocol, not a mock mailbox. Opt-in because CI may lack a LAN adapter.
    #[tokio::test]
    #[ignore = "requires a directly attached private IPv4 interface"]
    async fn live_direct_approval_and_independent_lanes() -> Result<()> {
        let fixture = Fixture::new()?;
        let sender = fixture.0.join("sender");
        let receiver = fixture.0.join("receiver");
        let intruder = fixture.0.join("intruder");
        for p in [&sender, &receiver, &intruder] {
            std::fs::create_dir(p)?;
        }
        let (receiver_cert, _) = app::identity(&receiver)?;
        let own = app::fingerprint(&receiver_cert);
        let ip = crate::discovery::local_addresses()?
            .first()
            .ok_or("No private LAN interface")?
            .parse::<IpAddr>()?;
        let listener = TcpListener::bind(SocketAddr::new(ip, 0)).await?;
        let address = listener.local_addr()?;
        let control_root = receiver.clone();
        let control_own = own.clone();
        let _server = ServerTask(tokio::spawn(async move {
            let mut jobs = JoinSet::new();
            loop {
                tokio::select! {
                    accepted=listener.accept(),if jobs.len()<8=>{
                        let Ok((mut socket,_))=accepted else{break};let root=control_root.clone();let own=control_own.clone();
                        jobs.spawn(async move{let _result=tokio::time::timeout(Duration::from_secs(5),async{
                            let mut magic=[0;8];socket.read_exact(&mut magic).await?;
                            if &magic!=control::MAGIC{return Err("Wrong control magic".into())}
                            control::serve(socket,&root,&own).await
                        }).await;});
                    }
                    _=jobs.join_next(),if !jobs.is_empty()=>{}
                }
            }
        }));
        let mut files = Vec::new();
        for i in 0..5 {
            let name = format!("{i}.bin");
            let path = sender.join(&name);
            let bytes = vec![i as u8; if i == 4 { 0 } else { (4 * 1024 * 1024) + 123 }];
            tokio::fs::write(&path, bytes).await?;
            files.push(SelectedFile { name, path });
        }
        assert!(
            control::call(
                &sender,
                receiver_cert.clone(),
                &address.to_string(),
                &json!({"op":"granular_probe"})
            )
            .await
            .is_err()
        );
        let availability = ReceiverAvailability::enable(&receiver)?;
        assert!(ReceiverAvailability::enable(&receiver).is_err());
        let prepared = PreparedSend::prepare(
            &sender,
            &app::card(&receiver_cert),
            address,
            "RC28 synthetic QA",
            files.clone(),
        )
        .await?;
        let controls = prepared.controls();
        assert!(controls.status(0).await.is_err());
        let mut sending = tokio::spawn(prepared.send());
        let reviewed = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let items = pending(&receiver)?;
                if let Some(v) = items.into_iter().next() {
                    return Ok::<_, Box<dyn std::error::Error + Send + Sync>>(v);
                }
                if sending.is_finished() {
                    return Err("Sender ended before approval".into());
                }
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        })
        .await??;
        assert!(control::incoming(&own)?.is_empty()); // legacy mailbox cannot consume it
        assert!(!receiver.join("checkpoint-v2").exists());
        let mut altered = reviewed.clone();
        altered["granular"]["manifest"][0]["hash"] = json!("aa".repeat(32));
        assert!(ApprovedReceive::approve(&receiver, &altered).await.is_err());
        assert!(controls.status(0).await.is_err()); // modified manifest did not approve
        let approved = ApprovedReceive::approve(&receiver, &reviewed).await?;
        assert!(
            ApprovedReceive::approve(&receiver, &reviewed)
                .await
                .is_err()
        );
        let local = approved.controls();
        let first = controls.status(0).await?;
        let paused = controls.command(first, Command::Pause).await?;
        assert!(matches!(
            paused.message,
            Message::Status {
                state: State::Paused,
                ..
            }
        ));
        assert!(controls.command(first, Command::Cancel).await.is_err()); // stale revision
        let second = controls.status(1).await?;
        assert!(matches!(
            controls.command(second, Command::Cancel).await?.message,
            Message::Status {
                state: State::Cancelled,
                ..
            }
        ));
        let wrong=control::call(&intruder,receiver_cert.clone(),&address.to_string(),&json!({"op":"granular_status","session":controls.binding.session().as_str(),"binding":blake3::Hash::from_bytes(controls.binding.tag()).to_hex().to_string(),"index":0})).await;
        assert!(wrong.is_err());
        let mut receiving = tokio::spawn(approved.run());
        tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                let status = controls.status(2).await?;
                if matches!(
                    status.message,
                    Message::Status {
                        state: State::Completed,
                        ..
                    }
                ) {
                    break;
                }
                if receiving.is_finished() || sending.is_finished() {
                    return Err("Batch ended before paused file resumed".into());
                }
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
            assert!(matches!(
                controls.status(0).await?.message,
                Message::Status {
                    state: State::Paused,
                    ..
                }
            ));
            controls
                .command(controls.status(0).await?, Command::Resume)
                .await?;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        })
        .await??;
        let (tx, rx) = tokio::time::timeout(Duration::from_secs(40), async {
            tokio::try_join!(&mut sending, &mut receiving)
        })
        .await??;
        let tx = tx?;
        let rx = rx?;
        assert_eq!(tx.statuses, rx.statuses);
        assert_eq!(rx.private_files.len(), 4);
        assert_eq!(tx.failed_lanes, 0);
        assert_eq!(rx.failed_lanes, 0);
        assert_eq!(tx.payload_bytes, 3 * (4 * 1024 * 1024 + 123));
        assert_eq!(rx.payload_bytes, tx.payload_bytes);
        for (i, path) in rx.private_files {
            assert_eq!(
                tokio::fs::read(path).await?,
                tokio::fs::read(&files[i].path).await?
            );
        }
        assert!(local.statuses().is_err());
        assert!(controls.status(0).await.is_err());
        assert!(pending(&receiver)?.is_empty());
        drop(availability);
        assert!(
            control::call(
                &sender,
                receiver_cert.clone(),
                &address.to_string(),
                &json!({"op":"granular_probe"})
            )
            .await
            .is_err()
        );
        eprintln!(
            "PASS authenticated live direct mailbox, exact manifest consent, remote pause/resume/cancel, stale/wrong peer rejected, 4 verified files"
        );
        Ok(())
    }
}

struct ReadyEntry {
    root: PathBuf,
    own: String,
}
static READY_RECEIVERS: Mutex<Vec<ReadyEntry>> = Mutex::new(Vec::new());
/// Keep this guard alive only while the host is able to present granular
/// manifest reviews. The legacy UI never obtains this guard.
pub struct ReceiverAvailability {
    root: PathBuf,
    own: String,
}
impl ReceiverAvailability {
    pub fn enable(root: &Path) -> Result<Self> {
        let root = std::fs::canonicalize(root)?;
        let (cert, _) = app::identity(&root)?;
        let own = app::fingerprint(&cert);
        let mut ready = READY_RECEIVERS
            .lock()
            .map_err(|_| "Granular availability unavailable")?;
        if ready.len() >= 16 || ready.iter().any(|e| e.root == root || e.own == own) {
            return Err("Granular receiver already enabled or capacity reached".into());
        }
        ready.push(ReadyEntry {
            root: root.clone(),
            own: own.clone(),
        });
        Ok(Self { root, own })
    }
}
impl Drop for ReceiverAvailability {
    fn drop(&mut self) {
        if let Ok(mut ready) = READY_RECEIVERS.lock() {
            ready.retain(|e| e.root != self.root || e.own != self.own);
            // Hold availability lock through mailbox cleanup; submit obtains
            // the same lock before inserting a new granular offer.
            control::clear_granular_pending(&self.own);
        }
    }
}
pub(crate) fn when_available<T>(
    root: &Path,
    own: &str,
    action: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let root = std::fs::canonicalize(root)?;
    let ready = READY_RECEIVERS
        .lock()
        .map_err(|_| "Granular availability unavailable")?;
    if !ready.iter().any(|e| e.root == root && e.own == own) {
        return Err("Granular receiver is not enabled".into());
    }
    action()
}
