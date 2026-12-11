//! Explicit paired single-file resume. No peer-controlled destination.
#[cfg(windows)]
#[path="checkpoint_publication.rs"]
pub(crate) mod public_destination;
use super::{addr, finish_stream, tls};
#[cfg(windows)]
use super::{available_bytes, check_capacity, safe_inbox};
use crate::domain::{manifest::valid_relative_path, progress::Phase};
use crate::{Result, progress, verify};
use rustls::pki_types::ServerName;
use serde_json::{Value, json};
use std::io::{Read, Seek, Write};
use std::{
    fs::File,
    future::Future,
    io::{self, SeekFrom},
    path::Path,
    sync::Arc,
    time::Duration,
};
#[cfg(windows)]
use std::{
    fs::OpenOptions,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::PathBuf,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;
#[cfg(target_os = "android")]
#[path = "checkpoint_android.rs"]
mod android_storage;
#[cfg(target_os = "android")]
use android_storage::Recovery;
use tokio::net::TcpStream;
type Digest = [u8; 32];
const ALPN: &[u8] = b"sendnear-checkpoint/1";
const MAGIC: &[u8; 8] = b"SNCP0001";
const CHUNK: u64 = 4 * 1024 * 1024;
const MAX_SLOTS: usize = 16;
#[cfg(any(windows,target_os="android"))]
const GRANULAR_SLOTS: usize = 128;
const RECORD: usize = 112;
const NETWORK_IDLE: Duration = Duration::from_secs(30);
const TOTAL_DEADLINE: Duration = Duration::from_secs(3600);

#[derive(Debug)]
struct Transient(io::Error);
impl std::fmt::Display for Transient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Network interrupted: {}", self.0)
    }
}
impl std::error::Error for Transient {}
fn transport_error(e: io::Error) -> Box<dyn std::error::Error + Send + Sync> {
    // A TLS protocol/certificate failure is InvalidData or carries a rustls error.
    // Do not turn that, local filesystem errors, or application rejects into retries.
    if matches!(
        e.kind(),
        io::ErrorKind::ConnectionRefused
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::BrokenPipe
            | io::ErrorKind::NotConnected
            | io::ErrorKind::TimedOut
            | io::ErrorKind::UnexpectedEof
            | io::ErrorKind::NetworkUnreachable
            | io::ErrorKind::HostUnreachable
            | io::ErrorKind::NetworkDown
    ) && !e.get_ref().is_some_and(|cause| cause.is::<rustls::Error>())
    {
        Box::new(Transient(e))
    } else {
        Box::new(e)
    }
}
async fn network<T>(f: impl Future<Output = io::Result<T>>) -> Result<T> {
    match tokio::time::timeout(NETWORK_IDLE, f).await {
        Ok(result) => result.map_err(transport_error),
        Err(_) => Err(Box::new(Transient(io::Error::new(
            io::ErrorKind::TimedOut,
            "network idle deadline",
        )))),
    }
}
async fn retry(
    count: &mut u8,
    max: u8,
    size: u64,
    error: Box<dyn std::error::Error + Send + Sync>,
) -> Result<()> {
    // Non-network failures are fatal even if a caller requested reconnection.
    if !error.is::<Transient>() || !progress::retry_allowed()? {
        return Err(error);
    }
    if *count >= max {
        if max == 0 {
            return Err(error);
        }
        return Err(format!("Reconnect budget exhausted after {count} retries: {error}").into());
    }
    *count += 1;
    progress::reconnect_state(*count, true, size);
    tokio::time::sleep(Duration::from_millis(250u64 << (*count - 1))).await;
    if !progress::retry_allowed()? {
        return Err(error);
    }
    progress::reconnect_state(*count, false, size);
    Ok(())
}

