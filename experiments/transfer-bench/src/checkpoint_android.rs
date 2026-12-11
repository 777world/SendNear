//! Android-owned checkpoint storage. All payload/ledger and publication operations
//! are relative to held private directory descriptors, never peer-supplied paths.
use super::{Digest, Ledger, MAX_SLOTS, GRANULAR_SLOTS, Spec};
use crate::Result;
use rustix::fs::{self, AtFlags, FlockOperation, Mode, OFlags, RenameFlags};
use std::{
    fs::File,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

pub(super) struct Recovery {
    pub(super) stage: File,
    pub(super) ledger: Ledger,
    pub(super) dest: PathBuf,
    folder: File,
    inbox: File,
    name: String,
    owner: u32,
}
fn private_dir(parent: &File, name: &str, owner: u32, create: bool) -> Result<File> {
    if create {
        match fs::mkdirat(parent, name, Mode::from_bits_truncate(0o700)) {
            Ok(()) => parent.sync_all()?,
            Err(rustix::io::Errno::EXIST) => {}
            Err(e) => return Err(e.into()),
        }
    }
    let dir = File::from(fs::openat(
        parent,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    let m = dir.metadata()?;
    if !m.is_dir() || m.uid() != owner || m.mode() & 0o077 != 0 {
        return Err("Unsafe private recovery directory".into());
    }
    Ok(dir)
}
fn present(parent: &File, name: &str) -> Result<bool> {
    match fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(_) => Ok(true),
        Err(rustix::io::Errno::NOENT) => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn identity(file: &File, owner: u32) -> Result<[u8; 16]> {
    let m = file.metadata()?;
    if !m.is_file() || m.uid() != owner || m.nlink() != 1 || m.mode() & 0o077 != 0 {
        return Err("Unsafe checkpoint file".into());
    }
    let mut out = [0; 16];
    out[..8].copy_from_slice(&m.dev().to_be_bytes());
    out[8..].copy_from_slice(&m.ino().to_be_bytes());
    Ok(out)
}
fn locked(parent: &File, name: &str, owner: u32, create: bool) -> Result<File> {
    let mut flags = OFlags::RDWR | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    if create {
        flags |= OFlags::CREATE | OFlags::EXCL;
    }
    let file = File::from(fs::openat(
        parent,
        name,
        flags,
        Mode::from_bits_truncate(0o600),
    )?);
    fs::flock(&file, FlockOperation::NonBlockingLockExclusive)?;
    identity(&file, owner)?;
    Ok(file)
}
impl Recovery {
    pub(super) async fn open(
        root: &Path,
        spec: &Spec,
        peer: Digest,
        existing: bool,
        inspect: bool,
    ) -> Result<Self> {
        Self::open_in(root,spec,peer,existing,inspect,false).await
    }
    pub(super) async fn open_in(root:&Path,spec:&Spec,peer:Digest,existing:bool,inspect:bool,granular:bool)->Result<Self>{
        // Android's /data/user/0 alias is canonicalized once. All children
        // thereafter use no-follow openat against pinned directory handles.
        let root = std::fs::canonicalize(root)?;
        let root_fd = File::from(fs::open(
            &root,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?);
        let owner = root_fd.metadata()?.uid();
        let parent = private_dir(&root_fd, if granular {"checkpoint-v2"} else {"checkpoint-v1"}, owner, !existing)?;
        // Bound retained partial payloads separately from completed replay
        // tombstones. Never silently erase a user's retained recovery data.
        if !present(&parent, &spec.id)? {
            const MAX_TOMBSTONES: usize = 4096;
            let (mut count, mut terminal) = (0, 0);
            for entry in fs::Dir::read_from(&parent)? {
                let entry = entry?;
                let name = entry.file_name();
                if matches!(name.to_bytes(), b"." | b"..") {
                    continue;
                }
                let candidate = private_dir(&parent, name.to_str()?, owner, false)?;
                if !present(&candidate, "payload.partial")?
                    && present(&candidate, "checkpoint.bin")?
                {
                    terminal += 1;
                    if terminal >= MAX_TOMBSTONES {
                        return Err("Checkpoint replay history capacity reached".into());
                    }
                } else {
                    count += 1;
                    if count >= if granular {GRANULAR_SLOTS} else {MAX_SLOTS} {
                        return Err("Checkpoint storage slots exhausted; review retained local recovery data".into());
                    }
                }
            }
        }
        let folder = private_dir(&parent, &spec.id, owner, !existing)?;
        let received = private_dir(&root_fd, "received", owner, !existing)?;
        let inbox = private_dir(&received, &spec.id, owner, !existing)?;
        if present(&inbox, &spec.name)? {
            return Err("Checkpoint destination already exists; no replay".into());
        }
        let exists = present(&folder, "payload.partial")?;
        let has_ledger = present(&folder, "checkpoint.bin")?;
        if granular && !existing && (exists || has_ledger) {return Err("Granular recovery already allocated".into())}
        if existing && (!exists || !has_ledger) {
            return Err("No retained checkpoint available".into());
        }
        if exists != has_ledger {
            return Err("Incomplete or completed checkpoint storage; no replay".into());
        }
        let stage = locked(&folder, "payload.partial", owner, !exists)?;
        let file_id = identity(&stage, owner)?;
        let ledger_file = locked(&folder, "checkpoint.bin", owner, !exists)?;
        let mut h = blake3::Hasher::new();
        h.update(&spec.descriptor);
        h.update(&peer);
        h.update(&file_id);
        let ledger = Ledger::open(ledger_file, *h.finalize().as_bytes(), spec.size, !exists)?;
        if !exists {
            folder.sync_all()?;
        }
        let len = stage.metadata()?.len();
        if len < ledger.point.offset || len > spec.size {
            return Err("Checkpoint/staging length mismatch".into());
        }
        if !inspect {
            let stat = fs::fstatvfs(&folder)?;
            let available = stat.f_bavail.saturating_mul(stat.f_frsize);
            let required = (spec.size - ledger.point.offset)
                .checked_add(128 * 1024 * 1024)
                .ok_or("Storage size overflow")?;
            if available < required {
                return Err("Not enough free storage for checkpoint transfer".into());
            }
        }
        Ok(Self {
            stage,
            ledger,
            dest: root.join("received").join(&spec.id).join(&spec.name),
            folder,
            inbox,
            name: spec.name.clone(),
            owner,
        })
    }
    pub(super) fn discard(self)->Result<()> {
        let expected=identity(&self.stage,self.owner)?;
        if locked_identity(&self.folder,"payload.partial",self.owner)?!=expected{return Err("Checkpoint staging identity changed".into())}
        fs::unlinkat(&self.folder,"payload.partial",AtFlags::empty())?;
        self.folder.sync_all()?;Ok(())
    }
    pub(super) fn publish(&self) -> Result<()> {
        let expected = identity(&self.stage, self.owner)?;
        let named = locked_identity(&self.folder, "payload.partial", self.owner)?;
        if named != expected {
            return Err("Checkpoint staging identity changed".into());
        }
        fs::renameat_with(
            &self.folder,
            "payload.partial",
            &self.inbox,
            &self.name,
            RenameFlags::NOREPLACE,
        )?;
        // A completed ledger stays as a bounded tombstone. Removing the
        // private inbox copy after export must not allow a duplicate replay.
        if locked_identity(&self.inbox, &self.name, self.owner)? != expected {
            return Err("Checkpoint publication identity changed".into());
        }
        self.inbox.sync_all()?;
        self.folder.sync_all()?;
        Ok(())
    }
}
fn locked_identity(parent: &File, name: &str, owner: u32) -> Result<[u8; 16]> {
    let file = File::from(fs::openat(
        parent,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    identity(&file, owner)
}
