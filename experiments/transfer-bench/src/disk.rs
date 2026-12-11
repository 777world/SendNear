//! Shared authenticated file streaming and isolated disk-to-disk benchmarks.
use super::{Result, tls_configs, verify};
use rustls::pki_types::ServerName;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    fs::{File, OpenOptions},
    io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
const BLOCK: usize = 256 * 1024;

use sendnear_domain::resources::{MAX_BLOCK, StreamPolicy};
use sendnear_domain::durability::ReceiveDurability;
fn stream_policy(size: u64) -> StreamPolicy {
    StreamPolicy::new(size, super::progress::stream_parallel())
}
struct Telemetry;
impl Drop for Telemetry {
    fn drop(&mut self) {
        super::progress::stream_resources(0, 0);
    }
}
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
    hash_open_file(File::open(path).await?, size).await
}

pub(super) async fn hash_open_file(mut file: File, size: u64) -> Result<Digest> {
    if file.metadata().await?.len() != size {
        return Err("file length mismatch".into());
    }
    hash_exact(&mut file, size).await
}

async fn hash_exact<R: AsyncRead + Unpin>(file: &mut R, size: u64) -> Result<Digest> {
    hash_exact_report(file, size, |_| {}).await
}

async fn hash_exact_report<R: AsyncRead + Unpin>(
    file: &mut R,
    size: u64,
    report: impl FnMut(u64) + Send,
) -> Result<Digest> {
    let mut block = vec![0; size.clamp(1, MAX_BLOCK as u64) as usize];
    hash_with_buffer(file, size, &mut block, report).await
}
async fn hash_with_buffer<R: AsyncRead + Unpin>(
    file: &mut R,
    size: u64,
    block: &mut [u8],
    mut report: impl FnMut(u64) + Send,
) -> Result<Digest> {
    let mut h = blake3::Hasher::new();
    // Hash exactly the declared length. A concurrently growing source must
    // not make hashing unbounded, and a truncated source must not be accepted.
    let mut left = size;
    while left > 0 {
        let n = left.min(block.len() as u64) as usize;
        file.read_exact(&mut block[..n]).await?;
        h.update(&block[..n]);
        report(n as u64);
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
    report: impl FnMut(u64) + Send,
) -> Result<()> {
    send_open_file(stream, File::open(path).await?, size, expected, report).await
}

pub(super) async fn send_open_file<W: AsyncWrite + Unpin>(
    stream: &mut W,
    file: File,
    size: u64,
    expected: Digest,
    report: impl FnMut(u64) + Send,
) -> Result<()> {
    send_buffered(stream, file, size, expected, report, stream_policy(size)).await
}

async fn send_buffered<W: AsyncWrite + Unpin>(
    stream: &mut W,
    mut file: File,
    size: u64,
    expected: Digest,
    mut report: impl FnMut(u64) + Send,
    policy: StreamPolicy,
) -> Result<()> {
    let mut policy = policy;
    let capacity = policy.ceiling();
    debug_assert!((1..=MAX_BLOCK).contains(&capacity));
    if file.metadata().await?.len() != size {
        return Err("source length changed".into());
    }
    let mut block = vec![0; capacity];
    let mut next = vec![0; if size > capacity as u64 { capacity } else { 0 }];
    let _telemetry = Telemetry;
    super::progress::stream_resources(policy.block(), block.len() + next.len());
    let parallel = super::progress::stream_parallel();
    let mut h = blake3::Hasher::new();
    let mut left = size;
    let mut n = left.min(policy.block() as u64) as usize;
    if n != 0 {
        file.read_exact(&mut block[..n]).await?;
    }
    while n != 0 {
        h.update(&block[..n]);
        left -= n as u64;
        let upcoming = left.min(policy.block() as u64) as usize;
        super::progress::pace_stream(n).await;
        let started = Instant::now();
        // No detached workers: both futures are scoped to this transfer.
        // Backpressure permits only one read ahead; byte order is unchanged.
        tokio::try_join!(async { stream.write_all(&block[..n]).await }, async {
            if upcoming != 0 {
                file.read_exact(&mut next[..upcoming]).await?;
            }
            Ok::<(), std::io::Error>(())
        },)?;
        report(n as u64);
        let old = policy.block();
        policy.observe(n, started.elapsed());
        if policy.block() != old {
            super::progress::stream_resources(policy.block(), block.len() + next.len());
        }
        if upcoming != 0 {
            std::mem::swap(&mut block, &mut next);
        }
        n = upcoming;
        if parallel && n != 0 {
            tokio::task::yield_now().await;
        }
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
    report: impl FnMut(u64) + Send,
) -> Result<Digest> {
    receive_report_verified(stream, path, size, expected, report, |_| {}).await
}

/// Actual receiver I/O phases. No changes to the wire protocol.
pub(super) enum ReceivePhase {
    Syncing,
    Verifying(u64),
    VerifiedBytes(u64),
}

pub(super) async fn receive_report_verified<R: AsyncRead + Unpin>(
    stream: &mut R,
    path: &Path,
    size: u64,
    expected: Digest,
    report: impl FnMut(u64) + Send,
    finalization: impl FnMut(ReceivePhase) + Send,
) -> Result<Digest> {
    receive_buffered(
        stream,
        path,
        size,
        expected,
        report,
        finalization,
        stream_policy(size),
    )
    .await
}

// Create synchronously before arming ownership cleanup. A cancelled async open
// could otherwise create a file after its caller's cleanup guard has run.
pub(super) fn create_receive_file(path: &Path) -> Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Deny concurrent writers while allowing cancellation cleanup.
        options.share_mode(1 | 4);
    }
    Ok(File::from_std(options.open(path)?))
}

