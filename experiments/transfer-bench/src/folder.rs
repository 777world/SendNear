//! Explicit paired Windows folder exchange. Bounded manifest pages, verified file-level continuation.
use super::{
    addr, available_bytes, check_capacity, finish_stream, pin_directory, receive_destination,
    safe_inbox, tls,
};
use crate::domain::{
    manifest::{add_size, valid_relative_path},
    progress::Phase,
};
use crate::{Result, disk, progress, verify};
use rustls::pki_types::ServerName;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

const MAX_ENTRIES: usize = 4096;
const PAGE: usize = 32;
const ALPN: &[u8] = b"sendnear-folder/1";
const MAGIC: &[u8; 8] = b"SNFD0001";
const DEADLINE: Duration = Duration::from_secs(3600);
type Digest = [u8; 32];

#[derive(Clone)]
struct Entry {
    path: String,
    dir: bool,
    size: u64,
    hash: Digest,
}
fn valid(path: &str) -> bool {
    // Restrict v1 to ASCII and exclude Windows short-name alias syntax.
    // Unicode names need native Windows collision equivalence validation.
    valid_relative_path(path) && path.is_ascii() && !path.contains('~')
}
fn encode(e: &Entry) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(43 + e.path.len());
    bytes.push(u8::from(e.dir));
    bytes.extend_from_slice(&(e.path.len() as u16).to_be_bytes());
    bytes.extend_from_slice(&e.size.to_be_bytes());
    bytes.extend_from_slice(&e.hash);
    bytes.extend_from_slice(e.path.as_bytes());
    bytes
}
struct Manifest {
    entries: Vec<Entry>,
    bytes: u64,
    files: usize,
    hash: Digest,
}
impl Manifest {
    fn new(entries: Vec<Entry>) -> Result<Self> {
        if entries.len() > MAX_ENTRIES {
            return Err("Folder manifest entry limit exceeded".into());
        }
        let mut paths = HashMap::<String, (&str, bool)>::new();
        let mut previous = None;
        let mut total = 0;
        let mut files = 0;
        let mut h = blake3::Hasher::new();
        h.update(MAGIC);
        h.update(&(entries.len() as u32).to_be_bytes());
        for e in &entries {
            if !valid(&e.path) || previous.is_some_and(|p: &str| p >= e.path.as_str()) {
                return Err("Invalid or unordered folder manifest path".into());
            }
            previous = Some(e.path.as_str());
            if e.dir {
                if e.size != 0 || e.hash != [0; 32] {
                    return Err("Invalid folder directory record".into());
                }
            } else {
                total = add_size(total, e.size)?;
                files += 1;
            }
            if let Some((parent, _)) = e.path.rsplit_once('/')
                && paths.get(&parent.to_ascii_lowercase()) != Some(&(parent, true))
            {
                return Err("Missing, conflicting or case-aliased parent directory".into());
            }
            if paths
                .insert(e.path.to_ascii_lowercase(), (&e.path, e.dir))
                .is_some()
            {
                return Err("Folder path collision".into());
            }
            h.update(&encode(e));
        }
        Ok(Self {
            entries,
            bytes: total,
            files,
            hash: *h.finalize().as_bytes(),
        })
    }
}
struct Spec {
    id: String,
    count: usize,
    bytes: u64,
    hash: Digest,
}
impl Spec {
    fn new(v: &Value) -> Result<Self> {
        let id = v["folder_id"]
            .as_str()
            .ok_or("Missing folder id")?
            .to_owned();
        let count = usize::try_from(v["entries"].as_u64().ok_or("Missing entry count")?)?;
        let bytes = v["bytes"].as_u64().ok_or("Missing folder bytes")?;
        let hash =
            *blake3::Hash::from_hex(v["hash"].as_str().ok_or("Missing manifest hash")?)?.as_bytes();
        if crate::domain::transfer::TransferId::parse(&id).is_none()
            || count > MAX_ENTRIES
            || bytes > crate::domain::manifest::MAX_TOTAL
        {
            return Err("Invalid folder descriptor".into());
        }
        Ok(Self {
            id,
            count,
            bytes,
            hash,
        })
    }
    fn check(&self, m: &Manifest) -> Result<()> {
        if self.count != m.entries.len() || self.bytes != m.bytes || self.hash != m.hash {
            return Err("Folder manifest differs from approved descriptor".into());
        }
        Ok(())
    }
}
fn pins(path: &Path) -> Result<Vec<File>> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("Invalid local folder path".into());
    }
    let mut dirs: Vec<_> = path.ancestors().collect();
    dirs.reverse();
    let mut result = Vec::new();
    for dir in dirs {
        if dir.as_os_str().is_empty()
            || (dir.components().count() == 1
                && matches!(
                    dir.components().next(),
                    Some(std::path::Component::Prefix(_))
                ))
        {
            continue;
        }
        result.push(pin_directory(dir)?);
    }
    Ok(result)
}
fn source(path: &Path) -> Result<File> {
    let f = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x00200000)
        .open(path)?;
    let m = f.metadata()?;
    if !m.is_file() || m.file_attributes() & 0x400 != 0 {
        return Err("Unsafe folder source file".into());
    }
    Ok(f)
}
fn collect(root: &Path, dir: &Path, prefix: &str, entries: &mut Vec<Entry>) -> Result<()> {
    let _pin = pin_directory(dir)?;
    for item in std::fs::read_dir(dir)? {
        let item = item?;
        if entries.len() >= MAX_ENTRIES {
            return Err("Folder manifest entry limit exceeded".into());
        }
        let name = item
            .file_name()
            .into_string()
            .map_err(|_| "Invalid file name encoding")?;
        let path = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        if !valid(&path) {
            return Err("Unsupported folder name or path depth".into());
        }
        let full = root.join(&path);
        let meta = std::fs::symlink_metadata(&full)?;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("Folder links and reparse points are not supported".into());
        }
        if meta.is_dir() {
            entries.push(Entry {
                path: path.clone(),
                dir: true,
                size: 0,
                hash: [0; 32],
            });
            collect(root, &full, &path, entries)?;
        } else if meta.is_file() {
            entries.push(Entry {
                path,
                dir: false,
                size: meta.len(),
                hash: [0; 32],
            });
        } else {
            return Err("Unsupported folder entry".into());
        }
    }
    Ok(())
}
async fn scan(root: &Path) -> Result<Manifest> {
    let _pins = pins(root)?;
    let mut entries = Vec::new();
    collect(root, root, "", &mut entries)?;
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    // Validate bounds and collisions before hashing potentially large sources.
    Manifest::new(entries.clone())?;
    for entry in &mut entries {
        if !entry.dir {
            let path = root.join(&entry.path);
            let _pins = pins(path.parent().ok_or("Missing source parent")?)?;
            entry.hash =
                disk::hash_open_file(tokio::fs::File::from_std(source(&path)?), entry.size).await?;
        }
    }
    Manifest::new(entries)
}
pub(super) async fn plan(v: &Value) -> Result<Value> {
    tokio::time::timeout(DEADLINE,async{
        let root=Path::new(v["path"].as_str().ok_or("Missing selected folder")?);
        let m=scan(root).await?;
        Ok(json!({"folder_id":super::nonce()?,"entries":m.entries.len(),"files":m.files,"directories":m.entries.len()-m.files,"bytes":m.bytes,"hash":blake3::Hash::from_bytes(m.hash).to_hex().to_string()}))
    }).await?
}
async fn write_manifest<S: AsyncWrite + Unpin>(s: &mut S, m: &Manifest, id: &str) -> Result<()> {
    s.write_all(MAGIC).await?;
    s.write_all(id.as_bytes()).await?;
    s.write_u32(m.entries.len() as u32).await?;
    for page in m.entries.chunks(PAGE) {
        s.write_u8(page.len() as u8).await?;
        for e in page {
            s.write_all(&encode(e)).await?;
        }
    }
    s.flush().await?;
    Ok(())
}
async fn read_manifest<S: AsyncRead + Unpin>(s: &mut S, spec: &Spec) -> Result<Manifest> {
    let mut magic = [0; 8];
    s.read_exact(&mut magic).await?;
    let mut id = [0; 32];
    s.read_exact(&mut id).await?;
    if &magic != MAGIC || id != spec.id.as_bytes() {
        return Err("Folder session mismatch".into());
    }
    let count = s.read_u32().await? as usize;
    if count != spec.count || count > MAX_ENTRIES {
        return Err("Folder entry count mismatch".into());
    }
    let mut entries = Vec::with_capacity(count);
    while entries.len() < count {
        let n = s.read_u8().await? as usize;
        if n != (count - entries.len()).min(PAGE) {
            return Err("Invalid folder manifest page".into());
        }
        for _ in 0..n {
            let kind = s.read_u8().await?;
            let len = s.read_u16().await? as usize;
            if kind > 1 || len == 0 || len > 512 {
                return Err("Invalid folder record".into());
            }
            let size = s.read_u64().await?;
            let mut hash = [0; 32];
            s.read_exact(&mut hash).await?;
            let mut path = vec![0; len];
            s.read_exact(&mut path).await?;
            entries.push(Entry {
                path: String::from_utf8(path)?,
                dir: kind == 1,
                size,
                hash,
            });
        }
    }
    let m = Manifest::new(entries)?;
    spec.check(&m)?;
    Ok(m)
}
fn exists(path: &Path) -> Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
struct Destination {
    tree: PathBuf,
    work: PathBuf,
    _pins: Vec<File>,
    _marker: File,
}
async fn destination(root: &Path, spec: &Spec, peer: Digest, resume: bool) -> Result<Destination> {
    let base = root.join("received-folders");
    let mut pinned = safe_inbox(&base).await?;
    let folder = base.join(&spec.id);
    if !resume {
        if std::fs::read_dir(&base)?.take(17).count() >= 16 {
            return Err("Folder storage slots exhausted".into());
        }
        std::fs::create_dir(&folder)?;
    }
    pinned.push(pin_directory(&folder)?);
    let tree = folder.join("tree");
    let work = folder.join("work");
    let mut binding = blake3::Hasher::new();
    binding.update(MAGIC);
    binding.update(spec.id.as_bytes());
    binding.update(&spec.hash);
    binding.update(&peer);
    let binding = *binding.finalize().as_bytes();
    let mut marker = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(!resume)
        .share_mode(0)
        .custom_flags(0x00200000)
        .open(folder.join("manifest.bin"))?;
    let meta = marker.metadata()?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 {
        return Err("Unsafe folder marker".into());
    }
    if resume {
        if meta.len() != 32 {
            return Err("Invalid folder recovery marker".into());
        }
        let mut stored = [0; 32];
        marker.read_exact(&mut stored)?;
        verify(binding, stored).map_err(|_| "Folder recovery binding mismatch")?;
    } else {
        std::fs::create_dir(&tree)?;
        std::fs::create_dir(&work)?;
        marker.write_all(&binding)?;
        marker.sync_all()?;
    }
    pinned.push(pin_directory(&tree)?);
    pinned.push(pin_directory(&work)?);
    Ok(Destination {
        tree,
        work,
        _pins: pinned,
        _marker: marker,
    })
}
async fn send<S: AsyncRead + AsyncWrite + Unpin>(
    s: &mut S,
    root: &Path,
    spec: &Spec,
    m: &Manifest,
) -> Result<Value> {
    write_manifest(s, m, &spec.id).await?;
    if s.read_u8().await? != 1 {
        return Err("Folder manifest not accepted".into());
    }
    progress::phase(Phase::Transferring);
    let mut skipped = 0;
    let mut sent = 0;
    for (i, e) in m.entries.iter().enumerate() {
        if !e.dir {
            let path = root.join(&e.path);
            let _pins = pins(path.parent().ok_or("Missing source parent")?)?;
            match s.read_u8().await? {
                1 => {
                    disk::send_open_file(
                        s,
                        tokio::fs::File::from_std(source(&path)?),
                        e.size,
                        e.hash,
                        progress::advance,
                    )
                    .await?;
                    sent += e.size;
                }
                2 => {
                    skipped += 1;
                    progress::advance(e.size);
                }
                _ => return Err("Invalid folder file disposition".into()),
            }
            let mut ack = [0; 32];
            s.read_exact(&mut ack).await?;
            verify(e.hash, ack)?;
        }
        progress::folder_entries(i + 1, m.entries.len());
    }
    progress::seal()?;
    let mut ack = [0; 32];
    s.read_exact(&mut ack).await?;
    verify(m.hash, ack)?;
    Ok(
        json!({"count":m.files,"entries":m.entries.len(),"bytes":m.bytes,"skipped_files":skipped,"transmitted_bytes":sent,"message":"Folder sent and verified"}),
    )
}
async fn receive<S: AsyncRead + AsyncWrite + Unpin>(
    s: &mut S,
    root: &Path,
    spec: &Spec,
    peer: Digest,
    resume: bool,
) -> Result<Value> {
    let m = read_manifest(s, spec).await?;
    let d = destination(root, spec, peer, resume).await?;
    check_capacity(available_bytes(&d.tree)?, m.bytes)?;
    s.write_u8(1).await?;
    s.flush().await?;
    progress::phase(Phase::Transferring);
    let mut skipped = 0;
    let mut sent = 0;
    for (i, e) in m.entries.iter().enumerate() {
        if e.dir {
            let (path, _parents) = receive_destination(&d.tree, &e.path).await?;
            if !exists(&path)? {
                std::fs::create_dir(&path)?;
            }
            let _pin = pin_directory(&path)?;
        } else {
            let (path, _parents) = receive_destination(&d.tree, &e.path).await?;
            if exists(&path)? {
                if !resume {
                    return Err("Unexpected existing folder file".into());
                }
                let existing =
                    disk::hash_open_file(tokio::fs::File::from_std(source(&path)?), e.size).await?;
                verify(e.hash, existing)
                    .map_err(|_| "Retained folder file differs; no overwrite")?;
                s.write_u8(2).await?;
                skipped += 1;
                progress::advance(e.size);
            } else {
                // Keep orphaned staging outside the user-visible tree after a crash.
                if std::fs::read_dir(&d.work)?.take(17).count() >= 16 {
                    return Err("Folder staging capacity reached; inspect retained files".into());
                }
                let owned = crate::owned_stage::OwnedStage::create(
                    &d.work.join(format!("{}.partial", super::nonce()?)),
                )?;
                s.write_u8(1).await?;
                s.flush().await?;
                disk::receive_open_verified(
                    s,
                    owned.stream()?,
                    e.size,
                    e.hash,
                    progress::advance,
                    |_| {},
                )
                .await?;
                owned.publish(&path)?;
                sent += e.size;
            }
            s.write_all(&e.hash).await?;
            s.flush().await?;
        }
        progress::folder_entries(i + 1, m.entries.len());
    }
    // Validate the entire resulting tree, including empty directories and
    // unexpected extra files, before claiming folder completion.
    progress::phase(Phase::Verifying);
    let actual = scan(&d.tree).await?;
    spec.check(&actual)?;
    progress::seal()?;
    progress::phase(Phase::Finalizing);
    s.write_all(&m.hash).await?;
    s.flush().await?;
    Ok(
        json!({"count":m.files,"entries":m.entries.len(),"bytes":m.bytes,"skipped_files":skipped,"transmitted_bytes":sent,"directory":d.tree,"message":"Folder received and verified"}),
    )
}
pub(super) async fn run(root: &Path, v: &Value) -> Result<Value> {
    tokio::time::timeout(DEADLINE,async{
        let spec=Spec::new(v)?;let address=addr(v)?;
        let (mut client,mut server,expected)=tls(root)?;
        client.alpn_protocols=vec![ALPN.to_vec()];server.alpn_protocols=vec![ALPN.to_vec()];
        let (local,_)=super::identity(root)?;
        let mut h=blake3::Hasher::new();h.update(blake3::hash(local.as_ref()).as_bytes());h.update(blake3::hash(expected.as_ref()).as_bytes());
        let peer=*h.finalize().as_bytes();
        let _guard=progress::start(spec.bytes);progress::folder_entries(0,spec.count);
        if v["op"]=="folder_send"{
            let path=Path::new(v["path"].as_str().ok_or("Missing selected folder")?);
            let _pins=pins(path)?;
            let m=scan(path).await?;spec.check(&m)?;
            let socket=TcpStream::connect(address).await?;
            let mut s=tokio_rustls::TlsConnector::from(Arc::new(client)).connect(ServerName::try_from("localhost")?,socket).await?;
            if s.get_ref().1.alpn_protocol()!=Some(ALPN)||s.get_ref().1.peer_certificates().and_then(|c|c.first())!=Some(&expected){return Err("Folder peer identity mismatch".into());}
            let result=send(&mut s,path,&spec,&m).await?;finish_stream(&mut s).await?;Ok(result)
        }else{
            let listener=TcpListener::bind(address).await?;
            let (socket,remote)=listener.accept().await?;
            if !matches!(remote.ip(),std::net::IpAddr::V4(i) if i.is_loopback()||crate::discovery::on_local_subnet(i)){return Err("Connection outside local subnet rejected".into());}
            let mut s=tokio_rustls::TlsAcceptor::from(Arc::new(server)).accept(socket).await?;
            if s.get_ref().1.alpn_protocol()!=Some(ALPN)||s.get_ref().1.peer_certificates().and_then(|c|c.first())!=Some(&expected){return Err("Folder peer identity mismatch".into());}
            let result=receive(&mut s,root,&spec,peer,v["resume"]==true).await?;finish_stream(&mut s).await?;Ok(result)
        }
    }).await?
}
#[cfg(test)]
mod tests {
    use super::*;
    fn entry(path: &str, dir: bool) -> Entry {
        Entry {
            path: path.into(),
            dir,
            size: 0,
            hash: [0; 32],
        }
    }
    #[test]
    fn rejects_cross_page_aliases_and_missing_parents() {
        let mut e = vec![entry("A", true)];
        for i in 0..64 {
            e.push(entry(&format!("A/{i:03}"), false));
        }
        e.push(entry("a", true));
        assert!(Manifest::new(e).is_err());
        assert!(Manifest::new(vec![entry("a/b", false)]).is_err());
        assert!(Manifest::new(vec![entry("a", false), entry("a/b", false)]).is_err());
        assert!(Manifest::new(vec![entry("a", true), entry("a/b", true)]).is_ok());
        assert!(Manifest::new(vec![entry("../escape", false)]).is_err());
        assert!(Manifest::new(vec![entry("LONG~1", false)]).is_err());
    }
}
