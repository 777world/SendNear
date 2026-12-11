//! One-transfer consent. Discovery is only an untrusted rendezvous hint.
//! Both users compare a fresh certificate-bound verification code. No silent trust.
use super::{Result, app_session as app};
use crate::domain::manifest::{MAX_FILE, MAX_FILES, MAX_TOTAL, add_size, validate_count, validate_relative_paths};
use mdns_sd::{ResolvedService, ServiceDaemon, ServiceEvent, ServiceInfo};
use rustls::pki_types::{CertificateDer, ServerName};
use serde_json::{Value, json};
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
const OFFER: &str = "_sendnear-offer._tcp.local.";
const READY: &str = "_sendnear-ready._tcp.local.";
const WAIT: Duration = Duration::from_secs(60);
const TOTAL: u64 = MAX_TOTAL;
fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .ok_or_else(|| format!("Missing {key}").into())
}
fn hexid(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub(super) fn cert(card: &str) -> Result<CertificateDer<'static>> {
    if card.len() > 2048 {
        return Err("Invalid public identity".into());
    }
    let der = CertificateDer::from(app::unhex(
        card.strip_prefix("SN1:").ok_or("Invalid public identity")?,
    )?);
    let mut roots = rustls::RootCertStore::empty();
    roots.add(der.clone())?;
    Ok(der)
}
pub(super) fn safe_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
pub(super) fn code(sender: &str, target: &str, session: &str) -> Result<String> {
    if !hexid(sender, 64) || !hexid(target, 64) || !hexid(session, 32) || sender == target {
        return Err("Invalid offer identity".into());
    }
    let mut h = blake3::Hasher::new_derive_key("SendNear one-time offer verification v1");
    h.update(sender.as_bytes());
    h.update(target.as_bytes());
    h.update(session.as_bytes());
    let s = h.finalize().to_hex();
    Ok(s[..24]
        .as_bytes()
        .chunks(6)
        .map(|v| std::str::from_utf8(v).unwrap())
        .collect::<Vec<_>>()
        .join("-"))
}
fn local_endpoint(remote: &str) -> Result<SocketAddr> {
    let a: SocketAddr = remote.parse()?;
    if !matches!(a.ip(),IpAddr::V4(ip) if super::discovery::on_local_subnet(ip)) {
        return Err("Device is not on the attached local network".into());
    }
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    s.connect(a)?;
    let mut local = s.local_addr()?;
    local.set_port(0);
    if !matches!(local.ip(),IpAddr::V4(ip) if super::discovery::on_local_subnet(ip)) {
        return Err("No local route".into());
    }
    Ok(local)
}
struct Daemon(ServiceDaemon);
impl Drop for Daemon {
    fn drop(&mut self) {
        if let Ok(r) = self.0.shutdown() {
            let _ = r.recv_timeout(Duration::from_millis(500));
        }
    }
}
fn daemon() -> Result<Daemon> {
    Ok(Daemon(ServiceDaemon::new()?))
}
fn advertise(kind: &str, local: SocketAddr, v: &Value) -> Result<Daemon> {
    let d = daemon()?;
    let session = field(v, "session")?;
    if !hexid(session, 32) {
        return Err("Invalid session".into());
    }
    let mut props: Vec<(String, String)> = Vec::new();
    for k in [
        "session", "sender", "target", "name", "mode", "count", "bytes",
    ] {
        if let Some(s) = v[k].as_str() {
            props.push((k.into(), s.into()));
        }
    }
    if let Some(c) = v["card"].as_str() {
        for (i, p) in c.as_bytes().chunks(180).enumerate() {
            props.push((format!("c{i}"), std::str::from_utf8(p)?.into()));
        }
        props.push(("parts".into(), c.len().div_ceil(180).to_string()));
    }
    let p: Vec<(&str, &str)> = props
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    d.0.register(ServiceInfo::new(
        kind,
        &format!("SN-{session}"),
        &format!(
            "sn-{}-{session}.local.",
            if kind == READY { "rx" } else { "tx" }
        ),
        local.ip(),
        local.port(),
        &p[..],
    )?)?;
    Ok(d)
}
fn address(s: &ResolvedService) -> Option<String> {
    s.get_addresses_v4()
        .into_iter()
        .filter(|ip| super::discovery::on_local_subnet(*ip))
        .map(|ip| SocketAddr::from((ip, s.get_port())).to_string())
        .next()
}
fn decode(s: &ResolvedService, target: &str) -> Option<Value> {
    let prop = |k: &str| s.get_property_val_str(k);
    let sender = prop("sender")?;
    let session = prop("session")?;
    let name = prop("name")?;
    let mode = prop("mode")?;
    if prop("target")? != target || !safe_name(name) || !matches!(mode, "listen" | "connect") {
        return None;
    }
    let c = code(sender, target, session).ok()?;
    let count = prop("count")?.parse::<usize>().ok()?;
    let bytes = prop("bytes")?.parse::<u64>().ok()?;
    if count == 0 || count > MAX_FILES || bytes > TOTAL || s.get_port() < 1024 {
        return None;
    }
    let parts = prop("parts")?.parse::<usize>().ok()?;
    if !(1..=12).contains(&parts) {
        return None;
    }
    let mut public = String::new();
    for i in 0..parts {
        let part = prop(&format!("c{i}"))?;
        if part.len() > 180 {
            return None;
        }
        public.push_str(part);
    }
    if app::fingerprint(&cert(&public).ok()?) != sender {
        return None;
    }
    Some(
        json!({"session":session,"sender":sender,"target":target,"name":name,"mode":mode,"count":count,"bytes":bytes,"card":public,"address":address(s)?,"code":c}),
    )
}
fn list(target: &str) -> Result<Vec<Value>> {
    let d = daemon()?;
    let r = d.0.browse(OFFER)?;
    let end = Instant::now() + Duration::from_millis(1400);
    let mut out = Vec::new();
    while Instant::now() < end && out.len() < 4 {
        let Ok(e) = r.recv_timeout(end.saturating_duration_since(Instant::now())) else {
            break;
        };
        if let ServiceEvent::ServiceResolved(s) = e
            && let Some(v) = decode(&s, target)
            && !out.iter().any(|x: &Value| x["session"] == v["session"])
        {
            out.push(v);
        }
    }
    Ok(out)
}
fn ready(v: &Value) -> Result<String> {
    let d = daemon()?;
    let r = d.0.browse(READY)?;
    let end = Instant::now() + WAIT;
    while Instant::now() < end {
        let Ok(e) = r.recv_timeout(end.saturating_duration_since(Instant::now())) else {
            break;
        };
        if let ServiceEvent::ServiceResolved(s) = e
            && ["session", "sender", "target"]
                .iter()
                .all(|k| s.get_property_val_str(k) == v[*k].as_str())
            && s.get_port() >= 1024
            && let Some(a) = address(&s)
        {
            return Ok(a);
        }
    }
    Err("No acceptance received. Keep both apps open and retry.".into())
}
async fn bind_session<S: AsyncRead + AsyncWrite + Unpin>(s: &mut S, token: &str) -> Result<()> {
    let raw = app::unhex(token)?;
    if raw.len() != 16 {
        return Err("Invalid session".into());
    }
    s.write_all(&raw).await?;
    s.flush().await?;
    let mut other = [0; 16];
    s.read_exact(&mut other).await?;
    if other.as_slice() != raw {
        return Err("Offer session mismatch".into());
    }
    Ok(())
}
async fn connect(
    root: &Path,
    remote: CertificateDer<'static>,
    addr: SocketAddr,
    session: &str,
    req: &Value,
) -> Result<Value> {
    if !matches!(addr.ip(),IpAddr::V4(ip) if super::discovery::on_local_subnet(ip)) {
        return Err("Non-local connection rejected".into());
    }
    let (c, _, expected) = app::tls_for(root, remote)?;
    let mut stream = tokio::time::timeout(Duration::from_secs(8), async {
        let s = TcpStream::connect(addr).await?;
        s.set_nodelay(true)?;
        let mut s = tokio_rustls::TlsConnector::from(Arc::new(c))
            .connect(ServerName::try_from("localhost")?, s)
            .await?;
        let info = s.get_ref().1;
        if info.alpn_protocol() != Some(app::ALPN)
            || info.peer_certificates().and_then(|x| x.first()) != Some(&expected)
        {
            return Err("Peer identity mismatch".into());
        }
        bind_session(&mut s, session).await?;
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(s)
    })
    .await??;
    let result = app::exchange(&mut stream, root, req).await?;
    app::finish_stream(&mut stream).await?;
    Ok(result)
}
async fn listen(
    root: &Path,
    remote: CertificateDer<'static>,
    l: TcpListener,
    session: &str,
    req: &Value,
) -> Result<Value> {
    let (_, s, expected) = app::tls_for(root, remote)?;
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(s));
    let deadline = tokio::time::Instant::now() + WAIT;
    for _ in 0..8 {
        let (socket, addr) = tokio::time::timeout_at(deadline, l.accept()).await??;
        if !matches!(addr.ip(),IpAddr::V4(ip) if super::discovery::on_local_subnet(ip)) {
            continue;
        }
        let trial = tokio::time::timeout_at(
            deadline.min(tokio::time::Instant::now() + Duration::from_secs(4)),
            async {
                socket.set_nodelay(true)?;
                let mut s = acceptor.accept(socket).await?;
                let info = s.get_ref().1;
                if info.alpn_protocol() != Some(app::ALPN)
                    || info.peer_certificates().and_then(|x| x.first()) != Some(&expected)
                {
                    return Err("Peer identity mismatch".into());
                }
                bind_session(&mut s, session).await?;
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(s)
            },
        )
        .await;
        if let Ok(Ok(mut stream)) = trial {
            let result = app::exchange(&mut stream, root, req).await?;
            app::finish_stream(&mut stream).await?;
            return Ok(result);
        }
    }
    Err("Too many failed connection attempts".into())
}
// Scale the overall budget to a conservative 128 KiB/s; connection and acceptance still have short deadlines.
fn transfer_budget(bytes: u64) -> Duration {
    Duration::from_secs(180 + bytes.div_ceil(128 * 1024))
}
fn file_summary(root: &Path,req: &Value) -> Result<(usize, u64)> {
    let files = req["files"].as_array().ok_or("Select files first")?;
    validate_count(files.len())?;
    let names = files
        .iter()
        .map(|file| field(file, "name"))
        .collect::<Result<Vec<_>>>()?;
    validate_relative_paths(names.iter().copied())?;
    let mut size = 0u64;
    for f in files {
        let m = app::source_metadata(root,f)?;
        if !m.is_file() || m.len() > MAX_FILE {
            return Err("File exceeds the 64 GiB transfer safety ceiling".into());
        }
        size = add_size(size, m.len())?;
    }
    Ok((files.len(), size))
}
pub(super) async fn execute(root: &Path, req: &Value) -> Result<Value> {
    let (local, _) = app::identity(root)?;
    let own = app::fingerprint(&local);
    match field(req, "op")? {
        "offer_prepare" => {
            let remote = cert(field(req, "card")?)?;
            let target = app::fingerprint(&remote);
            let session = app::nonce()?;
            let (c, b) = file_summary(root,req)?;
            Ok(json!({"session":session,"code":code(&own,&target,&session)?,"count":c,"bytes":b}))
        }
        "offer_inbox" => Ok(json!({"offers":super::control::incoming(&own)?,"qr_peer":super::control::qr_receive_peer(&own)})),
        "offer_list" => {
            let mut offers = super::control::incoming(&own)?;
            if cfg!(target_os = "windows") && offers.is_empty() {
                let peers = if req["peers"].is_array() {
                    req["peers"].clone()
                } else {
                    let own_id = own.clone();
                    Value::Array(
                        tokio::task::spawn_blocking(move || super::presence::browse(&own_id))
                            .await??,
                    )
                };
                offers.extend(super::control::poll(root, &own, &peers).await?);
            }
            if offers.is_empty() {
                offers = tokio::task::spawn_blocking(move || list(&own)).await??;
            }
            Ok(json!({"offers":offers}))
        }
        "offer_send" => {
            let remote = cert(field(req, "card")?)?;
            let target = app::fingerprint(&remote);
            let session = field(req, "session")?;
            let name = field(req, "name")?;
            if !safe_name(name) {
                return Err("Invalid device name".into());
            }
            let _ = code(&own, &target, session)?;
            let (c, b) = file_summary(root,req)?;
            let _progress = super::progress::start(b);
            let local_addr = local_endpoint(field(req, "address")?)?;
            let sender_listens = cfg!(target_os = "android");
            let mut advertised = local_addr;
            advertised.set_port(crate::config::DEFAULT_CONTROL_PORT);
            let listener = if sender_listens {
                let l = TcpListener::bind(local_addr).await?;
                advertised = l.local_addr()?;
                Some(l)
            } else {
                None
            };
            let v = json!({"session":session,"sender":own,"target":target,"name":name,"mode":if sender_listens{"listen"}else{"connect"},"count":c.to_string(),"bytes":b.to_string(),"card":app::card(&local)});
            let mut transfer = req.clone();
            transfer["op"] = json!("send");
            if req["direct"] == true {
                let control_port=super::presence::qr_routes(&own).map(|(port,_)|port).unwrap_or(crate::config::DEFAULT_CONTROL_PORT);
                let direct = json!({"control_port":control_port,"session":session,"sender":own,"target":target,"name":name,"mode":if sender_listens{"listen"}else{"connect"},"count":c,"bytes":b,"card":app::card(&local),"address":advertised.to_string(),"code":code(&own,&target,session)?,"direct":true});
                return tokio::time::timeout(transfer_budget(b), async {
                    let _outgoing = super::control::outgoing(&own, direct.clone())?;
                    if let Some(l) = listener {
                        // Push first; the legacy poll remains a compatibility fallback.
                        let address=field(req,"address")?;
                        let _=super::control::call(root,remote.clone(),address,&json!({"op":"submit","offer":direct})).await;
                        listen(root, remote, l, session, &transfer).await
                    } else {
                        let address = field(req, "address")?;
                        super::control::call(
                            root,
                            remote.clone(),
                            address,
                            &json!({"op":"submit","offer":direct}),
                        )
                        .await?;
                        let deadline = tokio::time::Instant::now() + WAIT;
                        let a = loop {
                            if tokio::time::Instant::now() >= deadline {
                                return Err(
                                    "Receiver did not accept in time. Keep both apps open.".into(),
                                );
                            }
                            if let Ok(reply) = super::control::call(
                                root,
                                remote.clone(),
                                address,
                                &json!({"op":"ready","session":session}),
                            )
                            .await {
                                if reply["pending"]==false{return Err("Receiver declined or withdrew the transfer".into());}
                                if let Some(addr)=reply["address"].as_str(){break addr.parse::<SocketAddr>()?;}
                            }
                            tokio::time::sleep(Duration::from_millis(350)).await;
                        };
                        let expected: SocketAddr = address.parse()?;
                        if a.ip() != expected.ip() || a.port() < 1024 {
                            return Err("Invalid approved receiver route".into());
                        }
                        connect(root, remote, a, session, &transfer).await
                    }
                })
                .await?;
            }
            let _offer = advertise(OFFER, advertised, &v)?;
            tokio::time::timeout(transfer_budget(b), async {
                if let Some(l) = listener {
                    listen(root, remote, l, session, &transfer).await
                } else {
                    let a = tokio::task::spawn_blocking(move || ready(&v)).await??;
                    connect(root, remote, a.parse()?, session, &transfer).await
                }
            })
            .await?
        }
        "offer_decline" => {
            let v=&req["offer"];let remote=cert(field(v,"card")?)?;let sender=app::fingerprint(&remote);let session=field(v,"session")?;
            if v["target"]!=own||v["sender"]!=sender||v["code"]!=code(&sender,&own,session)?{return Err("Offer identity mismatch".into());}
            super::control::decline_local(&own,v)?;
            if v["direct"]==true{
                let mut endpoint:SocketAddr=field(v,"address")?.parse()?;
                let port=v["control_port"].as_u64().and_then(|n|u16::try_from(n).ok()).filter(|n|*n>=1024).unwrap_or(crate::config::DEFAULT_CONTROL_PORT);
                endpoint.set_port(port);
                let _=tokio::time::timeout(Duration::from_millis(900),super::control::call(root,remote,&endpoint.to_string(),&json!({"op":"decline","session":session}))).await;
            }
            Ok(json!({"declined":true}))
        }
        "offer_accept" => {
            let v = &req["offer"];
            if v.get("granular").is_some(){return Err("Granular offer requires exact manifest approval".into())}
            let remote = cert(field(v, "card")?)?;
            let sender = app::fingerprint(&remote);
            let session = field(v, "session")?;
            if field(v, "sender")? != sender
                || field(v, "target")? != own
                || field(v, "code")? != code(&sender, &own, session)?
            {
                return Err("Offer identity mismatch".into());
            }
            let count = v["count"].as_u64().ok_or("Missing file count")?;
            let bytes = v["bytes"].as_u64().ok_or("Missing size")?;
            if count == 0 || count > MAX_FILES as u64 || bytes > TOTAL {
                return Err("Invalid approved batch".into());
            }
            if req["qr_auto"]==true { super::control::consume_qr(&own,&sender,v)?; }
            else if req["quick"] == true {
                let pinned = std::fs::read(root.join("peer.cert"))?;
                if pinned.as_slice() != remote.as_ref() || bytes > 1024 * 1024 * 1024 {
                    return Err("Quick receive requires the pinned peer and a batch no larger than 1 GiB".into());
                }
            }
            let a: SocketAddr = field(v, "address")?.parse()?;
            let local_addr = local_endpoint(field(v, "address")?)?;
            let _progress = super::progress::start(bytes);
            let durability=crate::domain::durability::ReceiveDurability::from_local_choice(req["receive_durability"].as_str());
            let transfer = json!({"op":"receive","approved_count":count,"approved_bytes":bytes,"receive_dir":req["receive_dir"],"receive_durability":durability.as_str()});
            tokio::time::timeout(transfer_budget(bytes), async {
                match field(v, "mode")? {
                    "listen" => {
                        let _claim=if v["direct"]==true{super::control::claim_listening(&own,v)?}else{None};
                        connect(root,remote,a,session,&transfer).await
                    },
                    "connect" => {
                        let l = TcpListener::bind(local_addr).await?;
                        if v["direct"] == true {
                            let _approved = super::control::approve(&own, v, l.local_addr()?)?;
                            listen(root, remote, l, session, &transfer).await
                        } else {
                            let _ready = advertise(READY, l.local_addr()?, v)?;
                            listen(root, remote, l, session, &transfer).await
                        }
                    }
                    _ => Err("Invalid connection mode".into()),
                }
            })
            .await?
        }
        _ => Err("Invalid offer operation".into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn codes_bind_identity_and_session() {
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let n = "1".repeat(32);
        let c = code(&a, &b, &n).unwrap();
        assert_ne!(c, code(&b, &a, &n).unwrap());
        assert_ne!(c, code(&a, &b, &"2".repeat(32)).unwrap());
        assert!(code(&a, &a, &n).is_err());
    }
}
