//! Manually paired, consent-gated beta file sessions. No discovery trust.
use super::{Result, disk, verify};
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
pub(super) const ALPN: &[u8] = b"sendnear-app/1";
// Large-file policy shared by offers and manifests. Storage is checked separately.
pub(super) const MAX_FILE: u64 = 64 * 1024 * 1024 * 1024;
pub(super) const MAX_TOTAL: u64 = 64 * 1024 * 1024 * 1024;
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
const MAX_FILES: usize = 32;
fn hex(b: &[u8]) -> String {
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
fn valid_name(n: &str) -> bool {
    if n.is_empty()
        || n.len() > 180
        || n == "."
        || n == ".."
        || n.ends_with(['.', ' '])
        || n.chars().any(|c| {
            c.is_control()
                || "/\\:<>|\"?*".contains(c)
                || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
    {
        return false;
    }
    let stem = n.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "CONIN$"
            | "CONOUT$"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "COM¹" | "COM²" | "COM³"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
            | "LPT¹" | "LPT²" | "LPT³"
    )
}
pub(super) fn valid_relative_path(path: &str) -> bool {
    if path.is_empty() || path.len() > 512 || path.starts_with('/') || path.ends_with('/') || path.contains('\\') {
        return false;
    }
    let parts: Vec<&str> = path.split('/').collect();
    parts.len() <= 16 && parts.iter().all(|part| valid_name(part))
}
pub(super) fn validate_relative_paths<'a>(names: impl IntoIterator<Item = &'a str>) -> Result<()> {
    let mut full = std::collections::HashSet::new();
    let mut prefixes = std::collections::HashMap::<String, String>::new();
    for name in names {
        if !valid_relative_path(name) {
            return Err("invalid relative file path".into());
        }
        let folded = name.to_lowercase();
        if !full.insert(folded) {
            return Err("duplicate file path".into());
        }
        let mut original_prefix = String::new();
        let mut folded_prefix = String::new();
        for (index, component) in name.split('/').enumerate() {
            if index > 0 {
                original_prefix.push('/');
                folded_prefix.push('/');
            }
            original_prefix.push_str(component);
            folded_prefix.push_str(&component.to_lowercase());
            if let Some(existing) = prefixes.get(&folded_prefix) {
                if existing != &original_prefix {
                    return Err("case-insensitive folder path collision".into());
                }
            } else {
                prefixes.insert(folded_prefix.clone(), original_prefix.clone());
            }
        }
    }
    for path in &full {
        let parts: Vec<&str> = path.split('/').collect();
        let mut prefix = String::new();
        for component in parts.iter().take(parts.len().saturating_sub(1)) {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(component);
            if full.contains(&prefix) {
                return Err("a file conflicts with a folder path".into());
            }
        }
    }
    Ok(())
}
async fn frame_write<W: AsyncWrite + Unpin>(w: &mut W, v: &Value) -> Result<()> {
    let b = serde_json::to_vec(v)?;
    if b.len() > 32768 {
        return Err("manifest too large".into());
    }
    w.write_u32(b.len() as u32).await?;
    w.write_all(&b).await?;
    w.flush().await?;
    Ok(())
}
async fn frame_read<R: AsyncRead + Unpin>(r: &mut R) -> Result<Value> {
    let n = r.read_u32().await? as usize;
    if n == 0 || n > 32768 {
        return Err("invalid manifest size".into());
    }
    let mut b = vec![0; n];
    r.read_exact(&mut b).await?;
    Ok(serde_json::from_slice(&b)?)
}
fn entries(v: &Value) -> Result<Vec<(String, u64, [u8; 32])>> {
    let a = v.as_array().ok_or("invalid manifest")?;
    if a.is_empty() || a.len() > MAX_FILES {
        return Err("invalid file count".into());
    }
    let names = a
        .iter()
        .map(|item| item["name"].as_str().ok_or("missing name"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    validate_relative_paths(names.iter().copied())?;
    let mut total = 0u64;
    let mut out = Vec::new();
    for item in a {
        let name = item["name"].as_str().ok_or("missing name")?;
        let size = item["size"].as_u64().ok_or("invalid size")?;
        let hash = blake3::Hash::from_hex(item["hash"].as_str().ok_or("missing hash")?)?;
        if size > MAX_FILE {
            return Err("invalid file size".into());
        }
        total = total.checked_add(size).ok_or("size overflow")?;
        if total > MAX_TOTAL {
            return Err("batch exceeds the 64 GiB transfer safety ceiling".into());
        }
        out.push((name.to_owned(), size, *hash.as_bytes()));
    }
    Ok(out)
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
                tokio::fs::create_dir(dir).await?;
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
pub(super) fn source_metadata(file: &Value) -> Result<std::fs::Metadata> {
    let path = file["path"].as_str().ok_or("missing source path")?;
    if file.get("document_fd").is_some() {
        #[cfg(target_os = "android")]
        return Ok(document_source(file)?.metadata()?);
        #[cfg(not(target_os = "android"))]
        return Err("Document descriptors are Android-only".into());
    }
    Ok(std::fs::symlink_metadata(path)?)
}
async fn open_transfer_source(file: &Value) -> Result<tokio::fs::File> {
    if file.get("document_fd").is_some() {
        #[cfg(target_os = "android")]
        return Ok(tokio::fs::File::from_std(document_source(file)?));
        #[cfg(not(target_os = "android"))]
        return Err("Document descriptors are Android-only".into());
    }
    let path = file["path"].as_str().ok_or("missing source path")?;
    Ok(tokio::fs::File::open(path).await?)
}
pub(super) async fn exchange<S: AsyncRead + AsyncWrite + Unpin>(
    s: &mut S,
    root: &Path,
    req: &Value,
) -> Result<Value> {
    super::progress::phase(2);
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
        if files.is_empty() || files.len() > MAX_FILES {
            return Err("select 1–32 files".into());
        }
        let mut paths = Vec::new();
        let mut manifest = Vec::new();
        let mut total = 0u64;
        for f in files {
            let n = f["name"].as_str().ok_or("missing name")?;
            let m = source_metadata(f)?;
            if !m.is_file() || !valid_relative_path(n) || m.len() > MAX_FILE {
                return Err("invalid source file or transfer safety ceiling".into());
            }
            total = total.checked_add(m.len()).ok_or("size overflow")?;
            if total > MAX_TOTAL {
                return Err("batch exceeds the 64 GiB transfer safety ceiling".into());
            }
            let h = disk::hash_open_file(open_transfer_source(f).await?, m.len()).await?;
            manifest.push(json!({"name":n,"size":m.len(),"hash":hex(&h)}));
            paths.push(f);
        }
        let v = Value::Array(manifest);
        let e = entries(&v)?;
        frame_write(s, &v).await?;
        if s.read_u8().await.map_err(|e| format!("Receiver manifest acceptance missing: {e}"))? != 1 {
            return Err("receiver did not accept".into());
        }
        for (index, (p, (_, size, h))) in paths.iter().zip(e.iter()).enumerate() {
            disk::send_open_file(s, open_transfer_source(p).await?, *size, *h, super::progress::advance).await?;
            super::progress::phase(4);
            let mut ack = [0; 32];
            s.read_exact(&mut ack).await.map_err(|e| format!("File {} verification acknowledgement missing: {e}",index+1))?;
            verify(*h, ack).map_err(|e| format!("File {} verification acknowledgement invalid: {e}",index+1))?;
        }
        Ok(json!({"count":e.len(),"bytes":total,"message":"Files sent and verified"}))
    } else {
        let manifest = frame_read(s).await?;
        let e = entries(&manifest)?;
        if let Some(count) = req["approved_count"].as_u64()
            && count != e.len() as u64
        {
            return Err("Approved file count changed".into());
        }
        if let Some(bytes) = req["approved_bytes"].as_u64()
            && bytes != e.iter().map(|x| x.1).sum::<u64>()
        {
            return Err("Approved file size changed".into());
        }
        // A local Android callback is installed only for the approved receive.
        // Single flat files can bypass private staging while retaining full readback.
        #[cfg(target_os="android")]
        if e.len()==1 && req["approved_count"]==1 && req["approved_bytes"].as_u64()==Some(e[0].1) {
            let (name,size,hash)=&e[0];
            if !name.contains('/') && !name.starts_with('.') {
                if let Some(file)=super::android_destination::prepare(name,*size,*hash)?{
                    s.write_u8(1).await?;
                    s.flush().await?;
                    disk::receive_open_verified(s,file,*size,*hash,super::progress::advance,|event|{
                        match event{
                            disk::ReceivePhase::Syncing=>super::progress::phase(4),
                            disk::ReceivePhase::Verifying(total)=>super::progress::verify_start(total),
                            disk::ReceivePhase::VerifiedBytes(bytes)=>super::progress::verify_advance(bytes),
                        }
                    }).await?;
                    // Seal the cancellation boundary before publishing. Never report
                    // a cancellation after the verified destination became visible.
                    super::progress::seal()?;
                    super::progress::phase(4);
                    let row=super::android_destination::complete()?;
                    s.write_all(hash).await.map_err(|e|format!("Verified file acknowledgement write failed: {e}"))?;
                    s.flush().await?;
                    return Ok(json!({"count":1,"bytes":size,"message":"File received and published","direct_publication":row}));
                }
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
        check_capacity(available_bytes(&inbox)?,e.iter().map(|x|x.1).sum())?;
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
        let mut names = Vec::new();
        let mut total = 0;
        for (index,(n, size, h)) in e.into_iter().enumerate() {
            let (dest,_parent_pins) = receive_destination(&batch, &n).await?;
            let parent = dest.parent().ok_or("invalid receive destination")?;
            let stage = parent.join(format!(".{}.partial", nonce()?));
            let owned=super::owned_stage::OwnedStage::create(&stage)?;
            disk::receive_open_verified(s, owned.stream()?, size, h, super::progress::advance, |event| {
                match event {
                    disk::ReceivePhase::Syncing => super::progress::phase(4),
                    disk::ReceivePhase::Verifying(total) => super::progress::verify_start(total),
                    disk::ReceivePhase::VerifiedBytes(bytes) => super::progress::verify_advance(bytes),
                }
            }).await?;
            super::progress::phase(4);
            owned.publish(&dest)?;
            s.write_all(&h).await.map_err(|e| format!("File {} verification acknowledgement write failed: {e}",index+1))?;
            s.flush().await.map_err(|e| format!("File {} verification acknowledgement flush failed: {e}",index+1))?;
            total += size;
            names.push(n);
        }
        Ok(
            json!({"count":names.len(),"bytes":total,"message":"Files received and verified","directory":batch,"files":names}),
        )
    }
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
pub(super) async fn execute(root: &Path, req: &Value) -> Result<Value> {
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
            let port = match req.get("port") { None => 45843, Some(v) => v.as_u64().and_then(|n| u16::try_from(n).ok()).filter(|&n| n >= 1024).ok_or("Invalid control port")? };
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
        "send" | "receive" => {
            let a = addr(req)?;
            let (c, s, expected) = tls(root)?;
            tokio::time::timeout(Duration::from_secs(180), async {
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
    if raw.len()>32768{return None;}
    let v:Value=serde_json::from_str(raw).ok()?;
    if !matches!(v["op"].as_str(),Some("offer_inbox"|"nearby"|"offer_list"|"device_probe")){return None;}
    // One bounded operation of each read-only type may run concurrently.
    // A legacy offer scan or an unreachable peer must not hold up device discovery.
    // The transfer/mutation lock remains exclusive. Never create identities here.
    static DISCOVERY:std::sync::Mutex<()>=std::sync::Mutex::new(());
    static LEGACY_OFFERS:std::sync::Mutex<()>=std::sync::Mutex::new(());
    static PROBE:std::sync::Mutex<()>=std::sync::Mutex::new(());
    let result=(||->Result<Value>{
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
        let rt=tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        rt.block_on(execute(root,&v))
    })();
    Some(match result{Ok(v)=>json!({"ok":true,"data":v}).to_string(),Err(e)=>json!({"ok":false,"error":e.to_string()}).to_string()})
}
pub(super) fn request(root: &Path, raw: &str) -> String {
    let result = (|| -> Result<Value> {
        if raw.len() > 32768 {
            return Err("request too large".into());
        }
        let req: Value = serde_json::from_str(raw)?;
        let runtime=tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2).enable_all().build()?;
        runtime.block_on(async{
            if matches!(req["op"].as_str(),Some("offer_send"|"offer_accept"|"send"|"receive")){
                let _guard=super::progress::CancelGuard::acquire()?;
                let result=tokio::select!{
                    biased;
                    result=execute(root,&req)=>result,
                    reason=super::progress::cancelled()=>Err(reason.into()),
                };
                if result.is_err()&&req["op"]=="offer_send"&&req["direct"]==true
                    && let (Some(card),Some(addr),Some(session))=(req["card"].as_str(),req["address"].as_str(),req["session"].as_str())
                    && let Ok(cert)=super::offer::cert(card) {
                    let _=tokio::time::timeout(Duration::from_millis(800),super::control::call(root,cert,addr,&json!({"op":"withdraw","session":session}))).await;
                }
                result
            }else{execute(root,&req).await}
        })
    })();
    match result {
        Ok(v) => json!({"ok":true,"data":v}).to_string(),
        Err(e) => json!({"ok":false,"error":e.to_string()}).to_string(),
    }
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