pub(super) async fn receive_open_verified<R: AsyncRead + Unpin>(
    stream: &mut R,
    file: File,
    size: u64,
    expected: Digest,
    report: impl FnMut(u64) + Send,
    finalization: impl FnMut(ReceivePhase) + Send,
) -> Result<Digest> {
    receive_open_with_durability(
        stream, file, size, expected, report, finalization, ReceiveDurability::SecureStorage,
    ).await
}

/// Only the locally approved ordinary receive path may choose FastTransfer.
pub(super) async fn receive_open_with_durability<R: AsyncRead + Unpin>(
    stream: &mut R,
    file: File,
    size: u64,
    expected: Digest,
    report: impl FnMut(u64) + Send,
    finalization: impl FnMut(ReceivePhase) + Send,
    durability: ReceiveDurability,
) -> Result<Digest> {
    receive_open_buffered(
        stream, file, size, expected, report, finalization, (stream_policy(size), durability),
    ).await
}

// The direct small-file path uses one blocking filesystem job rather than
// a sequence of per-chunk async filesystem operations. The original large
// and checkpointed paths retain bounded streaming.
#[cfg(target_os="android")]
pub(super) async fn receive_direct_batch_file<R: AsyncRead + Unpin>(
    stream: &mut R,
    file: File,
    size: u64,
    expected: Digest,
    mut report: impl FnMut(u64) + Send,
    mut finalization: impl FnMut(ReceivePhase) + Send,
) -> Result<Digest> {
    let limit=if super::progress::stream_parallel(){MAX_BLOCK/2}else{MAX_BLOCK};
    if size>limit as u64 {
        return receive_open_verified(stream,file,size,expected,report,finalization).await;
    }
    let mut data=vec![0;size as usize];
    let _telemetry=Telemetry;
    super::progress::stream_resources(data.len().max(1),data.len());
    stream.read_exact(&mut data).await?;
    report(size);
    finalization(ReceivePhase::Syncing);
    let file=file.into_std().await;
    let actual=tokio::task::spawn_blocking(move||
        crate::infrastructure::verified_small_file::write_verified(file,data,expected)
    ).await??;
    finalization(ReceivePhase::Verifying(size));
    finalization(ReceivePhase::VerifiedBytes(size));
    Ok(actual)
}

async fn receive_buffered<R: AsyncRead + Unpin>(
    stream: &mut R,
    path: &Path,
    size: u64,
    expected: Digest,
    report: impl FnMut(u64) + Send,
    finalization: impl FnMut(ReceivePhase) + Send,
    policy: StreamPolicy,
) -> Result<Digest> {
    let file = create_receive_file(path)?;
    receive_open_buffered(stream, file, size, expected, report, finalization, (policy, ReceiveDurability::SecureStorage)).await
}

