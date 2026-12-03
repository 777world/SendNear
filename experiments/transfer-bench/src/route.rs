//! Independent authenticated connection selection experiment.
//! Loopback only; candidate addresses are provisioned locally, not discovery input.
use super::{ALPN, Result, tls_configs};
use rustls::{ClientConfig, ServerConfig, pki_types::ServerName};
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::JoinSet,
};
use tokio_rustls::{TlsAcceptor, TlsConnector, client::TlsStream};
const READY: &[u8; 8] = b"SNREADY1";
const MAX_ROUTES: usize = 4;
const STAGGER: Duration = Duration::from_millis(150);
const DEADLINE: Duration = Duration::from_secs(3);

async fn connect(addr: SocketAddr, cfg: Arc<ClientConfig>) -> Result<TlsStream<TcpStream>> {
    let socket = TcpStream::connect(addr).await?;
    let mut tls = TlsConnector::from(cfg)
        .connect(ServerName::try_from("localhost")?, socket)
        .await?;
    if tls.get_ref().1.alpn_protocol() != Some(ALPN) {
        return Err("unexpected ALPN".into());
    }
    // TLS client completion alone does not prove the server accepted client identity.
    // Only accept an application-ready marker sent after server-side mTLS completes.
    let mut marker = [0; 8];
    tls.read_exact(&mut marker).await?;
    if &marker != READY {
        return Err("invalid readiness marker".into());
    }
    Ok(tls)
}
async fn select(
    candidates: &[SocketAddr],
    cfg: Arc<ClientConfig>,
) -> Result<(SocketAddr, TlsStream<TcpStream>)> {
    if candidates.is_empty() || candidates.len() > MAX_ROUTES {
        return Err("invalid candidate count".into());
    }
    if candidates
        .iter()
        .any(|a| !a.ip().is_loopback() || a.port() == 0)
    {
        return Err("route experiment is loopback only".into());
    }
    let mut tasks = JoinSet::new();
    for (i, addr) in candidates.iter().copied().enumerate() {
        let cfg = cfg.clone();
        tasks.spawn(async move {
            tokio::time::sleep(STAGGER * i as u32).await;
            let stream = connect(addr, cfg).await?;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>((addr, stream))
        });
    }
    let selected = tokio::time::timeout(DEADLINE, async {
        while let Some(result) = tasks.join_next().await {
            if let Ok(Ok(route)) = result {
                return Ok(route);
            }
        }
        Err::<_, Box<dyn std::error::Error + Send + Sync>>("no authenticated route".into())
    })
    .await;
    tasks.abort_all();
    while tasks.join_next().await.is_some() {}
    selected?
}
async fn listener() -> Result<TcpListener> {
    Ok(TcpListener::bind("127.0.0.1:0").await?)
}
async fn serve(listener: TcpListener, cfg: ServerConfig) -> Result<()> {
    let (socket, _) = listener.accept().await?;
    let mut tls = TlsAcceptor::from(Arc::new(cfg)).accept(socket).await?;
    if tls.get_ref().1.alpn_protocol() != Some(ALPN) {
        return Err("unexpected ALPN".into());
    }
    tls.write_all(READY).await?;
    tls.flush().await?;
    let mut msg = [0; 4];
    tls.read_exact(&mut msg).await?;
    if &msg != b"PING" {
        return Err("invalid probe".into());
    }
    tls.write_all(b"PONG").await?;
    tls.flush().await?;
    tls.shutdown().await?;
    Ok(())
}
async fn probe(stream: &mut TlsStream<TcpStream>) -> Result<()> {
    stream.write_all(b"PING").await?;
    stream.flush().await?;
    let mut response = [0; 4];
    stream.read_exact(&mut response).await?;
    if &response != b"PONG" {
        return Err("invalid probe response".into());
    }
    Ok(())
}
pub(super) async fn demo() -> Result<()> {
    let (client, server) = tls_configs()?;
    let stalled = listener().await?;
    let stall_addr = stalled.local_addr()?;
    let good = listener().await?;
    let good_addr = good.local_addr()?;
    let start = std::time::Instant::now();
    let stalled_task = tokio::spawn(async move {
        if let Ok((_socket, _)) = stalled.accept().await {
            tokio::time::sleep(Duration::from_secs(10)).await;
        }
    });
    let server_task = tokio::spawn(serve(good, server));
    let result = async {
        let (addr, mut stream) = select(&[stall_addr, good_addr], Arc::new(client)).await?;
        if addr != good_addr {
            return Err("incorrect route selected".into());
        }
        tokio::time::timeout(DEADLINE, probe(&mut stream)).await??;
        println!(
            "PASS stalled first route bypassed; authenticated application probe in {} ms",
            start.elapsed().as_millis()
        );
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    }
    .await;
    stalled_task.abort();
    let _ = stalled_task.await;
    if result.is_err() {
        server_task.abort();
        let _ = server_task.await;
        return result;
    }
    server_task.await??;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn stalled_first_route() {
        demo().await.unwrap();
    }
    #[tokio::test]
    async fn wrong_identity_never_selected() {
        let (client, _) = tls_configs().unwrap();
        let (_, wrong) = tls_configs().unwrap();
        let l = listener().await.unwrap();
        let addr = l.local_addr().unwrap();
        let task = tokio::spawn(serve(l, wrong));
        assert!(select(&[addr], Arc::new(client)).await.is_err());
        assert!(task.await.unwrap().is_err());
    }
    #[tokio::test]
    async fn wrong_client_never_ready() {
        let (mut client, server) = tls_configs().unwrap();
        let (wrong_client, _) = tls_configs().unwrap();
        // Preserve correct server trust but substitute an unrelated client identity.
        client.client_auth_cert_resolver = wrong_client.client_auth_cert_resolver;
        let l = listener().await.unwrap();
        let addr = l.local_addr().unwrap();
        let task = tokio::spawn(serve(l, server));
        assert!(select(&[addr], Arc::new(client)).await.is_err());
        assert!(task.await.unwrap().is_err());
    }
    #[tokio::test]
    async fn bounded_candidates() {
        let (client, _) = tls_configs().unwrap();
        let cfg = Arc::new(client);
        assert!(select(&[], cfg.clone()).await.is_err());
        assert!(
            select(&["127.0.0.1:1".parse().unwrap(); 5], cfg.clone())
                .await
                .is_err()
        );
        assert!(
            select(&["192.168.0.1:1".parse().unwrap()], cfg)
                .await
                .is_err()
        );
    }
}
