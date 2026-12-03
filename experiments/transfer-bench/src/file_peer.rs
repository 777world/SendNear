//! Experimental file exchange on already authenticated streams.
//! All paths, lengths and expected hashes are locally provisioned; no peer-controlled paths.
//! Not a production wire protocol or recovery implementation.
use super::{Result, disk, verify};
use std::path::{Path, PathBuf};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
type Digest = [u8; 32];

#[cfg(not(target_os = "android"))]
pub(super) async fn publish(stage: &Path, dest: &Path) -> Result<()> {
    tokio::fs::hard_link(stage, dest).await?;
    tokio::fs::remove_file(stage).await?;
    Ok(())
}

#[cfg(target_os = "android")]
pub(super) async fn publish(stage: &Path, dest: &Path) -> Result<()> {
    // Android's shell SELinux domain prohibits hard links. Never fall back to
    // a replacing rename or change security policy.
    let stage = stage.to_owned();
    let dest = dest.to_owned();
    tokio::task::spawn_blocking(move || {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        renameat_with(CWD, stage, CWD, dest, RenameFlags::NOREPLACE)
    })
    .await??;
    Ok(())
}

pub(super) struct Plan {
    source: Option<(PathBuf, Digest)>,
    destination: Option<(PathBuf, Digest)>,
    bytes: u64,
}