async fn receive_open_buffered<R: AsyncRead + Unpin>(
    stream: &mut R,
    mut file: File,
    size: u64,
    expected: Digest,
    mut report: impl FnMut(u64) + Send,
    mut finalization: impl FnMut(ReceivePhase) + Send,
    policy: (StreamPolicy, ReceiveDurability),
) -> Result<Digest> {
    let (mut policy, durability) = policy;
    let capacity = policy.ceiling();
    debug_assert!((1..=MAX_BLOCK).contains(&capacity));
    let mut block = vec![0; capacity];
    let mut next = vec![0; if size > capacity as u64 { capacity } else { 0 }];
    let _telemetry = Telemetry;
    super::progress::stream_resources(policy.block(), block.len() + next.len());
    let parallel = super::progress::stream_parallel();
    let mut h = blake3::Hasher::new();
    let mut left = size;
    let mut n = left.min(policy.block() as u64) as usize;
    if n != 0 {
        stream.read_exact(&mut block[..n]).await?;
    }
    while n != 0 {
        h.update(&block[..n]);
        left -= n as u64;
        let upcoming = left.min(policy.block() as u64) as usize;
        let started = Instant::now();
        tokio::try_join!(async { file.write_all(&block[..n]).await }, async {
            if upcoming != 0 {
                stream.read_exact(&mut next[..upcoming]).await?;
            }
            Ok::<(), std::io::Error>(())
        },)?;
        report(n as u64);
        let old = policy.block();
        policy.observe(n, started.elapsed());
        if policy.block() != old {
            super::progress::stream_resources(policy.block(), block.len() + next.len());
        }
        if upcoming != 0 {
            std::mem::swap(&mut block, &mut next);
        }
        n = upcoming;
        if parallel && n != 0 {
            tokio::task::yield_now().await;
        }
    }
    verify(expected, *h.finalize().as_bytes())?;
    drop(next);
    super::progress::stream_resources(policy.block(), block.len());
    finalization(ReceivePhase::Syncing);
    file.flush().await?;
    if durability == ReceiveDurability::FastTransfer {
        // Flush pending Tokio writes, check the exact descriptor length, and
        // close our handle. This verifies the stream, NOT durable storage.
        let meta = file.metadata().await?;
        if !meta.is_file() || meta.len() != size {
            return Err("file length mismatch after receive".into());
        }
        drop(file.into_std().await);
        return Ok(expected);
    }
    file.sync_all().await?;
    // Verify the exact object written, not a second pathname resolution.
    finalization(ReceivePhase::Verifying(size));
    if size >= sendnear_domain::resources::LARGE_READBACK_MIN {
        let actual=crate::infrastructure::verified_readback::readback(file,size,block,|n|{
            finalization(ReceivePhase::VerifiedBytes(n))
        }).await?;
        verify(expected,actual)?;
        return Ok(actual);
    }
    file.seek(std::io::SeekFrom::Start(0)).await?;
    if file.metadata().await?.len() != size {
        return Err("file length mismatch".into());
    }
    let actual = hash_with_buffer(&mut file, size, &mut block, |n| {
        finalization(ReceivePhase::VerifiedBytes(n))
    })
    .await?;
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

    // Same production stream functions, same incompressible fixture and full
    // integrity/sync policy. Capacity is injectable only in this private QA
    // harness; the app has no buffer override or security-policy switch.
    #[tokio::test]
    #[ignore = "explicit disk throughput benchmark"]
    async fn measured_buffer_matrix() -> Result<()> {
        let dir = std::env::current_dir()?.join(format!(
            "buffer-qa-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ));
        tokio::fs::create_dir(&dir).await?;
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let size = 256 * 1048576;
        let src = dir.join("source.bin");
        let digest = fixture(&src, size).await?;
        println!(
            "run,buffer_kib,bytes,payload_and_handshake_s,sync_s,readback_and_ack_s,total_s,mib_s,result"
        );
        for run in 0..3 {
            for offset in 0..3 {
                let capacity = BLOCK << ((run + offset) % 3);
                let dst = dir.join(format!("{run}-{capacity}.bin"));
                let (cc, sc) = tls_configs()?;
                let listener = TcpListener::bind("127.0.0.1:0").await?;
                let addr = listener.local_addr()?;
                let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(sc));
                let connector = tokio_rustls::TlsConnector::from(Arc::new(cc));
                let start = Instant::now();
                let server = async {
                    let (socket, _) = listener.accept().await?;
                    let mut stream = acceptor.accept(socket).await?;
                    let mut synced_at = None;
                    let mut verify_at = None;
                    let actual = receive_buffered(
                        &mut stream,
                        &dst,
                        size,
                        digest,
                        |_| {},
                        |phase| match phase {
                            ReceivePhase::Syncing => synced_at = Some(Instant::now()),
                            ReceivePhase::Verifying(_) => verify_at = Some(Instant::now()),
                            ReceivePhase::VerifiedBytes(_) => {}
                        },
                        StreamPolicy::fixed(capacity),
                    )
                    .await?;
                    stream.write_all(&actual).await?;
                    stream.flush().await?;
                    Ok::<_, Box<dyn std::error::Error + Send + Sync>>((
                        synced_at.ok_or("missing sync timestamp")?,
                        verify_at.ok_or("missing verify timestamp")?,
                    ))
                };
                let client = async {
                    let mut stream = connector
                        .connect(
                            ServerName::try_from("localhost")?,
                            TcpStream::connect(addr).await?,
                        )
                        .await?;
                    send_buffered(
                        &mut stream,
                        File::open(&src).await?,
                        size,
                        digest,
                        |_| {},
                        StreamPolicy::fixed(capacity),
                    )
                    .await?;
                    let mut actual = [0; 32];
                    stream.read_exact(&mut actual).await?;
                    verify(digest, actual)
                };
                let ((sync, verify_at), ()) =
                    tokio::time::timeout(Duration::from_secs(300), async {
                        tokio::try_join!(server, client)
                    })
                    .await??;
                let end = Instant::now();
                let total = end.duration_since(start).as_secs_f64();
                println!(
                    "{},{},{},{:.6},{:.6},{:.6},{:.6},{:.2},verified",
                    run + 1,
                    capacity / 1024,
                    size,
                    sync.duration_since(start).as_secs_f64(),
                    verify_at.duration_since(sync).as_secs_f64(),
                    end.duration_since(verify_at).as_secs_f64(),
                    total,
                    size as f64 / 1048576.0 / total
                );
                tokio::fs::remove_file(dst).await?;
            }
        }
        Ok(())
    }

    #[test]
    fn transfer_buffer_policy_is_bounded() {
        assert_eq!(stream_policy(0).ceiling(), 1);
        assert_eq!(stream_policy(1).ceiling(), 1);
        assert_eq!(stream_policy(262145).ceiling(), BLOCK);
        assert_eq!(stream_policy(16 * 1048576).ceiling(), 2 * BLOCK);
        assert_eq!(stream_policy(256 * 1048576).ceiling(), 4 * BLOCK);
        assert_eq!(stream_policy(u64::MAX).ceiling(), 4 * BLOCK);
    }

    #[tokio::test]
    async fn pipelined_disk_roundtrip_preserves_tail_and_empty() {
        let dir = std::env::temp_dir().join(format!(
            "sendnear-pipeline-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        tokio::fs::create_dir(&dir).await.unwrap();
        for size in [0, 1, (BLOCK * 3 + 19) as u64, 16 * 1048576 + 3] {
            let src = dir.join(format!("source-{size}"));
            let dst = dir.join(format!("destination-{size}"));
            let digest = fixture(&src, size).await.unwrap();
            let (mut a, mut b) = tokio::io::duplex(64 * 1024);
            let mut sent = 0;
            let mut received = 0;
            let mut verified = 0;
            let mut phase = 0;
            tokio::try_join!(
                async { send_report(&mut a, &src, size, digest, |n| sent += n).await },
                async {
                    receive_report_verified(
                        &mut b,
                        &dst,
                        size,
                        digest,
                        |n| received += n,
                        |event| match event {
                            ReceivePhase::Syncing => {
                                assert_eq!(phase, 0);
                                phase = 1;
                            }
                            ReceivePhase::Verifying(total) => {
                                assert_eq!(phase, 1);
                                assert_eq!(total, size);
                                phase = 2;
                            }
                            ReceivePhase::VerifiedBytes(n) => {
                                assert_eq!(phase, 2);
                                verified += n;
                            }
                        },
                    )
                    .await?;
                    Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
                },
            )
            .unwrap();
            assert_eq!((sent, received, verified, phase), (size, size, size, 2));
            assert_eq!(
                tokio::fs::read(&src).await.unwrap(),
                tokio::fs::read(&dst).await.unwrap()
            );
        }
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[tokio::test]
    async fn fast_receive_checks_stream_and_length_without_readback() -> Result<()> {
        let dir=std::env::temp_dir().join(format!("sendnear-fast-{}",super::super::app_session::nonce()?));
        std::fs::create_dir(&dir)?;
        let result=async {
            for (index, data, size, expected, ok) in [
                (0, &b"abc"[..], 3, *blake3::hash(b"abc").as_bytes(), true),
                (1, &b""[..], 0, *blake3::hash(b"").as_bytes(), true),
                (2, &b"ab"[..], 3, *blake3::hash(b"abc").as_bytes(), false),
                (3, &b"abc"[..], 3, [0;32], false),
            ] {
                let path=dir.join(index.to_string());
                let mut input=data;
                let mut readback=false;
                let res=receive_open_with_durability(&mut input,create_receive_file(&path)?,size,expected,|_|{},|phase|{
                    if matches!(phase,ReceivePhase::Verifying(_)|ReceivePhase::VerifiedBytes(_)){readback=true;}
                },ReceiveDurability::FastTransfer).await;
                assert_eq!(res.is_ok(),ok);
                assert!(!readback);
                if ok { assert_eq!(std::fs::read(&path)?,data); }
            }
            Ok::<(),Box<dyn std::error::Error+Send+Sync>>(())
        }.await;
        std::fs::remove_dir_all(dir)?;
        result
    }

    #[tokio::test]
    async fn exclusive_receive_creation_preserves_existing_file() {
        let dir = std::env::temp_dir().join(format!(
            "sendnear-exclusive-{}",
            super::super::app_session::nonce().unwrap()
        ));
        std::fs::create_dir(&dir).unwrap();
        let target = dir.join("stage");
        std::fs::write(&target, b"existing").unwrap();
        assert!(create_receive_file(&target).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"existing");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn readback_uses_original_open_file_after_path_change() {
        let dir = std::env::temp_dir().join(format!(
            "sendnear-readback-{}",
            super::super::app_session::nonce().unwrap()
        ));
        std::fs::create_dir(&dir).unwrap();
        let target = dir.join("stage");
        let moved = dir.join("original");
        let file = create_receive_file(&target).unwrap();
        let expected = *blake3::hash(b"abc").as_bytes();
        let mut input = &b"abc"[..];
        let mut swapped = false;
        let actual = receive_open_verified(
            &mut input,
            file,
            3,
            expected,
            |_| {},
            |phase| {
                if matches!(phase, ReceivePhase::Verifying(_)) {
                    std::fs::rename(&target, &moved).unwrap();
                    std::fs::write(&target, b"bad").unwrap();
                    swapped = true;
                }
            },
        )
        .await
        .unwrap();
        assert!(swapped);
        assert_eq!(actual, expected);
        assert_eq!(std::fs::read(&moved).unwrap(), b"abc");
        assert_eq!(std::fs::read(&target).unwrap(), b"bad");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn accepts_exact_and_empty_inputs() {
        let bytes = vec![42u8; BLOCK + 17];
        let mut input = bytes.as_slice();
        assert_eq!(
            hash_exact(&mut input, bytes.len() as u64).await.unwrap(),
            *blake3::hash(&bytes).as_bytes()
        );
        let mut empty = &b""[..];
        assert_eq!(
            hash_exact(&mut empty, 0).await.unwrap(),
            *blake3::hash(b"").as_bytes()
        );
    }

    #[tokio::test]
    async fn rejects_truncated_and_growing_inputs() {
        let mut short = &b"abc"[..];
        assert!(hash_exact(&mut short, 4).await.is_err());
        let mut long = &b"abcd"[..];
        assert!(hash_exact(&mut long, 3).await.is_err());
        let mut endless = tokio::io::repeat(42);
        let result = tokio::time::timeout(Duration::from_secs(2), hash_exact(&mut endless, 1))
            .await
            .unwrap();
        assert!(result.is_err());
    }
}
