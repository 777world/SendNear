//! Manually paired, consent-gated beta file sessions. No discovery trust.
use super::{Result, disk, verify};
use crate::domain::manifest::{Manifest, ManifestEntry, add_size, valid_relative_path, validate_count, validate_relative_paths};
use sendnear_domain::batch::FileEvent;
use crate::domain::progress::Phase;
use crate::domain::durability::ReceiveDurability;
use crate::protocol::manifest::{read as frame_read, write as frame_write};
#[cfg(test)]
use crate::domain::manifest::valid_name;

use rustls::{
    ClientConfig, RootCertStore, ServerConfig,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName},
    server::WebPkiClientVerifier,
};
use serde_json::{Value, json};
use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
#[cfg(any(windows,target_os="android"))]
#[path="checkpoint.rs"]
pub(crate) mod checkpoint;
#[cfg(windows)]
#[path="folder.rs"]
mod folder;
pub(super) const ALPN: &[u8] = b"sendnear-app/1";
// Large-file policy shared by offers and manifests. Storage is checked separately.
pub(super) use crate::domain::manifest::{MAX_FILE, MAX_TOTAL};
fn default_alias(cert: &CertificateDer) -> String {
    const A: [&str; 32] = [
        "Quiet", "Silver", "Amber", "Velvet", "Blue", "Ivory", "Golden", "Slate", "Crimson",
        "Soft", "Lunar", "Solar", "Wild", "Still", "Gentle", "Clear", "Misty", "Bright", "Hidden",
        "Swift", "Deep", "Warm", "Cool", "Polar", "Urban", "Distant", "Open", "Rare", "Fresh",
        "Silent", "Coastal", "Cloudy",
    ];
    const B: [&str; 32] = [
        "Cedar", "Orbit", "Harbor", "Dune", "Reef", "Atlas", "Pine", "Nova", "Meadow", "Quartz",
        "Cove", "Comet", "Willow", "Ridge", "Vale", "Flint", "Birch", "Echo", "Peak", "Lumen",
        "Breeze", "Maple", "Fern", "Stone", "Wave", "Horizon", "Lotus", "Drift", "Grove", "Dawn",
        "Moss", "River",
    ];
    let hash = blake3::hash(cert.as_ref());
    let b = hash.as_bytes();
    format!("{} {}", A[(b[0] & 31) as usize], B[(b[1] & 31) as usize])
}
pub(super) fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
pub(super) fn unhex(s: &str) -> Result<Vec<u8>> {
    if s.len() > 8192 || !s.len().is_multiple_of(2) || !s.is_ascii() {
        return Err("invalid device card".into());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(Into::into))
        .collect()
}
pub(super) fn nonce() -> Result<String> {
    let mut b = [0; 16];
    getrandom::fill(&mut b).map_err(|_| "randomness unavailable")?;
    Ok(hex(&b))
}
fn write_new(p: &Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(p)?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(())
}
pub(super) fn identity(
    root: &Path,
) -> Result<(CertificateDer<'static>, PrivatePkcs8KeyDer<'static>)> {
    let p = root.join("identity");
    if !p.exists() {
        let staging = root.join(format!("identity-{}", nonce()?));
        std::fs::create_dir(&staging)?;
        let result = (|| -> Result<()> {
            let id = rcgen::generate_simple_self_signed(vec!["localhost".into()])?;
            write_new(&staging.join("cert"), id.cert.der().as_ref())?;
            write_new(&staging.join("key"), &id.key_pair.serialize_der())?;
            std::fs::rename(&staging, &p)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&staging);
        }
        result?;
    }
    Ok((
        CertificateDer::from(std::fs::read(p.join("cert"))?),
        PrivatePkcs8KeyDer::from(std::fs::read(p.join("key"))?),
    ))
}
fn peer(root: &Path) -> Result<CertificateDer<'static>> {
    Ok(CertificateDer::from(std::fs::read(root.join("peer.cert"))?))
}
pub(super) fn card(cert: &CertificateDer) -> String {
    format!("SN1:{}", hex(cert.as_ref()))
}
pub(super) fn fingerprint(cert: &CertificateDer) -> String {
    blake3::hash(cert.as_ref()).to_hex().to_string()
}
fn pair(root: &Path, s: &str) -> Result<Value> {
    let der = CertificateDer::from(unhex(
        s.trim().strip_prefix("SN1:").ok_or("invalid device card")?,
    )?);
    let (local, _) = identity(root)?;
    if der == local {
        return Err("cannot pair this device with itself".into());
    }
    let mut roots = RootCertStore::empty();
    roots.add(der.clone())?;
    let path = root.join("peer.cert");
    if path.exists() {
        if peer(root)? != der {
            return Err("forget the existing device before pairing another".into());
        }
    } else {
        write_new(&path, der.as_ref())?;
    }
    Ok(json!({"peer":fingerprint(&der)}))
}
fn tls(root: &Path) -> Result<(ClientConfig, ServerConfig, CertificateDer<'static>)> {
    tls_for(root, peer(root)?)
}
pub(super) fn tls_for(
    root: &Path,
    remote: CertificateDer<'static>,
) -> Result<(ClientConfig, ServerConfig, CertificateDer<'static>)> {
    let (cert, key) = identity(root)?;
    let mut roots = RootCertStore::empty();
    roots.add(remote.clone())?;
    let p = Arc::new(rustls::crypto::ring::default_provider());
    let mut c = ClientConfig::builder_with_provider(p.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_root_certificates(roots.clone())
        .with_client_auth_cert(vec![cert.clone()], key.clone_key().into())?;
    let verifier =
        WebPkiClientVerifier::builder_with_provider(Arc::new(roots), p.clone()).build()?;
    let mut s = ServerConfig::builder_with_provider(p)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_client_cert_verifier(verifier)
        .with_single_cert(vec![cert], key.into())?;
    c.alpn_protocols = vec![ALPN.to_vec()];
    s.alpn_protocols = vec![ALPN.to_vec()];
    c.enable_early_data = false;
    c.resumption = rustls::client::Resumption::disabled();
    s.max_early_data_size = 0;
    s.send_tls13_tickets = 0;
    Ok((c, s, remote))
}
// Reject links and all Windows reparse-point directories, not just symbolic links.
// This is a path check, not an OS-level race-free directory handle guarantee.
fn regular_directory(metadata: &std::fs::Metadata) -> bool {
    if !metadata.is_dir() || metadata.file_type().is_symlink() { return false; }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 { return false; }
    }
    true
}

