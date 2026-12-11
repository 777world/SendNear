//! Bounded, descriptor-owned durable writes for already validated small files.
use crate::Result;
use sendnear_domain::resources::MAX_BLOCK;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
};

/// Consumes the owned descriptor and reuses the payload buffer for readback.
/// The caller must not acknowledge receipt until this returns successfully.
pub(crate) fn write_verified(
    mut file: File,
    mut bytes: Vec<u8>,
    expected: [u8; 32],
) -> Result<[u8; 32]> {
    if bytes.len() > MAX_BLOCK {
        return Err("Small-file storage limit exceeded".into());
    }
    let size = bytes.len() as u64;
    if !file.metadata()?.is_file() || file.metadata()?.len() != 0 {
        return Err("Destination is not an empty regular file".into());
    }
    crate::verify(expected, *blake3::hash(&bytes).as_bytes())?;
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&bytes)?;
    file.flush()?;
    file.sync_all()?;
    file.seek(SeekFrom::Start(0))?;
    if file.metadata()?.len() != size {
        return Err("File length mismatch after durable write".into());
    }
    file.read_exact(&mut bytes)?;
    if file.read(&mut [0u8; 1])? != 0 {
        return Err("File grew during verification".into());
    }
    let actual = *blake3::hash(&bytes).as_bytes();
    crate::verify(expected, actual)?;
    Ok(actual)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs::OpenOptions, path::PathBuf};
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn scratch() -> Result<Scratch> {
        let path=std::env::temp_dir().join(format!("sendnear-small-{}",crate::app_session::nonce()?));
        std::fs::create_dir(&path)?;
        Ok(Scratch(path))
    }
    fn create(path: &std::path::Path) -> Result<File> {
        Ok(OpenOptions::new().read(true).write(true).create_new(true).open(path)?)
    }
    #[test]
    fn exact_boundary_empty_and_invalid_payload() -> Result<()> {
        let dir=scratch()?;
        for size in [0, 1, 262147, MAX_BLOCK] {
            let path=dir.0.join(size.to_string());
            let data=vec![0x69;size];
            let expected=*blake3::hash(&data).as_bytes();
            assert_eq!(write_verified(create(&path)?,data.clone(),expected)?,expected);
            assert_eq!(std::fs::read(path)?,data);
        }
        let bad=dir.0.join("bad");
        assert!(write_verified(create(&bad)?,vec![1], [0;32]).is_err());
        assert_eq!(std::fs::metadata(bad)?.len(),0);
        let oversized=dir.0.join("oversize");
        assert!(write_verified(create(&oversized)?,vec![0;MAX_BLOCK+1],[0;32]).is_err());
        assert_eq!(std::fs::metadata(oversized)?.len(),0);
        let occupied=dir.0.join("occupied");
        let mut file=create(&occupied)?;
        file.write_all(b"keep")?;
        assert!(write_verified(file,vec![1],*blake3::hash(&[1]).as_bytes()).is_err());
        assert_eq!(std::fs::read(occupied)?,b"keep");
        Ok(())
    }
}
