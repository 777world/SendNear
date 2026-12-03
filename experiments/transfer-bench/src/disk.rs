//! Authenticated, disk-to-disk loopback test; not production transfer code.
use super::{Result, tls_configs, verify};
use rustls::pki_types::ServerName;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    fs::{File, OpenOptions},
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
const BLOCK: usize = 256 * 1024;
type Digest = [u8; 32];

async fn new_file(path: &Path) -> Result<File> {
    Ok(OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .await?)
}

async fn fixture(path: &Path, size: u64) -> Result<Digest> {
    fixture_seeded(path, size, b"SendNear synthetic disk fixture v1").await
}

pub(super) async fn fixture_seeded(path: &Path, size: u64, seed: &[u8]) -> Result<Digest> {
    let mut file = new_file(path).await?;
    let mut xof = blake3::Hasher::new();
    xof.update(seed);
    let mut xof = xof.finalize_xof();
    let mut hash = blake3::Hasher::new();
    let mut block = vec![0; BLOCK];
    let mut left = size;
    while left > 0 {
        let n = left.min(BLOCK as u64) as usize;
        xof.fill(&mut block[..n]);
        file.write_all(&block[..n]).await?;
        hash.update(&block[..n]);
        left -= n as u64;
    }
    file.flush().await?;
    file.sync_all().await?;
    Ok(*hash.finalize().as_bytes())
}

pub(super) async fn hash_file(path: &Path, size: u64) -> Result<Digest> {
    let mut file = File::open(path).await?;
    if file.metadata().await?.len() != size {
        return Err("file length mismatch".into());
    }
    hash_exact(&mut file, size).await
}

async fn hash_exact<R: AsyncRead + Unpin>(file: &mut R, size: u64) -> Result<Digest> {
    let mut h = blake3::Hasher::new();
    let mut block = vec![0; BLOCK];
    // Hash exactly the declared length. A concurrently growing source must
    // not make hashing unbounded, and a truncated source must not be accepted.
    let mut left = size;
    while left > 0 {
        let n = left.min(BLOCK as u64) as usize;
        file.read_exact(&mut block[..n]).await?;
        h.update(&block[..n]);
        left -= n as u64;
    }
    if file.read(&mut block[..1]).await? != 0 {
        return Err("file grew during hashing".into());
    }
    Ok(*h.finalize().as_bytes())
}

pub(super) async fn send<W: AsyncWrite + Unpin>(
    stream: &mut W,
    path: &Path,
    size: u64,
    expected: Digest,
) -> Result<()> {
    send_report(stream, path, size, expected, |_| {}).await
}

pub(super) async fn send_report<W: AsyncWrite + Unpin>(
    stream: &mut W,
    path: &Path,
    size: u64,
    expected: Digest,
    mut report: impl FnMut(u64) + Send,
) -> Result<()> {
    let mut file = File::open(path).await?;
    if file.metadata().await?.len() != size {
        return Err("source length changed".into());
    }
    let mut block = vec![0; BLOCK];
    let mut h = blake3::Hasher::new();
    let mut left = size;
    while left > 0 {
        let n = left.min(BLOCK as u64) as usize;
        file.read_exact(&mut block[..n]).await?;
        h.update(&block[..n]);
        stream.write_all(&block[..n]).await?;
        report(n as u64);
        left -= n as u64;
    }
    if file.read(&mut block[..1]).await? != 0 {
        return Err("source grew".into());
    }
    verify(expected, *h.finalize().as_bytes())?;
    stream.flush().await?;
    Ok(())
}

pub(super) async fn receive<R: AsyncRead + Unpin>(
    stream: &mut R,
    path: &Path,
    size: u64,
    expected: Digest,
) -> Result<Digest> {
    receive_report(stream, path, size, expected, |_| {}).await
}

pub(super) async fn receive_report<R: AsyncRead + Unpin>(
    stream: &mut R,
    path: &Path,
    size: u64,
    expected: Digest,
    mut report: impl FnMut(u64) + Send,
) -> Result<Digest> {
    let mut file = new_file(path).await?;
    let mut block = vec![0; BLOCK];
    let mut h = blake3::Hasher::new();
    let mut left = size;
    while left > 0 {
        let n = left.min(BLOCK as u64) as usize;
        stream.read_exact(&mut block[..n]).await?;
        file.write_all(&block[..n]).await?;
        report(n as u64);
        h.update(&block[..n]);
        left -= n as u64;
    }
    verify(expected, *h.finalize().as_bytes())?;
    file.flush().await?;
    file.sync_all().await?;
    drop(file);
    let actual = hash_file(path, size).await?;
    verify(expected, actual)?;
    Ok(actual)
}

async fn tcp(src: &Path, dst: &Path, size: u64, expected: Digest) -> Result<Duration> {
    let (cc, sc) = tls_configs()?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(sc));
    let connector = tokio_rustls::TlsConnector::from(Arc::new(cc));
    let start = Instant::now();
    let server = async {
        let (socket, _) = listener.accept().await?;
        let mut stream = acceptor.accept(socket).await?;
        let actual = receive(&mut stream, dst, size, expected).await?;
        stream.write_all(&actual).await?;
        stream.flush().await?;
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    };
    let client = async {
        let mut stream = connector
            .connect(
                ServerName::try_from("localhost")?,
                TcpStream::connect(addr).await?,
            )
            .await?;
        send(&mut stream, src, size, expected).await?;
        let mut actual = [0; 32];
        stream.read_exact(&mut actual).await?;
        verify(expected, actual)
    };
    tokio::try_join!(server, client)?;
    Ok(start.elapsed())
}