// Pin Windows directories against rename/delete for the lifetime of the
// native write. OPEN_REPARSE_POINT checks the actual opened object.
// This does not secure the later independent UI publication transaction.
#[cfg(windows)]
fn pin_directory(path: &Path) -> Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    let handle=std::fs::OpenOptions::new()
        .access_mode(0x81) // FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES
        .share_mode(0x1 | 0x2) // READ | WRITE, intentionally not DELETE
        .custom_flags(0x02000000 | 0x00200000) // BACKUP_SEMANTICS | OPEN_REPARSE_POINT
        .open(path)?;
    if !regular_directory(&handle.metadata()?) { return Err("Unsafe receive directory".into()); }
    Ok(handle)
}
#[cfg(not(target_os = "android"))]
async fn safe_inbox(path: &Path) -> Result<Vec<std::fs::File>> {
    if !path.is_absolute() || path.components().any(|c| matches!(c,std::path::Component::ParentDir)) {
        return Err("Invalid receive directory".into());
    }
    #[allow(unused_mut)]
    let mut pins=Vec::new();
    let mut ancestors: Vec<_> = path.ancestors().collect();
    ancestors.reverse();
    for dir in ancestors {
        if dir.as_os_str().is_empty() { continue; }
        // A Windows drive prefix (C:) is not itself a directory; C:\ is.
        #[cfg(windows)]
        if dir.components().count() == 1 && matches!(dir.components().next(), Some(std::path::Component::Prefix(_))) { continue; }
        match tokio::fs::symlink_metadata(dir).await {
            Ok(m) if regular_directory(&m) => {},
            Ok(_) => return Err("Unsafe receive directory".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                match tokio::fs::create_dir(dir).await { Ok(()) => {}, Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}, Err(e) => return Err(e.into()), }
                if !regular_directory(&tokio::fs::symlink_metadata(dir).await?) { return Err("Unsafe receive directory".into()); }
            },
            Err(e) => return Err(e.into()),
        }
        #[cfg(windows)]
        pins.push(pin_directory(dir)?);
    }
    Ok(pins)
}

#[cfg(windows)]
fn available_bytes(path: &Path) -> Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name="kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(directory:*const u16, available:*mut u64, total:*mut u64, free:*mut u64)->i32;
    }
    let mut name:Vec<u16>=path.as_os_str().encode_wide().collect();
    if name.contains(&0) { return Err("Invalid receive directory".into()); }
    name.push(0);
    let mut available=0;
    // Caller supplied a checked local directory. The buffer is NUL-terminated
    // and valid for the duration of this call; optional result pointers are null.
    if unsafe { GetDiskFreeSpaceExW(name.as_ptr(),&mut available,std::ptr::null_mut(),std::ptr::null_mut()) }==0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(available)
}
#[cfg(any(windows,test))]
fn check_capacity(available:u64, bytes:u64) -> Result<()> {
    // Keep room for filesystem metadata and unrelated local writes.
    const RESERVE:u64=16*1024*1024;
    if available < bytes.checked_add(RESERVE).ok_or("Receive size overflow")? {
        return Err("Not enough free storage for this transfer".into());
    }
    Ok(())
}

