package com.sendnear.preview;

import android.content.*;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.provider.MediaStore;
import android.webkit.MimeTypeMap;
import java.io.*;
import java.security.MessageDigest;
import java.util.Locale;
import org.json.*;

/** Publishes verified inbox files with scoped storage, without broad storage permission. */
public final class SharedInbox {
    private final Context context;
    private final ContentResolver resolver;
    private final File inbox;
    private final SharedPreferences records;
    public SharedInbox(Context context, File root) {
        this.context=context.getApplicationContext();resolver=context.getContentResolver();
        inbox=new File(root,"received");
        records=context.getSharedPreferences("published-inbox-v1",Context.MODE_PRIVATE);
    }
    static String mime(File file) {
        String name=file.getName();int i=name.lastIndexOf('.');
        String type=i<0?null:MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substring(i+1).toLowerCase(Locale.ROOT));
        return type==null?"application/octet-stream":type;
    }
    private String key(File file)throws IOException {
        File f=file.getCanonicalFile(), parent=f.getParentFile();
        if(parent==null||!inbox.getCanonicalFile().equals(parent.getParentFile())||
            !parent.getName().matches("[a-f0-9]{32}")||!f.isFile()||f.getName().startsWith("."))
            throw new IOException("Not a verified inbox file");
        return parent.getName()+"/"+f.getName();
    }
    private static byte[] digest(InputStream in)throws Exception {
        if(in==null)throw new IOException("Cannot read saved file");
        try(InputStream stream=in){MessageDigest hash=MessageDigest.getInstance("SHA-256");byte[] b=new byte[256*1024];int n;while((n=stream.read(b))!=-1)hash.update(b,0,n);return hash.digest();}
    }
    public JSONObject record(File f) {
        try {
            JSONObject row=new JSONObject(records.getString(key(f),"{}"));
            if(!row.has("uri"))return null;
            Uri uri=Uri.parse(row.getString("uri"));
            try(android.database.Cursor cursor=resolver.query(uri,new String[]{MediaStore.MediaColumns.DISPLAY_NAME,MediaStore.MediaColumns.SIZE,MediaStore.MediaColumns.IS_PENDING},null,null,null)){
                if(cursor==null||!cursor.moveToFirst()||cursor.getInt(2)!=0||cursor.getLong(1)!=f.length())return null;
                row.put("name",cursor.getString(0));return row;
            }
        }catch(Exception e){return null;}
    }
    java.util.ArrayList<JSONObject> history(){
        java.util.ArrayList<JSONObject> rows=new java.util.ArrayList<>();
        for(java.util.Map.Entry<String,?> entry:records.getAll().entrySet()){
            if(!(entry.getValue() instanceof String))continue;
            try{JSONObject row=new JSONObject((String)entry.getValue());
                if(!row.has("name")||!row.has("bytes")||!row.has("uri"))continue;
                rows.add(row);
            }catch(Exception ignored){}
        }
        rows.sort((a,b)->Long.compare(b.optLong("date"),a.optLong("date")));return rows;
    }
    boolean available(JSONObject row){
        try(android.database.Cursor c=resolver.query(Uri.parse(row.getString("uri")),new String[]{MediaStore.MediaColumns.SIZE,MediaStore.MediaColumns.IS_PENDING},null,null,null)){
            return c!=null&&c.moveToFirst()&&c.getLong(0)==row.optLong("bytes")&&c.getInt(1)==0;
        }catch(Exception e){return false;}
    }
    android.graphics.Bitmap thumbnail(JSONObject row)throws Exception{
        if(Build.VERSION.SDK_INT<29)return null;
        String type=row.optString("mime");if(!type.startsWith("image/")&&!type.startsWith("video/"))return null;
        return resolver.loadThumbnail(Uri.parse(row.getString("uri")),new android.util.Size(144,144),null);
    }
    private void releaseStaging(File file)throws IOException{
        key(file);File batch=file.getParentFile();
        if(!file.delete())throw new IOException("Saved successfully; temporary file could not be removed");
        File[] remaining=batch.listFiles();if(remaining!=null&&remaining.length==0)batch.delete();
    }
    public synchronized JSONObject publish(File file)throws Exception {
        if(Build.VERSION.SDK_INT<29)throw new IOException("Choose Save a copy to select a folder on Android 8/9.");
        String key=key(file);
        JSONObject existing=record(file);
        if(existing!=null){
            // Old builds retained private copies. Never delete one solely based on a URI or file size.
            Uri saved=Uri.parse(existing.getString("uri"));
            if(MessageDigest.isEqual(digest(new FileInputStream(file)),digest(resolver.openInputStream(saved)))){
                existing.put("name",existing.optString("name",file.getName())).put("bytes",file.length()).put("date",file.lastModified());
                if(!records.edit().putString(key,existing.toString()).commit())throw new IOException("Cannot save history");
                releaseStaging(file);return existing;
            }
        }
        String type=mime(file), folder;
        Uri collection;
        if(type.startsWith("image/")){collection=MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);folder=Environment.DIRECTORY_PICTURES+"/SendNear/";}
        else if(type.startsWith("video/")){collection=MediaStore.Video.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);folder=Environment.DIRECTORY_MOVIES+"/SendNear/";}
        else{collection=MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);folder=Environment.DIRECTORY_DOWNLOADS+"/SendNear/";}
        ContentValues v=new ContentValues();v.put(MediaStore.MediaColumns.DISPLAY_NAME,file.getName());
        v.put(MediaStore.MediaColumns.MIME_TYPE,type);v.put(MediaStore.MediaColumns.RELATIVE_PATH,folder);v.put(MediaStore.MediaColumns.IS_PENDING,1);
        Uri uri=resolver.insert(collection,v);if(uri==null)throw new IOException("Phone storage refused the new file");
        boolean complete=false;
        try {
            MessageDigest expected=MessageDigest.getInstance("SHA-256");
            long count=0;
            android.os.ParcelFileDescriptor fd=resolver.openFileDescriptor(uri,"w");
            if(fd==null)throw new IOException("Cannot open phone storage");
            try(FileOutputStream out=new android.os.ParcelFileDescriptor.AutoCloseOutputStream(fd);InputStream in=new FileInputStream(file)){
                byte[] buffer=new byte[256*1024];int n;
                while((n=in.read(buffer))!=-1){out.write(buffer,0,n);expected.update(buffer,0,n);count+=n;}
                out.flush();out.getFD().sync();
            }
            if(count!=file.length()||!MessageDigest.isEqual(expected.digest(),digest(resolver.openInputStream(uri))))throw new IOException("Saved file verification failed");
            ContentValues done=new ContentValues();done.put(MediaStore.MediaColumns.IS_PENDING,0);
            if(resolver.update(uri,done,null,null)!=1)throw new IOException("Cannot publish saved file");
            JSONObject row=new JSONObject().put("uri",uri.toString()).put("folder",folder).put("mime",type).put("name",file.getName()).put("bytes",count).put("date",System.currentTimeMillis());
            try(android.database.Cursor cursor=resolver.query(uri,new String[]{MediaStore.MediaColumns.DISPLAY_NAME},null,null,null)){
                if(cursor!=null&&cursor.moveToFirst())row.put("name",cursor.getString(0));
            }
            if(!records.edit().putString(key,row.toString()).commit())throw new IOException("Cannot save file history");
            complete=true;releaseStaging(file);return row;
        }finally{if(!complete)try{resolver.delete(uri,null,null);}catch(Exception ignored){}}
    }
    String publishBatch(JSONObject result)throws Exception {
        File batch=new File(result.getString("directory"));JSONArray files=result.getJSONArray("files");int saved=0;String error=null;
        for(int i=0;i<files.length();i++){
            try{publish(new File(batch,files.getString(i)));saved++;}
            catch(Exception e){error=e.getMessage();}
        }
        if(saved!=files.length())return "Received and verified "+files.length()+" file(s); saved "+saved+". Private copies retained. Open History to save remaining files. "+(error==null?"":error);
        return "Received "+saved+" file(s) · saved to phone";
    }
    void open(JSONObject row) throws Exception {
        Intent intent=new Intent(Intent.ACTION_VIEW);intent.setDataAndType(Uri.parse(row.getString("uri")),row.getString("mime"));
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION|Intent.FLAG_ACTIVITY_NEW_TASK);
        context.startActivity(intent);
    }
}
