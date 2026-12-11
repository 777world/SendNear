//! Bounded full-file readback using the original owned descriptor.
use crate::Result;
use std::io::{Read, Seek, SeekFrom};
use tokio::{fs::File, sync::mpsc};

fn read_exact_digest(
    mut file: std::fs::File,
    size: u64,
    mut buffer: Vec<u8>,
    mut progress: impl FnMut(u64) -> Result<()>,
) -> Result<[u8; 32]> {
    if buffer.is_empty() || buffer.len() > sendnear_domain::resources::MAX_BLOCK {
        return Err("Invalid verification buffer".into());
    }
    if !file.metadata()?.is_file() || file.metadata()?.len() != size {
        return Err("Verification destination length mismatch".into());
    }
    file.seek(SeekFrom::Start(0))?;
    let mut hash = blake3::Hasher::new();
    let mut done = 0u64;
    while done < size {
        let n = (size - done).min(buffer.len() as u64) as usize;
        file.read_exact(&mut buffer[..n])?;
        hash.update(&buffer[..n]);
        done += n as u64;
        progress(done)?;
    }
    if file.read(&mut buffer[..1])? != 0 || file.metadata()?.len() != size {
        return Err("Verification destination grew".into());
    }
    Ok(*hash.finalize().as_bytes())
}

/// The caller has completed sync_all; no worker writes or publishes the file.
/// The one-slot channel carries cumulative bytes, never payloads. Dropping
/// the receiver stops readback at its next chunk boundary.
pub(crate) async fn readback(
    file: File,
    size: u64,
    buffer: Vec<u8>,
    mut report: impl FnMut(u64) + Send,
) -> Result<[u8; 32]> {
    let file = file.into_std().await;
    let (tx, mut rx) = mpsc::channel::<u64>(1);
    let mut job = tokio::task::spawn_blocking(move || {
        read_exact_digest(file,size,buffer,|done| {
            match tx.try_send(done) {
                Ok(()) | Err(mpsc::error::TrySendError::Full(_)) => Ok(()),
                Err(mpsc::error::TrySendError::Closed(_)) => Err("Readback cancelled".into()),
            }
        })
    });
    let mut reported = 0;
    let mut open = true;
    loop {
        tokio::select! {
            result = &mut job => {
                let digest = result??;
                if reported < size { report(size-reported); }
                return Ok(digest);
            }
            sample = rx.recv(), if open => {
                match sample {
                    Some(done) if done >= reported && done <= size => {
                        report(done-reported);
                        reported=done;
                    }
                    Some(_) => return Err("Invalid readback progress".into()),
                    None => open=false,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn readback_checks_exact_length_and_reports_all_bytes() -> Result<()> {
        let path=std::env::temp_dir().join(format!("sendnear-readback-{}",crate::app_session::nonce()?));
        let mut f=std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(&path)?;
        let data=vec![23u8; 2*1024*1024+17];
        let result=async {
            use std::io::Write;
            f.write_all(&data)?;
            f.sync_all()?;
            let mut done=0;
            let hash=readback(File::from_std(f),data.len() as u64,vec![0;1024*1024],|n|done+=n).await?;
            assert_eq!(done,data.len() as u64);
            assert_eq!(hash,*blake3::hash(&data).as_bytes());
            assert!(read_exact_digest(std::fs::File::open(&path)?,data.len() as u64-1,vec![0;1024],|_|Ok(())).is_err());
            assert!(read_exact_digest(std::fs::File::open(&path)?,data.len() as u64+1,vec![0;1024],|_|Ok(())).is_err());
            Ok::<(),Box<dyn std::error::Error+Send+Sync>>(())
        }.await;
        std::fs::remove_file(path)?;
        result
    }
}
