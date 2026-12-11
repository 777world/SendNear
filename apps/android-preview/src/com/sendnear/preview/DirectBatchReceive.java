package com.sendnear.preview;

import android.content.Context;
import java.io.IOException;
import java.util.ArrayList;
import java.util.concurrent.*;
import org.json.JSONArray;
import org.json.JSONObject;

/** One bounded publication worker overlaps provider IO with verified network receives. */
final class DirectBatchReceive implements ReceiveDestination {
    private final Context context;
    private final DirectJournal records;
    private final String session;
    private final SharedInbox.PublicationProgress progress;
    private long remainingBytes;
    private int remainingFiles;
    private DirectReceive current;
    private static final class Prepared {
        final DirectReceive item;final long size;final String hash;final int fd;
        Prepared(DirectReceive item,long size,String hash,int fd){this.item=item;this.size=size;this.hash=hash;this.fd=fd;}
    }
    private final java.util.LinkedHashMap<String,Prepared> prepared=new java.util.LinkedHashMap<>();
    private final ArrayList<DirectReceive> pending=new ArrayList<>();
    private final JSONArray published=new JSONArray();
    private final ExecutorService publisher=Executors.newSingleThreadExecutor(r->new Thread(r,"SendNear-publication"));
    private Future<ArrayList<JSONObject>> inFlight;

    DirectBatchReceive(Context context,DirectJournal records,String session,long bytes,int count,SharedInbox.PublicationProgress progress){
        if(count<2||count>128||bytes<0||bytes>64L*1024*1024*1024)throw new IllegalArgumentException("Invalid approved batch");
        this.context=context;this.records=records;this.session=session;this.remainingBytes=bytes;this.remainingFiles=count;this.progress=progress;
    }
    private int outstanding(){
        return records.pendingCount();
    }
    public void preallocate(String raw)throws Exception{
        if(current!=null||!prepared.isEmpty())throw new IOException("Previous allocation group unfinished");
        JSONArray entries=new JSONArray(raw);
        if(entries.length()<1||entries.length()>DirectReceive.ALLOCATION_GROUP||entries.length()>remainingFiles)throw new IOException("Invalid allocation group");
        long bytes=0;
        java.util.HashSet<String> names=new java.util.HashSet<>();
        for(int i=0;i<entries.length();i++){
            JSONObject entry=entries.getJSONObject(i);String name=entry.getString("name");long size=entry.getLong("size");
            SelectionExtras.safe(name);
            if(name.startsWith(".")||size<0||size>remainingBytes-bytes||!names.add(name)||!entry.getString("hash").matches("[a-f0-9]{64}"))
                throw new IOException("Invalid allocation metadata");
            bytes+=size;
        }
        if(inFlight!=null&&outstanding()+entries.length()>16)joinPublication();
        if(outstanding()+entries.length()>16)return; // sequential fallback
        DirectJournal.Editor group=records.edit();
        ArrayList<DirectReceive> items=new ArrayList<>();
        ArrayList<DirectReceive.Allocation> plans=new ArrayList<>();
        boolean committed=false;
        try{
            for(int i=0;i<entries.length();i++){
                JSONObject entry=entries.getJSONObject(i);
                long size=entry.getLong("size");
                DirectReceive item=new DirectReceive(context,records,session,size,progress);
                DirectReceive.Allocation plan=item.plan(entry.getString("name"),size,entry.getString("hash"));
                if(plan!=null){items.add(item);plans.add(plan);}
            }
            if(!items.isEmpty())DirectReceive.allocateGroup(items,plans);
            for(int i=0;i<items.size();i++){
                DirectReceive item=items.get(i);DirectReceive.Allocation plan=plans.get(i);
                int fd=item.openAllocated(plan,group);
                if(fd>=3)prepared.put(plan.name,new Prepared(item,plan.size,plan.hash,fd));
                else item.close();
            }
            if(!prepared.isEmpty()&&!group.commit())throw new IOException("Cannot journal allocation group");
            committed=true;
        }finally{
            if(!committed){for(DirectReceive item:items)item.close();prepared.clear();}
        }
    }

    public int prepare(String name,long size,String hash)throws Exception{
        if(current!=null||remainingFiles<=0||size<0||size>remainingBytes)throw new IOException("Destination exceeds approved batch");
        if(inFlight!=null&&inFlight.isDone())joinPublication();
        Prepared cached=prepared.get(name);
        if(cached!=null){
            if(cached.size!=size||!cached.hash.equals(hash))throw new IOException("Prepared destination mismatch");
            prepared.remove(name);remainingBytes-=size;remainingFiles--;current=cached.item;return cached.fd;
        }
        // Leave headroom under the existing 16-record pending ceiling, including
        // recovery records from previous sessions. Never increase that ceiling.
        if(outstanding()>=15&&inFlight!=null)joinPublication();
        DirectReceive next=new DirectReceive(context,records,session,size,progress);
        boolean retain=false;
        try{
            int fd=next.prepare(name,size,hash);
            if(fd<0)return -1;
            remainingBytes-=size;remainingFiles--;current=next;retain=true;return fd;
        }finally{if(!retain)next.close();}
    }
    public String complete()throws Exception{
        if(current==null)throw new IOException("No verified batch destination");
        DirectReceive next=current;current=null;
        boolean sealed=false;
        try{
            next.sealVerifiedForGroup();sealed=true;
            pending.add(next);
            if(pending.size()==8)flush();
            return "{\"deferred\":true}";
        }finally{if(!sealed)next.close();}
    }
    private void joinPublication()throws Exception{
        if(inFlight==null)return;
        Future<ArrayList<JSONObject>> job=inFlight;
        try{
            for(JSONObject row:job.get())published.put(row);
        }catch(InterruptedException e){Thread.currentThread().interrupt();throw new IOException("Publication interrupted; recovery retained",e);}
        catch(ExecutionException e){throw new IOException("Publication failed; recovery retained",e.getCause());}
        finally{if(job.isDone())inFlight=null;}
    }
    private void flush()throws Exception{
        if(pending.isEmpty())return;
        joinPublication();
        ArrayList<DirectReceive> group=new ArrayList<>(pending);
        inFlight=publisher.submit(()->DirectReceive.publishGroup(group));
        pending.clear();
    }
    public String finish()throws Exception{
        if(current!=null||!prepared.isEmpty())throw new IOException("Unfinished batch destination");
        if(progress!=null)progress.update("Publishing verified files",0,0);
        flush();joinPublication();return published.toString();
    }
    @Override public void close(){
        if(current!=null){current.close();current=null;}
        for(Prepared cached:prepared.values())cached.item.close();
        prepared.clear();
        // Wait for the bounded existing publication, not new work. A failed or
        // unscheduled group keeps its allocation records for verified recovery.
        boolean interrupted=Thread.interrupted();
        while(inFlight!=null){
            try{joinPublication();}
            catch(Exception e){android.util.Log.w("SendNearPerf","Publication recovery retained",e);
                if(Thread.interrupted())interrupted=true;
                else break;
            }
        }
        publisher.shutdown();
        for(DirectReceive item:pending)item.close();
        pending.clear();
        if(interrupted)Thread.currentThread().interrupt();
    }
}
