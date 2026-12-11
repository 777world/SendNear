//! Scoped JNI destination callback for an explicitly approved receive request.
//! The transport supplies only validated manifest metadata, never a descriptor.
use super::{Result,disk};
use jni::{JavaVM, objects::{GlobalRef,JValue,JString},JNIEnv};
use std::{cell::RefCell,os::fd::BorrowedFd,io::{Seek,SeekFrom}};
use serde_json::Value;
struct Callback{vm:JavaVM,object:GlobalRef}
thread_local!{static DESTINATION:RefCell<Option<Callback>>=const{RefCell::new(None)};}
pub(super) struct Scope;
impl Scope{
    pub(super) fn enter(env:&JNIEnv<'_>,object:&jni::objects::JObject<'_>)->Result<Self>{
        let callback=Callback{vm:env.get_java_vm()?,object:env.new_global_ref(object)?};
        DESTINATION.with(|slot|->Result<()>{
            let mut slot=slot.borrow_mut();
            if slot.is_some(){return Err("Destination callback already active".into());}
            *slot=Some(callback);Ok(())
        })?;
        Ok(Self)
    }
}
impl Drop for Scope{fn drop(&mut self){DESTINATION.with(|slot|{slot.borrow_mut().take();});}}

fn callback<T>(f:impl FnOnce(&mut JNIEnv<'_>,&GlobalRef)->Result<T>)->Result<Option<T>>{
    DESTINATION.with(|slot|{
        let slot=slot.borrow();
        let Some(c)=slot.as_ref() else{return Ok(None)};
        let mut env=c.vm.attach_current_thread()?;
        let result=f(&mut env,&c.object);
        if env.exception_check()?{
            env.exception_clear()?;
            return Err("Android destination operation failed".into());
        }
        result.map(Some)
    })
}
fn borrowed(fd:i32)->Result<std::fs::File>{
    if fd<3{return Err("Invalid local destination descriptor".into());}
    // The Java caller owns and retains its descriptor throughout this call.
    let mut file=std::fs::File::from(unsafe{BorrowedFd::borrow_raw(fd)}.try_clone_to_owned()?);
    if !file.metadata()?.is_file(){return Err("Destination is not a regular file".into());}
    file.seek(SeekFrom::Start(0))?;
    Ok(file)
}
pub(super) fn prepare(name:&str,size:u64,hash:[u8;32])->Result<Option<tokio::fs::File>>{
    let fd=callback(|env,object|{
        let name=env.new_string(name)?;
        let digest=env.new_string(blake3::Hash::from(hash).to_hex().as_str())?;
        let value=env.call_method(object.as_obj(),"prepare","(Ljava/lang/String;JLjava/lang/String;)I",
            &[JValue::Object(name.as_ref()),JValue::Long(i64::try_from(size)?),JValue::Object(digest.as_ref())])?;
        Ok(value.i()?)
    })?;
    match fd{
        None|Some(-1)=>Ok(None),
        Some(fd)=>{
            let file=borrowed(fd)?;
            if file.metadata()?.len()!=0{return Err("New destination is not empty".into());}
            Ok(Some(tokio::fs::File::from_std(file)))
        }
    }
}
pub(super) fn complete()->Result<Value>{
    complete_with_mode("secure_storage")
}
pub(super) fn complete_with_mode(mode:&str)->Result<Value>{
    callback(|env,object|{
        let value=env.new_string(mode)?;
        let result=env.call_method(object.as_obj(),"completeWithMode","(Ljava/lang/String;)Ljava/lang/String;",&[JValue::Object(value.as_ref())])?.l()?;
        let result=JString::from(result);
        let value:String=env.get_string(&result)?.into();
        let row:Value=serde_json::from_str(&value)?;
        if !row.is_object(){return Err("Invalid destination publication result".into());}
        Ok(row)
    })?.ok_or_else(||"Missing destination callback".into())
}
pub(super) fn preallocate_group(entries:&[crate::domain::manifest::ManifestEntry])->Result<()>{
    let rows=entries.iter().map(|entry|serde_json::json!({
        "name":entry.name,"size":entry.size,"hash":blake3::Hash::from(entry.hash).to_hex().as_str()
    })).collect::<Vec<_>>();
    let raw=serde_json::to_string(&rows)?;
    callback(|env,object|{
        let arg=env.new_string(&raw)?;
        env.call_method(object.as_obj(),"preallocate","(Ljava/lang/String;)V",&[JValue::Object(arg.as_ref())])?.v()?;
        Ok(())
    })?;
    Ok(())
}
pub(super) fn finish_batch()->Result<Vec<Value>>{
    callback(|env,object|{
        let result=env.call_method(object.as_obj(),"finish","()Ljava/lang/String;",&[])?.l()?;
        let result=JString::from(result);
        let value:String=env.get_string(&result)?.into();
        let rows:Vec<Value>=serde_json::from_str(&value)?;
        if rows.len()>crate::domain::manifest::MAX_FILES || rows.iter().any(|row|!row.is_object()){
            return Err("Invalid batch publication result".into());
        }
        Ok(rows)
    })?.ok_or_else(||"Missing batch destination callback".into())
}
pub(super) fn verify_descriptor(fd:i32,size:u64,expected:&str)->Result<bool>{
    if size>super::app_session::MAX_FILE{return Err("Destination length out of range".into());}
    let expected=*blake3::Hash::from_hex(expected)?.as_bytes();
    let file=borrowed(fd)?;
    let rt=tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let actual=rt.block_on(async{disk::hash_open_file(tokio::fs::File::from_std(file),size).await})?;
    Ok(actual==expected)
}
