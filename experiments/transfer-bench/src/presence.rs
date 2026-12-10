//! LAN presence: public identity and bounded authenticated control messages; never file payload.
use super::Result;
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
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
const PER_ADDRESS_CONTROL_LIMIT: usize = 2;
type AddressCounts = Arc<Mutex<BTreeMap<std::net::IpAddr,usize>>>;
struct AddressSlot {
    counts: AddressCounts,
    ip: std::net::IpAddr,
}
impl AddressSlot {
    fn try_acquire(counts:&AddressCounts,ip:std::net::IpAddr)->Option<Self>{
        let mut rows=counts.lock().ok()?;
        let active=rows.entry(ip).or_default();
        if *active>=PER_ADDRESS_CONTROL_LIMIT{return None;}
        *active+=1;
        Some(Self{counts:counts.clone(),ip})
    }
}
impl Drop for AddressSlot {
    fn drop(&mut self){
        if let Ok(mut rows)=self.counts.lock()
            && let Some(active)=rows.get_mut(&self.ip) {
            *active-=1;
            if *active==0 {rows.remove(&self.ip);}
        }
    }
}
const MAGIC: &[u8; 8] = b"SNID0001";
static ACTIVE: Mutex<Option<Presence>> = Mutex::new(None);
#[derive(Debug, PartialEq, Eq)]
struct PresenceConfig {
    id: String,
    name: String,
    addresses: Vec<String>,
    port: u16,
}
impl PresenceConfig {
    fn new(id: &str, name: &str, mut addresses: Vec<String>) -> Self {
        addresses.sort_unstable();
        addresses.dedup();
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            addresses,
            port: crate::config::DEFAULT_CONTROL_PORT,
        }
    }
}
struct Presence {
    daemon: ServiceDaemon,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
    config: PresenceConfig,
    routes: Vec<String>,
    browse_events: mdns_sd::Receiver<ServiceEvent>,
    browse_rows: BTreeMap<String, Value>,
    browse_names: BTreeMap<String, String>,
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
pub(super) fn start(root: &std::path::Path, id: &str, card: &str, name: &str, requested_port: u16) -> Result<()> {
    if !valid_id(id) || !safe_name(name) || card.len() > MAX_CARD {
        return Err("invalid local identity".into());
    }
    let mut active = ACTIVE.lock().map_err(|_| "presence lock failed")?;
    if requested_port < 1024 { return Err("Invalid control port".into()); }
    let mut config = PresenceConfig::new(id, name, super::discovery::local_addresses()?);
    config.port = requested_port;
    // A matching name and certificate are not enough after an adapter or Wi-Fi change.
    if active.as_ref().is_some_and(|p| p.config == config) {
        return Ok(());
    }
    *active = None;
    let mut listeners = Vec::new();
    let mut advertised = Vec::new();
    let mut port = config.port;
    for raw in &config.addresses {
        let ip: Ipv4Addr = raw.parse()?;
        if let Ok(l) = TcpListener::bind((ip, port)) {
            l.set_nonblocking(true)?;
            port = l.local_addr()?.port();
            listeners.push(l);
            advertised.push(raw.as_str());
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
    let browse_events=daemon.browse(KIND)?;
    let routes:Vec<String>=advertised.iter().map(|a|a.to_string()).collect();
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
        // The global semaphore bounds this map too: acquire it before an
        // address slot. Dropping or cancelling a task removes its entry.
        let addresses:AddressCounts=Arc::new(Mutex::new(BTreeMap::new()));
        while !flag.load(Ordering::Acquire) {
            for listener in &listeners {
                if flag.load(Ordering::Acquire) {
                    break;
                }
                if let Ok((s, remote)) = listener.accept()
                    && matches!(remote.ip(),std::net::IpAddr::V4(ip) if super::discovery::on_local_subnet(ip))
                    && let Ok(slot) = slots.clone().try_acquire_owned()
                    && let Some(address_slot)=AddressSlot::try_acquire(&addresses,remote.ip())
                {
                    let public = public.clone();
                    let root = root.clone();
                    let own = own.clone();
                    runtime.spawn(async move {
                        let _slot = slot;
                        let _address_slot=address_slot;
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
        config,
        routes,
        browse_events,
        browse_rows: BTreeMap::new(),
        browse_names: BTreeMap::new(),
    });
    Ok(())
}
// Only visible devices may introduce their own public presence to discovered peers.
pub(super) fn introduction(own:&str)->Option<Value>{
    let active=ACTIVE.lock().ok()?;
    let p=active.as_ref().filter(|p|p.config.id==own)?;
    Some(json!({"name":p.config.name,"port":p.config.port,"platform":if cfg!(target_os="android"){"phone"}else{"desktop"}}))
}
pub(super) fn qr_routes(own:&str)->Result<(u16,Vec<String>)>{
    let active=ACTIVE.lock().map_err(|_|"presence lock failed")?;
    let p=active.as_ref().filter(|p|p.config.id==own).ok_or("Enable nearby visibility before showing a live QR code")?;
    Ok((p.config.port,p.routes.iter().take(8).cloned().collect()))
}
pub(super) fn stop() -> Result<()> {
    let mut active = ACTIVE.lock().map_err(|_| "presence lock failed")?;
    if let Some(p) = active.as_ref() {
        super::control::clear(&p.config.id);
    }
    *active = None;
    Ok(())
}
fn bounded_candidates(previous: Option<&Value>, incoming: Vec<SocketAddr>) -> Vec<String> {
    // All prior addresses were validated on entry to this scan. Keep additional
    // interfaces seen in subsequent advertisements instead of overwriting them.
    let mut addresses: BTreeSet<SocketAddr> = incoming.into_iter().collect();
    if let Some(old) = previous.and_then(|row| row["addresses"].as_array()) {
        addresses.extend(
            old.iter()
                .filter_map(Value::as_str)
                .filter_map(|s| s.parse::<SocketAddr>().ok()),
        );
    }
    addresses
        .into_iter()
        .take(8)
        .map(|a| a.to_string())
        .collect()
}
fn apply_browse_event(ev:ServiceEvent, own:&str, rows:&mut BTreeMap<String,Value>, names:&mut BTreeMap<String,String>){
    match ev {
        ServiceEvent::ServiceRemoved(_,name)=>{
            if let Some(id)=names.remove(&name.to_ascii_lowercase()){rows.remove(&id);}
        }
        ServiceEvent::ServiceResolved(s)=>{
                let id = s.get_property_val_str("id").unwrap_or("");
                let name = s.get_property_val_str("name").unwrap_or("");
                if s.get_property_val_str("v") != Some("1")
                    || !valid_id(id)
                    || id == own
                    || !safe_name(name)
                    || s.get_port() < 1024
                {
                    return;
                }
                let addresses: Vec<SocketAddr> = s
                    .get_addresses_v4()
                    .into_iter()
                    .filter(|ip| super::discovery::on_local_subnet(*ip))
                    .map(|ip| SocketAddr::from((ip, s.get_port())))
                    .collect();
                if !addresses.is_empty() && (rows.len() < 16 || rows.contains_key(id)) {
                    let count = s
                        .get_property_val_str("parts")
                        .and_then(|v| v.parse::<usize>().ok())
                        .unwrap_or(0);
                    if !(1..=12).contains(&count) {
                        return;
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
                        return;
                    }
                    let Some(encoded) = public.strip_prefix("SN1:") else {
                        return;
                    };
                    let Ok(der) = super::app_session::unhex(encoded) else {
                        return;
                    };
                    if blake3::hash(&der).to_hex().as_str() != id {
                        return;
                    }
                    let addresses = bounded_candidates(rows.get(id), addresses);
                    names.retain(|_,existing|existing!=id);
                    names.insert(s.get_fullname().to_ascii_lowercase(),id.to_owned());
                    rows.insert(
                        id.to_owned(),
                        json!({"id":id,"name":name,"addresses":addresses,"card":public,"control":s.get_property_val_str("control")==Some("1"),"platform":if s.get_property_val_str("platform")==Some("phone"){"phone"}else{"desktop"}}),
                    );
                }
        }
        _=>{}
    }
}
pub(super) fn browse(own: &str) -> Result<Vec<Value>> {
    // While advertising, share the same mDNS socket/daemon instead of racing
    // multiple short-lived browsers for multicast replies. Hidden mode retains
    // the bounded one-shot path and does not advertise.
    {
        let mut active=ACTIVE.lock().map_err(|_|"presence lock failed")?;
        if let Some(p)=active.as_mut().filter(|p|p.config.id==own){
            for _ in 0..256 {
                match p.browse_events.try_recv(){
                    Ok(event)=>apply_browse_event(event,own,&mut p.browse_rows,&mut p.browse_names),
                    Err(mdns_sd::TryRecvError::Empty)=>break,
                    Err(mdns_sd::TryRecvError::Disconnected)=>return Err("Nearby browser disconnected".into()),
                }
            }
            let mut result=Vec::new();
            for row in p.browse_rows.values(){
                let mut row=row.clone();
                if let Some(routes)=row["addresses"].as_array_mut(){
                    routes.retain(|r|r.as_str().is_some_and(|s|endpoint(s).is_ok()));
                    if !routes.is_empty(){result.push(row);}
                }
            }
            for row in super::control::introduced_devices(own) {
                let Some(id)=row["id"].as_str() else{continue};
                let Some(route)=row["addresses"][0].as_str() else{continue};
                if endpoint(route).is_err(){continue;}
                if let Some(existing)=result.iter_mut().find(|r|r["id"].as_str()==Some(id)){
                    // Prioritize the live authenticated source address.
                    let mut routes=bounded_candidates(Some(existing),vec![route.parse()?]);
                    routes.retain(|r|r!=route&&endpoint(r).is_ok());
                    routes.insert(0,route.to_owned());routes.truncate(8);
                    let mut fresh=row;fresh["addresses"]=json!(routes);*existing=fresh;
                }else if result.len()<16 {result.push(row);}
            }
            return Ok(result);
        }
    }
    let d = ServiceDaemon::new()?;
    let result = (|| -> Result<Vec<Value>> {
        let events = d.browse(KIND)?;
        // Keep a bounded full scan window. Ending immediately after the first
        // peer can starve other devices that respond later on the same LAN.
        let end = Instant::now() + Duration::from_millis(1800);
        let mut rows: BTreeMap<String, Value> = BTreeMap::new();
        let mut names=BTreeMap::new();
        while Instant::now() < end {
            let Ok(ev) = events.recv_timeout(end.saturating_duration_since(Instant::now())) else {
                break;
            };
            apply_browse_event(ev,own,&mut rows,&mut names);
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
    fn presence_rebinds_when_local_interfaces_change() {
        let a = PresenceConfig::new("id", "PC", vec!["192.168.0.2".into(), "10.0.0.2".into()]);
        let same = PresenceConfig::new(
            "id",
            "PC",
            vec!["10.0.0.2".into(), "192.168.0.2".into(), "10.0.0.2".into()],
        );
        assert_eq!(a, same);
        assert_ne!(a, PresenceConfig::new("id", "PC", vec!["10.0.0.2".into()]));
        assert_ne!(
            a,
            PresenceConfig::new("id", "PC", vec!["10.0.0.3".into(), "192.168.0.2".into()])
        );
        assert_ne!(a, PresenceConfig::new("id", "Renamed", a.addresses.clone()));
        assert_ne!(a, PresenceConfig::new("new-id", "PC", a.addresses.clone()));
    }
    #[test]
    fn discovery_preserves_distinct_bounded_candidate_addresses() {
        let previous = json!({"addresses":["192.168.0.10:45843","192.168.0.11:45843"]});
        let incoming = vec![
            "192.168.0.11:45843".parse().unwrap(),
            "192.168.0.12:45843".parse().unwrap(),
        ];
        assert_eq!(
            bounded_candidates(Some(&previous), incoming),
            vec![
                "192.168.0.10:45843",
                "192.168.0.11:45843",
                "192.168.0.12:45843"
            ]
        );
        let many = (1..=16)
            .map(|i| format!("192.168.0.{i}:45843").parse().unwrap())
            .collect();
        assert_eq!(bounded_candidates(None, many).len(), 8);
    }
    #[test]
    fn control_slots_are_fair_and_released() {
        let counts:AddressCounts=Arc::new(Mutex::new(BTreeMap::new()));
        let a="192.168.0.2".parse().unwrap();
        let b="192.168.0.3".parse().unwrap();
        let one=AddressSlot::try_acquire(&counts,a).unwrap();
        let two=AddressSlot::try_acquire(&counts,a).unwrap();
        assert!(AddressSlot::try_acquire(&counts,a).is_none());
        let other=AddressSlot::try_acquire(&counts,b).unwrap();
        drop(one);
        let replacement=AddressSlot::try_acquire(&counts,a).unwrap();
        drop(replacement);drop(two);drop(other);
        assert!(counts.lock().unwrap().is_empty());
    }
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
