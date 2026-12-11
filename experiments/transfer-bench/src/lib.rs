//! Loopback-only encrypted transport experiment, not a production transfer protocol.
use rustls::{
    ClientConfig, RootCertStore, ServerConfig,
    pki_types::{PrivatePkcs8KeyDer, ServerName},
    server::WebPkiClientVerifier,
};
use std::{
    error::Error,
    io,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
const BLOCK: usize = 64 * 1024;
const ALPN: &[u8] = b"sendnear-bench/1";

fn tls_configs() -> Result<(ClientConfig, ServerConfig)> {
    let server = rcgen::generate_simple_self_signed(vec!["localhost".into()])?;
    let client = rcgen::generate_simple_self_signed(vec!["sendnear-test-client".into()])?;
    let mut server_trust = RootCertStore::empty();
    server_trust.add(server.cert.der().clone())?;
    let mut client_trust = RootCertStore::empty();
    client_trust.add(client.cert.der().clone())?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut client_cfg = ClientConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_root_certificates(server_trust)
        .with_client_auth_cert(
            vec![client.cert.der().clone()],
            PrivatePkcs8KeyDer::from(client.key_pair.serialize_der()).into(),
        )?;
    let verifier =
        WebPkiClientVerifier::builder_with_provider(Arc::new(client_trust), provider.clone())
            .build()?;
    let mut server_cfg = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_client_cert_verifier(verifier)
        .with_single_cert(
            vec![server.cert.der().clone()],
            PrivatePkcs8KeyDer::from(server.key_pair.serialize_der()).into(),
        )?;
    client_cfg.alpn_protocols = vec![ALPN.to_vec()];
    server_cfg.alpn_protocols = vec![ALPN.to_vec()];
    client_cfg.enable_early_data = false;
    server_cfg.max_early_data_size = 0;
    Ok((client_cfg, server_cfg))
}

fn payload() -> Vec<u8> {
    // Repeatable synthetic data, not cryptographic randomness or a disk fixture.
    let mut state = 0x5eed_1234_u64;
    (0..BLOCK)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect()
}

async fn send_payload<W: AsyncWrite + Unpin>(writer: &mut W, bytes: u64) -> Result<[u8; 32]> {
    let block = payload();
    let mut hasher = blake3::Hasher::new();
    let mut remaining = bytes;
    while remaining > 0 {
        let n = remaining.min(BLOCK as u64) as usize;
        writer.write_all(&block[..n]).await?;
        hasher.update(&block[..n]);
        remaining -= n as u64;
    }
    writer.flush().await?;
    Ok(*hasher.finalize().as_bytes())
}

async fn receive_payload<R: AsyncRead + Unpin>(reader: &mut R, bytes: u64) -> Result<[u8; 32]> {
    let mut block = vec![0u8; BLOCK];
    let mut hasher = blake3::Hasher::new();
    let mut remaining = bytes;
    while remaining > 0 {
        let n = remaining.min(BLOCK as u64) as usize;
        reader.read_exact(&mut block[..n]).await?;
        hasher.update(&block[..n]);
        remaining -= n as u64;
    }
    Ok(*hasher.finalize().as_bytes())
}

fn verify(expected: [u8; 32], actual: [u8; 32]) -> Result<()> {
    if expected != actual {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "BLAKE3 mismatch").into());
    }
    Ok(())
}

async fn tcp(bytes: u64) -> Result<Duration> {
    let (client_cfg, server_cfg) = tls_configs()?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(server_cfg));
    let connector = tokio_rustls::TlsConnector::from(Arc::new(client_cfg));
    let start = Instant::now();
    let server = async {
        let (socket, _) = listener.accept().await?;
        let mut stream = acceptor.accept(socket).await?;
        let hash = receive_payload(&mut stream, bytes).await?;
        stream.write_all(&hash).await?;
        stream.flush().await?;
        Ok::<_, Box<dyn Error + Send + Sync>>(())
    };
    let client = async {
        let socket = TcpStream::connect(addr).await?;
        let mut stream = connector
            .connect(ServerName::try_from("localhost")?, socket)
            .await?;
        let expected = send_payload(&mut stream, bytes).await?;
        let mut actual = [0u8; 32];
        stream.read_exact(&mut actual).await?;
        verify(expected, actual)
    };
    tokio::try_join!(server, client)?;
    Ok(start.elapsed())
}

