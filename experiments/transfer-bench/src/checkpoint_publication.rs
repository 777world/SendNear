//! Windows public destination for completed granular receipts.
use super::{identity, locked, pin_existing};
use crate::{Result, app_session, owned_stage::OwnedStage};
use sendnear_domain::manifest::ManifestEntry;
use std::{
    fs::File,
    path::{Path, PathBuf},
};
use tokio::io::AsyncReadExt;

pub(crate) struct Destination {
    path: PathBuf,
    _pins: Vec<File>,
}
impl Destination {
    pub(crate) async fn prepare(root: &Path, path: &Path) -> Result<Self> {
        if !path.is_absolute()
            || path.as_os_str().len() > 4096
            || path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err("Invalid receive destination".into());
        }
        let pins = app_session::safe_inbox(path).await?;
        let path = std::fs::canonicalize(path)?;
        let root = std::fs::canonicalize(root)?;
        let destination = path.to_string_lossy().to_lowercase();
        let app = root.to_string_lossy().to_lowercase();
        // The isolated Windows QA build uses this exact local subdirectory.
        let qa = root.join("qa-received").to_string_lossy().to_lowercase();
        if (destination == app || destination.starts_with(&(app + "\\"))) && destination != qa {
            return Err("Choose a public destination outside app storage".into());
        }
        Ok(Self { path, _pins: pins })
    }
    pub(crate) async fn allocate(&self, id: &str) -> Result<BatchFolder> {
        if sendnear_domain::transfer::TransferId::parse(id).is_none() {
            return Err("Invalid destination batch identity".into());
        }
        let folder = self.path.join(id);
        // Never merge a previously existing batch or follow a linked directory.
        tokio::fs::create_dir(&folder).await?;
        let pin = app_session::pin_directory(&folder)?;
        Ok(BatchFolder { folder, _pin: pin })
    }
}
pub(crate) struct BatchFolder {
    folder: PathBuf,
    _pin: File,
}
pub(crate) struct Saved {
    pub path: PathBuf,
    pub private_retained: bool,
}
impl BatchFolder {
    pub(crate) async fn publish(
        &self,
        root: &Path,
        relative: &str,
        entry: &ManifestEntry,
    ) -> Result<Saved> {
        let mut parts = relative.split('/');
        let group = parts.next().ok_or("Missing source group")?;
        let name = parts.next().ok_or("Missing source name")?;
        if sendnear_domain::transfer::TransferId::parse(group).is_none()
            || name != entry.name
            || parts.next().is_some()
            || !sendnear_domain::manifest::valid_relative_path(name)
            || name.starts_with('.')
            || name.contains('\\')
        {
            return Err("Invalid completed source receipt".into());
        }
        let source = root.join("received").join(group).join(name);
        let _source_pins = pin_existing(source.parent().ok_or("Missing private directory")?)?;
        let original = locked(&source, false, true)?;
        identity(&original, true)?;
        if original.metadata()?.len() != entry.size {
            return Err("Private source length changed".into());
        }
        let target = self.folder.join(name);
        let partial = self
            .folder
            .join(format!(".sendnear-{}.partial", app_session::nonce()?));
        let stage = OwnedStage::create(&partial)?;
        let mut reader = tokio::fs::File::from_std(original.try_clone()?);
        // Existing secure storage path checks exact payload and performs full
        // durable readback. The source remains locked until the copy is published.
        crate::disk::receive_open_verified(
            &mut reader,
            stage.stream()?,
            entry.size,
            entry.hash,
            |_| {},
            |_| {},
        )
        .await?;
        if reader.read(&mut [0u8; 1]).await? != 0 {
            return Err("Private source grew".into());
        }
        drop(reader);
        stage.publish(&target)?;
        let private_retained = crate::owned_stage::delete_handle(&original).is_err();
        Ok(Saved {
            path: target,
            private_retained,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    #[tokio::test]
    async fn verified_publication_is_confined_and_no_overwrite() -> Result<()> {
        let fixture = Fixture(
            std::env::temp_dir().join(format!("sendnear-public-{}", app_session::nonce()?)),
        );
        let root = fixture.0.join("app");
        let out = fixture.0.join("output");
        let group = "a".repeat(32);
        let id = "b".repeat(32);
        let private = root.join("received").join(&group);
        std::fs::create_dir_all(&private)?;
        std::fs::create_dir(&out)?;
        assert!(
            Destination::prepare(&root, &root.join("received"))
                .await
                .is_err()
        );
        let dest = Destination::prepare(&root, &out).await?;
        let batch = dest.allocate(&id).await?;
        assert!(dest.allocate(&id).await.is_err());
        let payload = b"verified contents";
        let entry = ManifestEntry {
            name: "a.bin".into(),
            size: payload.len() as u64,
            hash: *blake3::hash(payload).as_bytes(),
        };
        std::fs::write(private.join("a.bin"), payload)?;
        let result = batch
            .publish(&root, &format!("{group}/a.bin"), &entry)
            .await?;
        assert!(!result.private_retained);
        assert_eq!(std::fs::read(&result.path)?, payload);
        assert!(!private.join("a.bin").exists());
        std::fs::write(private.join("a.bin"), payload)?;
        assert!(
            batch
                .publish(&root, &format!("{group}/a.bin"), &entry)
                .await
                .is_err()
        );
        assert_eq!(std::fs::read(private.join("a.bin"))?, payload);
        assert_eq!(std::fs::read(&result.path)?, payload);
        let bad = ManifestEntry {
            name: "bad.bin".into(),
            size: 3,
            hash: *blake3::hash(b"abc").as_bytes(),
        };
        std::fs::write(private.join("bad.bin"), b"xyz")?;
        assert!(
            batch
                .publish(&root, &format!("{group}/bad.bin"), &bad)
                .await
                .is_err()
        );
        assert!(private.join("bad.bin").exists());
        assert!(!batch.folder.join("bad.bin").exists());
        let empty = ManifestEntry {
            name: "empty.bin".into(),
            size: 0,
            hash: *blake3::hash(&[]).as_bytes(),
        };
        std::fs::write(private.join("empty.bin"), [])?;
        let saved = batch
            .publish(&root, &format!("{group}/empty.bin"), &empty)
            .await?;
        assert_eq!(std::fs::metadata(saved.path)?.len(), 0);
        assert!(batch.publish(&root, "../empty.bin", &empty).await.is_err());
        assert_eq!(std::fs::read_dir(&batch.folder)?.count(), 2);
        drop(batch);
        drop(dest);
        Ok(())
    }
}
