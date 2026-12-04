//! Internal APK integration: bounded app-private test data only, not production pairing.
use super::{Result, disk, peer};
use jni::{
    JNIEnv,
    objects::{JClass, JString},
    sys::jstring,
};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
static RUNNING: AtomicBool = AtomicBool::new(false);
struct Busy;
impl Drop for Busy {
    fn drop(&mut self) {
        RUNNING.store(false, Ordering::Release);
    }
}
async fn exercise(root: PathBuf, mode: &str) -> Result<String> {
    if !root.is_absolute() || !root.is_dir() {
        return Err("invalid private app directory".into());
    }
    match mode {
        "check" => {
            super::tcp(1024 * 1024).await?;
            super::quic(1024 * 1024).await?;
            let scratch = root.join("self-test.sqlite3");
            let expected = *blake3::hash(b"SendNear integration").as_bytes();
            let peer = *blake3::hash(b"local test identity").as_bytes();
            tokio::task::spawn_blocking(move || -> Result<()> {
                let mut j = super::journal::Journal::open(&scratch, 1, expected, peer)?;
                if j.checkpoint().offset == 0 {
                    j.commit(super::journal::Checkpoint {
                        offset: 1,
                        hash: expected,
                    })?;
                }
                drop(j);
                let j = super::journal::Journal::open(&scratch, 1, expected, peer)?;
                j.validate(1, expected)?;
                drop(j);
                std::fs::remove_file(scratch)?;
                Ok(())
            })
            .await??;
            Ok("Encrypted TCP and QUIC verified. SQLite checkpoint reopened successfully.".into())
        }
        "transfer" => {
            let config = tokio::fs::read_to_string(root.join("qa-session.txt")).await?;
            if config.len() > 1024 {
                return Err("test configuration too large".into());
            }
            let lines: Vec<&str> = config.lines().collect();
            if lines.len() != 3 {
                return Err("invalid test configuration".into());
            }
            let addr: std::net::SocketAddr = lines[0].parse()?;
            if addr.ip().to_string() != "10.0.2.2" {
                return Err("APK test restricted to emulator host alias".into());
            }
            if !matches!(lines[1], "tcp" | "quic") {
                return Err("invalid transport".into());
            }
            let _ = blake3::Hash::from_hex(lines[2])?;
            let dest = root.join("received.bin");
            if dest.exists() {
                return Err("test result already exists".into());
            }
            let keys = root.join("qa-keys");
            let path_str = |p: &Path| -> Result<String> {
                Ok(p.to_str().ok_or("invalid path encoding")?.to_owned())
            };
            peer::run_args(vec![
                "journal".into(),
                "connect".into(),
                lines[1].into(),
                addr.to_string(),
                path_str(&keys)?,
                "1".into(),
                "-".into(),
                path_str(&dest)?,
                lines[2].into(),
            ])
            .await?;
            let h = disk::hash_file(&dest, 1048576).await?;
            if blake3::Hash::from_bytes(h).to_hex().as_str() != lines[2] {
                return Err("destination hash mismatch".into());
            }
            Ok("1 MiB received from Windows. Encrypted transfer, file digest and journal verified.".into())
        }
        _ => Err("unsupported integration operation".into()),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sendnear_preview_Engine_runNative(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    root: JString<'_>,
    mode: JString<'_>,
) -> jstring {
    let outcome = catch_unwind(AssertUnwindSafe(|| -> Result<String> {
        let root: String = env.get_string(&root)?.into();
        let mode: String = env.get_string(&mode)?.into();
        if RUNNING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err("engine busy".into());
        }
        let _busy = Busy;
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?
            .block_on(exercise(PathBuf::from(root), &mode))
    }));
    let msg = match outcome {
        Ok(Ok(s)) => format!("PASS: {s}"),
        Ok(Err(e)) => format!("ERROR: {e}"),
        Err(_) => "ERROR: native operation failed".into(),
    };
    env.new_string(msg)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sendnear_preview_Engine_requestNative(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    root: JString<'_>,
    request: JString<'_>,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<String> {
        let root: String = env.get_string(&root)?.into();
        let request: String = env.get_string(&request)?.into();
        if let Some(reply)=super::app_session::fast_inbox(Path::new(&root),&request){return Ok(reply);}
        if RUNNING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err("engine busy".into());
        }
        let _busy = Busy;
        Ok(super::app_session::request(Path::new(&root), &request))
    }));
    let output = match result {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => serde_json::json!({"ok":false,"error":e.to_string()}).to_string(),
        Err(_) => r#"{"ok":false,"error":"native failure"}"#.into(),
    };
    env.new_string(output)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

// The callback is a local Java object, never selected by a remote JSON field.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sendnear_preview_Engine_receiveNative(
    mut env:JNIEnv<'_>,_class:JClass<'_>,root:JString<'_>,request:JString<'_>,destination:jni::objects::JObject<'_>,
)->jstring{
    let result=catch_unwind(AssertUnwindSafe(||->Result<String>{
        let root:String=env.get_string(&root)?.into();
        let request:String=env.get_string(&request)?.into();
        if request.len()>32768{return Err("Request too large".into());}
        let parsed:serde_json::Value=serde_json::from_str(&request)?;
        if parsed["op"]!="offer_accept"{return Err("Destination requires an approved offer".into());}
        if RUNNING.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).is_err(){return Err("engine busy".into());}
        let _busy=Busy;
        let _scope=super::android_destination::Scope::enter(&env,&destination)?;
        Ok(super::app_session::request(Path::new(&root),&request))
    }));
    let output=match result{
        Ok(Ok(s))=>s,
        Ok(Err(e))=>serde_json::json!({"ok":false,"error":e.to_string()}).to_string(),
        Err(_)=>r#"{"ok":false,"error":"native failure"}"#.into(),
    };
    env.new_string(output).map(|s|s.into_raw()).unwrap_or(std::ptr::null_mut())
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sendnear_preview_Engine_verifyDestinationNative(
    mut env:JNIEnv<'_>,_class:JClass<'_>,fd:jni::sys::jint,size:jni::sys::jlong,hash:JString<'_>,
)->jni::sys::jboolean{
    match catch_unwind(AssertUnwindSafe(||->Result<bool>{
        let hash:String=env.get_string(&hash)?.into();
        super::android_destination::verify_descriptor(fd,u64::try_from(size)?,&hash)
    })){
        Ok(Ok(true))=>jni::sys::JNI_TRUE,_=>jni::sys::JNI_FALSE,
    }
}

// Independent from the transfer guard: hiding discovery must not wait for a transfer.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sendnear_preview_Engine_stopPresence(
    _env: JNIEnv<'_>,
    _class: JClass<'_>,
) -> jni::sys::jboolean {
    match catch_unwind(AssertUnwindSafe(super::presence::stop)) {
        Ok(Ok(())) => jni::sys::JNI_TRUE,
        _ => jni::sys::JNI_FALSE,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sendnear_preview_Engine_cancel(
    _env: JNIEnv<'_>, _class:JClass<'_>,
) -> jni::sys::jboolean {
    if super::progress::cancel(){jni::sys::JNI_TRUE}else{jni::sys::JNI_FALSE}
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sendnear_preview_Engine_progress(
    env: JNIEnv<'_>,
    _class: JClass<'_>,
) -> jni::sys::jlongArray {
    let Ok(out) = env.new_long_array(3) else {
        return std::ptr::null_mut();
    };
    let values = super::progress::snapshot().map(|x| x as i64);
    if env.set_long_array_region(&out, 0, &values).is_err() {
        return std::ptr::null_mut();
    }
    out.into_raw()
}
