//! Separate-process benchmark with one-shot mutual TLS credentials.
//! Host listens only on loopback. Android client may use emulator host alias.
//! Test credentials are ephemeral software keys, not production pairing.
use super::{ALPN, Result, receive_payload, send_payload, verify};
use rustls::{
    ClientConfig, RootCertStore, ServerConfig,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName},
    server::WebPkiClientVerifier,
};
use std::{
    net::SocketAddr,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
type Digest = [u8; 32];

fn init(dir: &Path) -> Result<()> {
    std::fs::create_dir(dir)?;
    let server = rcgen::generate_simple_self_signed(vec!["localhost".into()])?;
    let client = rcgen::generate_simple_self_signed(vec!["sendnear-test-client".into()])?;
    for (name, data) in [
        ("server.der", server.cert.der().to_vec()),
        ("server.key", server.key_pair.serialize_der()),
        ("client.der", client.cert.der().to_vec()),
        ("client.key", client.key_pair.serialize_der()),
    ] {
        use std::io::Write;
        std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(dir.join(name))?
            .write_all(&data)?;
    }
    println!("Test credentials generated; never reuse in production.");
    Ok(())
}
fn cert(dir: &Path, name: &str) -> Result<CertificateDer<'static>> {
    Ok(CertificateDer::from(std::fs::read(dir.join(name))?))
}
fn key(dir: &Path, name: &str) -> Result<rustls::pki_types::PrivateKeyDer<'static>> {
    Ok(PrivatePkcs8KeyDer::from(std::fs::read(dir.join(name))?).into())
}
fn client_config(dir: &Path) -> Result<ClientConfig> {
    let mut roots = RootCertStore::empty();
    roots.add(cert(dir, "server.der")?)?;
    let mut c =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_root_certificates(roots)
            .with_client_auth_cert(vec![cert(dir, "client.der")?], key(dir, "client.key")?)?;
    c.alpn_protocols = vec![ALPN.to_vec()];
    c.enable_early_data = false;
    c.resumption = rustls::client::Resumption::disabled();
    Ok(c)
}
fn server_config(dir: &Path) -> Result<ServerConfig> {
    let mut roots = RootCertStore::empty();
    roots.add(cert(dir, "client.der")?)?;
    let p = Arc::new(rustls::crypto::ring::default_provider());
    let auth = WebPkiClientVerifier::builder_with_provider(Arc::new(roots), p.clone()).build()?;
    let mut c = ServerConfig::builder_with_provider(p)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_client_cert_verifier(auth)
        .with_single_cert(vec![cert(dir, "server.der")?], key(dir, "server.key")?)?;
    c.alpn_protocols = vec![ALPN.to_vec()];
    c.max_early_data_size = 0;
    c.send_tls13_tickets = 0;
    Ok(c)
}
async fn tx<W: AsyncWrite + Unpin>(w: &mut W, bytes: u64) -> Result<Digest> {
    send_payload(w, bytes).await
}
async fn rx<R: AsyncRead + Unpin>(r: &mut R, bytes: u64) -> Result<Digest> {
    receive_payload(r, bytes).await
}
async fn ack<W: AsyncWrite + Unpin>(w: &mut W, hash: Digest) -> Result<()> {
    w.write_all(&hash).await?;
    w.flush().await?;
    Ok(())
}
async fn read_ack<R: AsyncRead + Unpin>(r: &mut R, hash: Digest) -> Result<()> {
    let mut actual = [0; 32];
    r.read_exact(&mut actual).await?;
    verify(hash, actual)
}
async fn exchange<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    bytes: u64,
    sending: bool,
) -> Result<()> {
    if sending {
        let h = tx(stream, bytes).await?;
        read_ack(stream, h).await?;
    } else {
        let h = rx(stream, bytes).await?;
        ack(stream, h).await?;
    }
    Ok(())
}
async fn exchange_quic(
    w: &mut quinn::SendStream,
    r: &mut quinn::RecvStream,
    bytes: u64,
    sending: bool,
) -> Result<()> {
    if sending {
        let h = tx(w, bytes).await?;
        read_ack(r, h).await?;
    } else {
        let h = rx(r, bytes).await?;
        ack(w, h).await?;
    }
    w.finish()?;
    Ok(())
}
struct Trial<'a> {
    server: bool,
    transport: &'a str,
    addr: SocketAddr,
    dir: &'a Path,
    bytes: u64,
    sending: bool,
    file: Option<super::file_peer::Plan>,
    resume: bool,
    journal: bool,
}
async fn trial(t: Trial<'_>) -> Result<()> {
    let start = Instant::now();
    match (t.server, t.transport) {
        (true, "tcp") => {
            let listener = TcpListener::bind(t.addr).await?;
            println!("READY {}", listener.local_addr()?);
            let (s, _) = listener.accept().await?;
            let mut s = tokio_rustls::TlsAcceptor::from(Arc::new(server_config(t.dir)?))
                .accept(s)
                .await?;
            if let Some(plan) = &t.file {
                let peer = if t.journal {
                    Some(
                        *blake3::hash(
                            s.get_ref()
                                .1
                                .peer_certificates()
                                .and_then(|c| c.first())
                                .ok_or("missing peer certificate")?
                                .as_ref(),
                        )
                        .as_bytes(),
                    )
                } else {
                    None
                };
                let (mut r, mut w) = tokio::io::split(&mut s);
                if t.resume {
                    plan.resume(&mut r, &mut w, peer).await?;
                } else {
                    plan.exchange(&mut r, &mut w).await?;
                }
            } else {
                exchange(&mut s, t.bytes, t.sending).await?;
            }
            s.shutdown().await?;
        }
        (false, "tcp") => {
            let c = tokio_rustls::TlsConnector::from(Arc::new(client_config(t.dir)?));
            let mut s = c
                .connect(
                    ServerName::try_from("localhost")?,
                    TcpStream::connect(t.addr).await?,
                )
                .await?;
            if let Some(plan) = &t.file {
                let peer = if t.journal {
                    Some(
                        *blake3::hash(
                            s.get_ref()
                                .1
                                .peer_certificates()
                                .and_then(|c| c.first())
                                .ok_or("missing peer certificate")?
                                .as_ref(),
                        )
                        .as_bytes(),
                    )
                } else {
                    None
                };
                let (mut r, mut w) = tokio::io::split(&mut s);
                if t.resume {
                    plan.resume(&mut r, &mut w, peer).await?;
                } else {
                    plan.exchange(&mut r, &mut w).await?;
                }
            } else {
                exchange(&mut s, t.bytes, t.sending).await?;
            }
            s.shutdown().await?;
        }
        (true, "quic") => {
            let sc = quinn::ServerConfig::with_crypto(Arc::new(
                quinn::crypto::rustls::QuicServerConfig::try_from(server_config(t.dir)?)?,
            ));
            let ep = quinn::Endpoint::server(sc, t.addr)?;
            println!("READY {}", ep.local_addr()?);
            let c = ep.accept().await.ok_or("endpoint closed")?.await?;
            // Client opens the stream and transmits a fixed marker first.
            let (mut w, mut r) = c.accept_bi().await?;
            let mut marker = [0u8; 1];
            r.read_exact(&mut marker).await?;
            if marker != [1] {
                return Err("invalid test marker".into());
            }
            if let Some(plan) = &t.file {
                let peer = if t.journal {
                    let identity = c.peer_identity().ok_or("missing peer identity")?;
                    let certs = identity
                        .downcast::<Vec<CertificateDer<'static>>>()
                        .map_err(|_| "unexpected peer identity type")?;
                    Some(
                        *blake3::hash(certs.first().ok_or("missing peer certificate")?.as_ref())
                            .as_bytes(),
                    )
                } else {
                    None
                };
                if t.resume {
                    plan.resume(&mut r, &mut w, peer).await?;
                } else {
                    plan.exchange(&mut r, &mut w).await?;
                }
                w.finish()?;
            } else {
                exchange_quic(&mut w, &mut r, t.bytes, t.sending).await?;
            }
            // Wait for peer close so the final acknowledgement is delivered.
            let _ = tokio::time::timeout(Duration::from_secs(3), c.closed()).await;
            c.close(0u32.into(), b"done");
        }
        (false, "quic") => {
            let mut ep = quinn::Endpoint::client("0.0.0.0:0".parse()?)?;
            ep.set_default_client_config(quinn::ClientConfig::new(Arc::new(
                quinn::crypto::rustls::QuicClientConfig::try_from(client_config(t.dir)?)?,
            )));
            let c = ep.connect(t.addr, "localhost")?.await?;
            let (mut w, mut r) = c.open_bi().await?;
            w.write_all(&[1]).await?;
            if let Some(plan) = &t.file {
                let peer = if t.journal {
                    let identity = c.peer_identity().ok_or("missing peer identity")?;
                    let certs = identity
                        .downcast::<Vec<CertificateDer<'static>>>()
                        .map_err(|_| "unexpected peer identity type")?;
                    Some(
                        *blake3::hash(certs.first().ok_or("missing peer certificate")?.as_ref())
                            .as_bytes(),
                    )
                } else {
                    None
                };
                if t.resume {
                    plan.resume(&mut r, &mut w, peer).await?;
                } else {
                    plan.exchange(&mut r, &mut w).await?;
                }
                w.finish()?;
            } else {
                exchange_quic(&mut w, &mut r, t.bytes, t.sending).await?;
            }
            // Ensure this side's finished stream was acknowledged before closing.
            w.stopped().await?;
            c.close(0u32.into(), b"done");
            ep.wait_idle().await;
        }
        _ => return Err("unknown transport".into()),
    }
    let elapsed = start.elapsed().as_secs_f64();
    println!(
        "PASS {} {} {} bytes {:.3}s {:.2} MiB/s",
        if t.server { "server" } else { "client" },
        t.transport,
        t.bytes,
        elapsed,
        t.bytes as f64 / 1048576.0 / elapsed
    );
    Ok(())
}
pub async fn run() -> Result<()> {
    run_args(std::env::args().skip(2).collect()).await
}

