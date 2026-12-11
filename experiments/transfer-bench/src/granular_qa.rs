//! Isolated transport acceptance for the granular coordinator.
//! Uses real mutual TLS, real files and durable checkpoints in a private test
//! directory. This test adapter is intentionally not exposed to app requests.
use super::{Result, tls_configs, verify};
use rustls::pki_types::ServerName;
use sendnear_domain::{
    granular::{Batch, CHECKPOINT_BYTES, Command, Event, Lease, State},
    manifest::{Manifest, ManifestEntry},
    transfer::TransferId,
};
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    fs,
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Result<Self> {
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|_| "QA fixture randomness unavailable")?;
        let path =
            std::env::temp_dir().join(format!("sendnear-granular-{}", u128::from_be_bytes(random)));
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            eprintln!("Granular QA fixture cleanup: {e}");
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    Complete,
    Pause,
    Cancel,
}

fn stage(root: &Path, lease: Lease) -> PathBuf {
    root.join(format!("{}.partial", lease.index()))
}
fn dest(root: &Path, lease: Lease) -> PathBuf {
    root.join(format!("{}.saved", lease.index()))
}

struct PairedTls {
    client: tokio_rustls::TlsConnector,
    server: tokio_rustls::TlsAcceptor,
}
impl PairedTls {
    fn new() -> Result<Self> {
        let (client, server) = tls_configs()?;
        Ok(Self {
            client: tokio_rustls::TlsConnector::from(Arc::new(client)),
            server: tokio_rustls::TlsAcceptor::from(Arc::new(server)),
        })
    }
}
async fn lane(
    root: &Path,
    batch: &Mutex<Batch>,
    paired: &PairedTls,
    lease: Lease,
    stop: Stop,
) -> Result<u64> {
    let (size, hash, binding) = {
        let guard = batch.lock().map_err(|_| "QA coordinator unavailable")?;
        let file = &guard.manifest().files()[lease.index()];
        let mut h = blake3::Hasher::new_derive_key("SendNear granular isolated QA binding");
        h.update(guard.id().as_str().as_bytes());
        for entry in guard.manifest().files() {
            h.update(&(entry.name.len() as u64).to_be_bytes());
            h.update(entry.name.as_bytes());
            h.update(&entry.size.to_be_bytes());
            h.update(&entry.hash);
        }
        (file.size, file.hash, *h.finalize().as_bytes())
    };
    let source = root.join(format!("{}.source", lease.index()));
    let partial = stage(root, lease);
    let output = dest(root, lease);
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let address = listener.local_addr()?;
    let tx = async {
        let mut input = fs::File::open(&source).await?;
        if input.metadata().await?.len() != size {
            return Err("QA source size changed".into());
        }
        let socket = TcpStream::connect(address).await?;
        let mut stream = paired
            .client
            .connect(ServerName::try_from("localhost")?, socket)
            .await?;
        stream.write_all(&binding).await?;
        stream.write_u64(lease.index() as u64).await?;
        stream.write_u64(lease.generation()).await?;
        stream.write_u64(lease.offset()).await?;
        stream.flush().await?;
        let mut prefix = [0; 32];
        stream.read_exact(&mut prefix).await?;
        let mut whole = blake3::Hasher::new();
        let mut buf = vec![0; CHECKPOINT_BYTES as usize];
        let mut offset = 0;
        while offset < lease.offset() {
            let n = (lease.offset() - offset).min(CHECKPOINT_BYTES) as usize;
            input.read_exact(&mut buf[..n]).await?;
            whole.update(&buf[..n]);
            offset += n as u64;
        }
        verify(prefix, *whole.finalize().as_bytes())?;
        let mut sent = 0;
        while offset < size {
            let n = (size - offset).min(CHECKPOINT_BYTES) as usize;
            input.read_exact(&mut buf[..n]).await?;
            whole.update(&buf[..n]);
            stream.write_u8(1).await?;
            stream.write_all(blake3::hash(&buf[..n]).as_bytes()).await?;
            stream.write_all(&buf[..n]).await?;
            stream.flush().await?;
            offset += n as u64;
            sent += n as u64;
            if stream.read_u64().await? != offset {
                return Err("Invalid durable ACK".into());
            }
            {
                let mut guard = batch.lock().map_err(|_| "QA coordinator unavailable")?;
                guard.event(lease, Event::Checkpoint(offset))?;
                if stop != Stop::Complete {
                    let rev = guard.rows()[lease.index()].revision();
                    guard.command(
                        lease.index(),
                        rev,
                        if stop == Stop::Pause {
                            Command::Pause
                        } else {
                            Command::Cancel
                        },
                    )?;
                }
            }
            if stop != Stop::Complete {
                let code = if stop == Stop::Cancel { 3 } else { 0 };
                stream.write_u8(code).await?;
                stream.flush().await?;
                if stream.read_u8().await? != code {
                    return Err("Invalid stop ACK".into());
                }
                return Ok((sent, offset));
            }
        }
        verify(hash, *whole.finalize().as_bytes())?;
        if input.read(&mut buf[..1]).await? != 0 {
            return Err("QA source grew".into());
        }
        stream.write_u8(2).await?;
        stream.flush().await?;
        let mut receipt = [0; 32];
        stream.read_exact(&mut receipt).await?;
        verify(hash, receipt)?;
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>((sent, offset))
    };
    let rx = async {
        let (socket, _) = listener.accept().await?;
        let mut stream = paired.server.accept(socket).await?;
        let mut offered = [0; 32];
        stream.read_exact(&mut offered).await?;
        verify(binding, offered)?;
        if stream.read_u64().await? != lease.index() as u64
            || stream.read_u64().await? != lease.generation()
            || stream.read_u64().await? != lease.offset()
        {
            return Err("QA lane binding mismatch".into());
        }
        let mut file = if lease.offset() == 0 {
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&partial)
                .await?
        } else {
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&partial)
                .await?
        };
        if file.metadata().await?.len() != lease.offset() {
            return Err("QA checkpoint length mismatch".into());
        }
        let mut whole = blake3::Hasher::new();
        let mut buf = vec![0; CHECKPOINT_BYTES as usize];
        let mut offset = 0;
        while offset < lease.offset() {
            let n = (lease.offset() - offset).min(CHECKPOINT_BYTES) as usize;
            file.read_exact(&mut buf[..n]).await?;
            whole.update(&buf[..n]);
            offset += n as u64;
        }
        stream.write_all(whole.finalize().as_bytes()).await?;
        stream.flush().await?;
        loop {
            match stream.read_u8().await? {
                code @ (0 | 3) => {
                    file.sync_all().await?;
                    drop(file);
                    if code == 3 {
                        fs::remove_file(&partial).await?;
                    }
                    stream.write_u8(code).await?;
                    stream.flush().await?;
                    return Ok::<_, Box<dyn std::error::Error + Send + Sync>>(());
                }
                1 if offset < size => {
                    let n = (size - offset).min(CHECKPOINT_BYTES) as usize;
                    let mut expected = [0; 32];
                    stream.read_exact(&mut expected).await?;
                    stream.read_exact(&mut buf[..n]).await?;
                    verify(expected, *blake3::hash(&buf[..n]).as_bytes())?;
                    file.write_all(&buf[..n]).await?;
                    file.flush().await?;
                    file.sync_all().await?;
                    whole.update(&buf[..n]);
                    offset += n as u64;
                    stream.write_u64(offset).await?;
                    stream.flush().await?;
                }
                2 if offset == size => {
                    verify(hash, *whole.finalize().as_bytes())?;
                    {
                        batch
                            .lock()
                            .map_err(|_| "QA coordinator unavailable")?
                            .event(lease, Event::VerificationStarted)?;
                    }
                    file.seek(std::io::SeekFrom::Start(0)).await?;
                    let mut readback = blake3::Hasher::new();
                    let mut left = size;
                    while left > 0 {
                        let n = left.min(CHECKPOINT_BYTES) as usize;
                        file.read_exact(&mut buf[..n]).await?;
                        readback.update(&buf[..n]);
                        left -= n as u64;
                    }
                    if file.read(&mut buf[..1]).await? != 0 {
                        return Err("QA stage grew".into());
                    }
                    verify(hash, *readback.finalize().as_bytes())?;
                    file.sync_all().await?;
                    drop(file);
                    {
                        batch
                            .lock()
                            .map_err(|_| "QA coordinator unavailable")?
                            .event(lease, Event::PublicationSealed)?;
                    }
                    fs::hard_link(&partial, &output).await?;
                    fs::remove_file(&partial).await?;
                    stream.write_all(&hash).await?;
                    stream.flush().await?;
                    return Ok(());
                }
                _ => return Err("QA invalid lane frame".into()),
            }
        }
    };
    let ((sent, offset), ()) =
        tokio::time::timeout(Duration::from_secs(30), async { tokio::try_join!(tx, rx) }).await??;
    let event = match stop {
        Stop::Complete => Event::Published,
        Stop::Pause => Event::Paused(offset),
        Stop::Cancel => Event::Cancelled,
    };
    batch
        .lock()
        .map_err(|_| "QA coordinator unavailable")?
        .event(lease, event)?;
    Ok(sent)
}

