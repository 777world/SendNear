//! Manually paired, consent-gated beta file sessions. No discovery trust.
use super::{Result, disk, file_peer, verify};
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
    let stem = n.split('.').next().unwrap_or("").to_ascii_uppercase();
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
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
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
async fn receive_destination(batch: &Path, relative: &str) -> Result<PathBuf> {
    if !valid_relative_path(relative) {
        return Err("invalid received path".into());
    }
    let path = Path::new(relative);
    let components: Vec<_> = path.components().collect();
    if components.is_empty() {
        return Err("invalid received path".into());
    }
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
                if !metadata.is_dir() || metadata.file_type().is_symlink() {
                    return Err("received folder path is not a safe directory".into());
                }
            }
            Err(error) => return Err(error.into()),
        }
        let metadata = tokio::fs::symlink_metadata(&parent).await?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err("received folder path is not a safe directory".into());
        }
    }
    let std::path::Component::Normal(name) = components.last().unwrap() else {
        return Err("invalid received filename".into());
    };
    parent.push(name);
    Ok(parent)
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
            let p = PathBuf::from(f["path"].as_str().ok_or("missing local path")?);
            let n = f["name"].as_str().ok_or("missing name")?;
            let m = tokio::fs::symlink_metadata(&p).await?;
            if !m.is_file() || !valid_relative_path(n) || m.len() > MAX_FILE {
                return Err("invalid source file or transfer safety ceiling".into());
            }
            total = total.checked_add(m.len()).ok_or("size overflow")?;
            if total > MAX_TOTAL {
                return Err("batch exceeds the 64 GiB transfer safety ceiling".into());
            }
            let h = disk::hash_file(&p, m.len()).await?;
            manifest.push(json!({"name":n,"size":m.len(),"hash":hex(&h)}));
            paths.push(p);
        }
        let v = Value::Array(manifest);
        let e = entries(&v)?;
        frame_write(s, &v).await?;
        if s.read_u8().await? != 1 {
            return Err("receiver did not accept".into());
        }
        for (p, (_, size, h)) in paths.iter().zip(e.iter()) {
            disk::send_report(s, p, *size, *h, super::progress::advance).await?;
            super::progress::phase(4);
            let mut ack = [0; 32];
            s.read_exact(&mut ack).await?;
            verify(*h, ack)?;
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
        tokio::fs::create_dir_all(&inbox).await?;
        let batch = inbox.join(nonce()?);
        tokio::fs::create_dir(&batch).await?;
        s.write_u8(1).await?;
        s.flush().await?;
        let mut names = Vec::new();
        let mut total = 0;
        for (n, size, h) in e {
            let dest = receive_destination(&batch, &n).await?;
            let parent = dest.parent().ok_or("invalid receive destination")?;
            let stage = parent.join(format!(".{}.partial", nonce()?));
            disk::receive_report(s, &stage, size, h, super::progress::advance).await?;
            super::progress::phase(4);
            file_peer::publish(&stage, &dest).await?;
            s.write_all(&h).await?;
            s.flush().await?;
            total += size;
            names.push(n);
        }
        Ok(
            json!({"count":names.len(),"bytes":total,"message":"Files received and verified","directory":batch,"files":names}),
        )
    }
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
        "offer_prepare" | "offer_send" | "offer_list" | "offer_accept" => {
            super::offer::execute(root, req).await
        }
        "identity" => {
            let (c, _) = identity(root)?;
            Ok(
                json!({"card":card(&c),"fingerprint":fingerprint(&c),"alias":default_alias(&c),"peer":peer(root).ok().map(|p|fingerprint(&p))}),
            )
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
            tokio::task::spawn_blocking(move || super::presence::start(&root, &id, &public, &name))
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
                    stream.shutdown().await?;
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
                    stream.shutdown().await?;
                    Ok(result)
                }
            })
            .await?
        }
        _ => Err("unknown operation".into()),
    }
}
pub(super) fn request(root: &Path, raw: &str) -> String {
    let result = (|| -> Result<Value> {
        if raw.len() > 32768 {
            return Err("request too large".into());
        }
        let req: Value = serde_json::from_str(raw)?;
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?
            .block_on(execute(root, &req))
    })();
    match result {
        Ok(v) => json!({"ok":true,"data":v}).to_string(),
        Err(e) => json!({"ok":false,"error":e.to_string()}).to_string(),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        for n in ["../x", "CON.txt", "foo/bar", "x:ads", "a.", "a\\b", "NUL"] {
            assert!(!valid_name(n), "{n}");
        }
        assert!(valid_name("Photo 2026.jpg"));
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