async fn receive_destination(batch: &Path, relative: &str) -> Result<(PathBuf,Vec<std::fs::File>)> {
    if !valid_relative_path(relative) {
        return Err("invalid received path".into());
    }
    if !regular_directory(&tokio::fs::symlink_metadata(batch).await?) { return Err("Unsafe batch directory".into()); }
    let path = Path::new(relative);
    let components: Vec<_> = path.components().collect();
    if components.is_empty() {
        return Err("invalid received path".into());
    }
    #[allow(unused_mut)]
    let mut pins=Vec::new();
    let mut parent = batch.to_path_buf();
    for component in components.iter().take(components.len() - 1) {
        let std::path::Component::Normal(name) = component else {
            return Err("invalid received path component".into());
        };
        parent.push(name);
        match tokio::fs::create_dir(&parent).await {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let metadata = tokio::fs::symlink_metadata(&parent).await?;
                if !regular_directory(&metadata) {
                    return Err("received folder path is not a safe directory".into());
                }
            }
            Err(error) => return Err(error.into()),
        }
        let metadata = tokio::fs::symlink_metadata(&parent).await?;
        if !regular_directory(&metadata) {
            return Err("received folder path is not a safe directory".into());
        }
        #[cfg(windows)]
        pins.push(pin_directory(&parent)?);
    }
    let std::path::Component::Normal(name) = components.last().unwrap() else {
        return Err("invalid received filename".into());
    };
    parent.push(name);
    Ok((parent,pins))
}
// Only the local application can supply a source descriptor. Network manifests
// never supply source paths or descriptors. All ordinary paths still reject links.
#[cfg(target_os = "android")]
fn document_source(file: &Value) -> Result<std::fs::File> {
    use std::os::fd::BorrowedFd;
    let path = file["path"].as_str().ok_or("missing source path")?;
    let fd = file["document_fd"].as_u64()
        .filter(|n| *n >= 3 && *n <= i32::MAX as u64)
        .ok_or("Invalid document descriptor")? as i32;
    if path != format!("/proc/self/fd/{fd}") {
        return Err("Invalid document descriptor path".into());
    }
    // Local JNI input only: SelectionImport retains the original PFD for the
    // entire request. Duplicating preserves its provider-granted access and
    // never reopens its underlying pathname. No network field reaches this API.
    let borrowed = unsafe { BorrowedFd::borrow_raw(fd) };
    let owned = borrowed.try_clone_to_owned()?;
    let mut source = std::fs::File::from(owned);
    if !source.metadata()?.is_file() {
        return Err("Document is not a regular file".into());
    }
    use std::io::{Seek, SeekFrom};
    source.seek(SeekFrom::Start(0))?;
    Ok(source)
}
pub(super) fn source_metadata(_root: &Path, file: &Value) -> Result<std::fs::Metadata> {
    let path = file["path"].as_str().ok_or("missing source path")?;
    if file.get("document_fd").is_some() {
        #[cfg(target_os = "android")]
        return Ok(document_source(file)?.metadata()?);
        #[cfg(not(target_os = "android"))]
        return Err("Document descriptors are Android-only".into());
    }
    #[cfg(target_os="android")]
    if Path::new(path)==_root.join("checkpoint-source-v1").join("source.bin"){
        return Ok(checkpoint::source(_root,Path::new(path))?.metadata()?);
    }
    Ok(std::fs::symlink_metadata(path)?)
}
async fn open_transfer_source(_root: &Path, file: &Value) -> Result<tokio::fs::File> {
    if file.get("document_fd").is_some() {
        #[cfg(target_os = "android")]
        return Ok(tokio::fs::File::from_std(document_source(file)?));
        #[cfg(not(target_os = "android"))]
        return Err("Document descriptors are Android-only".into());
    }
    let path = file["path"].as_str().ok_or("missing source path")?;
    #[cfg(target_os="android")]
    if Path::new(path)==_root.join("checkpoint-source-v1").join("source.bin"){
        // Each recipient has an independent open file description and offset.
        return Ok(tokio::fs::File::from_std(checkpoint::source(_root,Path::new(path))?));
    }
    Ok(tokio::fs::File::open(path).await?)
}
pub(super) async fn exchange<S: AsyncRead + AsyncWrite + Unpin>(
    s: &mut S,
    root: &Path,
    req: &Value,
) -> Result<Value> {
    super::progress::phase(Phase::Preparing);
    let send = req["op"] == "send";
    s.write_all(if send { b"SNS1" } else { b"SNR1" }).await?;
    s.flush().await?;
    let mut role = [0; 4];
    s.read_exact(&mut role).await?;
    if role != *if send { b"SNR1" } else { b"SNS1" } {
        return Err("choose Send on one device and Receive on the other".into());
    }
    if send {
        let files = req["files"].as_array().ok_or("select files first")?;
        validate_count(files.len())?;
        let names = files.iter().map(|file| file["name"].as_str().ok_or("missing name"))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        validate_relative_paths(names.iter().copied())?;
        let mut paths = Vec::new();
        let mut manifest = Vec::new();
        let mut total = 0u64;
        for f in files {
            let n = f["name"].as_str().ok_or("missing name")?;
            let m = source_metadata(root,f)?;
            if !m.is_file() || !valid_relative_path(n) || m.len() > MAX_FILE {
                return Err("invalid source file or transfer safety ceiling".into());
            }
            total = add_size(total, m.len())?;
            let h = disk::hash_open_file(open_transfer_source(root,f).await?, m.len()).await?;
            manifest.push(ManifestEntry { name: n.to_owned(), size: m.len(), hash: h });
            paths.push(f);
        }
        let manifest = Manifest::new(manifest)?;
        super::progress::track_manifest(&manifest);
        let e = manifest.files();
        frame_write(s, &manifest).await?;
        if s.read_u8().await.map_err(|e| format!("Receiver manifest acceptance missing: {e}"))? != 1 {
            return Err("receiver did not accept".into());
        }
        // Bounded small-file windows preserve the ordered wire format.
        use sendnear_domain::resources::{MAX_BLOCK, SMALL_FILE_WINDOW};
        let mut index = 0;
        while index < e.len() {
            let window = e[index..].iter().take(SMALL_FILE_WINDOW)
                .take_while(|entry| entry.size <= MAX_BLOCK as u64).count().max(1);
            let end = index + window;
            if window == 1 {
                let entry = &e[index];
                super::progress::file_event(index, FileEvent::Start);
                disk::send_open_file(s, open_transfer_source(root, paths[index]).await?,
                    entry.size, entry.hash, |n|super::progress::file_advance(index,n)).await?;
                super::progress::file_event(index, FileEvent::PayloadSent);
                super::progress::phase(Phase::Finalizing);
                let mut ack = [0; 32];
                s.read_exact(&mut ack).await.map_err(|e| format!("File {} verification acknowledgement missing: {e}", index + 1))?;
                verify(entry.hash, ack).map_err(|e| format!("File {} verification acknowledgement invalid: {e}", index + 1))?;
                super::progress::file_event(index, FileEvent::Verified);
            } else {
                let (mut reader, mut writer) = tokio::io::split(&mut *s);
                let send_window = async {
                    for i in index..end {
                        let entry = &e[i];
                        super::progress::file_event(i, FileEvent::Start);
                        disk::send_open_file(&mut writer, open_transfer_source(root, paths[i]).await?,
                            entry.size, entry.hash, |n|super::progress::file_advance(i,n)).await?;
                        super::progress::file_event(i, FileEvent::PayloadSent);
                    }
                    super::progress::phase(Phase::Finalizing);
                    Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
                };
                let verify_window = async {
                    for (i, entry) in e.iter().enumerate().take(end).skip(index) {
                        let mut ack = [0; 32];
                        reader.read_exact(&mut ack).await.map_err(|e| format!("File {} verification acknowledgement missing: {e}", i + 1))?;
                        verify(entry.hash, ack).map_err(|e| format!("File {} verification acknowledgement invalid: {e}", i + 1))?;
                        super::progress::file_event(i, FileEvent::Verified);
                    }
                    Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
                };
                tokio::try_join!(send_window, verify_window)?;
            }
            index = end;
        }
        Ok(json!({"count":e.len(),"bytes":total,"message":"Files sent and verified"}))
    } else {
        let manifest = frame_read(s).await?;
        let e = manifest.files();
        if let Some(count) = req["approved_count"].as_u64()
            && count != e.len() as u64
        {
            return Err("Approved file count changed".into());
        }
        if let Some(bytes) = req["approved_bytes"].as_u64()
            && bytes != manifest.total()
        {
            return Err("Approved file size changed".into());
        }
        super::progress::track_manifest(&manifest);
        // Only a single approved flat file can use stream-verified completion.
        // Provider fallback, grouped batches, folder/recovery and old callers stay strict.
        let durability = if e.len()==1 && req["approved_count"]==1
            && req["approved_bytes"].as_u64()==Some(e[0].size)
            && !e[0].name.contains('/') && !e[0].name.starts_with('.') {
            ReceiveDurability::from_local_choice(req["receive_durability"].as_str())
        } else { ReceiveDurability::SecureStorage };
        // A local Android callback is installed only for the approved receive.
        // Single flat files can bypass private staging. The receiver-local mode determines readback.
        #[cfg(target_os="android")]
        if e.len()==1 && req["approved_count"]==1 && req["approved_bytes"].as_u64()==Some(e[0].size) {
            let (name,size,hash)=(&e[0].name,&e[0].size,&e[0].hash);
            if !name.contains('/') && !name.starts_with('.')
                && let Some(file)=super::android_destination::prepare(name,*size,*hash)?{
                s.write_u8(1).await?;
                s.flush().await?;
                super::progress::file_event(0, FileEvent::Start);
                disk::receive_open_with_durability(s,file,*size,*hash,|n|super::progress::file_advance(0,n),|event|{
                    match event{
                        disk::ReceivePhase::Syncing=>super::progress::phase(Phase::Finalizing),
                        disk::ReceivePhase::Verifying(total)=>{super::progress::verify_start(total);super::progress::file_event(0,FileEvent::VerifyStart);},
                        disk::ReceivePhase::VerifiedBytes(bytes)=>{super::progress::verify_advance(bytes);super::progress::file_event(0,FileEvent::VerifyBytes(bytes));},
                    }
                },durability).await?;
                super::progress::file_event(0,FileEvent::Verified);
                // Seal the cancellation boundary before publishing. Never report
                // a cancellation after the verified destination became visible.
                super::progress::seal()?;
                super::progress::phase(Phase::Finalizing);
                let row=super::android_destination::complete_with_mode(durability.as_str())?;
                super::progress::file_event(0,FileEvent::Published);
                s.write_all(hash).await.map_err(|e|format!("Verified file acknowledgement write failed: {e}"))?;
                s.flush().await?;
                return Ok(json!({"count":1,"bytes":size,"message":"File received and published","storage_verification":durability.as_str(),"direct_publication":row}));
            }
        }
        // Only a locally supplied request can choose the Windows receive directory.
        // A network manifest never supplies paths. Keep test/default inbox isolated.
        let inbox = if cfg!(target_os = "windows") {
            if let Some(path) = req["receive_dir"].as_str() {
                let p = PathBuf::from(path);
                if !p.is_absolute() {
                    return Err("Invalid local receive directory".into());
                }
                p
            } else {
                root.join("received")
            }
        } else {
            root.join("received")
        };
        #[cfg(not(target_os = "android"))]
        let _inbox_pins=safe_inbox(&inbox).await?;
        #[cfg(windows)]
        check_capacity(available_bytes(&inbox)?,manifest.total())?;
        #[cfg(target_os = "android")]
        {
            // Android supplies an app-private root. System-managed ancestors
            // may be aliases in the application mount namespace. Check the
            // trusted root itself and the only permitted child, not OS aliases.
            if !root.is_absolute() || inbox != root.join("received")
                || !regular_directory(&tokio::fs::symlink_metadata(root).await?) {
                return Err("Unsafe private application root".into());
            }
            match tokio::fs::create_dir(&inbox).await {
                Ok(()) => {},
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {},
                Err(e) => return Err(e.into()),
            }
            if !regular_directory(&tokio::fs::symlink_metadata(&inbox).await?) {
                return Err("Unsafe receive directory".into());
            }
        }
        let batch = inbox.join(nonce()?);
        tokio::fs::create_dir(&batch).await?;
        #[cfg(windows)]
        let _batch_pin=pin_directory(&batch)?;
        s.write_u8(1).await?;
        s.flush().await?;
        #[cfg(target_os = "android")]
        let direct_batch = req["approved_count"].as_u64()==Some(e.len() as u64)
            && req["approved_bytes"].as_u64()==Some(manifest.total()) && e.len()>1;
        #[cfg(not(target_os = "android"))]
        let direct_batch = false;
        let (mut reader,mut writer)=tokio::io::split(s);
        #[cfg(target_os = "android")]
        if direct_batch && e.iter().all(|entry|entry.size<=1024*1024) {
            // Read ahead into a fixed-size pipe while the storage path awaits
            // durable writes/readback. Never consume beyond the approved bytes.
            // A sequential legacy sender still receives each ACK independently.
            let (mut feed,mut buffered)=tokio::io::duplex(2*1024*1024);
            let bytes=manifest.total();
            let entries=manifest.into_files();
            let (_,result)=tokio::try_join!(
                read_ahead_exact(&mut reader,&mut feed,bytes),
                receive_batch_entries(&mut buffered,&mut writer,&batch,entries,direct_batch,ReceiveDurability::SecureStorage)
            )?;
            return Ok(result);
        }
        let durability = if cfg!(windows) { durability } else { ReceiveDurability::SecureStorage };
        receive_batch_entries(&mut reader,&mut writer,&batch,manifest.into_files(),direct_batch,durability).await
    }
}