async fn quic(src: &Path, dst: &Path, size: u64, expected: Digest) -> Result<Duration> {
    let (cc, sc) = tls_configs()?;
    let server = quinn::Endpoint::server(
        quinn::ServerConfig::with_crypto(Arc::new(
            quinn::crypto::rustls::QuicServerConfig::try_from(sc)?,
        )),
        "127.0.0.1:0".parse()?,
    )?;
    let mut client = quinn::Endpoint::client("127.0.0.1:0".parse()?)?;
    client.set_default_client_config(quinn::ClientConfig::new(Arc::new(
        quinn::crypto::rustls::QuicClientConfig::try_from(cc)?,
    )));
    let start = Instant::now();
    let rx = async {
        let conn = server.accept().await.ok_or("endpoint closed")?.await?;
        let (mut tx, mut rx) = conn.accept_bi().await?;
        let actual = receive(&mut rx, dst, size, expected).await?;
        tx.write_all(&actual).await?;
        tx.finish()?;
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(conn)
    };
    let tx = async {
        let conn = client.connect(server.local_addr()?, "localhost")?.await?;
        let (mut tx, mut rx) = conn.open_bi().await?;
        send(&mut tx, src, size, expected).await?;
        tx.finish()?;
        let mut actual = [0; 32];
        rx.read_exact(&mut actual).await?;
        verify(expected, actual)?;
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(conn)
    };
    let (a, b) = tokio::try_join!(rx, tx)?;
    let elapsed = start.elapsed();
    a.close(0u32.into(), b"done");
    b.close(0u32.into(), b"done");
    Ok(elapsed)
}

async fn trial(
    dir: &Path,
    src: &Path,
    size: u64,
    digest: Digest,
    run: u32,
    mode: &str,
) -> Result<()> {
    let dst = dir.join(format!("{run}-{mode}.bin"));
    let elapsed = match mode {
        "tcp" => {
            tokio::time::timeout(Duration::from_secs(300), tcp(src, &dst, size, digest)).await??
        }
        "quic" => {
            tokio::time::timeout(Duration::from_secs(300), quic(src, &dst, size, digest)).await??
        }
        _ => return Err("unknown transport".into()),
    };
    println!(
        "{run},{mode},{size},{:.6},{:.2},verified",
        elapsed.as_secs_f64(),
        size as f64 / 1048576.0 / elapsed.as_secs_f64()
    );
    tokio::fs::remove_file(dst).await?;
    Ok(())
}

pub async fn run() -> Result<()> {
    let mib: u64 = std::env::args()
        .nth(2)
        .as_deref()
        .unwrap_or("256")
        .parse()?;
    let runs: u32 = std::env::args().nth(3).as_deref().unwrap_or("5").parse()?;
    if !(1..=1024).contains(&mib) || !(1..=10).contains(&runs) {
        return Err("disk experiment: 1..=1024 MiB, 1..=10 trials".into());
    }
    let size = mib * 1048576;
    let dir: PathBuf = std::env::current_dir()?.join(format!(
        "disk-test-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    tokio::fs::create_dir(&dir).await?;
    let src = dir.join("source.bin");
    let digest = fixture(&src, size).await?;
    println!(
        "Disk loopback: synthetic file, TLS 1.3 mTLS, destination sync_all + full reread; filesystem cache may contribute."
    );
    println!("run,transport,bytes,seconds,mib_per_second,result");
    for run in 1..=runs {
        let order = if run % 2 == 1 {
            ["tcp", "quic"]
        } else {
            ["quic", "tcp"]
        };
        for mode in order {
            trial(&dir, &src, size, digest, run, mode).await?;
        }
    }
    tokio::fs::remove_file(src).await?;
    tokio::fs::remove_dir(dir).await?;
    Ok(())
}

#[cfg(test)]
mod exact_hash_tests {
    use super::*;

    #[tokio::test]
    async fn accepts_exact_and_empty_inputs() {
        let bytes = vec![42u8; BLOCK + 17];
        let mut input = bytes.as_slice();
        assert_eq!(hash_exact(&mut input, bytes.len() as u64).await.unwrap(), *blake3::hash(&bytes).as_bytes());
        let mut empty = &b""[..];
        assert_eq!(hash_exact(&mut empty, 0).await.unwrap(), *blake3::hash(b"").as_bytes());
    }

    #[tokio::test]
    async fn rejects_truncated_and_growing_inputs() {
        let mut short = &b"abc"[..];
        assert!(hash_exact(&mut short, 4).await.is_err());
        let mut long = &b"abcd"[..];
        assert!(hash_exact(&mut long, 3).await.is_err());
        let mut endless = tokio::io::repeat(42);
        let result = tokio::time::timeout(Duration::from_secs(2), hash_exact(&mut endless, 1)).await.unwrap();
        assert!(result.is_err());
    }
}
