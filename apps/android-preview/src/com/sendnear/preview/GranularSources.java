package com.sendnear.preview;

import android.content.Context;
import android.os.Process;
import android.system.ErrnoException;
import android.system.Os;
import android.system.OsConstants;
import android.system.StructStat;
import java.io.*;
import java.util.*;
import java.util.concurrent.atomic.AtomicBoolean;
import org.json.*;

/** Immutable private snapshots of the explicitly selected flat batch.
 * Retained until the native sender has joined all data lanes. */
final class GranularSources implements AutoCloseable {
    private static final AtomicBoolean OWNED=new AtomicBoolean();
    private static final long RESERVE=128L*1024*1024;
    private final ArrayList<Owned> files=new ArrayList<>();
    private final JSONArray manifest=new JSONArray();
    private boolean closed;
    private static final class Owned {
        final File file;final long dev,ino;
        Owned(File file,StructStat stat){this.file=file;dev=stat.st_dev;ino=stat.st_ino;}
    }
    private static StructStat stat(File file)throws Exception{
        try{return Os.lstat(file.getAbsolutePath());}
        catch(ErrnoException e){if(e.errno==OsConstants.ENOENT)return null;throw e;}
    }
    private static boolean regular(StructStat s){
        return s!=null&&OsConstants.S_ISREG(s.st_mode)&&s.st_uid==Process.myUid()&&s.st_nlink==1&&(s.st_mode&077)==0;
    }
    private static void remove(Owned owned)throws Exception{
        StructStat s=stat(owned.file);
        if(s==null)return;
        if(!regular(s)||s.st_dev!=owned.dev||s.st_ino!=owned.ino)throw new IOException("Private snapshot identity changed.");
        if(!owned.file.delete())throw new IOException("Cannot remove owned snapshot.");
    }
    JSONArray files(){return manifest;}
    static GranularSources prepare(Context context,File root,List<JSONObject> selection)throws Exception{
        if(selection.isEmpty()||selection.size()>128)throw new IOException("Select 1–128 files.");
        if(!OWNED.compareAndSet(false,true))throw new IOException("An individual send is already preparing.");
        GranularSources batch=new GranularSources();boolean success=false;
        try{
            File dir=new File(root.getCanonicalFile(),"checkpoint-source-v2");
            StructStat directory=stat(dir);
            if(directory==null){Os.mkdir(dir.getAbsolutePath(),0700);directory=stat(dir);}
            if(directory==null||!OsConstants.S_ISDIR(directory.st_mode)||directory.st_uid!=Process.myUid()||(directory.st_mode&077)!=0)throw new IOException("Unsafe snapshot directory.");
            // The fixed, bounded slots belong only to this adapter. Reclaim
            // checked regular snapshots from interrupted prior processes.
            File[] stale=dir.listFiles();
            if(stale==null||stale.length>128)throw new IOException("Cannot inspect private snapshot storage.");
            for(File file:stale){
                if(!file.getName().matches("file-(00[0-9]|0[1-9][0-9]|1[01][0-9]|12[0-7])\\.bin"))throw new IOException("Unexpected snapshot entry.");
                StructStat s=stat(file);if(!regular(s))throw new IOException("Unsafe retained snapshot.");
                remove(new Owned(file,s));
            }
            long total=0;
            Set<String> names=new HashSet<>();
            byte[] buffer=new byte[256*1024];
            for(int i=0;i<selection.size();i++){
                JSONObject selected=selection.get(i);String name=selected.getString("name");
                if(name.isEmpty()||name.startsWith(".")||name.contains("/")||name.contains("\\")||!names.add(name.toLowerCase(Locale.ROOT)))throw new IOException("Individual transfers require unique flat file names.");
                long expected=SelectionImport.size(selected),usable=dir.getUsableSpace();
                if(expected<0||expected>SelectionImport.MAX-total||usable<RESERVE||expected>usable-RESERVE)throw new IOException("Not enough private storage for the selected batch.");
                File file=new File(dir,String.format(Locale.ROOT,"file-%03d.bin",i));
                java.io.FileDescriptor fd=Os.open(file.getAbsolutePath(),OsConstants.O_WRONLY|OsConstants.O_CREAT|OsConstants.O_EXCL|OsConstants.O_NOFOLLOW|OsConstants.O_CLOEXEC,0600);
                try{
                    StructStat created=Os.fstat(fd);
                    if(!regular(created))throw new IOException("Unsafe snapshot.");
                    batch.files.add(new Owned(file,created));
                    long size=0;
                    try(InputStream in=RecoverySource.selectedInput(context,selected);FileOutputStream out=new FileOutputStream(fd)){
                        int n;while((n=in.read(buffer))!=-1){
                            if(Thread.currentThread().isInterrupted())throw new InterruptedIOException("Snapshot preparation interrupted.");
                            if(n==0)continue;
                            if(n>expected-size||n>usable-RESERVE-size)throw new IOException("Selected file changed or storage limit exceeded.");
                            out.write(buffer,0,n);size+=n;
                        }
                        if(size!=expected)throw new IOException("Selected file length changed; select it again.");
                        out.flush();out.getFD().sync();
                    }
                    total+=size;batch.manifest.put(new JSONObject().put("name",name).put("path",file.getAbsolutePath()));
                }finally{try{Os.close(fd);}catch(ErrnoException e){if(e.errno!=OsConstants.EBADF)throw e;}}
            }
            success=true;return batch;
        }finally{if(!success)batch.close();}
    }
    @Override public synchronized void close(){
        if(closed)return;closed=true;
        try{for(Owned file:files)try{remove(file);}catch(Exception e){android.util.Log.w("SendNear","Snapshot cleanup requires review",e);}}
        finally{OWNED.set(false);}
    }
}