#[cfg(any(test,target_os="android"))]
async fn read_ahead_exact<R:AsyncRead+Unpin,W:AsyncWrite+Unpin>(reader:&mut R,writer:&mut W,mut remaining:u64)->Result<()>{
    let mut buffer=vec![0u8;256*1024];
    while remaining>0 {
        let limit=remaining.min(buffer.len() as u64) as usize;
        // Do not wait for a full chunk: an older sender may be waiting for
        // the ACK of a smaller file before sending the next one.
        let n=reader.read(&mut buffer[..limit]).await?;
        if n==0{return Err("Truncated batch payload".into());}
        writer.write_all(&buffer[..n]).await?;
        remaining-=n as u64;
    }
    writer.shutdown().await?;
    Ok(())
}
async fn receive_batch_entries<R:AsyncRead+Unpin,W:AsyncWrite+Unpin>(
    reader:&mut R,writer:&mut W,batch:&Path,entries:Vec<ManifestEntry>,_direct_batch:bool,durability:ReceiveDurability
)->Result<Value>{
        let mut names = Vec::new();
        #[cfg(target_os = "android")]
        let mut direct_rows = Vec::new();
        #[cfg(target_os = "android")]
        let file_count = entries.len();
        let mut total = 0;
        for (index, entry) in entries.iter().cloned().enumerate() {
            #[cfg(target_os = "android")]
            if _direct_batch && index%sendnear_domain::resources::ANDROID_ALLOCATION_GROUP==0 {
                let group=&entries[index..(index+sendnear_domain::resources::ANDROID_ALLOCATION_GROUP).min(file_count)];
                if group.iter().all(|entry|!entry.name.contains('/')&&!entry.name.starts_with('.')) {
                    super::android_destination::preallocate_group(group)?;
                }
            }
            let ManifestEntry { name: n, size, hash: h } = entry;
            super::progress::file_event(index,FileEvent::Start);
            #[cfg(target_os = "android")]
            if _direct_batch && !n.contains('/') && !n.starts_with('.')
                && let Some(file)=super::android_destination::prepare(&n,size,h)? {
                disk::receive_direct_batch_file(reader,file,size,h,|n|super::progress::file_advance(index,n),|event|{
                    match event {
                        disk::ReceivePhase::Syncing=>super::progress::phase(Phase::Finalizing),
                        disk::ReceivePhase::Verifying(total)=>{super::progress::verify_start(total);super::progress::file_event(index,FileEvent::VerifyStart);},
                        disk::ReceivePhase::VerifiedBytes(bytes)=>{super::progress::verify_advance(bytes);super::progress::file_event(index,FileEvent::VerifyBytes(bytes));},
                    }
                }).await?;
                super::progress::before_publication()?;
                super::progress::phase(Phase::Finalizing);
                direct_rows.push(super::android_destination::complete()?);
                super::progress::file_event(index,FileEvent::Verified);
                if index+1==file_count {
                    let rows=super::android_destination::finish_batch()?;
                    if rows.len()!=direct_rows.len(){return Err("Incomplete direct batch publication".into());}
                    direct_rows=rows;
                }
                writer.write_all(&h).await.map_err(|e| format!("File {} verification acknowledgement write failed: {e}",index+1))?;
                writer.flush().await?;
                total += size;
                continue;
            }
            let (dest,_parent_pins) = receive_destination(batch, &n).await?;
            let parent = dest.parent().ok_or("invalid receive destination")?;
            let stage = parent.join(format!(".{}.partial", nonce()?));
            let owned=super::owned_stage::OwnedStage::create(&stage)?;
            disk::receive_open_with_durability(reader, owned.stream()?, size, h, |n|super::progress::file_advance(index,n), |event| {
                match event {
                    disk::ReceivePhase::Syncing => super::progress::phase(Phase::Finalizing),
                    disk::ReceivePhase::Verifying(total) => {super::progress::verify_start(total);super::progress::file_event(index,FileEvent::VerifyStart);},
                    disk::ReceivePhase::VerifiedBytes(bytes) => {super::progress::verify_advance(bytes);super::progress::file_event(index,FileEvent::VerifyBytes(bytes));},
                }
            },durability).await?;
            super::progress::phase(Phase::Finalizing);
            super::progress::before_publication()?;
            owned.publish(&dest)?;
            super::progress::file_event(index,FileEvent::Verified);
            #[cfg(target_os = "android")]
            if index+1==file_count && !direct_rows.is_empty() {
                let rows=super::android_destination::finish_batch()?;
                if rows.len()!=direct_rows.len(){return Err("Incomplete direct batch publication".into());}
                direct_rows=rows;
            }
            writer.write_all(&h).await.map_err(|e| format!("File {} verification acknowledgement write failed: {e}",index+1))?;
            writer.flush().await.map_err(|e| format!("File {} verification acknowledgement flush failed: {e}",index+1))?;
            total += size;
            names.push(n);
        }
        #[cfg(target_os = "android")]
        if !direct_rows.is_empty() {
            if names.is_empty() { let _ = tokio::fs::remove_dir(batch).await; }
            return Ok(json!({"count":names.len()+direct_rows.len(),"bytes":total,"message":"Files received and verified","directory":batch,"files":names,"storage_verification":ReceiveDurability::SecureStorage.as_str(),"direct_publications":direct_rows}));
        }
        Ok(
            json!({"count":names.len(),"bytes":total,"message":"Files received and verified","storage_verification":durability.as_str(),"directory":batch,"files":names}),
        )
}
// Both endpoints send TLS close_notify and then drain the peer's close.
// Never substitute transport closure for the authenticated per-file ACK.
// A shutdown failure after exchange is still reported as a distinct error.
pub(super) async fn finish_stream<S: AsyncRead + AsyncWrite + Unpin>(s: &mut S) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(3), async {
        s.shutdown().await.map_err(|e| format!("Transfer verified; TLS close write failed: {e}"))?;
        let mut extra = [0u8; 1];
        let n = s.read(&mut extra).await.map_err(|e| format!("Transfer verified; TLS close read failed: {e}"))?;
        if n != 0 { return Err("Unexpected data after verified transfer".into()); }
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    }).await.map_err(|_| "Transfer verified; TLS close timed out")?
}