async fn quic(bytes: u64) -> Result<Duration> {
    let (client_cfg, server_cfg) = tls_configs()?;
    let server_config = quinn::ServerConfig::with_crypto(Arc::new(
        quinn::crypto::rustls::QuicServerConfig::try_from(server_cfg)?,
    ));
    let endpoint = quinn::Endpoint::server(server_config, "127.0.0.1:0".parse()?)?;
    let mut client_endpoint = quinn::Endpoint::client("127.0.0.1:0".parse()?)?;
    client_endpoint.set_default_client_config(quinn::ClientConfig::new(Arc::new(
        quinn::crypto::rustls::QuicClientConfig::try_from(client_cfg)?,
    )));
    let start = Instant::now();
    let server = async {
        let connection = endpoint.accept().await.ok_or("endpoint closed")?.await?;
        let (mut send, mut recv) = connection.accept_bi().await?;
        let hash = receive_payload(&mut recv, bytes).await?;
        send.write_all(&hash).await?;
        send.finish()?;
        Ok::<_, Box<dyn Error + Send + Sync>>(connection)
    };
    let client = async {
        let connection = client_endpoint
            .connect(endpoint.local_addr()?, "localhost")?
            .await?;
        let (mut send, mut recv) = connection.open_bi().await?;
        let expected = send_payload(&mut send, bytes).await?;
        send.finish()?;
        let mut actual = [0u8; 32];
        recv.read_exact(&mut actual).await?;
        verify(expected, actual)?;
        Ok::<_, Box<dyn Error + Send + Sync>>(connection)
    };
    let (server_conn, client_conn) = tokio::try_join!(server, client)?;
    let elapsed = start.elapsed();
    client_conn.close(0u32.into(), b"done");
    server_conn.close(0u32.into(), b"done");
    Ok(elapsed)
}

#[cfg(target_os = "android")]
mod android_bridge;
mod app_session;
use sendnear_domain as domain;
mod application;
mod config;
mod infrastructure;
mod protocol;
mod control;
mod discovery;
mod disk;
mod owned_stage;
#[cfg(target_os="android")]
mod android_destination;
mod file_peer;
mod journal;
mod offer;
mod peer;
mod presence;
mod progress;
mod resume;
mod route;
#[cfg(target_os = "windows")]
mod windows_bridge;

pub async fn run_cli() -> Result<()> {
    #[cfg(target_os = "android")]
    if std::env::args().nth(1).as_deref() == Some("app-qa") {
        // Native test harness only, separate from the installed APK and its identities.
        let root = std::path::PathBuf::from(std::env::args().nth(2).ok_or("QA root required")?);
        if root.parent() != Some(std::path::Path::new("/data/local/tmp"))
            || !root
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("sendnear-appqa-") && n.len() == 47)
            || !root.is_dir()
            || std::fs::symlink_metadata(&root)?.file_type().is_symlink()
        {
            return Err("isolated QA directory required".into());
        }
        let raw = tokio::fs::read_to_string(root.join("request.json")).await?;
        if raw.len() > 32768 {
            return Err("QA request too large".into());
        }
        let req: serde_json::Value = serde_json::from_str(&raw)?;
        match req["op"].as_str() {
            Some("identity" | "pair" | "receive") => {}
            Some("send") => {
                for file in req["files"].as_array().ok_or("QA files required")? {
                    let p = std::path::Path::new(file["path"].as_str().ok_or("QA file path")?);
                    if p.parent() != Some(root.as_path()) {
                        return Err("QA file outside root".into());
                    }
                }
            }
            _ => return Err("unsupported QA operation".into()),
        }
        let result = app_session::execute(&root, &req).await?;
        println!("{}", serde_json::to_string(&result)?);
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("route-test") {
        return route::demo().await;
    }
    if std::env::args().nth(1).as_deref() == Some("peer") {
        return peer::run().await;
    }
    if std::env::args().nth(1).as_deref() == Some("disk") {
        return disk::run().await;
    }
    let mib: u64 = std::env::args().nth(1).as_deref().unwrap_or("16").parse()?;
    if !(1..=1024).contains(&mib) {
        return Err("loopback experiment accepts 1..=1024 MiB".into());
    }
    let bytes = mib * 1024 * 1024;
    println!(
        "SendNear experimental loopback only; mutual TLS 1.3, synthetic memory payload, BLAKE3; not LAN or disk performance."
    );
    for (label, elapsed) in [
        (
            "TCP+TLS",
            tokio::time::timeout(Duration::from_secs(120), tcp(bytes)).await??,
        ),
        (
            "QUIC",
            tokio::time::timeout(Duration::from_secs(120), quic(bytes)).await??,
        ),
    ] {
        println!(
            "{label}: {mib} MiB verified in {:.3}s ({:.2} MiB/s)",
            elapsed.as_secs_f64(),
            mib as f64 / elapsed.as_secs_f64()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mismatch_rejected() {
        assert!(verify([1; 32], [2; 32]).is_err());
        assert!(verify([1; 32], [1; 32]).is_ok());
    }
    #[tokio::test]
    async fn encrypted_tcp_loopback() {
        tokio::time::timeout(Duration::from_secs(10), tcp(100_003))
            .await
            .unwrap()
            .unwrap();
    }
    #[tokio::test]
    async fn encrypted_quic_loopback() {
        tokio::time::timeout(Duration::from_secs(10), quic(100_003))
            .await
            .unwrap()
            .unwrap();
    }
}

#[cfg(test)]
mod granular_qa;

// Rust-only development API; no network or FFI dispatch.
pub mod granular { pub use crate::protocol::batch_v2::{Binding, Digest, Error, Frame, HEADER_BYTES, Message, Role}; pub use crate::infrastructure::transfer_store::live_batch::{PersistentBatch,JournalError,RecoveryRow,RecoveryState,RecoveryReport,inspect_abandoned}; }

#[cfg(any(windows,target_os="android"))]
pub use app_session::checkpoint::granular_lane as granular_stream;

#[cfg(any(windows,target_os="android"))]
pub mod granular_offer;
