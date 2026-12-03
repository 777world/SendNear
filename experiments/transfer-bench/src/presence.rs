//! LAN presence: public identity and bounded authenticated control messages; never file payload.
use super::Result;
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
const KIND: &str = "_sendnear-device._tcp.local.";
const MAX_CARD: usize = 2048;
const MAGIC: &[u8; 8] = b"SNID0001";
static ACTIVE: Mutex<Option<Presence>> = Mutex::new(None);
struct Presence {
    daemon: ServiceDaemon,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
    id: String,
    name: String,
}
impl Drop for Presence {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
        if let Ok(rx) = self.daemon.shutdown() {
            let _ = rx.recv_timeout(Duration::from_millis(500));
        }
    }
}
fn safe_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
fn valid_id(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn endpoint(s: &str) -> Result<SocketAddr> {
    let a: SocketAddr = s.parse()?;
    if !matches!(a.ip(),std::net::IpAddr::V4(ip) if super::discovery::on_local_subnet(ip))
        || a.port() < 1024
    {
        return Err("invalid local device address".into());
    }
    Ok(a)
}
#[allow(dead_code)]
fn legacy_serve(mut socket: TcpStream, card: &str) -> std::io::Result<()> {
    socket.set_read_timeout(Some(Duration::from_millis(250)))?;
    socket.set_write_timeout(Some(Duration::from_millis(250)))?;
    // Single bounded request; do not wait indefinitely for byte-by-byte clients.
    let deadline = Instant::now() + Duration::from_millis(500);
    let mut msg = [0; 8];
    let mut n = 0;
    while n < msg.len() {
        if Instant::now() >= deadline {
            return Ok(());
        }
        let got = socket.read(&mut msg[n..])?;
        if got == 0 {
            return Ok(());
        }
        n += got;
    }
    if &msg != MAGIC {
        return Ok(());
    }
    let mut response = (card.len() as u32).to_be_bytes().to_vec();
    response.extend_from_slice(card.as_bytes());
    socket.write_all(&response)
}
async fn serve(socket: TcpStream, card: &str, root: &std::path::Path, own: &str) -> Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    socket.set_nonblocking(true)?;
    let mut s = tokio::net::TcpStream::from_std(socket)?;
    tokio::time::timeout(Duration::from_secs(3), async {
        let mut magic = [0u8; 8];
        s.read_exact(&mut magic).await?;
        if &magic == MAGIC {
            s.write_u32(card.len() as u32).await?;
            s.write_all(card.as_bytes()).await?;
            s.flush().await?;
        } else if &magic == super::control::MAGIC {
            super::control::serve(s, root, own).await?;
        }
        Ok(())
    })
    .await?
}
pub(super) fn start(root: &std::path::Path, id: &str, card: &str, name: &str) -> Result<()> {
    if !valid_id(id) || !safe_name(name) || card.len() > MAX_CARD {
        return Err("invalid local identity".into());
    }
    let mut active = ACTIVE.lock().map_err(|_| "presence lock failed")?;
    if active
        .as_ref()
        .is_some_and(|p| p.id == id && p.name == name)
    {
        return Ok(());
    }
    *active = None;
    let ips = super::discovery::local_addresses()?;
    let mut listeners = Vec::new();
    let mut advertised = Vec::new();
    let mut port = 45843;
    for raw in ips {
        let ip: Ipv4Addr = raw.parse()?;
        if let Ok(l) = TcpListener::bind((ip, port)) {
            l.set_nonblocking(true)?;
            port = l.local_addr()?.port();
            listeners.push(l);
            advertised.push(raw);
        }
    }
    if listeners.is_empty() {
        return Err("No local Wi-Fi or Ethernet address".into());
    }
    let daemon = ServiceDaemon::new()?;
    // Include the public certificate in small TXT properties so an inbound
    // firewall does not force a separate identity-fetch connection.
    let mut props = vec![
        ("v".to_owned(), "1".to_owned()),
        ("control".to_owned(), "1".to_owned()),
        (
            "platform".to_owned(),
            if cfg!(target_os = "android") {
                "phone"
            } else {
                "desktop"
            }
            .to_owned(),
        ),
        ("id".to_owned(), id.to_owned()),
        ("name".to_owned(), name.to_owned()),
    ];
    for (i, part) in card.as_bytes().chunks(180).enumerate() {
        props.push((format!("c{i}"), std::str::from_utf8(part)?.to_owned()));
    }
    props.push(("parts".to_owned(), card.len().div_ceil(180).to_string()));
    let props: Vec<(&str, &str)> = props
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let info = ServiceInfo::new(
        KIND,
        &format!("SendNear-{}", &id[..16]),
        &format!("sendnear-id-{}.local.", &id[..24]),
        advertised.join(","),
        port,
        &props[..],
    )?;
    if let Err(e) = daemon.register(info) {
        let _ = daemon.shutdown();
        return Err(e.into());
    }
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let public = card.to_owned();
    let root = root.to_owned();
    let own = id.to_owned();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let worker = thread::spawn(move || {
        let slots = Arc::new(tokio::sync::Semaphore::new(8));
        while !flag.load(Ordering::Acquire) {
            for listener in &listeners {
                if flag.load(Ordering::Acquire) {
                    break;
                }
                if let Ok((s, remote)) = listener.accept()
                    && matches!(remote.ip(),std::net::IpAddr::V4(ip) if super::discovery::on_local_subnet(ip))
                    && let Ok(slot) = slots.clone().try_acquire_owned()
                {
                    let public = public.clone();
                    let root = root.clone();
                    let own = own.clone();
                    runtime.spawn(async move {
                        let _slot = slot;
                        let _ = serve(s, &public, &root, &own).await;
                    });
                }
            }
            runtime.block_on(async { tokio::time::sleep(Duration::from_millis(25)).await });
        }
    });
    *active = Some(Presence {
        daemon,
        stop,
        worker: Some(worker),
        id: id.to_owned(),
        name: name.to_owned(),
    });
    Ok(())
}
pub(super) fn stop() -> Result<()> {
    let mut active = ACTIVE.lock().map_err(|_| "presence lock failed")?;
    if let Some(p) = active.as_ref() {
        super::control::clear(&p.id);
    }
    *active = None;
    Ok(())
}
pub(super) fn browse(own: &str) -> Result<Vec<Value>> {
    let d = ServiceDaemon::new()?;
    let result = (|| -> Result<Vec<Value>> {
        let events = d.browse(KIND)?;
        let hard_end = Instant::now() + Duration::from_millis(1800);
        let mut end = hard_end;
        let mut rows = BTreeMap::new();
        while Instant::now() < end {
            let Ok(ev) = events.recv_timeout(end.saturating_duration_since(Instant::now())) else {
                break;
            };
            if let ServiceEvent::ServiceResolved(s) = ev {
                let id = s.get_property_val_str("id").unwrap_or("");
                let name = s.get_property_val_str("name").unwrap_or("");
                if s.get_property_val_str("v") != Some("1")
                    || !valid_id(id)
                    || id == own
                    || !safe_name(name)
                    || s.get_port() < 1024
                {
                    continue;
                }
                let addresses: Vec<String> = s
                    .get_addresses_v4()
                    .into_iter()
                    .filter(|ip| super::discovery::on_local_subnet(*ip))
                    .take(8)
                    .map(|ip| SocketAddr::from((ip, s.get_port())).to_string())
                    .collect();
                if !addresses.is_empty() && (rows.len() < 16 || rows.contains_key(id)) {
                    let count = s
                        .get_property_val_str("parts")
                        .and_then(|v| v.parse::<usize>().ok())
                        .unwrap_or(0);
                    if !(1..=12).contains(&count) {
                        continue;
                    }
                    let mut public = String::new();
                    for i in 0..count {
                        let Some(part) = s.get_property_val_str(&format!("c{i}")) else {
                            public.clear();
                            break;
                        };
                        if part.len() > 180 {
                            public.clear();
                            break;
                        }
                        public.push_str(part);
                    }
                    if public.len() > MAX_CARD {
                        continue;
                    }
                    let Some(encoded) = public.strip_prefix("SN1:") else {
                        continue;
                    };
                    let Ok(der) = super::app_session::unhex(encoded) else {
                        continue;
                    };
                    if blake3::hash(&der).to_hex().as_str() != id {
                        continue;
                    }
                    let is_new = !rows.contains_key(id);
                    rows.insert(
                        id.to_owned(),
                        json!({"id":id,"name":name,"addresses":addresses,"card":public,"control":s.get_property_val_str("control")==Some("1"),"platform":if s.get_property_val_str("platform")==Some("phone"){"phone"}else{"desktop"}}),
                    );
                    if is_new {
                        end = hard_end.min(Instant::now() + Duration::from_millis(300));
                    }
                }
            }
        }
        let _ = d.stop_browse(KIND);
        Ok(rows.into_values().collect())
    })();
    if let Ok(rx) = d.shutdown() {
        let _ = rx.recv_timeout(Duration::from_millis(500));
    }
    result
}
pub(super) fn fetch(address: &str, expected: &str) -> Result<String> {
    if !expected.is_empty() && !valid_id(expected) {
        return Err("invalid identity".into());
    }
    let addr = endpoint(address)?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(900))?;
    s.set_read_timeout(Some(Duration::from_millis(500)))?;
    s.set_write_timeout(Some(Duration::from_millis(500)))?;
    s.write_all(MAGIC)?;
    let mut length = [0; 4];
    s.read_exact(&mut length)?;
    let len = u32::from_be_bytes(length) as usize;
    if !(5..=MAX_CARD).contains(&len) {
        return Err("invalid identity response".into());
    }
    let mut buf = vec![0; len];
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut n = 0;
    while n < len {
        if Instant::now() >= deadline {
            return Err("identity response timed out".into());
        }
        let got = s.read(&mut buf[n..])?;
        if got == 0 {
            return Err("incomplete identity".into());
        }
        n += got;
    }
    let card = String::from_utf8(buf)?;
    let der = super::app_session::unhex(card.strip_prefix("SN1:").ok_or("invalid certificate")?)?;
    if !expected.is_empty() && blake3::hash(&der).to_hex().as_str() != expected {
        return Err("Device identity changed; refresh nearby devices".into());
    }
    Ok(card)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn input_bounds() {
        assert!(!safe_name("a\n"));
        assert!(!safe_name(&"x".repeat(65)));
        assert!(!valid_id(&"g".repeat(64)));
        assert!(endpoint("8.8.8.8:12345").is_err());
        assert!(endpoint("127.0.0.1:12345").is_err());
        assert!(endpoint("192.168.0.2:80").is_err());
    }
}