fn addr(req: &Value) -> Result<SocketAddr> {
    let a: SocketAddr = req["address"]
        .as_str()
        .ok_or("enter IP address and port")?
        .parse()?;
    if !matches!(a.ip(),std::net::IpAddr::V4(i) if i.is_loopback()||super::discovery::on_local_subnet(i))
        || a.port() < 1024
    {
        return Err("local IPv4 address and port required".into());
    }
    Ok(a)
}
pub(crate) async fn execute(root: &Path, req: &Value) -> Result<Value> {
    if !root.is_absolute() || !root.is_dir() {
        return Err("invalid application directory".into());
    }
    match req["op"].as_str().unwrap_or("") {
        "offer_prepare" | "offer_send" | "offer_list" | "offer_inbox" | "offer_accept" | "offer_decline" => {
            super::offer::execute(root, req).await
        }
        "identity" => {
            let (c, _) = identity(root)?;
            Ok(
                json!({"card":card(&c),"fingerprint":fingerprint(&c),"alias":default_alias(&c),"peer":peer(root).ok().map(|p|fingerprint(&p))}),
            )
        }
        "qr_open" => {
            let (c,_) = identity(root)?;let own=fingerprint(&c);
            let (port,ips)=super::presence::qr_routes(&own)?;
            let name=req["name"].as_str().ok_or("Missing device name")?;
            let token=super::control::qr_open(&own,name,req["receive_next"]==true)?;
            let encoded=format!("SN2:{}:{}:{}:{}",token,port,ips.join(","),base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD,c.as_ref()));
            let q=qrcode::QrCode::with_error_correction_level(encoded.as_bytes(),qrcode::EcLevel::M)?;
            let width=q.width();let rows:Vec<String>=q.to_colors().chunks(width).map(|r|r.iter().map(|p|if *p==qrcode::Color::Dark{'1'}else{'0'}).collect()).collect();
            Ok(json!({"rows":rows,"token":token,"code":encoded}))
        }
        "qr_status"|"qr_close" => {
            let (c,_)=identity(root)?;let own=fingerprint(&c);let token=req["token"].as_str().ok_or("Missing QR token")?;
            if req["op"]=="qr_close"{super::control::qr_close(&own,token)?;Ok(json!({"state":"closed"}))}else{super::control::qr_status(&own,token)}
        }
        "device_probe" => {
            let public=req["card"].as_str().ok_or("Missing device card")?;
            let cert=super::offer::cert(public)?;
            let id=fingerprint(&cert);
            let routes=req["addresses"].as_array().ok_or("Missing device routes")?;
            let mut jobs=tokio::task::JoinSet::new();
            for route in routes.iter().take(8).filter_map(|r|r.as_str()){
                let cert=cert.clone();let root=root.to_owned();let route=route.to_owned();
                jobs.spawn(async move{let result=super::control::call(&root,cert,&route,&json!({"op":"device_probe"})).await;(route,result)});
            }
            while let Some(result)=jobs.join_next().await{if let Ok((address,Ok(v)))=result && v["id"]==id{return Ok(json!({"connected":true,"address":address}));}}
            Ok(json!({"connected":false}))
        }
        "qr_connect" => {
            let (c,_)=identity(root)?;super::control::qr_connect(root,&fingerprint(&c),req).await
        }
        "identity_qr" => {
            let (c, _) = identity(root)?;
            let q = qrcode::QrCode::with_error_correction_level(
                card(&c).as_bytes(),
                qrcode::EcLevel::M,
            )?;
            let width = q.width();
            let pixels = q.to_colors();
            let rows: Vec<String> = pixels
                .chunks(width)
                .map(|row| {
                    row.iter()
                        .map(|p| if *p == qrcode::Color::Dark { '1' } else { '0' })
                        .collect()
                })
                .collect();
            Ok(json!({"rows":rows}))
        }
        "inspect_card" => {
            let raw = req["card"].as_str().ok_or("invalid device QR")?;
            let der =
                CertificateDer::from(unhex(raw.strip_prefix("SN1:").ok_or("invalid device QR")?)?);
            let mut roots = RootCertStore::empty();
            roots.add(der.clone())?;
            Ok(json!({"id":fingerprint(&der),"card":card(&der)}))
        }
        "presence_start" => {
            let (c, _) = identity(root)?;
            let name = req["name"]
                .as_str()
                .ok_or("missing device name")?
                .to_owned();
            let id = fingerprint(&c);
            let public = card(&c);
            let root = root.to_owned();
            let port = match req.get("port") { None => crate::config::DEFAULT_CONTROL_PORT, Some(v) => v.as_u64().and_then(|n| u16::try_from(n).ok()).filter(|&n| n >= 1024).ok_or("Invalid control port")? };
            tokio::task::spawn_blocking(move || super::presence::start(&root, &id, &public, &name, port))
                .await??;
            Ok(json!({"message":"Visible on local network"}))
        }
        "presence_stop" => {
            tokio::task::spawn_blocking(super::presence::stop).await??;
            Ok(json!({"message":"Visibility stopped"}))
        }
        "nearby" => {
            let (c, _) = identity(root)?;
            let own = fingerprint(&c);
            let devices =
                tokio::task::spawn_blocking(move || super::presence::browse(&own)).await??;
            Ok(json!({"devices":devices}))
        }
        "fetch_identity" => {
            let address = req["address"].as_str().ok_or("missing address")?.to_owned();
            let id = req["id"].as_str().unwrap_or("").to_owned();
            let public = tokio::task::spawn_blocking(move || super::presence::fetch(&address, &id))
                .await??;
            Ok(json!({"card":public}))
        }
        "local_addresses" => Ok(json!({"addresses":super::discovery::local_addresses()?})),
        "discover" => {
            let expected = fingerprint(&peer(root)?);
            let role = match req["role"].as_str() {
                Some("send") => "receive",
                Some("receive") => "send",
                _ => return Err("invalid discovery role".into()),
            };
            let found =
                tokio::task::spawn_blocking(move || super::discovery::browse(&expected, role))
                    .await??;
            Ok(json!({"addresses":found}))
        }
        "pair" => pair(root, req["card"].as_str().ok_or("paste the device card")?),
        "forget" => {
            let p = root.join("peer.cert");
            if p.exists() {
                std::fs::remove_file(p)?;
            }
            Ok(json!({"message":"Device forgotten"}))
        }
        #[cfg(any(windows,target_os="android"))]
        "checkpoint_plan" => checkpoint::plan(root,req).await,
        #[cfg(windows)]
        "folder_plan" => folder::plan(req).await,
        #[cfg(windows)]
        "folder_send" | "folder_receive" => folder::run(root,req).await,
        #[cfg(not(windows))]
        "folder_plan" | "folder_send" | "folder_receive" => Err("Folder transfers are currently Windows-only".into()),
        #[cfg(not(any(windows,target_os="android")))]
        "checkpoint_plan" => Err("Checkpoint transfers are currently Windows and Android send-only".into()),
        #[cfg(any(windows,target_os="android"))]
        "checkpoint_send" | "checkpoint_receive" | "checkpoint_resume_receive" => checkpoint::run(root,req).await,
        #[cfg(any(windows,target_os="android"))]
        "checkpoint_status" => checkpoint::status(root,req).await,
        #[cfg(not(any(windows,target_os="android")))]
        "checkpoint_send" => Err("Checkpoint sending is unavailable on this platform".into()),
        #[cfg(not(any(windows,target_os="android")))]
        "checkpoint_receive" | "checkpoint_resume_receive" | "checkpoint_status" => Err("Checkpoint receiving unavailable on this platform".into()),
        "send" | "receive" => {
            let a = addr(req)?;
            let (c, s, expected) = tls(root)?;
            tokio::time::timeout(crate::config::EngineConfig::load()?.legacy_timeout, async {
                if req["listen"] == true {
                    let l = TcpListener::bind(a).await?;
                    // Publish only during explicitly authorized listening, on the bound private address.
                    // Failure to advertise must not prevent manual connections.
                    let (local, _) = identity(root)?;
                    let advert = if a.ip().is_loopback() {
                        None
                    } else {
                        super::discovery::Advert::start(
                            l.local_addr()?,
                            &fingerprint(&local),
                            req["op"].as_str().unwrap_or(""),
                        )
                        .ok()
                    };
                    let (socket, remote) = l.accept().await?;
                    drop(advert);
                    if !matches!(remote.ip(),std::net::IpAddr::V4(i) if i.is_loopback()||super::discovery::on_local_subnet(i)){return Err("connection outside local subnet rejected".into());}
                    socket.set_nodelay(true)?;
                    let mut stream = tokio_rustls::TlsAcceptor::from(Arc::new(s))
                        .accept(socket)
                        .await?;
                    let sess = stream.get_ref().1;
                    if sess.alpn_protocol() != Some(ALPN)
                        || sess.peer_certificates().and_then(|x| x.first()) != Some(&expected)
                    {
                        return Err("peer identity not matched".into());
                    }
                    let result = exchange(&mut stream, root, req).await?;
                    finish_stream(&mut stream).await?;
                    Ok(result)
                } else {
                    let socket = TcpStream::connect(a).await?;
                    socket.set_nodelay(true)?;
                    let mut stream = tokio_rustls::TlsConnector::from(Arc::new(c))
                        .connect(ServerName::try_from("localhost")?, socket)
                        .await?;
                    let sess = stream.get_ref().1;
                    if sess.alpn_protocol() != Some(ALPN)
                        || sess.peer_certificates().and_then(|x| x.first()) != Some(&expected)
                    {
                        return Err("peer identity not matched".into());
                    }
                    let result = exchange(&mut stream, root, req).await?;
                    finish_stream(&mut stream).await?;
                    Ok(result)
                }
            })
            .await?
        }
        _ => Err("unknown operation".into()),
    }
}
// This read-only mailbox snapshot must not acquire the serialized transfer
// request guard or build a Tokio runtime. Never create an identity here.
pub(super) fn fast_inbox(root:&Path,raw:&str)->Option<String>{
    #[cfg(any(windows,target_os="android"))]
    if let Some(reply)=crate::application::granular_bridge::concurrent(root,raw){return Some(reply)}
    let request=crate::application::commands::Request::parse(raw).ok()?;
    if let Some(result)=request.local_control(root){return Some(crate::application::service::envelope(result));}
    if !request.read_only(){return None;}
    let v=request.value();
    // One bounded operation of each read-only type may run concurrently.
    // A legacy offer scan or an unreachable peer must not hold up device discovery.
    // The transfer/mutation lock remains exclusive. Never create identities here.
    static DISCOVERY:std::sync::Mutex<()>=std::sync::Mutex::new(());
    static LEGACY_OFFERS:std::sync::Mutex<()>=std::sync::Mutex::new(());
    static PROBE:std::sync::Mutex<()>=std::sync::Mutex::new(());
    let result=(||->Result<Value>{
        if !root.is_absolute() || !root.is_dir(){return Err("invalid application directory".into());}
        let config=crate::config::EngineConfig::load()?;
        let cert=CertificateDer::from(std::fs::read(root.join("identity").join("cert"))?);
        let own=fingerprint(&cert);
        if v["op"]=="offer_inbox"{return Ok(json!({"offers":super::control::incoming(&own)?,"qr_peer":super::control::qr_receive_peer(&own)}));}
        let lease=match v["op"].as_str(){
            Some("nearby")=>&DISCOVERY,
            Some("offer_list")=>&LEGACY_OFFERS,
            Some("device_probe")=>&PROBE,
            _=>return Err("Unsupported read-only operation".into()),
        };
        let _lease=lease.lock().map_err(|_|"Discovery lease unavailable")?;
        if v["op"]=="nearby"{return Ok(json!({"devices":super::presence::browse(&own)?}));}
        // The identity was already loaded above; this call cannot initialize an identity.
        if !root.join("identity").join("key").is_file(){return Err("Identity unavailable".into());}
        let rt=tokio::runtime::Builder::new_multi_thread().worker_threads(config.workers).enable_all().build()?;
        rt.block_on(execute(root,v))
    })();
    Some(match result{Ok(v)=>json!({"ok":true,"data":v}).to_string(),Err(e)=>json!({"ok":false,"error":e.to_string()}).to_string()})
}
pub(super) fn request(root: &Path, raw: &str) -> String {
    crate::application::service::request(root,raw)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn finish_stream_drains_peer_and_rejects_extra_data() {
        let (mut a,mut b)=tokio::io::duplex(64);
        let (ra,rb)=tokio::join!(finish_stream(&mut a),finish_stream(&mut b));
        assert!(ra.is_ok() && rb.is_ok());
        let (mut a,mut b)=tokio::io::duplex(64);
        b.write_all(b"x").await.unwrap();
        b.shutdown().await.unwrap();
        assert!(finish_stream(&mut a).await.unwrap_err().to_string().contains("Unexpected data"));
    }
    #[tokio::test]
    async fn missing_or_wrong_ack_never_completes_send() {
        for wrong in [false,true] {
            let root=std::env::temp_dir().join(format!("sendnear-ack-{}",nonce().unwrap()));
            std::fs::create_dir(&root).unwrap();
            let src=root.join("source");
            std::fs::write(&src,b"abc").unwrap();
            let req=json!({"op":"send","files":[{"path":src,"name":"a.txt"}]});
            let (mut a,mut b)=tokio::io::duplex(4096);
            let peer=async {
                let mut role=[0;4];b.read_exact(&mut role).await.unwrap();
                assert_eq!(&role,b"SNS1");b.write_all(b"SNR1").await.unwrap();
                let _=frame_read(&mut b).await.unwrap();
                b.write_u8(1).await.unwrap();
                let mut data=[0;3];b.read_exact(&mut data).await.unwrap();
                assert_eq!(&data,b"abc");
                if wrong {b.write_all(&[0u8;32]).await.unwrap();}
                b.shutdown().await.unwrap();
            };
            let (result,_)=tokio::join!(exchange(&mut a,&root,&req),peer);
            let err=result.unwrap_err().to_string();
            assert!(err.contains(if wrong {"acknowledgement invalid"}else{"acknowledgement missing"}),"{err}");
            std::fs::remove_dir_all(root).unwrap();
        }
    }
    #[tokio::test]
    async fn small_batch_pipeline_requires_all_ordered_acks() {
        for wrong in [false, true] {
            let root = std::env::temp_dir().join(format!("sendnear-pipeline-{}", nonce().unwrap()));
            std::fs::create_dir(&root).unwrap();
            let a_path = root.join("a");
            let b_path = root.join("b");
            std::fs::write(&a_path, b"abc").unwrap();
            std::fs::write(&b_path, b"def").unwrap();
            let req = json!({"op":"send","files":[{"path":a_path,"name":"a.txt"},{"path":b_path,"name":"b.txt"}]});
            let (mut a, mut b) = tokio::io::duplex(4096);
            let peer = async {
                let mut role = [0; 4];
                b.read_exact(&mut role).await.unwrap();
                b.write_all(b"SNR1").await.unwrap();
                let manifest = frame_read(&mut b).await.unwrap();
                b.write_u8(1).await.unwrap();
                // A test peer delays the first ACK until both small payloads arrive.
                let mut data = [0; 6];
                b.read_exact(&mut data).await.unwrap();
                assert_eq!(&data, b"abcdef");
                b.write_all(&manifest.files()[0].hash).await.unwrap();
                b.write_all(&if wrong { [0; 32] } else { manifest.files()[1].hash }).await.unwrap();
                b.shutdown().await.unwrap();
            };
            let (result, _) = tokio::time::timeout(Duration::from_secs(5), async {
                tokio::join!(exchange(&mut a, &root, &req), peer)
            }).await.unwrap();
            if wrong {
                assert!(result.unwrap_err().to_string().contains("File 2 verification acknowledgement invalid"));
            } else {
                assert_eq!(result.unwrap()["count"], 2);
            }
            std::fs::remove_dir_all(root).unwrap();
        }
    }
    #[tokio::test]
    async fn read_ahead_preserves_boundaries_and_short_sender_progress() {
        let (mut peer, mut wire)=tokio::io::duplex(64);
        let (mut feed,mut buffered)=tokio::io::duplex(8);
        let (mut read,mut ack)=tokio::io::split(&mut wire);
        let peer_task=async {
            peer.write_all(b"abc").await.unwrap();
            assert_eq!(peer.read_u8().await.unwrap(),1);
            peer.write_all(b"defghTAIL").await.unwrap();
        };
        let consume=async {
            let mut first=[0;3];buffered.read_exact(&mut first).await.unwrap();
            assert_eq!(&first,b"abc");
            ack.write_u8(1).await.unwrap();
            let mut second=[0;5];buffered.read_exact(&mut second).await.unwrap();
            assert_eq!(&second,b"defgh");
            assert_eq!(buffered.read(&mut [0;1]).await.unwrap(),0);
        };
        tokio::time::timeout(Duration::from_secs(3),async {
            let (result,_,_)=tokio::join!(read_ahead_exact(&mut read,&mut feed,8),consume,peer_task);
            result.unwrap();
        }).await.unwrap();
        let mut tail=[0;4];read.read_exact(&mut tail).await.unwrap();
        assert_eq!(&tail,b"TAIL");
    }
    #[test]
    fn names() {
        for n in ["../x", "CON.txt", "foo/bar", "x:ads", "a.", "a\\b", "NUL"] {
            assert!(!valid_name(n), "{n}");
        }
        for n in ["COM¹.txt", "LPT².txt", "COM³", "NUL .txt", "CON .jpg", "AUX .bin"] {
            assert!(!valid_name(n), "{n}");
        }
        assert!(valid_name("Photo 2026.jpg"));
        assert!(valid_name("COM10.txt"));
    }
    #[test]
    fn capacity_preflight_boundaries() {
        assert!(check_capacity(16*1024*1024,0).is_ok());
        assert!(check_capacity(16*1024*1024,1).is_err());
        assert!(check_capacity(u64::MAX,u64::MAX).is_err());
    }
    #[cfg(windows)]
    #[tokio::test]
    async fn pinned_directory_cannot_be_renamed_until_release() {
        let root=std::env::temp_dir().join(format!("sendnear-pin-{}",nonce().unwrap()));
        std::fs::create_dir(&root).unwrap();
        let child=root.join("child");let moved=root.join("moved");
        std::fs::create_dir(&child).unwrap();
        let pins=safe_inbox(&child).await.unwrap();
        assert!(std::fs::rename(&child,&moved).is_err());
        drop(pins);
        std::fs::rename(&child,&moved).unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
    #[cfg(not(target_os = "android"))]
    #[tokio::test]
    async fn inbox_rejects_non_directory_components() {
        let root=std::env::temp_dir().join(format!("sendnear-safe-inbox-{}",nonce().unwrap()));
        std::fs::create_dir(&root).unwrap();
        let file=root.join("ordinary-file");
        std::fs::write(&file,b"preserve").unwrap();
        assert!(safe_inbox(&file.join("child")).await.is_err());
        assert_eq!(std::fs::read(&file).unwrap(),b"preserve");
        assert!(!file.join("child").exists());
        let safe=root.join("nested").join("inbox");
        safe_inbox(&safe).await.unwrap();
        assert!(safe.is_dir());
        #[cfg(unix)]
        {
            let link=root.join("link");
            std::os::unix::fs::symlink(&safe,&link).unwrap();
            assert!(safe_inbox(&link.join("not-created")).await.is_err());
            assert!(!safe.join("not-created").exists());
        }
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn relative_paths_preserve_folders_and_reject_traversal() {
        assert!(valid_relative_path("Photos/2026/IMG_001.jpg"));
        for path in [
            "../escape.txt", "/root.txt", "folder/", "folder//file.txt",
            "folder/../escape.txt", "folder\\\\file.txt", "folder/CON.txt",
            "folder/name:stream", "folder/a./file.txt",
        ] {
            assert!(!valid_relative_path(path), "{path}");
        }
        assert!(validate_relative_paths(["Photos/a.jpg", "Photos/2026/b.jpg"]).is_ok());
        assert!(validate_relative_paths(["Photos/a.jpg", "photos/b.jpg"]).is_err());
        assert!(validate_relative_paths(["Photos", "Photos/a.jpg"]).is_err());
        assert!(validate_relative_paths(["same.txt", "SAME.txt"]).is_err());
    }
    #[tokio::test]
    async fn untrusted_peer_cannot_receive_or_publish() {
        let root = std::env::temp_dir().join(format!("sendnear-untrusted-{}", nonce().unwrap()));
        std::fs::create_dir(&root).unwrap();
        let a = root.join("a");
        let b = root.join("b");
        let c = root.join("c");
        for path in [&a, &b, &c] {
            std::fs::create_dir(path).unwrap();
        }
        let (bc, _) = identity(&b).unwrap();
        let (cc, _) = identity(&c).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let rx = json!({"op":"receive","listen":true,"address":addr.to_string()});
        assert!(execute(&b, &rx).await.is_err());
        assert!(!b.join("received").exists());
        pair(&a, &card(&bc)).unwrap();
        pair(&b, &card(&cc)).unwrap();
        let src = a.join("src");
        std::fs::write(&src, b"must not be received").unwrap();
        let tx = json!({"op":"send","listen":false,"address":addr.to_string(),"files":[{"path":src,"name":"blocked.txt"}]});
        let send = async {
            tokio::time::sleep(Duration::from_millis(150)).await;
            execute(&a, &tx).await
        };
        let (received, sent) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(execute(&b, &rx), send)
        })
        .await
        .unwrap();
        assert!(received.is_err());
        assert!(sent.is_err());
        assert!(!b.join("received").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn identity_qr_is_public_and_not_authorization() {
        let root = std::env::temp_dir().join(format!("sendnear-qr-{}", nonce().unwrap()));
        std::fs::create_dir(&root).unwrap();
        let (cert, _) = identity(&root).unwrap();
        let public = card(&cert);
        let qr = execute(&root, &json!({"op":"identity_qr"})).await.unwrap();
        let rows = qr["rows"].as_array().unwrap();
        assert!(!rows.is_empty());
        assert!(rows.iter().all(|r| r.as_str().unwrap().len() == rows.len()));
        let inspected = execute(&root, &json!({"op":"inspect_card","card":public}))
            .await
            .unwrap();
        assert_eq!(inspected["id"], fingerprint(&cert));
        assert!(!root.join("peer.cert").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn real_pair_and_batch() {
        let root = std::env::temp_dir().join(format!("sendnear-app-{}", nonce().unwrap()));
        std::fs::create_dir(&root).unwrap();
        let a = root.join("a");
        let b = root.join("b");
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        let (ac, _) = identity(&a).unwrap();
        let (bc, _) = identity(&b).unwrap();
        pair(&a, &card(&bc)).unwrap();
        pair(&b, &card(&ac)).unwrap();
        assert!(pair(&a, &card(&ac)).is_err());
        let src = a.join("src");
        std::fs::write(&src, b"actual file").unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let rx = json!({"op":"receive","listen":true,"address":addr.to_string()});
        let tx = json!({"op":"send","listen":false,"address":addr.to_string(),"files":[{"path":src,"name":"actual.txt"}]});
        let send = async {
            tokio::time::sleep(Duration::from_millis(150)).await;
            execute(&a, &tx).await
        };
        let (received, sent) = tokio::try_join!(execute(&b, &rx), send).unwrap();
        assert_eq!(sent["count"], 1);
        let p = PathBuf::from(received["directory"].as_str().unwrap()).join("actual.txt");
        assert_eq!(std::fs::read(p).unwrap(), b"actual file");
        std::fs::remove_dir_all(root).unwrap();
    }
}