struct Spec {
    id: String,
    name: String,
    size: u64,
    hash: Digest,
    descriptor: Digest,
}
impl Spec {
    fn new(v: &Value) -> Result<Self> {
        let id = v["recovery_id"]
            .as_str()
            .ok_or("Missing recovery id")?
            .to_owned();
        let name = v["name"]
            .as_str()
            .ok_or("Missing local file name")?
            .to_owned();
        let size = v["size"].as_u64().ok_or("Missing file size")?;
        let hash = *blake3::Hash::from_hex(v["hash"].as_str().ok_or("Missing digest")?)?.as_bytes();
        if crate::domain::transfer::TransferId::parse(&id).is_none()
            || !valid_relative_path(&name)
            || name.contains('/')
            || name.starts_with('.')
            || size > crate::domain::manifest::MAX_FILE
        {
            return Err("Invalid checkpoint descriptor".into());
        }
        let mut h = blake3::Hasher::new();
        h.update(MAGIC);
        h.update(id.as_bytes());
        h.update(&size.to_be_bytes());
        h.update(&hash);
        h.update(name.as_bytes());
        let descriptor = *h.finalize().as_bytes();
        Ok(Self {
            id,
            name,
            size,
            hash,
            descriptor,
        })
    }
}
#[cfg(windows)]
#[repr(C)]
struct FileInfo {
    attributes: u32,
    creation: [u32; 2],
    access: [u32; 2],
    write: [u32; 2],
    volume: u32,
    size_high: u32,
    size_low: u32,
    links: u32,
    index_high: u32,
    index_low: u32,
}
#[cfg(windows)]
fn identity(file: &File, exclusive: bool) -> Result<[u8; 12]> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandle(file: *mut std::ffi::c_void, info: *mut FileInfo) -> i32;
    }
    let meta = file.metadata()?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 {
        return Err("Unsafe checkpoint file".into());
    }
    let mut info = std::mem::MaybeUninit::<FileInfo>::uninit();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let info = unsafe { info.assume_init() };
    if info.attributes & 0x400 != 0 || (exclusive && info.links != 1) {
        return Err("Unsafe checkpoint file identity".into());
    }
    let mut out = [0; 12];
    out[..4].copy_from_slice(&info.volume.to_be_bytes());
    out[4..8].copy_from_slice(&info.index_high.to_be_bytes());
    out[8..].copy_from_slice(&info.index_low.to_be_bytes());
    Ok(out)
}
#[cfg(windows)]
fn locked(path: &Path, create: bool, stage: bool) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .access_mode(if stage { 0xc0010000 } else { 0xc0000000 })
        .share_mode(0)
        .custom_flags(0x00200000)
        .create_new(create)
        .open(path)?;
    identity(&file, true)?;
    Ok(file)
}
#[cfg(windows)]
fn present(path: &Path) -> Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Point {
    offset: u64,
    hash: Digest,
}
fn boundary(offset: u64, size: u64) -> bool {
    offset <= size && (offset == size || offset.is_multiple_of(CHUNK))
}
fn encode(binding: Digest, p: Point) -> [u8; RECORD] {
    let mut out = [0; RECORD];
    out[..8].copy_from_slice(MAGIC);
    out[8..40].copy_from_slice(&binding);
    out[40..48].copy_from_slice(&p.offset.to_be_bytes());
    out[48..80].copy_from_slice(&p.hash);
    let checksum = *blake3::hash(&out[..80]).as_bytes();
    out[80..].copy_from_slice(&checksum);
    out
}
fn decode(bytes: &[u8; RECORD], binding: Digest, size: u64) -> Option<Point> {
    if &bytes[..8] != MAGIC
        || bytes[8..40] != binding
        || bytes[80..] != *blake3::hash(&bytes[..80]).as_bytes()
    {
        return None;
    }
    let offset = u64::from_be_bytes(bytes[40..48].try_into().ok()?);
    if !boundary(offset, size) {
        return None;
    }
    Some(Point {
        offset,
        hash: bytes[48..80].try_into().ok()?,
    })
}
struct Ledger {
    file: File,
    binding: Digest,
    point: Point,
    slot: u64,
    size: u64,
}
impl Ledger {
    fn open(mut file: File, binding: Digest, size: u64, new: bool) -> Result<Self> {
        let empty = Point {
            offset: 0,
            hash: *blake3::hash(&[]).as_bytes(),
        };
        if new {
            file.set_len((2 * RECORD) as u64)?;
            file.seek(SeekFrom::Start(0))?;
            file.write_all(&encode(binding, empty))?;
            file.sync_all()?;
            return Ok(Self {
                file,
                binding,
                point: empty,
                slot: 0,
                size,
            });
        }
        if file.metadata()?.len() != (2 * RECORD) as u64 {
            return Err("Invalid checkpoint ledger length".into());
        }
        let mut best = None;
        for slot in 0..2 {
            let mut record = [0; RECORD];
            file.seek(SeekFrom::Start(slot * RECORD as u64))?;
            file.read_exact(&mut record)?;
            if let Some(point) = decode(&record, binding, size)
                && best.is_none_or(|(p, _): (Point, u64)| point.offset > p.offset)
            {
                best = Some((point, slot));
            }
        }
        let (point, slot) =
            best.ok_or("Checkpoint manifest, peer, file identity or ledger mismatch")?;
        Ok(Self {
            file,
            binding,
            point,
            slot,
            size,
        })
    }
    fn commit(&mut self, point: Point) -> Result<()> {
        if point.offset <= self.point.offset || !boundary(point.offset, self.size) {
            return Err("Invalid checkpoint transition".into());
        }
        let slot = 1 - self.slot;
        self.file.seek(SeekFrom::Start(slot * RECORD as u64))?;
        self.file.write_all(&encode(self.binding, point))?;
        self.file.sync_all()?;
        self.point = point;
        self.slot = slot;
        Ok(())
    }
}
#[cfg(windows)]
struct Recovery {
    stage: File,
    ledger: Ledger,
    dest: PathBuf,
    _pins: Vec<File>,
}
#[cfg(windows)]
impl Recovery {
    async fn open(
        root: &Path,
        spec: &Spec,
        peer: Digest,
        existing: bool,
        inspect: bool,
    ) -> Result<Self> {
        Self::open_in(root,spec,peer,existing,inspect,false).await
    }
    async fn open_in(root:&Path,spec:&Spec,peer:Digest,existing:bool,inspect:bool,granular:bool)->Result<Self>{
        let parent = root.join(if granular {"checkpoint-v2"} else {"checkpoint-v1"});
        let folder = parent.join(&spec.id);
        let mut pins = if existing {
            pin_existing(&folder)?
        } else {
            safe_inbox(&parent).await?
        };
        if !present(&folder)? {
            let mut count = 0;
            for entry in std::fs::read_dir(&parent)? {
                entry?;
                count += 1;
                if count >= if granular {GRANULAR_SLOTS*16} else {MAX_SLOTS} {
                    return Err(
                        "Checkpoint storage slots exhausted; review retained local recovery data"
                            .into(),
                    );
                }
            }
        }
        if !existing {
            pins.extend(safe_inbox(&folder).await?);
        }
        let inbox = root.join("received").join(&spec.id);
        if existing {
            pins.extend(pin_existing(&inbox)?);
        } else {
            pins.extend(safe_inbox(&inbox).await?);
        }
        let dest = inbox.join(&spec.name);
        if present(&dest)? {
            return Err("Checkpoint destination already exists; no replay".into());
        }
        let stage_path = folder.join("payload.partial");
        let ledger_path = folder.join("checkpoint.bin");
        let exists = present(&stage_path)?;
        let ledger_exists = present(&ledger_path)?;
        if granular && !existing && (exists || ledger_exists) {return Err("Granular recovery already allocated".into())}
        if existing && (!exists || !ledger_exists) {
            return Err("No retained checkpoint available".into());
        }
        if exists != ledger_exists {
            return Err("Incomplete checkpoint storage; inspect locally".into());
        }
        let stage = locked(&stage_path, !exists, true)?;
        let file_id = identity(&stage, true)?;
        let ledger_file = locked(&ledger_path, !exists, false)?;
        let mut h = blake3::Hasher::new();
        h.update(&spec.descriptor);
        h.update(&peer);
        h.update(&file_id);
        let ledger = Ledger::open(ledger_file, *h.finalize().as_bytes(), spec.size, !exists)?;
        let len = stage.metadata()?.len();
        if len < ledger.point.offset || len > spec.size {
            return Err("Checkpoint/staging length mismatch".into());
        }
        if !inspect {
            check_capacity(available_bytes(&folder)?, spec.size - ledger.point.offset)?;
        }
        Ok(Self {
            stage,
            ledger,
            dest,
            _pins: pins,
        })
    }
}
#[cfg(windows)]
impl Recovery {
    fn discard(self)->Result<()> {
        identity(&self.stage,true)?;
        crate::owned_stage::delete_handle(&self.stage)?;
        Ok(())
    }
}
#[cfg(any(windows,target_os="android"))]
#[path="checkpoint_granular.rs"]
pub mod granular_lane;
#[cfg(windows)]
fn pin_existing(path: &Path) -> Result<Vec<File>> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("Invalid checkpoint directory".into());
    }
    let mut ancestors: Vec<_> = path.ancestors().collect();
    ancestors.reverse();
    let mut pins = Vec::new();
    for dir in ancestors {
        if dir.as_os_str().is_empty()
            || (dir.components().count() == 1
                && matches!(
                    dir.components().next(),
                    Some(std::path::Component::Prefix(_))
                ))
        {
            continue;
        }
        pins.push(super::pin_directory(dir)?);
    }
    Ok(pins)
}
fn peer_binding(root: &Path) -> Result<Digest> {
    // Do not initialize identity in a read-only status request.
    let local = std::fs::read(root.join("identity").join("cert"))?;
    let remote = std::fs::read(root.join("peer.cert"))?;
    let mut h = blake3::Hasher::new();
    h.update(blake3::hash(&local).as_bytes());
    h.update(blake3::hash(&remote).as_bytes());
    Ok(*h.finalize().as_bytes())
}
pub(super) async fn status(root: &Path, v: &Value) -> Result<Value> {
    let spec = Spec::new(v)?;
    // Existing exclusive payload and ledger handles serialize inspection without creating a database.
    let recovery = Recovery::open(root, &spec, peer_binding(root)?, true, true).await?;
    let offset = recovery.ledger.point.offset;
    let mut file = tokio::fs::File::from_std(recovery.stage.try_clone()?);
    let mut buf = vec![0; CHUNK as usize];
    let actual = tokio::time::timeout(
        Duration::from_secs(3600),
        hash_prefix(&mut file, offset, &mut buf),
    )
    .await??;
    verify(recovery.ledger.point.hash, *actual.finalize().as_bytes())
        .map_err(|_| "Retained checkpoint prefix corrupted")?;
    Ok(
        json!({"recovery_id":spec.id,"state":"retained","verified_bytes":offset,"remaining_bytes":spec.size-offset,"total_bytes":spec.size,"verified":true}),
    )
}
async fn hash_prefix(
    file: &mut tokio::fs::File,
    offset: u64,
    buf: &mut [u8],
) -> Result<blake3::Hasher> {
    file.seek(SeekFrom::Start(0)).await?;
    let mut h = blake3::Hasher::new();
    let mut left = offset;
    while left > 0 {
        let n = left.min(buf.len() as u64) as usize;
        file.read_exact(&mut buf[..n]).await?;
        h.update(&buf[..n]);
        left -= n as u64;
    }
    Ok(h)
}
async fn digest<S: AsyncRead + Unpin>(s: &mut S) -> Result<Digest> {
    let mut h = [0; 32];
    network(s.read_exact(&mut h)).await?;
    Ok(h)
}
async fn send<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    spec: &Spec,
    file: &mut tokio::fs::File,
) -> Result<Value> {
    network(stream.write_all(MAGIC)).await?;
    network(stream.write_all(&spec.descriptor)).await?;
    network(stream.flush()).await?;
    let offset = network(stream.read_u64()).await?;
    let prefix = digest(stream).await?;
    if !boundary(offset, spec.size) {
        return Err("Invalid checkpoint offset".into());
    }
    let mut buf = vec![0; CHUNK as usize];
    let mut whole = hash_prefix(file, offset, &mut buf).await?;
    verify(prefix, *whole.finalize().as_bytes()).map_err(|_| "Sender prefix mismatch")?;
    if offset == spec.size {
        progress::seal()?;
    }
    network(stream.write_u8(1)).await?;
    network(stream.flush()).await?;
    progress::advance(offset);
    let mut left = spec.size - offset;

    while left > 0 {
        if left <= CHUNK {
            progress::seal()?;
        }
        let n = left.min(CHUNK) as usize;
        file.read_exact(&mut buf[..n]).await?;
        whole.update(&buf[..n]);
        network(stream.write_all(blake3::hash(&buf[..n]).as_bytes())).await?;
        network(stream.write_all(&buf[..n])).await?;
        left -= n as u64;
        progress::advance(n as u64);
    }
    verify(spec.hash, *whole.finalize().as_bytes())?;
    if file.read(&mut buf[..1]).await? != 0 {
        return Err("Source grew".into());
    }
    network(stream.flush()).await?;
    verify(spec.hash, digest(stream).await?)?;
    Ok(
        json!({"count":1,"bytes":spec.size,"recovery_id":spec.id,"name":spec.name,"resumed_bytes":offset,"transmitted_bytes":spec.size-offset,"message":"File sent and verified"}),
    )
}
async fn receive<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    root: &Path,
    spec: &Spec,
    peer: Digest,
    existing: bool,
) -> Result<Value> {
    let mut magic = [0; 8];
    network(stream.read_exact(&mut magic)).await?;
    if &magic != MAGIC || digest(stream).await? != spec.descriptor {
        return Err("Checkpoint descriptor mismatch".into());
    }
    let mut recovery = Recovery::open(root, spec, peer, existing, false).await?;
    let mut file = tokio::fs::File::from_std(recovery.stage.try_clone()?);
    let offset = recovery.ledger.point.offset;
    let mut buf = vec![0; CHUNK as usize];
    let mut whole = hash_prefix(&mut file, offset, &mut buf).await?;
    verify(recovery.ledger.point.hash, *whole.finalize().as_bytes())
        .map_err(|_| "Retained checkpoint prefix corrupted")?;
    network(stream.write_u64(offset)).await?;
    network(stream.write_all(whole.finalize().as_bytes())).await?;
    network(stream.flush()).await?;
    if network(stream.read_u8()).await? != 1 {
        return Err("Checkpoint not accepted".into());
    }
    file.set_len(offset).await?;
    file.seek(SeekFrom::Start(offset)).await?;
    progress::advance(offset);
    let mut left = spec.size - offset;
    while left > 0 {
        let n = left.min(CHUNK) as usize;
        let chunk = digest(stream).await?;
        network(stream.read_exact(&mut buf[..n])).await?;
        verify(chunk, *blake3::hash(&buf[..n]).as_bytes())?;
        file.write_all(&buf[..n]).await?;
        file.flush().await?;
        file.sync_all().await?;
        whole.update(&buf[..n]);
        left -= n as u64;
        recovery.ledger.commit(Point {
            offset: spec.size - left,
            hash: *whole.finalize().as_bytes(),
        })?;
        progress::advance(n as u64);
    }
    verify(spec.hash, *whole.finalize().as_bytes())?;
    file.sync_all().await?;
    progress::verify_start(spec.size);
    let mut actual = blake3::Hasher::new();
    file.seek(SeekFrom::Start(0)).await?;
    let mut left = spec.size;
    while left > 0 {
        let n = left.min(CHUNK) as usize;
        file.read_exact(&mut buf[..n]).await?;
        actual.update(&buf[..n]);
        left -= n as u64;
        progress::verify_advance(n as u64);
    }
    if file.read(&mut buf[..1]).await? != 0 {
        return Err("Checkpoint staging length changed".into());
    }
    verify(spec.hash, *actual.finalize().as_bytes())?;
    drop(file);
    progress::seal()?;
    progress::phase(Phase::Finalizing);
    #[cfg(windows)]
    {
        identity(&recovery.stage, true)?;
        crate::owned_stage::rename_handle(&recovery.stage, &recovery.dest)?;
    }
    #[cfg(target_os = "android")]
    recovery.publish()?;
    network(stream.write_all(&spec.hash)).await?;
    network(stream.flush()).await?;
    Ok(
        json!({"count":1,"bytes":spec.size,"resumed_bytes":offset,"transmitted_bytes":spec.size-offset,"directory":recovery.dest.parent(),"files":[spec.name],"message":"File received and verified"}),
    )
}
#[cfg(windows)]
pub(crate) fn source(_root: &Path, path: &Path) -> Result<File> {
    if !path.is_absolute() {
        return Err("Source must be absolute".into());
    }
    let file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x00200000)
        .open(path)?;
    identity(&file, false)?;
    Ok(file)
}
// Android only reads an explicitly staged, app-private regular file. Open
// relative to owned directory handles and reject symlinks and hard links.
// No arbitrary path or shared-storage write is enabled.
#[cfg(target_os = "android")]
pub(crate) fn source(root: &Path, path: &Path) -> Result<File> {
    use rustix::fs::{Mode, OFlags, open, openat};
    use std::os::unix::fs::MetadataExt;
    if path != root.join("checkpoint-source-v1").join("source.bin") {
        return Err("Checkpoint source must be the private staged selection".into());
    }
    let root = std::fs::canonicalize(root)?;
    let root_fd = open(
        &root,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let dir = openat(
        &root_fd,
        "checkpoint-source-v1",
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let root_file = File::from(root_fd);
    let folder = File::from(dir);
    let owner = root_file.metadata()?.uid();
    let folder_meta = folder.metadata()?;
    if folder_meta.uid() != owner || folder_meta.mode() & 0o077 != 0 {
        return Err("Unsafe private checkpoint directory".into());
    }
    let fd = openat(
        &folder,
        "source.bin",
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let file = File::from(fd);
    let meta = file.metadata()?;
    if !meta.is_file() || meta.nlink() != 1 || meta.uid() != owner || meta.mode() & 0o077 != 0 {
        return Err("Unsafe private checkpoint source".into());
    }
    Ok(file)
}
#[cfg(windows)]
pub(crate) fn granular_source(root:&Path,path:&Path)->Result<File>{source(root,path)}
#[cfg(target_os="android")]
pub(crate) fn granular_source(root:&Path,path:&Path)->Result<File>{
    use rustix::fs::{Mode,OFlags,open,openat};
    use std::os::unix::fs::MetadataExt;
    let root=std::fs::canonicalize(root)?;
    let dir=root.join("checkpoint-source-v2");
    let name=path.file_name().and_then(|s|s.to_str()).ok_or("Invalid granular snapshot name")?;
    let ordinal=name.strip_prefix("file-").and_then(|s|s.strip_suffix(".bin")).ok_or("Invalid granular snapshot name")?;
    if ordinal.len()!=3||!ordinal.bytes().all(|b|b.is_ascii_digit())||ordinal.parse::<usize>()?>=128||path!=dir.join(name){return Err("Granular source must be a private snapshot".into())}
    let root_fd=File::from(open(&root,OFlags::RDONLY|OFlags::DIRECTORY|OFlags::NOFOLLOW|OFlags::CLOEXEC,Mode::empty())?);
    let owner=root_fd.metadata()?.uid();
    let folder=File::from(openat(&root_fd,"checkpoint-source-v2",OFlags::RDONLY|OFlags::DIRECTORY|OFlags::NOFOLLOW|OFlags::CLOEXEC,Mode::empty())?);
    let meta=folder.metadata()?;
    if meta.uid()!=owner||meta.mode()&0o077!=0{return Err("Unsafe granular snapshot directory".into())}
    let file=File::from(openat(&folder,name,OFlags::RDONLY|OFlags::NOFOLLOW|OFlags::NONBLOCK|OFlags::CLOEXEC,Mode::empty())?);
    let meta=file.metadata()?;
    if !meta.is_file()||meta.uid()!=owner||meta.nlink()!=1||meta.mode()&0o077!=0{return Err("Unsafe granular snapshot".into())}
    Ok(file)
}
pub(super) async fn plan(root: &Path, v: &Value) -> Result<Value> {
    let name = v["name"].as_str().ok_or("Missing local file name")?;
    if !valid_relative_path(name) || name.contains('/') || name.starts_with('.') {
        return Err("Invalid file name".into());
    }
    let path = Path::new(v["path"].as_str().ok_or("Missing source")?);
    let file = source(root, path)?;
    let size = file.metadata()?.len();
    if size > crate::domain::manifest::MAX_FILE {
        return Err("File exceeds checkpoint limit".into());
    }
    let mut file = tokio::fs::File::from_std(file);
    let mut buf = vec![0; CHUNK as usize];
    let hash = tokio::time::timeout(
        Duration::from_secs(3600),
        hash_prefix(&mut file, size, &mut buf),
    )
    .await??;
    Ok(
        json!({"recovery_id":super::nonce()?,"name":name,"size":size,"hash":hash.finalize().to_hex().to_string()}),
    )
}

pub(super) async fn run(root: &Path, v: &Value) -> Result<Value> {
    tokio::time::timeout(TOTAL_DEADLINE, run_bounded(root, v)).await?
}
async fn run_bounded(root: &Path, v: &Value) -> Result<Value> {
    let spec = Spec::new(v)?;
    let address = addr(v)?;
    let max = v["reconnect_attempts"].as_u64().unwrap_or(0) as u8;
    let (mut client, server, expected) = tls(root)?;
    client.alpn_protocols = vec![ALPN.to_vec()];
    let _guard = progress::start(spec.size);

    let mut count = 0;
    if v["op"] == "checkpoint_send" {
        let mut routes = vec![address];
        if let Some(extra) = v["fallback_addresses"].as_array() {
            for a in extra {
                routes.push(addr(&json!({"address":a}))?);
            }
        }
        let path = Path::new(v["path"].as_str().ok_or("Missing source")?);
        let file = source(root, path)?;
        if file.metadata()?.len() != spec.size {
            return Err("Source length changed".into());
        }
        // Retain the non-writable source handle across all attempts.
        let mut file = tokio::fs::File::from_std(file);
        progress::phase(Phase::Preparing);
        let mut buf = vec![0; CHUNK as usize];
        verify(
            spec.hash,
            *hash_prefix(&mut file, spec.size, &mut buf)
                .await?
                .finalize()
                .as_bytes(),
        )?;
        drop(buf);
        let connector = tokio_rustls::TlsConnector::from(Arc::new(client));
        loop {
            let target = routes[count as usize % routes.len()];
            // Recheck local routing on each attempt; never use a peer-supplied address.
            addr(&json!({"address":target.to_string()}))?;
            let result: Result<Value> = async {
                let socket = network(TcpStream::connect(target)).await?;
                let mut stream =
                    network(connector.connect(ServerName::try_from("localhost")?, socket)).await?;
                if stream.get_ref().1.alpn_protocol() != Some(ALPN)
                    || stream
                        .get_ref()
                        .1
                        .peer_certificates()
                        .and_then(|c| c.first())
                        != Some(&expected)
                {
                    return Err("Checkpoint peer identity mismatch".into());
                }
                progress::phase(Phase::Transferring);
                let result = send(&mut stream, &spec, &mut file).await?;
                // Any error after the final chunk/verified ACK is not replayed.
                finish_stream(&mut stream).await?;
                Ok(result)
            }
            .await;
            match result {
                Ok(mut data) => {
                    data["reconnects"] = json!(count);
                    return Ok(data);
                }
                Err(error) => retry(&mut count, max, spec.size, error).await?,
            }
        }
    } else {
        {
            let mut server = server;
            server.alpn_protocols = vec![ALPN.to_vec()];
            let (local, _) = super::identity(root)?;
            let mut binding = blake3::Hasher::new();
            binding.update(blake3::hash(local.as_ref()).as_bytes());
            binding.update(blake3::hash(expected.as_ref()).as_bytes());
            let peer = *binding.finalize().as_bytes();
            let listener = TcpListener::bind(address).await?;
            let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(server));
            loop {
                let result:Result<Value>=async{
                // Initial authorization may wait within the overall deadline.
                // Reconnection after a failed session has a bounded idle window.
                let (socket,remote)=if count==0{listener.accept().await?}else{network(listener.accept()).await?};
                if !matches!(remote.ip(),std::net::IpAddr::V4(i) if i.is_loopback()||crate::discovery::on_local_subnet(i)){return Err("Connection outside local subnet rejected".into());}
                let mut stream=network(acceptor.accept(socket)).await?;
                if stream.get_ref().1.alpn_protocol()!=Some(ALPN)||stream.get_ref().1.peer_certificates().and_then(|c|c.first())!=Some(&expected){return Err("Checkpoint peer identity mismatch".into());}
                progress::phase(Phase::Transferring);
                let result=receive(&mut stream,root,&spec,peer,v["op"]=="checkpoint_resume_receive").await?;
                finish_stream(&mut stream).await?;Ok(result)
            }.await;
                match result {
                    Ok(mut data) => {
                        data["reconnects"] = json!(count);
                        return Ok(data);
                    }
                    Err(error) => retry(&mut count, max, spec.size, error).await?,
                }
            }
        }
    }
}
#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn only_transport_failures_retry() {
        for kind in [
            io::ErrorKind::ConnectionReset,
            io::ErrorKind::ConnectionRefused,
            io::ErrorKind::UnexpectedEof,
            io::ErrorKind::TimedOut,
        ] {
            assert!(transport_error(io::Error::from(kind)).is::<Transient>());
        }
        for kind in [
            io::ErrorKind::InvalidData,
            io::ErrorKind::PermissionDenied,
            io::ErrorKind::StorageFull,
            io::ErrorKind::Other,
        ] {
            assert!(!transport_error(io::Error::from(kind)).is::<Transient>());
        }
        assert!(
            !transport_error(io::Error::new(
                io::ErrorKind::InvalidData,
                rustls::Error::General("bad certificate".into())
            ))
            .is::<Transient>()
        );
    }
    #[test]
    fn ledger_reopens_previous_valid_slot() {
        let dir = std::env::temp_dir().join(format!(
            "sendnear-checkpoint-ledger-{}",
            super::super::nonce().unwrap()
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("checkpoint.bin");
        let binding = [4; 32];
        let p1 = Point {
            offset: CHUNK,
            hash: [1; 32],
        };
        let p2 = Point {
            offset: 2 * CHUNK,
            hash: [2; 32],
        };
        {
            let mut ledger = Ledger::open(
                locked(&path, true, false).unwrap(),
                binding,
                3 * CHUNK,
                true,
            )
            .unwrap();
            ledger.commit(p1).unwrap();
            ledger.commit(p2).unwrap();
            assert!(ledger.commit(p1).is_err());
            assert!(locked(&path, false, false).is_err());
        }
        {
            let mut file = locked(&path, false, false).unwrap();
            file.seek(SeekFrom::Start(80)).unwrap();
            file.write_all(&[0; 32]).unwrap();
            file.sync_all().unwrap();
        }
        {
            let mut ledger = Ledger::open(
                locked(&path, false, false).unwrap(),
                binding,
                3 * CHUNK,
                false,
            )
            .unwrap();
            assert_eq!(ledger.point, p1);
            ledger.commit(p2).unwrap();
        }
        assert!(
            Ledger::open(
                locked(&path, false, false).unwrap(),
                [8; 32],
                3 * CHUNK,
                false
            )
            .is_err()
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn records_validate_binding_boundaries_and_torn_writes() {
        let p = Point {
            offset: CHUNK,
            hash: [3; 32],
        };
        let mut record = encode([1; 32], p);
        assert_eq!(decode(&record, [1; 32], 2 * CHUNK), Some(p));
        assert!(decode(&record, [2; 32], 2 * CHUNK).is_none());
        record[48] ^= 1;
        assert!(decode(&record, [1; 32], 2 * CHUNK).is_none());
        assert!(
            decode(
                &encode(
                    [1; 32],
                    Point {
                        offset: CHUNK + 1,
                        hash: [3; 32]
                    }
                ),
                [1; 32],
                2 * CHUNK
            )
            .is_none()
        );
    }
}
