package com.sendnear.preview;

import android.content.Context;
import android.net.Uri;
import android.os.Process;
import android.system.ErrnoException;
import android.system.Os;
import android.system.OsConstants;
import android.system.StructStat;
import java.io.*;
import java.util.concurrent.atomic.AtomicBoolean;
import org.json.JSONObject;

/** One explicit private snapshot, owned until the recovery dialog or transfer ends. */
final class RecoverySource implements AutoCloseable {
    private static final AtomicBoolean OWNED=new AtomicBoolean();
    private final File file;
    private final long device,inode;
    private boolean closed;
    private RecoverySource(File file,StructStat stat){this.file=file;device=stat.st_dev;inode=stat.st_ino;}
    String path(){return file.getAbsolutePath();}
    private static StructStat stat(File path)throws IOException{
        try{return Os.lstat(path.getAbsolutePath());}
        catch(ErrnoException e){if(e.errno==OsConstants.ENOENT)return null;throw new IOException("Cannot inspect private recovery storage",e);}
    }
    private static boolean regular(StructStat s){return s!=null&&OsConstants.S_ISREG(s.st_mode)&&s.st_uid==Process.myUid()&&s.st_nlink==1&&(s.st_mode&077)==0;}
    private static InputStream selectedInput(Context context,JSONObject selected)throws Exception{
        if(selected.has("uri")){
            Uri uri=Uri.parse(selected.getString("uri"));
            if(!"content".equals(uri.getScheme())||!SelectionImport.hasGrant(context,Uri.parse(SelectionImport.grant(selected))))throw new IOException("Document permission expired; select it again.");
            InputStream input=context.getContentResolver().openInputStream(uri);
            if(input==null)throw new IOException("Cannot read selected document.");
            return input;
        }
        File source=new File(selected.getString("path"));
        if(!context.getCacheDir().getCanonicalFile().equals(source.getCanonicalFile().getParentFile())||!source.getName().matches("(send-|text-).*")||!source.isFile())
            throw new IOException("Select the original file again.");
        StructStat s=stat(source);if(s==null||!OsConstants.S_ISREG(s.st_mode)||s.st_uid!=Process.myUid()||s.st_nlink!=1)throw new IOException("Unsafe selected cache file.");
        return new FileInputStream(source);
    }
    static RecoverySource prepare(Context context,File root,JSONObject selected)throws Exception{
        if(!OWNED.compareAndSet(false,true))throw new IOException("A recovery source is already open.");
        RecoverySource result=null;
        boolean success=false;
        try{
            File dir=new File(root,"checkpoint-source-v1");
            StructStat directory=stat(dir);
            if(directory==null){Os.mkdir(dir.getAbsolutePath(),0700);directory=stat(dir);}
            if(directory==null||!OsConstants.S_ISDIR(directory.st_mode)||directory.st_uid!=Process.myUid()||(directory.st_mode&077)!=0)
                throw new IOException("Unsafe private recovery directory.");
            File file=new File(dir,"source.bin");
            StructStat prior=stat(file);
            // Fixed private slot: reclaim only a regular owned snapshot from a
            // previously terminated process. Never follow a link.
            if(prior!=null){if(!regular(prior)||!file.delete())throw new IOException("Cannot reclaim private recovery snapshot.");}
            long reserve=128L*1024*1024,usable=dir.getUsableSpace();
            if(usable<reserve)throw new IOException("Not enough free storage for recovery snapshot.");
            java.io.FileDescriptor fd=Os.open(file.getAbsolutePath(),OsConstants.O_WRONLY|OsConstants.O_CREAT|OsConstants.O_EXCL|OsConstants.O_NOFOLLOW|OsConstants.O_CLOEXEC,0600);
            try{
                StructStat created=Os.fstat(fd);
                if(!regular(created))throw new IOException("Unsafe recovery snapshot.");
                result=new RecoverySource(file,created);
                try(InputStream in=selectedInput(context,selected);FileOutputStream out=new FileOutputStream(fd)){
                    byte[] buffer=new byte[256*1024];long size=0;int n;
                    while((n=in.read(buffer))!=-1){
                        if(n==0)continue;
                        if(n>SelectionImport.MAX-size||n>usable-reserve-size)throw new IOException("Recovery snapshot exceeds storage limit.");
                        out.write(buffer,0,n);size+=n;
                    }
                    out.flush();out.getFD().sync();
                }
            }finally{try{Os.close(fd);}catch(ErrnoException e){if(e.errno!=OsConstants.EBADF)throw e;}}
            success=true;return result;
        }finally{
            if(!success){if(result!=null)result.close();else OWNED.set(false);}
        }
    }
    @Override public synchronized void close(){
        if(closed)return;closed=true;
        try{StructStat s=stat(file);if(regular(s)&&s.st_dev==device&&s.st_ino==inode)file.delete();}
        catch(IOException ignored){}finally{OWNED.set(false);}
    }
}
