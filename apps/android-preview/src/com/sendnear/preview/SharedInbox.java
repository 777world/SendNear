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
    private final DirectJournal directJournal;
    interface PublicationProgress {void update(String phase,long done,long total);}
    private PublicationProgress progress;
    private void report(String phase,long current,long total){if(progress!=null)progress.update(phase,Math.min(total,current),total);}
    private byte[] verifySaved(InputStream in,long size)throws Exception{
        if(in==null)throw new IOException("Cannot read saved file");
        try(InputStream stream=in){return ExactPublication.copy(stream,null,size,(done,total)->report("Verifying saved file",done,total));}
    }
    public SharedInbox(Context context, File root) {
        this.context=context.getApplicationContext();resolver=context.getContentResolver();
        inbox=new File(root,"received");
        records=context.getSharedPreferences("published-inbox-v1",Context.MODE_PRIVATE);
        directJournal=new DirectJournal(this.context,records);
    }
    ReceiveDestination directReceive(String session,long size,int count,PublicationProgress progress){
        if(Build.VERSION.SDK_INT<29||!records.getString("destination","").isEmpty())return null;
        return count==1?new DirectReceive(context,directJournal,session,size,progress):new DirectBatchReceive(context,directJournal,session,size,count,progress);
    }
    boolean hasInterruptedDirect(){return DirectReceive.hasPending(directJournal);}
    String recoverInterruptedDirect()throws Exception{return DirectReceive.recover(context,directJournal);}
    String destinationLabel(){String value=records.getString("destination","");return value.isEmpty()?"Automatic: Downloads, Pictures and Videos / SendNear":"Custom folder: "+Uri.parse(value).getLastPathSegment();}
    synchronized void setDestination(Uri tree,int flags)throws Exception{
        if(tree==null){if(!records.edit().remove("destination").commit())throw new IOException("Cannot reset destination");return;}
        if(!"com.android.externalstorage.documents".equals(tree.getAuthority())||!android.provider.DocumentsContract.isTreeUri(tree))throw new IOException("Choose a folder on local device storage");
        int mask=Intent.FLAG_GRANT_READ_URI_PERMISSION|Intent.FLAG_GRANT_WRITE_URI_PERMISSION;
        if((flags&mask)!=mask)throw new IOException("Read and write access required");
        resolver.takePersistableUriPermission(tree,mask);
        if(!records.edit().putString("destination",tree.toString()).commit())throw new IOException("Cannot save destination");
    }
    static String mime(File file) {
        String name=file.getName();if(name.toLowerCase(Locale.ROOT).endsWith(".apk"))return "application/vnd.android.package-archive";int i=name.lastIndexOf('.');
        String type=i<0?null:MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substring(i+1).toLowerCase(Locale.ROOT));
        return type==null?"application/octet-stream":type;
    }
    private String key(File file)throws IOException {
        File f=file.getCanonicalFile(),root=inbox.getCanonicalFile();String prefix=root.getPath()+File.separator;
        if(!f.getPath().startsWith(prefix)||!f.isFile())throw new IOException("Not a verified inbox file");
        String key=f.getPath().substring(prefix.length()).replace(File.separatorChar,'/');String[] parts=key.split("/");
        if(parts.length<2||parts.length>17||!parts[0].matches("[a-f0-9]{32}"))throw new IOException("Invalid verified batch");
        for(int i=1;i<parts.length;i++){SelectionExtras.safe(parts[i]);if(parts[i].startsWith("."))throw new IOException("Not a verified inbox file");}
        return key;
    }
    private String relativeParent(String key){int first=key.indexOf('/'),last=key.lastIndexOf('/');return last>first?key.substring(first+1,last+1):"";}
    java.util.ArrayList<File> pendingFiles(){java.util.ArrayList<File> result=new java.util.ArrayList<>();try{collect(inbox.getCanonicalFile(),result,0);}catch(IOException ignored){}return result;}
    private void collect(File dir,java.util.ArrayList<File> files,int depth){if(depth>17||files.size()>=128)return;File[] children=dir.listFiles();if(children==null)return;for(File child:children){if(files.size()>=128)break;try{if(child.isDirectory()){if(child.getCanonicalFile().equals(child.getAbsoluteFile()))collect(child,files,depth+1);}else{key(child);files.add(child);}}catch(Exception ignored){}}}
    private static byte[] digest(InputStream in,long size)throws Exception {
        if(in==null)throw new IOException("Cannot read saved file");
        try(InputStream stream=in){return ExactPublication.copy(stream,null,size,null);}
    }
    public JSONObject record(File f) {
        try {
            JSONObject row=new JSONObject(records.getString(key(f),"{}"));
            if(!row.has("uri"))return null;
            Uri uri=Uri.parse(row.getString("uri"));if(row.optBoolean("saf"))return available(row)?row:null;
            try(android.database.Cursor cursor=resolver.query(uri,new String[]{MediaStore.MediaColumns.DISPLAY_NAME,MediaStore.MediaColumns.SIZE,MediaStore.MediaColumns.IS_PENDING},null,null,null)){
                if(cursor==null||!cursor.moveToFirst()||cursor.getInt(2)!=0||cursor.getLong(1)!=f.length())return null;
                row.put("name",cursor.getString(0));return row;
            }
        }catch(Exception e){return null;}
    }
    java.util.ArrayList<JSONObject> history(){
        java.util.ArrayList<JSONObject> rows=new java.util.ArrayList<>();
        for(java.util.Map.Entry<String,?> entry:records.getAll().entrySet()){
            if(DirectJournal.directKey(entry.getKey())||entry.getKey().startsWith("publication:")||!(entry.getValue() instanceof String))continue;
            try{JSONObject row=new JSONObject((String)entry.getValue());
                if(!row.has("name")||!row.has("bytes")||!row.has("uri"))continue;
                if(!records.getBoolean("hidden:"+entry.getKey(),false)){row.put("historyKey",entry.getKey());rows.add(row);}
            }catch(Exception ignored){}
        }
        for(java.util.Map.Entry<String,String> entry:directJournal.visibleHistory().entrySet()){
            try{JSONObject row=new JSONObject(entry.getValue());
                if(!row.has("name")||!row.has("bytes")||!row.has("uri"))continue;
                row.put("historyKey",entry.getKey());rows.add(row);
            }catch(JSONException invalid){android.util.Log.w("SendNear","Invalid direct history record",invalid);}
        }
        rows.sort((a,b)->Long.compare(b.optLong("date"),a.optLong("date")));return rows;
    }
    synchronized void hide(JSONObject row)throws IOException{
        String key=row.optString("historyKey");
        if(DirectJournal.directKey(key)){
            if(!directJournal.contains(key)||!directJournal.edit().putString("hidden:"+key,"true").commit())throw new IOException("Cannot update direct history");
            return;
        }
        if(key.isEmpty()||!records.contains(key)||!records.edit().putBoolean("hidden:"+key,true).commit())throw new IOException("Cannot update history");
    }
    synchronized void clearHistory()throws IOException{
        SharedPreferences.Editor edit=records.edit();
        DirectJournal.Editor directEdit=directJournal.edit();
        for(JSONObject row:history()){
            String key=row.optString("historyKey");
            if(DirectJournal.directKey(key))directEdit.putString("hidden:"+key,"true");
            else edit.putBoolean("hidden:"+key,true);
        }
        if(!directEdit.commit()||!edit.commit())throw new IOException("Cannot clear history");
    }
    void openFolder(String folder)throws Exception{
        String path=folder==null?"Download/SendNear/":folder;
        if(path.startsWith("content://com.android.externalstorage.documents/")){Uri tree=Uri.parse(path);Uri doc=android.provider.DocumentsContract.buildDocumentUriUsingTree(tree,android.provider.DocumentsContract.getTreeDocumentId(tree));Intent browse=new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*").addCategory(Intent.CATEGORY_OPENABLE).putExtra(android.provider.DocumentsContract.EXTRA_INITIAL_URI,doc).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);context.startActivity(browse);return;}
        if(!path.startsWith("Download/SendNear/")&&!path.equals("Pictures/SendNear/")&&!path.equals("Movies/SendNear/"))throw new IOException("Unknown received folder");
        if(path.startsWith("Download/SendNear/"))for(String part:path.substring("Download/SendNear/".length()).split("/"))if(!part.isEmpty())SelectionExtras.safe(part);
        Uri location=android.provider.DocumentsContract.buildDocumentUri("com.android.externalstorage.documents","primary:"+path.substring(0,path.length()-1));
        Intent view=new Intent(Intent.ACTION_VIEW).setDataAndType(location,"vnd.android.document/directory").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        try{context.startActivity(view);return;}catch(ActivityNotFoundException|SecurityException ignored){}
        Intent browse=new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*").addCategory(Intent.CATEGORY_OPENABLE)
            .putExtra(android.provider.DocumentsContract.EXTRA_INITIAL_URI,location).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        context.startActivity(browse);
    }
    boolean available(JSONObject row){
        if(row.optBoolean("saf")){try(android.database.Cursor c=resolver.query(Uri.parse(row.getString("uri")),new String[]{android.provider.DocumentsContract.Document.COLUMN_SIZE},null,null,null)){return c!=null&&c.moveToFirst()&&!c.isNull(0)&&c.getLong(0)==row.optLong("bytes");}catch(Exception e){return false;}}
        try(android.database.Cursor c=resolver.query(Uri.parse(row.getString("uri")),new String[]{MediaStore.MediaColumns.SIZE,MediaStore.MediaColumns.IS_PENDING},null,null,null)){
            return c!=null&&c.moveToFirst()&&c.getLong(0)==row.optLong("bytes")&&c.getInt(1)==0;
        }catch(Exception e){return false;}
    }
    android.graphics.Bitmap thumbnail(JSONObject row)throws Exception{
        if(Build.VERSION.SDK_INT<29||row.optBoolean("saf"))return null;
        String type=row.optString("mime");if(!type.startsWith("image/")&&!type.startsWith("video/"))return null;
        return resolver.loadThumbnail(Uri.parse(row.getString("uri")),new android.util.Size(144,144),null);
    }
    private void releaseStaging(File file)throws IOException{
        key(file);File dir=file.getParentFile();if(!file.delete())throw new IOException("Saved successfully; temporary file could not be removed");
        while(dir!=null&&!dir.equals(inbox)){File[] remaining=dir.listFiles();if(remaining==null||remaining.length!=0||!dir.delete())break;dir=dir.getParentFile();}
    }
    private JSONObject publishTree(File file,String key,Uri tree)throws Exception {
        Uri parent=android.provider.DocumentsContract.buildDocumentUriUsingTree(tree,android.provider.DocumentsContract.getTreeDocumentId(tree));
        String relative=relativeParent(key),prefix=key.substring(0,key.indexOf('/'));
        if(!relative.isEmpty())for(String component:relative.split("/")){
            prefix+="/"+component;String mapKey="directory:"+prefix;String stored=records.getString(mapKey,"");
            if(stored.isEmpty()){Uri made=android.provider.DocumentsContract.createDocument(resolver,parent,android.provider.DocumentsContract.Document.MIME_TYPE_DIR,component);if(made==null)throw new IOException("Cannot create received folder");if(!records.edit().putString(mapKey,made.toString()).commit())throw new IOException("Cannot record received folder");parent=made;}
            else parent=Uri.parse(stored);
        }
        // ExternalStorageProvider resolves filename collisions without replacing existing files.
        String unique=file.getName();
        Uri uri=android.provider.DocumentsContract.createDocument(resolver,parent,mime(file),unique);
        if(uri==null)throw new IOException("Cannot create document in selected folder");
        try(android.database.Cursor cursor=resolver.query(uri,new String[]{android.provider.DocumentsContract.Document.COLUMN_DISPLAY_NAME},null,null,null)){if(cursor!=null&&cursor.moveToFirst())unique=cursor.getString(0);}
        boolean committed=false;try{
            long count=file.length();byte[] expected;
            android.os.ParcelFileDescriptor fd=resolver.openFileDescriptor(uri,"rwt");
            if(fd==null)throw new IOException("Cannot open destination");
            try(FileOutputStream out=new android.os.ParcelFileDescriptor.AutoCloseOutputStream(fd);InputStream in=new FileInputStream(file)){
                expected=ExactPublication.copy(in,out,count,(done,total)->report("Saving current file",done,total));
                out.flush();report("Finalizing saved file",0,0);out.getFD().sync();
            }
            if(count!=file.length()||!MessageDigest.isEqual(expected,verifySaved(resolver.openInputStream(uri),count)))throw new IOException("Saved file verification failed");
            JSONObject row=new JSONObject().put("uri",uri.toString()).put("folder",tree.toString()).put("saf",true).put("mime",mime(file)).put("name",unique).put("bytes",count).put("date",System.currentTimeMillis());
            if(!records.edit().putString(key,row.toString()).commit())throw new IOException("Cannot save file history");committed=true;try{releaseStaging(file);}catch(IOException cleanup){android.util.Log.w("SendNearPerf","Published; staging cleanup deferred",cleanup);}return row;
        }finally{if(!committed)try{android.provider.DocumentsContract.deleteDocument(resolver,uri);}catch(Exception ignored){}}
    }
    public synchronized JSONObject publish(File file)throws Exception {
        String key=key(file);
        JSONObject recovered=recoverPublication(file,key);
        if(recovered!=null)return recovered;
        JSONObject existing=record(file);
        if(existing!=null){
            // Old builds retained private copies. Never delete one solely based on a URI or file size.
            Uri saved=Uri.parse(existing.getString("uri"));
            if(MessageDigest.isEqual(digest(new FileInputStream(file),file.length()),digest(resolver.openInputStream(saved),file.length()))){
                existing.put("name",existing.optString("name",file.getName())).put("bytes",file.length()).put("date",file.lastModified());
                if(!records.edit().putString(key,existing.toString()).commit())throw new IOException("Cannot save history");
                releaseStaging(file);return existing;
            }
        }
        String destination=records.getString("destination","");if(!destination.isEmpty())return publishTree(file,key,Uri.parse(destination));
        if(Build.VERSION.SDK_INT<29)throw new IOException("Choose a receive folder or Save a copy on Android 8/9.");
        String type=mime(file), folder;
        Uri collection;
        String relative=relativeParent(key);
        if(!relative.isEmpty()){collection=MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);folder=Environment.DIRECTORY_DOWNLOADS+"/SendNear/"+relative;}
        else if(type.startsWith("image/")){collection=MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);folder=Environment.DIRECTORY_PICTURES+"/SendNear/";}
        else if(type.startsWith("video/")){collection=MediaStore.Video.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);folder=Environment.DIRECTORY_MOVIES+"/SendNear/";}
        else{collection=MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);folder=Environment.DIRECTORY_DOWNLOADS+"/SendNear/";}
        ContentValues v=new ContentValues();v.put(MediaStore.MediaColumns.DISPLAY_NAME,file.getName());
        v.put(MediaStore.MediaColumns.MIME_TYPE,type);v.put(MediaStore.MediaColumns.RELATIVE_PATH,folder);v.put(MediaStore.MediaColumns.IS_PENDING,1);
        Uri uri=resolver.insert(collection,v);if(uri==null)throw new IOException("Phone storage refused the new file");
        boolean journaled=false;
        try {
            byte[] expected;
            long count=file.length();
            android.os.ParcelFileDescriptor fd=resolver.openFileDescriptor(uri,"w");
            if(fd==null)throw new IOException("Cannot open phone storage");
            try(FileOutputStream out=new android.os.ParcelFileDescriptor.AutoCloseOutputStream(fd);InputStream in=new FileInputStream(file)){
                expected=ExactPublication.copy(in,out,count,(written,total)->report("Saving current file",written,total));
                out.flush();report("Finalizing saved file",0,0);out.getFD().sync();
            }
            if(count!=file.length()||!MessageDigest.isEqual(expected,verifySaved(resolver.openInputStream(uri),count)))throw new IOException("Saved file verification failed");
            JSONObject row=new JSONObject().put("uri",uri.toString()).put("folder",folder).put("mime",type).put("name",file.getName()).put("bytes",count).put("date",System.currentTimeMillis());
            try(android.database.Cursor cursor=resolver.query(uri,new String[]{MediaStore.MediaColumns.DISPLAY_NAME},null,null,null)){
                if(cursor!=null&&cursor.moveToFirst())row.put("name",cursor.getString(0));
            }
            // Persist the verified URI and digest before making it visible.
            // A crash after this point retries the same URI, never creates a duplicate.
            JSONObject journal=new JSONObject(row.toString()).put("sha256",android.util.Base64.encodeToString(expected,android.util.Base64.NO_WRAP));
            if(!records.edit().putString("publication:"+key,journal.toString()).commit())throw new IOException("Cannot record verified publication");
            journaled=true;
            return finishPublication(file,key,row,uri,true);
        }finally{if(!journaled)try{resolver.delete(uri,null,null);}catch(Exception ignored){}}
    }
    private JSONObject recoverPublication(File file,String key)throws Exception{
        String raw=records.getString("publication:"+key,"");
        if(raw.isEmpty())return null;
        JSONObject row=new JSONObject(raw);Uri uri=Uri.parse(row.getString("uri"));long size=row.getLong("bytes");
        if(!"media".equals(uri.getAuthority())||!ContentResolver.SCHEME_CONTENT.equals(uri.getScheme())||file.length()!=size)
            throw new IOException("Interrupted publication needs review; verified source retained");
        byte[] expected=android.util.Base64.decode(row.getString("sha256"),android.util.Base64.NO_WRAP);
        if(expected.length!=32)throw new IOException("Invalid publication recovery record");
        boolean pending;
        try(android.database.Cursor c=resolver.query(uri,new String[]{MediaStore.MediaColumns.SIZE,MediaStore.MediaColumns.IS_PENDING,MediaStore.MediaColumns.DISPLAY_NAME},null,null,null)){
            if(c==null||!c.moveToFirst()||c.getLong(0)!=size)throw new IOException("Interrupted destination unavailable; verified source retained");
            pending=c.getInt(1)!=0;row.put("name",c.getString(2));
        }
        if(!MessageDigest.isEqual(expected,digest(new FileInputStream(file),size))||
            !MessageDigest.isEqual(expected,verifySaved(resolver.openInputStream(uri),size)))
            throw new IOException("Interrupted destination changed; verified source retained");
        row.remove("sha256");return finishPublication(file,key,row,uri,pending);
    }
    private JSONObject finishPublication(File file,String key,JSONObject row,Uri uri,boolean pending)throws Exception{
        report("Publishing verified file",0,0);
        if(pending){
            ContentValues done=new ContentValues();done.put(MediaStore.MediaColumns.IS_PENDING,0);
            if(resolver.update(uri,done,null,null)!=1)throw new IOException("Cannot publish saved file");
        }
        if(!records.edit().putString(key,row.toString()).remove("publication:"+key).commit())throw new IOException("Cannot save file history; retry publication");
        try{releaseStaging(file);}catch(IOException cleanup){android.util.Log.w("SendNearPerf","Published; staging cleanup deferred",cleanup);}
        return row;
    }
    String publishBatch(JSONObject result)throws Exception {return publishBatch(result,new java.util.ArrayList<JSONObject>());}
    String publishBatch(JSONObject result,java.util.ArrayList<JSONObject> published)throws Exception {return publishBatch(result,published,null);}
    synchronized String publishBatch(JSONObject result,java.util.ArrayList<JSONObject> published,PublicationProgress callback)throws Exception {
        File batch=new File(result.getString("directory"));JSONArray files=result.getJSONArray("files");int saved=0;String error=null;
        progress=callback;
        try{
        for(int i=0;i<files.length();i++){
            try{File file=new File(batch,files.getString(i));String k=key(file);report("Preparing current file",0,0);JSONObject row=publish(file);row.put("historyKey",k);published.add(row);saved++;}
            catch(Exception e){error=e.getMessage();}
        }
        if(saved!=files.length())return "Received and verified "+files.length()+" file(s); saved "+saved+". Private copies retained. Open History to save remaining files. "+(error==null?"":error);
        return "Received "+saved+" file(s) · saved to phone";
        }finally{progress=null;}
    }
    /** Publish only the native receiver's completed manifest receipts. Never scan
     * the inbox or export cancelled/failed rows as part of this operation. */
    synchronized java.util.Set<Integer> publishGranular(JSONObject result,PublicationProgress callback)throws Exception{
        JSONArray receipts=result.getJSONArray("verified_files");
        if(receipts.length()!=result.getInt("completed")||receipts.length()>128)throw new IOException("Incomplete verified receipt list");
        java.util.LinkedHashMap<Integer,File> sources=new java.util.LinkedHashMap<>();
        java.util.Set<String> paths=new java.util.HashSet<>();
        File root=inbox.getCanonicalFile();
        for(int i=0;i<receipts.length();i++){
            JSONObject receipt=receipts.getJSONObject(i);
            int index=receipt.getInt("index");long size=receipt.getLong("size");
            String name=SelectionExtras.safe(receipt.getString("name")),relative=receipt.getString("relative");
            String[] parts=relative.split("/",-1);
            if(index<0||index>=128||size<0||size>SelectionImport.MAX||parts.length!=2||!parts[0].matches("[0-9a-f]{32}")||!parts[1].equals(name)||name.startsWith(".")||sources.containsKey(index)||!paths.add(relative))throw new IOException("Invalid verified receipt");
            File file=new File(root,relative);
            if(!file.getCanonicalFile().equals(file)||!key(file).equals(relative)||file.length()!=size)throw new IOException("Verified private file changed");
            sources.put(index,file);
        }
        java.util.Set<Integer> saved=new java.util.LinkedHashSet<>();
        progress=callback;
        try{
            for(java.util.Map.Entry<Integer,File> source:sources.entrySet()){
                try{publish(source.getValue());saved.add(source.getKey());}
                catch(Exception e){android.util.Log.w("SendNear","Verified file retained for manual publication",e);}
            }
            return saved;
        }finally{progress=null;}
    }
    static boolean isApk(JSONObject row) {
        return row.optString("name").toLowerCase(Locale.ROOT).endsWith(".apk");
    }
    void open(JSONObject row) throws Exception {
        if(isApk(row))throw new IOException("Use the explicit Install APK action");
        launchViewer(row,row.getString("mime"));
    }
    void installApk(JSONObject row) throws Exception {
        if(!isApk(row))throw new IOException("Not a standalone APK");
        if(!context.getPackageManager().canRequestPackageInstalls())throw new IOException("Installation permission is not enabled");
        launchViewer(row,"application/vnd.android.package-archive");
    }
    private void launchViewer(JSONObject row,String mime)throws Exception{
        if(!available(row))throw new IOException("Received file is no longer available");
        Uri uri=Uri.parse(row.getString("uri"));
        if(!"content".equals(uri.getScheme()))throw new IOException("Unsupported file URI");
        Intent intent=new Intent(Intent.ACTION_VIEW);intent.setDataAndType(uri,mime);
        intent.setClipData(ClipData.newRawUri("Received file",uri));
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION|Intent.FLAG_ACTIVITY_NEW_TASK);
        context.startActivity(intent);
    }
}