pub(super) async fn run_args(a: Vec<String>) -> Result<()> {
    if a.len() == 2 && a[0] == "init" {
        return init(Path::new(&a[1]));
    }
    if a.len() == 4 && a[0] == "fixture" {
        let mib: u64 = a[2].parse()?;
        if !(1..=1024).contains(&mib) {
            return Err("fixture size must be 1..=1024 MiB".into());
        }
        return super::file_peer::fixture(Path::new(&a[1]), mib * 1048576, &a[3]).await;
    }
    let journal = a.len() == 9 && a[0] == "journal";
    let resume = a.len() == 9 && (a[0] == "resume" || journal);
    // Explicit opt-in for small physical-LAN file tests only.
    let lan = a.len() == 9 && a[0] == "lan-file";
    let file_mode = a.len() == 9 && (a[0] == "file" || resume || lan);
    if !file_mode && a.len() != 6 {
        return Err("peer init DIR | peer fixture PATH MIB SEED | peer serve|connect tcp|quic ADDR DIR MIB send|receive | peer file serve|connect tcp|quic ADDR DIR MIB SOURCE|- DEST|- EXPECTED_HASH|-".into());
    }
    let a = if file_mode { &a[1..] } else { &a[..] };
    let server = match a[0].as_str() {
        "serve" => true,
        "connect" => false,
        _ => return Err("invalid role".into()),
    };
    let addr: SocketAddr = a[2].parse()?;
    if lan {
        if !matches!(addr.ip(), std::net::IpAddr::V4(ip) if ip.is_private()) {
            return Err("LAN smoke test requires an explicit private IPv4 address".into());
        }
    } else {
        if server && !addr.ip().is_loopback() {
            return Err("benchmark server must bind loopback only".into());
        }
        if !server && !(addr.ip().is_loopback() || addr.ip().to_string() == "10.0.2.2") {
            return Err("benchmark client requires loopback or emulator host alias".into());
        }
    }
    let mib: u64 = a[4].parse()?;
    if !(1..=1024).contains(&mib) {
        return Err("test size must be 1..=1024 MiB".into());
    }
    if lan && mib > 4 {
        return Err("physical LAN smoke test is capped at 4 MiB per direction".into());
    }
    let (sending, file) = if file_mode {
        (
            false,
            Some(super::file_peer::Plan::new(&a[5], &a[6], &a[7], mib * 1048576).await?),
        )
    } else {
        (
            match a[5].as_str() {
                "send" => true,
                "receive" => false,
                _ => return Err("invalid direction".into()),
            },
            None,
        )
    };
    tokio::time::timeout(
        Duration::from_secs(if lan { 15 } else { 120 }),
        trial(Trial {
            server,
            transport: &a[1],
            addr,
            dir: Path::new(&a[3]),
            bytes: mib * 1048576,
            sending,
            file,
            resume,
            journal,
        }),
    )
    .await?
}
