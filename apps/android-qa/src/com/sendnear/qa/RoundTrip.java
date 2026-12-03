package com.sendnear.qa;
import android.app.Instrumentation;
import android.content.Context;
import android.net.Uri;
import android.net.wifi.WifiManager;
import android.os.Bundle;
import com.sendnear.preview.Engine;
import com.sendnear.preview.SharedInbox;
import com.sendnear.preview.SelectionImport;
import java.io.*;
import java.util.*;
import org.json.*;

/** Separate, non-launchable QA package. Only ephemeral synthetic test identities and data. */
public final class RoundTrip extends Instrumentation {
    Bundle args;File root;
    @Override public void onCreate(Bundle a){super.onCreate(a);args=a;start();}
    private JSONObject req(JSONObject r)throws Exception {
        JSONObject result=new JSONObject(Engine.requestNative(root.getAbsolutePath(),r.toString()));
        if(!result.optBoolean("ok"))throw new IOException(result.optString("error"));return result.getJSONObject("data");
    }
    private JSONObject op(String s)throws Exception{return new JSONObject().put("op",s);}
    private void log(String s){Bundle b=new Bundle();b.putString("stream",s+"\n");sendStatus(1,b);}
    private void remove(File f){if(f.isDirectory()){File[] children=f.listFiles();if(children!=null)for(File child:children)remove(child);}f.delete();}
    @Override public void onStart(){
        Bundle out=new Bundle();int result=0;Context c=getTargetContext();
        Uri published=null;File staged=null;String recordKey=null;
        WifiManager.MulticastLock lock=null;
        try {
            String token=args.getString("token","");String card=args.getString("card","");String id=args.getString("id","");
            if(!token.matches("[a-f0-9]{16}")||!id.matches("[a-f0-9]{64}")||!card.matches("SN1:[a-f0-9]+"))throw new IOException("Invalid QA configuration");
            root=new File(c.getFilesDir(),"qa-"+token);if(!root.mkdir())throw new IOException("QA root exists");
            WifiManager wifi=(WifiManager)c.getApplicationContext().getSystemService(Context.WIFI_SERVICE);lock=wifi.createMulticastLock("SendNear-QA");lock.setReferenceCounted(false);lock.acquire();
            req(op("identity"));req(op("presence_start").put("name","SendNear-QA-"+token));
            log("QA_READY");
            JSONObject offer=null;long deadline=android.os.SystemClock.elapsedRealtime()+30000;
            while(offer==null&&android.os.SystemClock.elapsedRealtime()<deadline){
                JSONArray a=req(op("offer_list")).getJSONArray("offers");for(int i=0;i<a.length();i++){JSONObject v=a.getJSONObject(i);if(id.equals(v.optString("sender"))&&card.equals(v.optString("card"))&&v.optInt("count")==1){offer=v;break;}}
            }
            if(offer==null)throw new IOException("QA offer not found");
            JSONObject received=req(op("offer_accept").put("offer",offer));
            String expected="SendNear-QA-"+token+".png";
            if(received.getInt("count")!=1||!expected.equals(received.getJSONArray("files").getString(0)))throw new IOException("Unexpected QA filename");
            File file=new File(received.getString("directory"),expected);
            SharedInbox store=new SharedInbox(c,root);
            JSONObject row=store.publish(file);published=Uri.parse(row.getString("uri"));
            recordKey=file.getParentFile().getName()+"/"+file.getName();
            JSONObject record=store.record(file);
            if(record==null||!"Pictures/SendNear/".equals(record.optString("folder")))throw new IOException("Photo not published to shared folder");
            try(android.database.Cursor cursor=c.getContentResolver().query(published,new String[]{"relative_path","_display_name","_size","is_pending"},null,null,null)){
                if(cursor==null||!cursor.moveToFirst()||!"Pictures/SendNear/".equals(cursor.getString(0))||!expected.equals(cursor.getString(1))||cursor.getLong(2)!=file.length()||cursor.getInt(3)!=0)throw new IOException("Shared MediaStore entry mismatch");
            }
            log("PASS_PHONE_SHARED_IMAGE bytes="+file.length()+" folder=Pictures/SendNear");
            ArrayList<JSONObject> files=SelectionImport.stage(c,Collections.singletonList(published),0,0);
            staged=new File(files.get(0).getString("path"));
            if(staged.length()!=file.length()||!expected.equals(files.get(0).getString("name")))throw new IOException("Selected image staging mismatch");
            log("PASS_PHONE_CONTENT_URI_IMPORT bytes="+staged.length());
            JSONArray payload=new JSONArray(files);
            JSONObject prepared=req(op("offer_prepare").put("card",card).put("files",payload));
            JSONObject sent=req(op("offer_send").put("card",card).put("address",args.getString("address")).put("name","SendNear-QA-"+token).put("session",prepared.getString("session")).put("files",payload));
            if(sent.getLong("bytes")!=file.length())throw new IOException("Returned file byte count mismatch");
            log("PASS_PHONE_SEND");
            out.putString("stream","PASS_ANDROID_ROUNDTRIP\n");result=-1;
        }catch(Throwable e){out.putString("stream","QA_FAILED "+e.toString()+"\n");}
        finally {
            try{Engine.stopPresence();}catch(Throwable ignored){}
            if(lock!=null&&lock.isHeld())lock.release();
            if(published!=null)try{c.getContentResolver().delete(published,null,null);}catch(Exception e){out.putString("stream",out.getString("stream")+"QA_MEDIA_CLEANUP_FAILED\n");result=0;}
            if(staged!=null)staged.delete();
            if(recordKey!=null)c.getSharedPreferences("published-inbox-v1",Context.MODE_PRIVATE).edit().remove(recordKey).commit();
            if(root!=null&&root.getName().matches("qa-[a-f0-9]{16}"))remove(root);
            finish(result,out);
        }
    }
}
