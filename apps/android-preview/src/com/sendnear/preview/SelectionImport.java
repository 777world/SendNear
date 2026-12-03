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
    public static ArrayList<JSONObject> stage(Context c,List<Uri> uris,int existing,long total)throws Exception {
        if(uris.isEmpty()||existing+uris.size()>32)throw new IOException("Select 1–32 files");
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
