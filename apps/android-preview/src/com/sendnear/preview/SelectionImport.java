package com.sendnear.preview;
import android.content.Context;
import android.database.Cursor;
import android.net.Uri;
import android.provider.OpenableColumns;
import java.io.*;
import java.util.*;
import org.json.*;

/** Copies only explicitly selected content URIs into app-private staging. */
public final class SelectionImport {
    static final long MAX=64L*1024*1024*1024,TOTAL=MAX;
    private static String name(Context c,Uri uri){
        try(Cursor cur=c.getContentResolver().query(uri,new String[]{OpenableColumns.DISPLAY_NAME},null,null,null)){
            if(cur!=null&&cur.moveToFirst()&&!cur.isNull(0))return cur.getString(0);
        }catch(Exception ignored){}
        return "File-"+UUID.randomUUID().toString();
    }
    static long size(JSONObject item){return item.has("uri")?item.optLong("size",0):new File(item.optString("path")).length();}
    static boolean hasGrant(Context c,Uri uri){for(android.content.UriPermission p:c.getContentResolver().getPersistedUriPermissions())if(p.isReadPermission()&&p.getUri().equals(uri))return true;return false;}
    static String grant(JSONObject item){return item.optString("grant",item.optString("uri"));}
    static void release(Context c,JSONObject item){if(item.has("uri")){try{c.getContentResolver().releasePersistableUriPermission(Uri.parse(grant(item)),android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION);}catch(Exception ignored){}}else{String path=item.optString("path");if(!path.isEmpty())new File(path).delete();}}
    static ArrayList<JSONObject> references(Context c,List<Uri> uris,int existing,long total)throws Exception{
        if(uris.isEmpty()||existing+uris.size()>128)throw new IOException("Select 1-128 files");
        ArrayList<JSONObject> result=new ArrayList<>();ArrayList<Uri> newGrants=new ArrayList<>();boolean ok=false;
        try{for(Uri uri:uris){
            if(!"content".equals(uri.getScheme()))throw new IOException("Invalid document");
            long bytes=-1;String name=null;
            try(Cursor cur=c.getContentResolver().query(uri,new String[]{OpenableColumns.DISPLAY_NAME,OpenableColumns.SIZE},null,null,null)){
                if(cur!=null&&cur.moveToFirst()){name=cur.getString(0);if(!cur.isNull(1))bytes=cur.getLong(1);}
            }
            if(bytes<0||name==null||name.isEmpty())throw new IOException("Provider did not report document size or name; use a local file");
            if(bytes>MAX||total>MAX-bytes)throw new IOException("Transfer exceeds 64 GiB safety ceiling");
            if(!hasGrant(c,uri)){c.getContentResolver().takePersistableUriPermission(uri,android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION);newGrants.add(uri);}
            total+=bytes;result.add(new JSONObject().put("uri",uri.toString()).put("size",bytes).put("name",name));
        }ok=true;return result;}finally{if(!ok)for(Uri uri:newGrants)try{c.getContentResolver().releasePersistableUriPermission(uri,android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION);}catch(Exception ignored){}}
    }
    static ArrayList<JSONObject> folderReferences(Context c,Uri tree,int existing,long total,int[] skipped)throws Exception{
        if(!"content".equals(tree.getScheme())||!android.provider.DocumentsContract.isTreeUri(tree))throw new IOException("Invalid document tree");
        String rootId=android.provider.DocumentsContract.getTreeDocumentId(tree);Uri doc=android.provider.DocumentsContract.buildDocumentUriUsingTree(tree,rootId);
        String name;try(Cursor cur=c.getContentResolver().query(doc,new String[]{android.provider.DocumentsContract.Document.COLUMN_DISPLAY_NAME},null,null,null)){if(cur==null||!cur.moveToFirst())throw new IOException("Cannot read folder");name=SelectionExtras.safe(cur.getString(0));}
        ArrayList<JSONObject> result=new ArrayList<>();Set<String> visited=new HashSet<>(),names=new HashSet<>();long[] bytes={total};int[] nodes={0};boolean retained=hasGrant(c,tree),success=false;
        try{
            if(!retained)c.getContentResolver().takePersistableUriPermission(tree,android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION);
            enumerate(c,tree,rootId,name,existing,bytes,nodes,visited,names,result,1,skipped);
            if(result.isEmpty())throw new IOException(skipped[0]>0?"No shareable files; hidden or temporary entries excluded":"Empty folders cannot be sent");success=true;return result;
        }finally{if(!success&&!retained)try{c.getContentResolver().releasePersistableUriPermission(tree,android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION);}catch(Exception ignored){}}
    }
    private static void enumerate(Context c,Uri tree,String id,String prefix,int existing,long[] total,int[] nodes,Set<String> visited,Set<String> names,ArrayList<JSONObject> result,int depth,int[] skipped)throws Exception{
        if(depth>15||!visited.add(id)||++nodes[0]>10000)throw new IOException("Folder nesting or cycle limit");
        Uri children=android.provider.DocumentsContract.buildChildDocumentsUriUsingTree(tree,id);
        try(Cursor cur=c.getContentResolver().query(children,new String[]{android.provider.DocumentsContract.Document.COLUMN_DOCUMENT_ID,android.provider.DocumentsContract.Document.COLUMN_DISPLAY_NAME,android.provider.DocumentsContract.Document.COLUMN_MIME_TYPE,android.provider.DocumentsContract.Document.COLUMN_SIZE},null,null,null)){
            if(cur==null)throw new IOException("Cannot enumerate folder");
            while(cur.moveToNext()){
                if(++nodes[0]>10000)throw new IOException("Folder entry limit exceeded");String child=cur.getString(0),name=cur.getString(1),mime=cur.getString(2);
                if(FolderSelectionPolicy.skip(name,android.provider.DocumentsContract.Document.MIME_TYPE_DIR.equals(mime))){skipped[0]++;continue;}
                String relative=prefix+"/"+SelectionExtras.safe(name);
                if(relative.getBytes(java.nio.charset.StandardCharsets.UTF_8).length>512||!names.add(relative.toLowerCase(Locale.ROOT)))throw new IOException("Invalid or duplicate relative path");
                if(android.provider.DocumentsContract.Document.MIME_TYPE_DIR.equals(mime)){enumerate(c,tree,child,relative,existing,total,nodes,visited,names,result,depth+1,skipped);continue;}
                if(existing+result.size()>=128)throw new IOException("Folder exceeds the 128-file batch limit");
                long size=cur.isNull(3)?-1:cur.getLong(3);if(size<0||size>MAX-total[0])throw new IOException("Unknown or excessive folder file size");
                total[0]+=size;result.add(new JSONObject().put("uri",android.provider.DocumentsContract.buildDocumentUriUsingTree(tree,child).toString()).put("grant",tree.toString()).put("name",relative).put("size",size));
            }
        }
    }
    static JSONArray materialize(Context c,List<JSONObject> items,List<File> temporary,List<android.os.ParcelFileDescriptor> handles)throws Exception{
        JSONArray result=new JSONArray();long total=0;
        for(JSONObject item:items){
            if(!item.has("uri")){total+=size(item);result.put(item);continue;}
            Uri uri=Uri.parse(item.getString("uri"));if(!hasGrant(c,Uri.parse(grant(item))))throw new IOException("Document permission expired; select it again");
            // Prefer an already-authorized, seekable regular document. The Rust
            // engine shares this process; the open descriptor is retained until
            // the authenticated transfer completes. Pipes/cloud providers stage.
            android.os.ParcelFileDescriptor handle=null;boolean direct=false;
            try{
                handle=c.getContentResolver().openFileDescriptor(uri,"r");if(handle!=null){
                    android.system.StructStat stat=android.system.Os.fstat(handle.getFileDescriptor());long actual=stat.st_size;
                    if(android.system.OsConstants.S_ISREG(stat.st_mode)&&actual>=0&&actual<=MAX-total){
                        String path="/proc/self/fd/"+handle.getFd();
                        // Test the original granted descriptor, not a pathname reopen.
                        // Scoped-storage providers may deny the latter even for seekable files.
                        if(android.system.Os.lseek(handle.getFileDescriptor(),0,android.system.OsConstants.SEEK_SET)==0){
                            JSONObject source=new JSONObject().put("path",path).put("document_fd",handle.getFd()).put("name",item.getString("name"));
                            handles.add(handle);result.put(source);total+=actual;direct=true;
                        }
                    }
                }
            }catch(Exception failure){android.util.Log.i("SendNearPerf","Direct source unavailable: "+failure.getClass().getSimpleName());}finally{if(!direct&&handle!=null)try{handle.close();}catch(Exception ignored){}}
            if(direct){android.util.Log.i("SendNear","Selected document uses direct descriptor, no staging copy");continue;}
            android.util.Log.i("SendNear","Selected document requires bounded staging");
            ArrayList<JSONObject> staged=stage(c,Collections.singletonList(uri),0,total);JSONObject file=staged.get(0);File path=new File(file.getString("path"));temporary.add(path);
            total+=path.length();file.put("name",item.getString("name"));result.put(file);
        }return result;
    }
    public static ArrayList<JSONObject> stage(Context c,List<Uri> uris,int existing,long total)throws Exception {
        if(uris.isEmpty()||existing+uris.size()>128)throw new IOException("Select 1–128 files");
        ArrayList<JSONObject> added=new ArrayList<>();ArrayList<File> staged=new ArrayList<>();
        boolean success=false;
        try{
            for(Uri uri:uris){
                if(!"content".equals(uri.getScheme()))throw new IOException("Invalid file selection");
                long usable=c.getCacheDir().getUsableSpace();if(usable<128L*1024*1024)throw new IOException("Not enough free storage to prepare files");
                File file=File.createTempFile("send-",".bin",c.getCacheDir());staged.add(file);long size=0;
                try(InputStream in=c.getContentResolver().openInputStream(uri);FileOutputStream out=new FileOutputStream(file)){
                    if(in==null)throw new IOException("Cannot read selected file");
                    byte[] b=new byte[256*1024];int n;
                    while((n=in.read(b))!=-1){size+=n;if(size>MAX||total+size>TOTAL)throw new IOException("Transfer exceeds 64 GiB safety ceiling");if(size>usable-128L*1024*1024)throw new IOException("Not enough free storage to prepare this file");out.write(b,0,n);}
                    out.flush();
                }
                total+=size;added.add(new JSONObject().put("path",file.getAbsolutePath()).put("name",name(c,uri)));
            }
            success=true;return added;
        }finally{if(!success)for(File f:staged)f.delete();}
    }
}
