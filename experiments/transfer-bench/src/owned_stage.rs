// Receive staging ownership. The application holds the original file handle
// until verified publication. No path-based deletion of an unowned file.
use super::Result;
#[cfg(test)] use super::disk;
use std::{fs::{File, OpenOptions},path::Path};

pub(super) struct OwnedStage {
    file: File,
    #[cfg(not(windows))]
    path: std::path::PathBuf,
    committed: bool,
}
impl OwnedStage {
    pub(super) fn create(path: &Path) -> Result<Self> {
        let mut options=OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(windows)] {
            use std::os::windows::fs::OpenOptionsExt;
            // GENERIC_READ | GENERIC_WRITE | DELETE, exclusive sharing.
            options.access_mode(0xc0010000).share_mode(0);
        }
        let file=options.open(path)?;
        Ok(Self{file,#[cfg(not(windows))] path:path.to_owned(),committed:false})
    }
    pub(super) fn stream(&self) -> Result<tokio::fs::File> {
        Ok(tokio::fs::File::from_std(self.file.try_clone()?))
    }
    #[cfg(unix)]
    fn path_matches(&self) -> bool {
        use std::os::unix::fs::MetadataExt;
        match (self.file.metadata(),std::fs::symlink_metadata(&self.path)){
            (Ok(a),Ok(b))=>b.is_file()&&a.dev()==b.dev()&&a.ino()==b.ino(),
            _=>false,
        }
    }
    pub(super) fn publish(mut self,dest:&Path)->Result<()> {
        #[cfg(windows)]
        rename_handle(&self.file,dest)?;
        #[cfg(target_os="android")]
        {
            use rustix::fs::{CWD,RenameFlags,renameat_with};
            if !self.path_matches(){return Err("Receive staging identity changed".into());}
            renameat_with(CWD,&self.path,CWD,dest,RenameFlags::NOREPLACE)?;
        }
        #[cfg(all(unix,not(target_os="android")))]
        {
            if !self.path_matches(){return Err("Receive staging identity changed".into());}
            std::fs::hard_link(&self.path,dest)?;
            std::fs::remove_file(&self.path)?;
        }
        self.committed=true;
        Ok(())
    }
}
impl Drop for OwnedStage{
    fn drop(&mut self){
        if self.committed{return;}
        #[cfg(windows)]
        {
            // Mark the actual owned object for removal when its last handle
            // closes, including a pending Tokio I/O operation on a clone.
            let mut delete=1u8;
            let _=set_info(&self.file,4,(&mut delete as *mut u8).cast(),1);
        }
        #[cfg(unix)]
        if self.path_matches(){let _=std::fs::remove_file(&self.path);}
    }
}
#[cfg(windows)]
fn set_info(file:&File,class:i32,buffer:*mut std::ffi::c_void,len:u32)->std::io::Result<()>{
    use std::os::windows::io::AsRawHandle;
    #[link(name="kernel32")]
    unsafe extern "system" {
        fn SetFileInformationByHandle(file:*mut std::ffi::c_void,class:i32,buffer:*mut std::ffi::c_void,len:u32)->i32;
    }
    if unsafe{SetFileInformationByHandle(file.as_raw_handle(),class,buffer,len)}==0{
        Err(std::io::Error::last_os_error())
    }else{Ok(())}
}
#[cfg(windows)]
pub(super) fn delete_handle(file:&File)->Result<()> {
    let mut delete=1u8;
    set_info(file,4,(&mut delete as *mut u8).cast(),1)?;
    Ok(())
}
#[cfg(windows)]
pub(super) fn rename_handle(file:&File,dest:&Path)->Result<()> {
    use std::{mem::{offset_of,size_of},os::windows::ffi::OsStrExt};
    #[repr(C)]
    struct RenameInfo{replace:u32,root:isize,len:u32,name:[u16;1]}
    if !dest.is_absolute(){return Err("Invalid receive destination".into());}
    let name:Vec<u16>=dest.as_os_str().encode_wide().collect();
    if name.contains(&0){return Err("Invalid receive destination".into());}
    let bytes=u32::try_from(name.len().checked_mul(2).ok_or("Destination length overflow")?)?;
    let offset=offset_of!(RenameInfo,name);
    let len=(offset+bytes as usize+2).max(size_of::<RenameInfo>());
    // Aligned, zero-initialized variable-length FILE_RENAME_INFO.
    let mut storage=vec![0usize;len.div_ceil(size_of::<usize>())];
    let ptr=storage.as_mut_ptr().cast::<RenameInfo>();
    unsafe{
        (*ptr).len=bytes;
        std::ptr::copy_nonoverlapping(name.as_ptr(),ptr.cast::<u8>().add(offset).cast::<u16>(),name.len());
    }
    set_info(file,3,ptr.cast(),u32::try_from(len)?)?;
    Ok(())
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::io::Write;
    #[test]
    fn owned_stage_no_overwrite_and_cleanup(){
        let dir=std::env::temp_dir().join(format!("sendnear-owned-stage-{}",super::super::app_session::nonce().unwrap()));
        std::fs::create_dir(&dir).unwrap();
        let partial=dir.join("partial");let dest=dir.join("dest");
        std::fs::write(&partial,b"existing").unwrap();
        assert!(OwnedStage::create(&partial).is_err());
        assert_eq!(std::fs::read(&partial).unwrap(),b"existing");
        std::fs::remove_file(&partial).unwrap();
        let mut stage=OwnedStage::create(&partial).unwrap();
        stage.file.write_all(b"verified").unwrap();
        stage.file.sync_all().unwrap();
        #[cfg(windows)]
        {
            assert!(std::fs::rename(&partial,dir.join("swap")).is_err());
            assert!(OpenOptions::new().write(true).open(&partial).is_err());
        }
        std::fs::write(&dest,b"occupied").unwrap();
        assert!(stage.publish(&dest).is_err());
        assert!(!partial.exists());
        assert_eq!(std::fs::read(&dest).unwrap(),b"occupied");
        let mut stage=OwnedStage::create(&partial).unwrap();
        stage.file.write_all(b"verified").unwrap();
        stage.file.sync_all().unwrap();
        let final_name=dir.join("résultat.bin");
        stage.publish(&final_name).unwrap();
        assert!(!partial.exists());
        assert_eq!(std::fs::read(&final_name).unwrap(),b"verified");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[tokio::test]
    async fn owned_stage_verifies_and_commits(){
        let dir=std::env::temp_dir().join(format!("sendnear-owned-stream-{}",super::super::app_session::nonce().unwrap()));
        std::fs::create_dir(&dir).unwrap();
        let partial=dir.join("partial");let dest=dir.join("dest");
        let stage=OwnedStage::create(&partial).unwrap();
        let mut data=&b"abc"[..];
        disk::receive_open_verified(&mut data,stage.stream().unwrap(),3,*blake3::hash(b"abc").as_bytes(),|_|{},|_|{}).await.unwrap();
        stage.publish(&dest).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(),b"abc");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
