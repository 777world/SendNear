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
// A TLS-authenticated introduction is a nearby-device hint, never saved trust.
struct Introduction { own:String, id:String, row:Value, expires:Instant }
static INTRODUCTIONS: Mutex<Vec<Introduction>>=Mutex::new(Vec::new());
fn introduction_row(own:&str,sender:&str,public:&str,addr:SocketAddr,meta:&Value)->Result<Value>{
    let name=field(meta,"name")?;
    let port=meta["port"].as_u64().and_then(|n|u16::try_from(n).ok()).filter(|p|*p>=1024).ok_or("Invalid introduction port")?;
    let platform=match meta["platform"].as_str(){Some("phone")=>"phone",Some("desktop")=>"desktop",_=>return Err("Invalid platform".into())};
    if sender==own||!offer::safe_name(name)||!matches!(addr.ip(),IpAddr::V4(ip) if super::discovery::on_local_subnet(ip)){return Err("Invalid local introduction".into());}
    Ok(json!({"id":sender,"name":name,"card":public,"addresses":[SocketAddr::new(addr.ip(),port).to_string()],"control":true,"platform":platform}))
}
fn remember_introduction(own:&str,sender:&str,public:&str,addr:SocketAddr,meta:&Value)->Result<()>{
    let row=introduction_row(own,sender,public,addr,meta)?;
    let mut rows=INTRODUCTIONS.lock().map_err(|_|"Discovery cache unavailable")?;
    let now=Instant::now();
    rows.retain(|r|r.expires>now&&!(r.own==own&&r.id==sender));
    if rows.len()<16{rows.push(Introduction{own:own.into(),id:sender.into(),row,expires:now+Duration::from_secs(12)});}
    Ok(())
}
pub(super) fn introduced_devices(own:&str)->Vec<Value>{
    let Ok(mut rows)=INTRODUCTIONS.lock() else{return Vec::new()};
    rows.retain(|r|r.expires>Instant::now());
    rows.iter().filter(|r|r.own==own).map(|r|r.row.clone()).collect()
}
// A short-lived QR rendezvous grants no persistent trust or file authorization.
struct QrSession { own:String, token:String, name:String, expires:Instant, peer:Option<Value>, receive_next:bool }
struct QrGrant { own:String, sender:String, expires:Instant }
static QR_GRANTS:Mutex<Vec<QrGrant>>=Mutex::new(Vec::new());
fn grant_qr(own:&str,sender:&str)->Result<()>{
    let mut grants=QR_GRANTS.lock().map_err(|_|"QR authorization unavailable")?;
    let now=Instant::now();grants.retain(|g|g.expires>now&&g.own!=own);
    if grants.len()>=8{return Err("Too many QR authorizations".into());}
    grants.push(QrGrant{own:own.into(),sender:sender.into(),expires:now+Duration::from_secs(120)});Ok(())
}
pub(super) fn qr_receive_peer(own:&str)->Option<String>{
    let mut grants=QR_GRANTS.lock().ok()?;grants.retain(|g|g.expires>Instant::now());
    grants.iter().find(|g|g.own==own).map(|g|g.sender.clone())
}
pub(super) fn consume_qr(own:&str,sender:&str,v:&Value)->Result<()>{
    if v["direct"]!=true||!v["bytes"].as_u64().is_some_and(|n|n<=1024*1024*1024){return Err("QR receive requires a direct batch up to 1 GiB".into());}
    // Only a matching, authenticated mailbox entry may consume the one-shot grant.
    {let mut b=BOX.lock().map_err(|_|"Offer mailbox unavailable")?;prune(&mut b);
    if !b.iter().any(|e|e.own==own&&!e.outgoing&&e.ready.is_none()&&e.value==*v){return Err("No matching authenticated offer".into());}}
    let mut grants=QR_GRANTS.lock().map_err(|_|"QR authorization unavailable")?;
    let now=Instant::now();grants.retain(|g|g.expires>now);
    let pos=grants.iter().position(|g|g.own==own&&g.sender==sender).ok_or("QR receive authorization expired or used")?;
    grants.remove(pos);Ok(())
}
static QR: Mutex<Vec<QrSession>> = Mutex::new(Vec::new());
fn qr_prune(rows:&mut Vec<QrSession>){let now=Instant::now();rows.retain(|r|r.expires>now);}
pub(super) fn qr_open(own:&str,name:&str,receive_next:bool)->Result<String>{
    if !offer::safe_name(name){return Err("Invalid device name".into());}
    let token=app::nonce()?;let mut rows=QR.lock().map_err(|_|"QR unavailable")?;qr_prune(&mut rows);
    rows.retain(|r|r.own!=own);if rows.len()>=8{return Err("Too many QR sessions".into());}
    rows.push(QrSession{own:own.into(),token:token.clone(),name:name.into(),expires:Instant::now()+Duration::from_secs(120),peer:None,receive_next});Ok(token)
}
pub(super) fn qr_status(own:&str,token:&str)->Result<Value>{
    let mut rows=QR.lock().map_err(|_|"QR unavailable")?;qr_prune(&mut rows);
    let Some(row)=rows.iter().find(|r|r.own==own&&r.token==token) else{return Ok(json!({"state":"expired"}))};
    Ok(match &row.peer{Some(p)=>json!({"state":"connected","device":p}),None=>json!({"state":"waiting"})})
}
pub(super) fn qr_close(own:&str,token:&str)->Result<()>{
    let mut rows=QR.lock().map_err(|_|"QR unavailable")?;rows.retain(|r|r.own!=own||r.token!=token);Ok(())
}
fn qr_hello(own:&str,sender:&str,public:&str,addr:SocketAddr,req:&Value)->Result<Value>{
    let name=field(req,"name")?;let token=field(req,"token")?;
    if !offer::safe_name(name)||sender==own{return Err("Invalid QR device".into());}
    let port=req["port"].as_u64().and_then(|v|u16::try_from(v).ok()).filter(|v|*v>=1024).ok_or("Invalid QR port")?;
    let platform=match req["platform"].as_str(){Some("phone")=>"phone",Some("desktop")=>"desktop",_=>return Err("Invalid device platform".into())};
    let mut rows=QR.lock().map_err(|_|"QR unavailable")?;qr_prune(&mut rows);
    let row=rows.iter_mut().find(|r|r.own==own&&r.token==token).ok_or("QR code expired or closed; open a new code")?;
    if let Some(peer)=&row.peer{if peer["id"]!=sender{return Err("QR code already used".into());}}
    else if row.receive_next{grant_qr(own,sender)?;}
    row.peer=Some(json!({"id":sender,"name":name,"card":public,"addresses":[SocketAddr::new(addr.ip(),port).to_string()],"control":true,"platform":platform}));
    Ok(json!({"name":row.name,"platform":if cfg!(target_os="android"){"phone"}else{"desktop"}}))
}
pub(super) async fn qr_connect(root:&Path,own:&str,req:&Value)->Result<Value>{
    let raw=field(req,"code")?;if raw.len()>2300{return Err("QR code too large".into());}
    let mut parts=raw.splitn(5,':');
    if parts.next()!=Some("SN2"){return Err("Open a new live SendNear QR code".into());}
    let token=parts.next().ok_or("Missing QR token")?;
    if token.len()!=32||!token.bytes().all(|b|b.is_ascii_hexdigit()){return Err("Invalid QR token".into());}
    let port:u16=parts.next().ok_or("Missing QR port")?.parse()?;if port<1024{return Err("Invalid QR port".into());}
    let ips=parts.next().ok_or("Missing QR routes")?;
    let der=base64::Engine::decode(&base64::engine::general_purpose::URL_SAFE_NO_PAD,parts.next().ok_or("Missing QR identity")?)?;
    let public=app::card(&CertificateDer::from(der));
    let remote=offer::cert(&public)?;let id=app::fingerprint(&remote);if id==own{return Err("This is your own device".into());}
    let name=field(req,"name")?;if !offer::safe_name(name){return Err("Invalid device name".into());}
    let own_port=req["port"].as_u64().and_then(|v|u16::try_from(v).ok()).filter(|v|*v>=1024).ok_or("Invalid local port")?;
    let hello=json!({"op":"qr_hello","token":token,"name":name,"port":own_port,"platform":if cfg!(target_os="android"){"phone"}else{"desktop"}});
    let mut jobs=tokio::task::JoinSet::new();
    for raw_ip in ips.split(',').take(8){
        let Ok(ip)=raw_ip.parse::<std::net::Ipv4Addr>() else{continue};
        if !super::discovery::on_local_subnet(ip){continue}
        let endpoint=SocketAddr::from((ip,port)).to_string();let cert=remote.clone();let root=root.to_owned();let hello=hello.clone();
        jobs.spawn(async move{let reply=call(&root,cert,&endpoint,&hello).await; (endpoint,reply)});
    }
    let mut error="No reachable local route. Connect both devices to the same Wi-Fi.".to_owned();
    while let Some(result)=jobs.join_next().await{if let Ok((endpoint,reply))=result{match reply{
        Ok(v)=>{let name=field(&v,"name")?;if !offer::safe_name(name){return Err("Invalid remote name".into());}
        if req["receive_next"]==true{grant_qr(own,&id)?;}
        return Ok(json!({"device":{"id":id,"name":name,"card":public,"addresses":[endpoint],"control":true,"platform":v["platform"]}}));}
        Err(e)=>error=e.to_string()
    }}}
    Err(error.into())
}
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
    if v.get("granular").is_some() {
        #[cfg(any(windows,target_os="android"))]
        crate::granular_offer::check_offer(v)?;
        #[cfg(not(any(windows,target_os="android")))]
        return Err("Granular offers unsupported".into());
    }
    let (session, sender, target) = key(v);
    let _ = offer::code(sender, target, session)?;
    if !offer::safe_name(field(v, "name")?)
        || !matches!(v["mode"].as_str(), Some("listen" | "connect"))
        || !v["count"].as_u64().is_some_and(|n| (1..=crate::domain::manifest::MAX_FILES as u64).contains(&n))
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
    // A single authenticated certificate must not monopolize the pending
    // inbox. Identical retries were already handled idempotently above.
    if !outgoing && b.iter().any(|e| e.own==own && !e.outgoing && e.value["sender"]==v["sender"]) {
        return Err("This sender already has a pending transfer".into());
    }
    // Parallel outgoing offers remain bounded and one per authenticated recipient.
    if outgoing && b.iter().any(|e| e.own==own && e.outgoing && e.value["target"]==v["target"]) {
        return Err("This recipient already has a pending transfer".into());
    }
    let limit = if outgoing { 2 } else { 4 };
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
    sender: String,
    target: String,
    outgoing: bool,
}
impl Guard {
    fn new(own:&str,v:&Value,outgoing:bool)->Result<Self> {
        Ok(Self{own:own.into(),session:field(v,"session")?.into(),
            sender:field(v,"sender")?.into(),target:field(v,"target")?.into(),outgoing})
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        if let Ok(mut b) = BOX.lock() {
            b.retain(|e| e.own != self.own || e.outgoing != self.outgoing
                || e.value["session"] != self.session || e.value["sender"] != self.sender
                || e.value["target"] != self.target);
        }
    }
}
pub(super) fn outgoing(own: &str, v: Value) -> Result<Guard> {
    insert(own, v.clone(), true)?;
    Guard::new(own,&v,true)
}
pub(super) fn incoming(own: &str) -> Result<Vec<Value>> {
    let mut b = BOX.lock().map_err(|_| "Offer mailbox unavailable")?;
    prune(&mut b);
    Ok(b.iter()
        .filter(|e| e.own == own && !e.outgoing && e.ready.is_none() && e.value.get("granular").is_none())
        .map(|e| e.value.clone())
        .collect())
}
#[cfg(any(windows,target_os="android"))]
pub(super) fn granular_incoming(own:&str)->Result<Vec<Value>>{
    let mut b=BOX.lock().map_err(|_|"Offer mailbox unavailable")?;prune(&mut b);
    Ok(b.iter().filter(|e|e.own==own&&!e.outgoing&&e.ready.is_none()&&e.value.get("granular").is_some()).map(|e|e.value.clone()).collect())
}
#[cfg(any(windows,target_os="android"))]
pub(super) fn clear_granular_pending(own:&str){if let Ok(mut b)=BOX.lock(){b.retain(|e|e.own!=own||e.outgoing||e.ready.is_some()||e.value.get("granular").is_none());}}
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
    Guard::new(own,v,false)
}
pub(super) fn claim_listening(own:&str,v:&Value)->Result<Option<Guard>>{
    let mut b=BOX.lock().map_err(|_|"Offer mailbox unavailable")?;prune(&mut b);
    let Some(entry)=b.iter_mut().find(|e|e.own==own&&!e.outgoing&&key(&e.value)==key(v))else{return Ok(None)};
    if entry.value!=*v||entry.ready.is_some(){return Err("Offer expired or already accepted".into());}
    entry.ready=Some("accepted".into());
    Ok(Some(Guard::new(own,v,false)?))
}
pub(super) fn decline_local(own:&str,v:&Value)->Result<()>{
    let mut b=BOX.lock().map_err(|_|"Offer mailbox unavailable")?;
    b.retain(|e|e.own!=own||e.outgoing||key(&e.value)!=key(v)||e.ready.is_some());Ok(())
}
pub(super) fn clear(own: &str) {
    if let Ok(mut grants)=QR_GRANTS.lock(){grants.retain(|g|g.own!=own);}
    if let Ok(mut rows)=INTRODUCTIONS.lock(){rows.retain(|r|r.own!=own);}
    if let Ok(mut rows)=QR.lock(){rows.retain(|r|r.own!=own);}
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
    s.set_nodelay(true)?;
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
            "qr_hello" => qr_hello(own,&sender,public,addr,&req),
            "device_probe" => Ok(json!({"id":own})),
            #[cfg(any(windows,target_os="android"))]
            "granular_probe" => crate::granular_offer::when_available(root,own,||Ok(json!({"version":2}))),
            #[cfg(any(windows,target_os="android"))]
            "granular_status" | "granular_control" | "granular_page" => crate::granular_offer::remote_request(root,&sender,&req),
            "submit" => {
                let mut v = req["offer"].clone();
                check(&v)?;
                if v["sender"] != sender || v["target"] != own {
                    return Err("Wrong direct offer identity".into());
                }
                let port=if v["mode"]=="listen"{
                    let proposed:SocketAddr=field(&v,"address")?.parse()?;
                    if proposed.port()<1024{return Err("Invalid sender transfer port".into());}
                    proposed.port()
                }else{crate::config::DEFAULT_CONTROL_PORT};
                v["address"] = json!(SocketAddr::new(addr.ip(), port).to_string());
                v["code"] = json!(offer::code(&sender, own, field(&v, "session")?)?);
                v["direct"] = json!(true);
                #[cfg(any(windows,target_os="android"))]
                if v.get("granular").is_some(){return crate::granular_offer::when_available(root,own,||{insert(own,v,false)?;Ok(json!({"accepted_for_review":true}))})}
                insert(own, v, false)?;
                Ok(json!({"accepted_for_review":true}))
            }
            "decline" => {
                let session=field(&req,"session")?;let _=offer::code(own,&sender,session)?;
                let b=BOX.lock().map_err(|_|"Offer mailbox unavailable")?;
                if b.iter().any(|e|e.own==own&&e.outgoing&&e.value["target"]==sender&&e.value["session"]==session){super::progress::reject(root,session,&sender);}
                Ok(json!({"declined":true}))
            }
            "withdraw" => {
                let session=field(&req,"session")?;
                let _=offer::code(&sender,own,session)?;
                let mut b=BOX.lock().map_err(|_|"Offer mailbox unavailable")?;
                b.retain(|e|e.own!=own||e.outgoing||e.value["sender"]!=sender||e.value["session"]!=session||e.ready.is_some());
                Ok(json!({"withdrawn":true}))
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
                Ok(json!({"address":found.and_then(|e|e.ready.clone()),"pending":found.is_some()}))
            }
            "poll" => {
                // This path is reached only after proof of the exact peer certificate.
                // Ignore malformed optional discovery hints; existing offers still poll normally.
                if let Some(meta)=req.get("presence"){let _=remember_introduction(own,&sender,public,addr,meta);}
                let mut b = BOX.lock().map_err(|_| "Offer mailbox unavailable")?;
                prune(&mut b);
                let found: Vec<Value> = b
                    .iter()
                    .filter(|e| e.own == own && e.outgoing && e.value["target"] == sender && e.value.get("granular").is_none())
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
        || a.port() < 1024
    {
        return Err("Control endpoint is not local".into());
    }
    let (local, _) = app::identity(root)?;
    let public = app::card(&local);
    let (mut config, _, expected) = app::tls_for(root, remote)?;
    config.alpn_protocols = vec![ALPN.to_vec()];
    tokio::time::timeout(Duration::from_secs(3), async {
        let mut s = TcpStream::connect(a).await?;
        s.set_nodelay(true)?;
        // Preserve wire bytes while emitting the bounded identity header in one write.
        let mut header = Vec::with_capacity(MAGIC.len() + 2 + public.len());
        header.extend_from_slice(MAGIC);
        header.extend_from_slice(&(public.len() as u16).to_be_bytes());
        header.extend_from_slice(public.as_bytes());
        s.write_all(&header).await?;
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
    let mut poll_request=json!({"op":"poll"});
    if let Some(meta)=super::presence::introduction(own){poll_request["presence"]=meta;}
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
        let poll_request=poll_request.clone();
        tasks.spawn(async move {
            let v = call(&root, cert, &addr, &poll_request).await?;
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
    #[test]
    fn mailbox_per_peer_limit_and_exact_guard_cleanup() {
        let own=app::nonce().unwrap().repeat(2);
        let session=app::nonce().unwrap();
        let make=|id:&str| {
            let cert=rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
            let card=app::card(cert.cert.der());
            let sender=app::fingerprint(cert.cert.der());
            json!({"session":id,"sender":sender,"target":own,"name":"QA peer","mode":"connect","count":1,"bytes":0,"card":card})
        };
        let a=make(&session);
        let b=make(&session); // Same session token, different authenticated certificate.
        insert(&own,a.clone(),false).unwrap();
        insert(&own,a.clone(),false).unwrap(); // Retransmission is idempotent.
        let mut duplicate=a.clone();duplicate["session"]=json!(app::nonce().unwrap());
        assert!(insert(&own,duplicate,false).is_err());
        insert(&own,b.clone(),false).unwrap();
        assert_eq!(incoming(&own).unwrap().len(),2);
        let guard=approve(&own,&a,"127.0.0.1:45843".parse().unwrap()).unwrap();
        drop(guard);
        assert_eq!(incoming(&own).unwrap(),vec![b.clone()]);
        clear(&own);
    }
}

#[cfg(test)]
mod qr_grant_tests {
    use super::*;
    #[test]
    fn qr_grant_rejects_wrong_peer_expiry_replay_and_unlisted_offer(){
        let own="qr-test-receiver";
        let sender="qr-test-sender";
        let offer=json!({"direct":true,"bytes":1024,"sender":sender,"target":own,"session":"test-qr"});
        grant_qr(own,sender).unwrap();
        assert_eq!(qr_receive_peer(own).as_deref(),Some(sender));
        assert!(consume_qr(own,sender,&offer).is_err());
        {
            BOX.lock().unwrap().push(Entry{own:own.into(),value:offer.clone(),expires:Instant::now()+LIFE,outgoing:false,ready:None});
        }
        assert!(consume_qr(own,"wrong-peer",&offer).is_err());
        assert!(consume_qr(own,sender,&json!({"direct":true,"bytes":1073741825u64})).is_err());
        assert!(consume_qr(own,sender,&offer).is_ok());
        assert!(consume_qr(own,sender,&offer).is_err());
        grant_qr(own,sender).unwrap();
        {let mut g=QR_GRANTS.lock().unwrap();g.iter_mut().find(|g|g.own==own).unwrap().expires=Instant::now();}
        assert!(consume_qr(own,sender,&offer).is_err());
        clear(own);
    }
}