#[tokio::test]
async fn independent_mutual_tls_pause_resume_cancel() -> Result<()> {
    let root = Fixture::new()?;
    let mut entries = Vec::new();
    let size = CHECKPOINT_BYTES * 2 + 123;
    for i in 0..5 {
        let bytes: Vec<u8> = (0..size)
            .map(|n| ((n % 251 + i * 17) % 256) as u8)
            .collect();
        let source = root.0.join(format!("{i}.source"));
        fs::write(&source, &bytes).await?;
        entries.push(ManifestEntry {
            name: format!("{i}.bin"),
            size,
            hash: *blake3::hash(&bytes).as_bytes(),
        });
    }
    let batch = Mutex::new(Batch::new(
        TransferId::parse("0123456789abcdef0123456789abcdef").ok_or("Invalid fixture ID")?,
        Manifest::new(entries)?,
    ));
    let admit = || -> Result<Lease> {
        Ok(batch
            .lock()
            .map_err(|_| "QA coordinator unavailable")?
            .admit()?
            .ok_or("No eligible lane")?)
    };
    let paired = PairedTls::new()?;
    let a = admit()?;
    let b = admit()?;
    assert!(batch.lock().unwrap().admit()?.is_none());
    let (first, second) = tokio::try_join!(
        lane(&root.0, &batch, &paired, a, Stop::Pause),
        lane(&root.0, &batch, &paired, b, Stop::Complete)
    )?;
    assert_eq!(first, CHECKPOINT_BYTES);
    assert_eq!(second, size);
    assert_eq!(
        fs::metadata(stage(&root.0, a)).await?.len(),
        CHECKPOINT_BYTES
    );
    assert_eq!(batch.lock().unwrap().rows()[0].state(), State::Paused);
    assert_eq!(batch.lock().unwrap().rows()[1].state(), State::Completed);
    let c = admit()?;
    let d = admit()?;
    let (third, fourth) = tokio::try_join!(
        lane(&root.0, &batch, &paired, c, Stop::Complete),
        lane(&root.0, &batch, &paired, d, Stop::Cancel)
    )?;
    assert_eq!(third, size);
    assert_eq!(fourth, CHECKPOINT_BYTES);
    assert_eq!(
        fs::metadata(stage(&root.0, d)).await.unwrap_err().kind(),
        ErrorKind::NotFound
    );
    assert_eq!(
        fs::metadata(dest(&root.0, d)).await.unwrap_err().kind(),
        ErrorKind::NotFound
    );
    {
        let mut guard = batch.lock().unwrap();
        assert_eq!(guard.rows()[0].state(), State::Paused);
        assert_eq!(guard.rows()[2].state(), State::Completed);
        assert_eq!(guard.rows()[3].state(), State::Cancelled);
        let rev = guard.rows()[0].revision();
        guard.command(0, rev, Command::Resume)?;
    }
    let resumed = admit()?;
    let fifth = admit()?;
    assert_eq!(resumed.index(), 0);
    assert_eq!(resumed.offset(), CHECKPOINT_BYTES);
    assert_ne!(resumed.generation(), a.generation());
    let (suffix, last) = tokio::try_join!(
        lane(&root.0, &batch, &paired, resumed, Stop::Complete),
        lane(&root.0, &batch, &paired, fifth, Stop::Complete)
    )?;
    assert_eq!(suffix, size - CHECKPOINT_BYTES);
    assert_eq!(last, size);
    for lease in [resumed, b, c, fifth] {
        assert_eq!(
            fs::read(root.0.join(format!("{}.source", lease.index()))).await?,
            fs::read(dest(&root.0, lease)).await?
        );
    }
    let summary = batch.lock().unwrap().summary();
    assert_eq!(summary.completed, 4);
    assert_eq!(summary.cancelled, 1);
    assert_eq!(summary.completed_bytes, 4 * size);
    assert_eq!(summary.planned_bytes, 5 * size);
    assert!(summary.terminal);
    eprintln!(
        "PASS real mutual TLS lanes: 4 files byte-identical, one cancelled, 4 MiB retained and not retransmitted"
    );
    Ok(())
}
