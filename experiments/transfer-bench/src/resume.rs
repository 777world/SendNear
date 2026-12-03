//! Controlled one-way recovery experiment; no remote-supplied paths.
//! Authenticated manifest + validated contiguous prefix. Not a production journal.
use super::{Result, disk, file_peer, verify};
use std::path::Path;
use tokio::{
    fs::{File, OpenOptions},
    io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite, AsyncWriteExt},
};
const CHUNK: u64 = 1024 * 1024;
const MAGIC: &[u8; 8] = b"SNRSM001";
type Digest = [u8; 32];

async fn read_hash<R: AsyncRead + Unpin>(r: &mut R) -> Result<Digest> {
    let mut h = [0; 32];
    r.read_exact(&mut h).await?;
    Ok(h)
}
async fn prefix(file: &mut File, len: u64, buf: &mut [u8]) -> Result<blake3::Hasher> {
    file.seek(std::io::SeekFrom::Start(0)).await?;
    let mut h = blake3::Hasher::new();
    let mut left = len;
    while left > 0 {
        let n = left.min(buf.len() as u64) as usize;
        file.read_exact(&mut buf[..n]).await?;
        h.update(&buf[..n]);
        left -= n as u64;
    }
    Ok(h)
}
fn boundary(len: u64, size: u64) -> Result<u64> {
    if len > size {
        return Err("staging length exceeds manifest".into());
    }
    Ok(if len == size {
        len
    } else {
        len / CHUNK * CHUNK
    })
}
pub(super) async fn send<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    r: &mut R,
    w: &mut W,
    path: &Path,
    size: u64,
    expected: Digest,
) -> Result<()> {
    let mut file = File::open(path).await?;
    if !file.metadata().await?.is_file() || file.metadata().await?.len() != size {
        return Err("source changed".into());
    }
    w.write_all(MAGIC).await?;
    w.write_u64(size).await?;
    w.write_all(&expected).await?;
    w.flush().await?;
    let offset = r.read_u64().await?;
    let requested = read_hash(r).await?;
    if boundary(offset, size)? != offset {
        return Err("invalid resume boundary".into());
    }
    let mut buf = vec![0; CHUNK as usize];
    let mut whole = prefix(&mut file, offset, &mut buf).await?;
    verify(requested, *whole.finalize().as_bytes()).map_err(|_| "resume prefix mismatch")?;
    w.write_u8(1).await?;
    w.flush().await?;
    println!("RESUME_SEND offset={offset} remaining={}", size - offset);
    let mut left = size - offset;
    while left > 0 {
        let n = left.min(CHUNK) as usize;
        file.read_exact(&mut buf[..n]).await?;
        whole.update(&buf[..n]);
        w.write_all(blake3::hash(&buf[..n]).as_bytes()).await?;
        w.write_all(&buf[..n]).await?;
        left -= n as u64;
    }
    if file.read(&mut buf[..1]).await? != 0 {
        return Err("source grew".into());
    }
    verify(expected, *whole.finalize().as_bytes())?;
    w.flush().await?;
    verify(expected, read_hash(r).await?)?;
    Ok(())
}
pub(super) async fn receive<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    r: &mut R,
    w: &mut W,
    dest: &Path,
    size: u64,
    expected: Digest,
    peer: Option<Digest>,
) -> Result<()> {
    let mut magic = [0; 8];
    r.read_exact(&mut magic).await?;
    if &magic != MAGIC || r.read_u64().await? != size {
        return Err("resume manifest mismatch".into());
    }
    verify(expected, read_hash(r).await?)?;
    let mut stage = dest.as_os_str().to_os_string();
    stage.push(".sendnear-partial");
    let stage = std::path::PathBuf::from(stage);
    let mut journal = if let Some(peer) = peer {
        let mut db_path = dest.as_os_str().to_os_string();
        db_path.push(".sendnear-journal.sqlite3");
        let db_path = std::path::PathBuf::from(db_path);
        Some(
            tokio::task::spawn_blocking(move || {
                super::journal::Journal::open(&db_path, size, expected, peer)
            })
            .await??,
        )
    } else {
        None
    };
    let mut file = match tokio::fs::symlink_metadata(&stage).await {
        Ok(m) if m.file_type().is_file() => {
            OpenOptions::new()
                .read(true)
                .write(true)
                .open(&stage)
                .await?
        }
        Ok(_) => return Err("invalid staging file type".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&stage)
                .await?
        }
        Err(e) => return Err(e.into()),
    };
    let len = file.metadata().await?.len();
    let offset = if let Some(j) = &journal {
        let offset = j.checkpoint().offset;
        if offset > len || boundary(offset, size)? != offset || len > size {
            return Err("invalid journal/staging length".into());
        }
        offset
    } else {
        boundary(len, size)?
    };
    let mut buf = vec![0; CHUNK as usize];
    let mut whole = prefix(&mut file, offset, &mut buf).await?;
    if let Some(j) = &journal {
        j.validate(offset, *whole.finalize().as_bytes())?;
    }
    w.write_u64(offset).await?;
    w.write_all(whole.finalize().as_bytes()).await?;
    w.flush().await?;
    if r.read_u8().await? != 1 {
        return Err("resume not accepted".into());
    }
    // Do not modify retained content before the authenticated peer accepts its hash.
    file.set_len(offset).await?;
    file.seek(std::io::SeekFrom::Start(offset)).await?;
    println!("RESUME_RECEIVE offset={offset} remaining={}", size - offset);
    let mut left = size - offset;
    while left > 0 {
        let n = left.min(CHUNK) as usize;
        let chunk = read_hash(r).await?;
        r.read_exact(&mut buf[..n]).await?;
        verify(chunk, *blake3::hash(&buf[..n]).as_bytes())?;
        file.write_all(&buf[..n]).await?;
        file.flush().await?;
        file.sync_data().await?;
        whole.update(&buf[..n]);
        left -= n as u64;
        if let Some(mut j) = journal.take() {
            let cp = super::journal::Checkpoint {
                offset: size - left,
                hash: *whole.finalize().as_bytes(),
            };
            journal = Some(
                tokio::task::spawn_blocking(move || {
                    j.commit(cp)?;
                    Ok::<_, Box<dyn std::error::Error + Send + Sync>>(j)
                })
                .await??,
            );
        }
    }
    verify(expected, *whole.finalize().as_bytes())?;
    file.sync_all().await?;
    drop(file);
    verify(expected, disk::hash_file(&stage, size).await?)?;
    file_peer::publish(&stage, dest).await?;
    w.write_all(&expected).await?;
    w.flush().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Temp(std::path::PathBuf);
    impl Temp {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let p = std::env::temp_dir().join(format!(
                "sendnear-resume-{}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    async fn case(corrupt: bool) {
        let t = Temp::new();
        let src = t.0.join("src");
        let dst = t.0.join("dst");
        let stage = t.0.join("dst.sendnear-partial");
        let size = CHUNK * 2 + 123;
        let h = disk::fixture_seeded(&src, size, b"resume-test")
            .await
            .unwrap();
        let mut data = tokio::fs::read(&src).await.unwrap();
        data.truncate(CHUNK as usize + 17);
        if corrupt {
            data[0] ^= 1;
        }
        tokio::fs::write(&stage, &data).await.unwrap();
        let (a, b) = tokio::io::duplex(65536);
        let (mut ar, mut aw) = tokio::io::split(a);
        let (mut br, mut bw) = tokio::io::split(b);
        let result = tokio::time::timeout(std::time::Duration::from_secs(20), async {
            tokio::try_join!(
                send(&mut ar, &mut aw, &src, size, h),
                receive(&mut br, &mut bw, &dst, size, h, None)
            )
        })
        .await
        .unwrap();
        if corrupt {
            assert!(result.is_err());
            assert!(!dst.exists());
            assert_eq!(tokio::fs::read(&stage).await.unwrap(), data);
        } else {
            result.unwrap();
            assert_eq!(disk::hash_file(&dst, size).await.unwrap(), h);
            assert!(!stage.exists());
        }
    }
    #[tokio::test]
    async fn resume_roundtrip() {
        case(false).await;
    }
    #[tokio::test]
    async fn corrupted_prefix_rejected() {
        case(true).await;
    }
    #[test]
    fn checked_boundary() {
        assert_eq!(boundary(CHUNK + 17, CHUNK * 2).unwrap(), CHUNK);
        assert!(boundary(CHUNK * 3, CHUNK * 2).is_err());
        assert_eq!(boundary(CHUNK + 17, CHUNK + 17).unwrap(), CHUNK + 17);
    }
}