impl Plan {
    pub(super) async fn new(
        source: &str,
        destination: &str,
        expected: &str,
        bytes: u64,
    ) -> Result<Self> {
        let source = if source == "-" {
            None
        } else {
            let p = PathBuf::from(source);
            if !tokio::fs::symlink_metadata(&p).await?.file_type().is_file() {
                return Err("source must be a regular file".into());
            }
            let h = disk::hash_file(&p, bytes).await?;
            Some((p, h))
        };
        let destination = if destination == "-" {
            if expected != "-" {
                return Err("unexpected receive hash".into());
            }
            None
        } else {
            let p = PathBuf::from(destination);
            let h = *blake3::Hash::from_hex(expected)?.as_bytes();
            match tokio::fs::symlink_metadata(&p).await {
                Ok(_) => return Err("destination already exists".into()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
            Some((p, h))
        };
        if source.is_none() && destination.is_none() {
            return Err("at least one file direction required".into());
        }
        Ok(Self {
            source,
            destination,
            bytes,
        })
    }

    async fn send<W: AsyncWrite + Unpin>(&self, w: &mut W) -> Result<Option<Digest>> {
        if let Some((p, h)) = &self.source {
            disk::send(w, p, self.bytes, *h).await?;
            Ok(Some(*h))
        } else {
            Ok(None)
        }
    }

    async fn receive<R: AsyncRead + Unpin>(&self, r: &mut R) -> Result<Option<Digest>> {
        if let Some((p, h)) = &self.destination {
            let mut stage = p.as_os_str().to_os_string();
            stage.push(".sendnear-partial");
            let stage = PathBuf::from(stage);
            let actual = disk::receive(r, &stage, self.bytes, *h).await?;
            // Commit only verified contents, with an atomic no-overwrite primitive.
            publish(&stage, p).await?;
            Ok(Some(actual))
        } else {
            Ok(None)
        }
    }

    pub(super) async fn resume<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
        &self,
        r: &mut R,
        w: &mut W,
        peer: Option<Digest>,
    ) -> Result<()> {
        match (&self.source, &self.destination) {
            (Some((path, hash)), None) => super::resume::send(r, w, path, self.bytes, *hash).await,
            (None, Some((path, hash))) => {
                super::resume::receive(r, w, path, self.bytes, *hash, peer).await
            }
            _ => Err("resume experiment requires exactly one direction per connection".into()),
        }
    }

    pub(super) async fn exchange<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
        &self,
        r: &mut R,
        w: &mut W,
    ) -> Result<()> {
        // Independent read/write halves avoid full-duplex flow-control deadlock.
        let (sent, received) = tokio::try_join!(self.send(w), self.receive(r))?;
        let send_ack = async {
            if let Some(h) = received {
                w.write_all(&h).await?;
                w.flush().await?;
            }
            Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
        };
        let read_ack = async {
            if let Some(h) = sent {
                let mut a = [0; 32];
                r.read_exact(&mut a).await?;
                verify(h, a)?;
            }
            Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
        };
        tokio::try_join!(send_ack, read_ack)?;
        Ok(())
    }
}
pub(super) async fn fixture(path: &Path, bytes: u64, seed: &str) -> Result<()> {
    let hash = disk::fixture_seeded(path, bytes, seed.as_bytes()).await?;
    println!("FIXTURE {}", blake3::Hash::from_bytes(hash).to_hex());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let p = std::env::temp_dir().join(format!(
                "sendnear-filetest-{}-{}-{}",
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
    #[tokio::test]
    async fn duplex_file_roundtrip() {
        let t = Temp::new();
        let a = t.0.join("a.bin");
        let b = t.0.join("b.bin");
        let ar = t.0.join("a-received");
        let br = t.0.join("b-received");
        let size = 777_777;
        let ah = disk::fixture_seeded(&a, size, b"a").await.unwrap();
        let bh = disk::fixture_seeded(&b, size, b"b").await.unwrap();
        let pa = Plan::new(
            a.to_str().unwrap(),
            ar.to_str().unwrap(),
            &blake3::Hash::from_bytes(bh).to_hex(),
            size,
        )
        .await
        .unwrap();
        let pb = Plan::new(
            b.to_str().unwrap(),
            br.to_str().unwrap(),
            &blake3::Hash::from_bytes(ah).to_hex(),
            size,
        )
        .await
        .unwrap();
        let (left, right) = tokio::io::duplex(8192);
        let (mut lr, mut lw) = tokio::io::split(left);
        let (mut rr, mut rw) = tokio::io::split(right);
        tokio::time::timeout(std::time::Duration::from_secs(20), async {
            tokio::try_join!(pa.exchange(&mut lr, &mut lw), pb.exchange(&mut rr, &mut rw))
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(disk::hash_file(&ar, size).await.unwrap(), bh);
        assert_eq!(disk::hash_file(&br, size).await.unwrap(), ah);
        assert!(
            Plan::new(
                "-",
                ar.to_str().unwrap(),
                &blake3::Hash::from_bytes(bh).to_hex(),
                size
            )
            .await
            .is_err()
        );
    }
    #[tokio::test]
    async fn wrong_hash_never_published() {
        let t = Temp::new();
        let dest = t.0.join("received");
        let wrong = blake3::hash(b"wrong").to_hex();
        let p = Plan::new("-", dest.to_str().unwrap(), &wrong, 3)
            .await
            .unwrap();
        let mut input = &b"abc"[..];
        assert!(p.receive(&mut input).await.is_err());
        assert!(!dest.exists());
    }
    #[tokio::test]
    async fn truncated_file_never_published() {
        let t = Temp::new();
        let dest = t.0.join("received");
        let h = blake3::hash(b"abc").to_hex();
        let p = Plan::new("-", dest.to_str().unwrap(), &h, 3).await.unwrap();
        let mut input = &b"ab"[..];
        assert!(p.receive(&mut input).await.is_err());
        assert!(!dest.exists());
    }
    #[tokio::test]
    async fn collision_after_plan_preserves_existing_file() {
        let t = Temp::new();
        let dest = t.0.join("received");
        let h = blake3::hash(b"abc").to_hex();
        let p = Plan::new("-", dest.to_str().unwrap(), &h, 3).await.unwrap();
        tokio::fs::write(&dest, b"keep").await.unwrap();
        let mut input = &b"abc"[..];
        assert!(p.receive(&mut input).await.is_err());
        assert_eq!(tokio::fs::read(&dest).await.unwrap(), b"keep");
    }
}
