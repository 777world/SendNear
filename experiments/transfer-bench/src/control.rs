//! Bounded, mutually authenticated direct offer rendezvous. Never receives file payload.
//! Discovery remains an untrusted hint; the actual user approval and data TLS remain mandatory.
use super::{Result, app_session as app, offer};
use rustls::pki_types::{CertificateDer, ServerName};
use serde_json::{Value, json};
use std::{
    net::{IpAddr, SocketAddr},
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
};
pub(super) const MAGIC: &[u8; 8] = b"SNCT0001";
const ALPN: &[u8] = b"sendnear-control/1";
const LIFE: Duration = Duration::from_secs(65);
const MAX_FRAME: usize = 8192;
struct Entry {
    own: String,
    value: Value,
    expires: Instant,
    outgoing: bool,
    ready: Option<String>,
}
static BOX: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
fn prune(b: &mut Vec<Entry>) {
    let now = Instant::now();
    b.retain(|e| e.expires > now);
}
fn key(v: &Value) -> (&str, &str, &str) {
    (
        v["session"].as_str().unwrap_or(""),
        v["sender"].as_str().unwrap_or(""),
        v["target"].as_str().unwrap_or(""),
    )
}
fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().ok_or_else(|| format!("Missing {k}").into())
}
fn check(v: &Value) -> Result<()> {
    let (session, sender, target) = key(v);
    let _ = offer::code(sender, target, session)?;
    if !offer::safe_name(field(v, "name")?)
        || !matches!(v["mode"].as_str(), Some("listen" | "connect"))
        || !matches!(v["count"].as_u64(), Some(1..=32))
        || v["bytes"].as_u64().is_none_or(|n| n > app::MAX_TOTAL)
        || app::fingerprint(&offer::cert(field(v, "card")?)?) != sender
    {
        return Err("Invalid direct offer".into());
    }
    Ok(())
}
fn insert(own: &str, v: Value, outgoing: bool) -> Result<()> {
    check(&v)?;
    if (outgoing && v["sender"] != own) || (!outgoing && v["target"] != own) {
        return Err("Wrong recipient".into());
    }
    let mut b = BOX.lock().map_err(|_| "Offer mailbox unavailable")?;
    prune(&mut b);
    if let Some(e) = b.iter().find(|e| e.own == own && key(&e.value) == key(&v)) {
        return if e.value == v {
            Ok(())
        } else {
            Err("Conflicting offer".into())
        };
    }
    let limit = if outgoing { 1 } else { 4 };
    if b.iter()
        .filter(|e| e.own == own && e.outgoing == outgoing)
        .count()
        >= limit
        || b.len() >= 16
    {
        return Err("Device is busy".into());
    }
    b.push(Entry {
        own: own.into(),
        value: v,
        expires: Instant::now() + LIFE,
        outgoing,
        ready: None,
    });
    Ok(())
}
pub(super) struct Guard {
    own: String,
    session: String,
}
impl Drop for Guard {
    fn drop(&mut self) {
        if let Ok(mut b) = BOX.lock() {
            b.retain(|e| e.own != self.own || e.value["session"] != self.session);
        }
    }
}
pub(super) fn outgoing(own: &str, v: Value) -> Result<Guard> {
    let session = field(&v, "session")?.to_owned();
    insert(own, v, true)?;
    Ok(Guard {
        own: own.into(),
        session,
    })
}
pub(super) fn incoming(own: &str) -> Result<Vec<Value>> {
    let mut b = BOX.lock().map_err(|_| "Offer mailbox unavailable")?;
    prune(&mut b);
    Ok(b.iter()
        .filter(|e| e.own == own && !e.outgoing && e.ready.is_none())
        .map(|e| e.value.clone())
        .collect())
}
pub(super) fn approve(own: &str, v: &Value, addr: SocketAddr) -> Result<Guard> {
    let mut b = BOX.lock().map_err(|_| "Offer mailbox unavailable")?;
    prune(&mut b);
    let e = b
        .iter_mut()
        .find(|e| e.own == own && !e.outgoing && e.value == *v)
        .ok_or("Offer expired; ask the sender to retry")?;
    if e.ready.is_some() {
        return Err("Offer already accepted".into());
    }
    e.ready = Some(addr.to_string());
    Ok(Guard {
        own: own.into(),
        session: field(v, "session")?.into(),
    })
}
pub(super) fn clear(own: &str) {
    if let Ok(mut b) = BOX.lock() {
        b.retain(|e| e.own != own);
    }
}
async fn write<S: AsyncWrite + Unpin>(s: &mut S, v: &Value) -> Result<()> {
    let data = serde_json::to_vec(v)?;
    if data.len() > MAX_FRAME {
        return Err("Control frame too large".into());
    }
    s.write_u32(data.len() as u32).await?;
    s.write_all(&data).await?;
    s.flush().await?;
    Ok(())
}
async fn read<S: AsyncRead + Unpin>(s: &mut S) -> Result<Value> {
    let n = s.read_u32().await? as usize;
    if n == 0 || n > MAX_FRAME {
        return Err("Invalid control frame".into());
    }
    let mut bytes = vec![0; n];
    s.read_exact(&mut bytes).await?;
    Ok(serde_json::from_slice(&bytes)?)
}
pub(super) async fn serve(mut s: TcpStream, root: &Path, own: &str) -> Result<()> {
    // The first card is PUBLIC. The TLS handshake must prove possession before
    // accepting any control message. No root certificate-store changes.
    let n = s.read_u16().await? as usize;
    if !(5..=2048).contains(&n) {
        return Err("Invalid identity length".into());
    }
    let mut raw = vec![0; n];
    s.read_exact(&mut raw).await?;
    let public = std::str::from_utf8(&raw)?;
    let cert = offer::cert(public)?;
    let sender = app::fingerprint(&cert);
    let (_, mut config, expected) = app::tls_for(root, cert)?;
    config.alpn_protocols = vec![ALPN.to_vec()];
    let addr = s.peer_addr()?;
    let mut tls = tokio_rustls::TlsAcceptor::from(Arc::new(config))
        .accept(s)
        .await?;
    let info = tls.get_ref().1;
    if info.alpn_protocol() != Some(ALPN)
        || info.peer_certificates().and_then(|v| v.first()) != Some(&expected)
    {
        return Err("Control identity mismatch".into());
    }
    let req = read(&mut tls).await?;
    let response = (|| -> Result<Value> {
        match field(&req, "op")? {
            "submit" => {
                let mut v = req["offer"].clone();
                check(&v)?;
                if v["sender"] != sender || v["target"] != own || v["mode"] != "connect" {
                    return Err("Wrong direct offer identity".into());
                }
                v["address"] = json!(SocketAddr::new(addr.ip(), 45843).to_string());
                v["code"] = json!(offer::code(&sender, own, field(&v, "session")?)?);
                v["direct"] = json!(true);
                insert(own, v, false)?;
                Ok(json!({"accepted_for_review":true}))
            }
            "ready" => {
                let mut b = BOX.lock().map_err(|_| "Offer mailbox unavailable")?;
                prune(&mut b);
                let found = b.iter().find(|e| {
                    e.own == own
                        && !e.outgoing
                        && e.value["sender"] == sender
                        && e.value["session"] == req["session"]
                });
                Ok(json!({"address":found.and_then(|e|e.ready.clone())}))
            }
            "poll" => {
                let mut b = BOX.lock().map_err(|_| "Offer mailbox unavailable")?;
                prune(&mut b);
                let found: Vec<Value> = b
                    .iter()
                    .filter(|e| e.own == own && e.outgoing && e.value["target"] == sender)
                    .map(|e| e.value.clone())
                    .collect();
                Ok(json!({"offers":found}))
            }
            _ => Err("Unknown control request".into()),
        }
    })();
    let reply = match response {
        Ok(v) => json!({"ok":true,"data":v}),
        Err(e) => json!({"ok":false,"error":e.to_string()}),
    };
    write(&mut tls, &reply).await?;
    tls.shutdown().await?;
    Ok(())
}
pub(super) async fn call(
    root: &Path,
    remote: CertificateDer<'static>,
    address: &str,
    request: &Value,
) -> Result<Value> {
    let a: SocketAddr = address.parse()?;
    if !matches!(a.ip(),IpAddr::V4(ip) if super::discovery::on_local_subnet(ip))
        || a.port() != 45843
    {
        return Err("Control endpoint is not local".into());
    }
    let (local, _) = app::identity(root)?;
    let public = app::card(&local);
    let (mut config, _, expected) = app::tls_for(root, remote)?;
    config.alpn_protocols = vec![ALPN.to_vec()];
    tokio::time::timeout(Duration::from_secs(3), async {
        let mut s = TcpStream::connect(a).await?;
        s.write_all(MAGIC).await?;
        s.write_u16(public.len() as u16).await?;
        s.write_all(public.as_bytes()).await?;
        s.flush().await?;
        let mut tls = tokio_rustls::TlsConnector::from(Arc::new(config))
            .connect(ServerName::try_from("localhost")?, s)
            .await?;
        let info = tls.get_ref().1;
        if info.alpn_protocol() != Some(ALPN)
            || info.peer_certificates().and_then(|v| v.first()) != Some(&expected)
        {
            return Err("Control identity mismatch".into());
        }
        write(&mut tls, request).await?;
        let response = read(&mut tls).await?;
        if response["ok"] != true {
            return Err(response["error"]
                .as_str()
                .unwrap_or("Peer rejected control request")
                .to_owned()
                .into());
        }
        Ok(response["data"].clone())
    })
    .await?
}
pub(super) async fn poll(root: &Path, own: &str, peers: &Value) -> Result<Vec<Value>> {
    let peers = peers.as_array().ok_or("Invalid peer list")?;
    let mut tasks = tokio::task::JoinSet::new();
    for peer in peers.iter().take(8) {
        if peer["control"] != true {
            continue;
        }
        let Ok(cert) = offer::cert(peer["card"].as_str().unwrap_or("")) else {
            continue;
        };
        let id = app::fingerprint(&cert);
        if peer["id"] != id || id == own {
            continue;
        }
        let Some(addr) = peer["addresses"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_str)
        else {
            continue;
        };
        let addr = addr.to_owned();
        let root = root.to_owned();
        tasks.spawn(async move {
            let v = call(&root, cert, &addr, &json!({"op":"poll"})).await?;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>((id, addr, v))
        });
    }
    let mut result = Vec::new();
    while let Some(item) = tasks.join_next().await {
        if let Ok(Ok((id, addr, data))) = item
            && let Some(rows) = data["offers"].as_array()
        {
            for v in rows.iter().take(1) {
                if check(v).is_err()
                    || v["sender"] != id
                    || v["target"] != own
                    || v["mode"] != "listen"
                    || v["direct"] != true
                {
                    continue;
                }
                // Route the transfer to the authenticated control peer's address, not a third host.
                let Ok(a) = addr.parse::<SocketAddr>() else {
                    continue;
                };
                let Ok(endpoint) = field(v, "address").and_then(|s| Ok(s.parse::<SocketAddr>()?))
                else {
                    continue;
                };
                if endpoint.ip() != a.ip() || endpoint.port() < 1024 {
                    continue;
                }
                if v["code"].as_str() != offer::code(&id, own, field(v, "session")?).ok().as_deref()
                {
                    continue;
                }
                result.push(v.clone());
            }
        }
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bad_control_offer_rejected() {
        assert!(check(&json!({"session":"bad"})).is_err());
    }
}
