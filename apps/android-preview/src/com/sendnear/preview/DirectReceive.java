package com.sendnear.preview;

import android.content.*;
import android.net.Uri;
import android.os.Build;
import android.os.ParcelFileDescriptor;
import android.provider.MediaStore;
import android.os.Environment;
import android.system.Os;
import android.system.OsConstants;
import java.io.*;
import java.util.Map;
import org.json.*;

/** Local capability for one approved flat file, hidden until full verification. */
final class DirectReceive implements AutoCloseable {
    private static final String PREFIX="direct-pending:",HISTORY="direct-file:";
    private final ContentResolver resolver;
    private final SharedPreferences records;
    private final String session,owner;
    private final String publicationId=java.util.UUID.randomUUID().toString().replace("-","");
    private final long approved;
    private final SharedInbox.PublicationProgress progress;
    private ParcelFileDescriptor descriptor;
    private Uri uri;
    private JSONObject journal;
    private boolean preserve,completed;
    DirectReceive(Context context,SharedPreferences records,String session,long approved,SharedInbox.PublicationProgress progress){
        this.resolver=context.getContentResolver();this.owner=context.getPackageName();this.records=records;this.session=session;this.approved=approved;this.progress=progress;
    }
    private static void validate(String session,String hash,long size)throws IOException{
        if(!session.matches("[a-f0-9]{32}")||!hash.matches("[a-f0-9]{64}")||size<0||size>64L*1024*1024*1024)throw new IOException("Invalid approved destination metadata");
    }
    private String key(){return PREFIX+publicationId;}
    public int prepare(String name,long size,String hash)throws Exception{
        validate(session,hash,size);
        if(size!=approved||uri!=null||records.contains(key()))throw new IOException("Destination request already used");
        int outstanding=0;for(String existing:records.getAll().keySet())if(isPendingKey(existing))outstanding++;
        if(outstanding>=16)throw new IOException("Recover interrupted files in Activity before receiving more");
        SelectionExtras.safe(name);
        if(name.startsWith(".")||Build.VERSION.SDK_INT<29)return -1;
        String mime=SharedInbox.mime(new File(name)),folder;Uri collection;
        if(mime.startsWith("image/")){folder=Environment.DIRECTORY_PICTURES+"/SendNear/";collection=MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);}
        else if(mime.startsWith("video/")){folder=Environment.DIRECTORY_MOVIES+"/SendNear/";collection=MediaStore.Video.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);}
        else{folder=Environment.DIRECTORY_DOWNLOADS+"/SendNear/";collection=MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);}
        ContentValues values=new ContentValues();
        values.put(MediaStore.MediaColumns.DISPLAY_NAME,name);values.put(MediaStore.MediaColumns.MIME_TYPE,mime);
        values.put(MediaStore.MediaColumns.RELATIVE_PATH,folder);values.put(MediaStore.MediaColumns.IS_PENDING,1);
        uri=resolver.insert(collection,values);
        if(uri==null)return -1;
        try{
            journal=new JSONObject().put("uri",uri.toString()).put("name",name).put("mime",mime)
                .put("folder",folder).put("bytes",size).put("date",System.currentTimeMillis()).put("blake3",hash).put("state","allocated");
            if(!records.edit().putString(key(),journal.toString()).commit())throw new IOException("Cannot journal pending destination");
            descriptor=resolver.openFileDescriptor(uri,"rw");
            if(descriptor==null||!OsConstants.S_ISREG(Os.fstat(descriptor.getFileDescriptor()).st_mode)||descriptor.getStatSize()!=0)throw new IOException("Destination is not a new seekable file");
            Os.lseek(descriptor.getFileDescriptor(),0,OsConstants.SEEK_SET);
            return descriptor.getFd();
        }catch(Exception failure){
            closeDescriptor();
            if(!discardPending(resolver,records,key(),uri,owner))throw new IOException("Cannot remove unused pending destination",failure);
            uri=null;journal=null;return -1;
        }
    }
    private void closeDescriptor()throws IOException{
        if(descriptor!=null){ParcelFileDescriptor fd=descriptor;descriptor=null;fd.close();}
    }
    public String complete()throws Exception{
        if(uri==null||journal==null||completed)throw new IOException("No destination to publish");
        preserve=true;closeDescriptor();
        journal.put("state","verified");
        if(!records.edit().putString(key(),journal.toString()).commit())throw new IOException("Cannot checkpoint verified destination");
        if(progress!=null)progress.update("Publishing verified file",0,0);
        JSONObject row=publish(resolver,records,key(),journal,true,owner);
        completed=true;return row.toString();
    }
    private static boolean isMedia(Uri uri){return ContentResolver.SCHEME_CONTENT.equals(uri.getScheme())&&"media".equals(uri.getAuthority());}
    private static int pending(ContentResolver resolver,Uri uri,String owner)throws IOException{
        if(!isMedia(uri))throw new IOException("Invalid recorded destination");
        try(android.database.Cursor c=resolver.query(uri,new String[]{MediaStore.MediaColumns.IS_PENDING,MediaStore.MediaColumns.OWNER_PACKAGE_NAME},null,null,null)){
            if(c==null||!c.moveToFirst()||!owner.equals(c.getString(1)))throw new IOException("Destination unavailable or ownership changed");
            return c.getInt(0);
        }
    }
    private static boolean discardPending(ContentResolver resolver,SharedPreferences records,String key,Uri uri,String owner){
        try{
            if(pending(resolver,uri,owner)!=1||resolver.delete(uri,null,null)!=1)return false;
            return records.edit().remove(key).commit();
        }catch(Exception e){return false;}
    }
    private static JSONObject publish(ContentResolver resolver,SharedPreferences records,String key,JSONObject journal,boolean hidden,String owner)throws Exception{
        Uri uri=Uri.parse(journal.getString("uri"));
        if(pending(resolver,uri,owner)!=(hidden?1:0))throw new IOException("Destination state changed");
        if(hidden){
            ContentValues done=new ContentValues();done.put(MediaStore.MediaColumns.IS_PENDING,0);
            if(resolver.update(uri,done,null,null)!=1)throw new IOException("Cannot publish verified file");
        }
        JSONObject row=new JSONObject(journal.toString());row.remove("blake3");row.remove("state");
        try(android.database.Cursor c=resolver.query(uri,new String[]{MediaStore.MediaColumns.DISPLAY_NAME,MediaStore.MediaColumns.SIZE,MediaStore.MediaColumns.IS_PENDING},null,null,null)){
            if(c==null||!c.moveToFirst()||c.getInt(2)!=0||c.getLong(1)!=row.getLong("bytes"))throw new IOException("Published destination unavailable");
            row.put("name",c.getString(0));
        }
        String history=HISTORY+key.substring(PREFIX.length());
        if(!records.edit().putString(history,row.toString()).remove(key).commit())throw new IOException("Cannot commit publication history");
        row.put("historyKey",history);return row;
    }
    static boolean isPendingKey(String key){return key.startsWith(PREFIX);}
    static boolean hasPending(SharedPreferences records){for(String key:records.getAll().keySet())if(isPendingKey(key))return true;return false;}
    static String recover(Context context,SharedPreferences records)throws Exception{
        ContentResolver resolver=context.getContentResolver();String owner=context.getPackageName();
        int recovered=0,discarded=0,retained=0;
        for(Map.Entry<String,?> e:records.getAll().entrySet()){
            String key=e.getKey();if(!isPendingKey(key)||!(e.getValue() instanceof String))continue;
            try{
                JSONObject journal=new JSONObject((String)e.getValue());
                long size=journal.getLong("bytes");String hash=journal.getString("blake3");
                validate(key.substring(PREFIX.length()),hash,size);
                Uri uri=Uri.parse(journal.getString("uri"));boolean hidden=pending(resolver,uri,owner)==1;
                boolean verified;long actual;
                try(ParcelFileDescriptor fd=resolver.openFileDescriptor(uri,hidden?"rw":"r")){
                    if(fd==null)throw new IOException("Cannot read interrupted destination");
                    actual=fd.getStatSize();
                    if(hidden&&actual==size)fd.getFileDescriptor().sync();
                    verified=actual==size&&Engine.verifyDestinationNative(fd.getFd(),size,hash);
                }
                if(verified){publish(resolver,records,key,journal,hidden,owner);recovered++;}
                else if(hidden&&actual>=0&&actual<size&&"allocated".equals(journal.optString("state"))&&discardPending(resolver,records,key,uri,owner))discarded++;
                else retained++;
            }catch(Exception failure){retained++;}
        }
        return "Recovered "+recovered+" file(s); discarded "+discarded+" incomplete file(s); retained "+retained+" for review.";
    }
    @Override public void close(){
        try{closeDescriptor();}catch(IOException e){preserve=true;}
        if(uri!=null&&!preserve&&!completed&&!discardPending(resolver,records,key(),uri,owner))android.util.Log.w("SendNear","Pending receive retained for recovery");
    }
}
