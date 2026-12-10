//! Internal Windows UI bridge. No arbitrary command execution or remote paths.
use super::{Result, disk, peer};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
static BUSY: AtomicBool = AtomicBool::new(false);
struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}
async fn run(root: PathBuf, mode: u32) -> Result<()> {
    match mode {
        0 => {
            super::tcp(1048576).await?;
            super::quic(1048576).await?;
            super::route::demo().await?;
            Ok(())
        }
        1 => {
            if !root.is_absolute() || !root.is_dir() {
                return Err("invalid preview directory".into());
            }
            let config = tokio::fs::read_to_string(root.join("qa-session.txt")).await?;
            if config.len() > 1024 {
                return Err("config too large".into());
            }
            let lines: Vec<_> = config.lines().collect();
            if lines.len() != 3 {
                return Err("invalid QA configuration".into());
            }
            let addr: std::net::SocketAddr = lines[0].parse()?;
            if !addr.ip().is_loopback() || !matches!(lines[1], "tcp" | "quic") {
                return Err("preview requires loopback TCP or QUIC".into());
            }
            let src = root.join("source.bin");
            let hash = disk::hash_file(&src, 1048576).await?;
            if blake3::Hash::from_bytes(hash).to_hex().as_str() != lines[2] {
                return Err("source mismatch".into());
            }
            let source = src.to_str().ok_or("source path encoding")?.to_owned();
            let keys = root
                .join("qa-keys")
                .to_str()
                .ok_or("keys path encoding")?
                .to_owned();
            peer::run_args(vec![
                "journal".into(),
                "serve".into(),
                lines[1].into(),
                addr.to_string(),
                keys,
                "1".into(),
                source,
                "-".into(),
                "-".into(),
            ])
            .await
        }
        _ => Err("invalid preview operation".into()),
    }
}
/// # Safety
/// Caller must provide a valid readable UTF-8 buffer of exactly len bytes for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sendnear_preview_run(path: *const u8, len: usize, mode: u32) -> i32 {
    if path.is_null() || len == 0 || len > 4096 {
        return 2;
    }
    let outcome = catch_unwind(AssertUnwindSafe(|| -> Result<()> {
        // SAFETY: validated non-null and bounded length; caller owns buffer.
        let bytes = unsafe { std::slice::from_raw_parts(path, len) };
        let root = PathBuf::from(std::str::from_utf8(bytes)?);
        if BUSY
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err("engine busy".into());
        }
        let _guard = Guard;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(30), run(root, mode)).await?
        })
    }));
    match outcome {
        Ok(Ok(())) => 0,
        Ok(Err(_)) => 1,
        Err(_) => 3,
    }
}

/// # Safety
/// All input buffers must be readable for their stated lengths; output must be writable for capacity bytes and not overlap inputs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sendnear_app_request(
    root: *const u8,
    root_len: usize,
    req: *const u8,
    req_len: usize,
    out: *mut u8,
    capacity: usize,
) -> i32 {
    if root.is_null()
        || req.is_null()
        || out.is_null()
        || root_len == 0
        || root_len > crate::config::MAX_ROOT_BYTES
        || req_len > crate::config::MAX_REQUEST_BYTES
        || capacity < 65536
    {
        return -1;
    }
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<String> {
        let root = std::str::from_utf8(unsafe { std::slice::from_raw_parts(root, root_len) })?;
        let req = std::str::from_utf8(unsafe { std::slice::from_raw_parts(req, req_len) })?;
        if let Some(reply)=super::app_session::fast_inbox(std::path::Path::new(root),req){return Ok(reply);}
        if BUSY
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err("engine busy".into());
        }
        let _guard = Guard;
        Ok(super::app_session::request(std::path::Path::new(root), req))
    }));
    let msg = match result {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => serde_json::json!({"ok":false,"error":e.to_string()}).to_string(),
        Err(_) => r#"{"ok":false,"error":"native failure"}"#.into(),
    };
    if msg.len() >= capacity || msg.len() > i32::MAX as usize {
        return -2;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(msg.as_ptr(), out, msg.len());
    }
    msg.len() as i32
}

// Independent of any active file operation.
#[unsafe(no_mangle)]
pub extern "C" fn sendnear_presence_stop() -> i32 {
    match catch_unwind(AssertUnwindSafe(super::presence::stop)) {
        Ok(Ok(())) => 0,
        _ => 1,
    }
}

/// # Safety
/// out must point to three writable u64 values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sendnear_cancel() -> i32 {
    if super::progress::cancel(){0}else{1}
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sendnear_progress(out: *mut u64) -> i32 {
    if out.is_null() {
        return 1;
    }
    let values = super::progress::snapshot();
    unsafe {
        std::ptr::copy_nonoverlapping(values.as_ptr(), out, 3);
    }
    0
}
