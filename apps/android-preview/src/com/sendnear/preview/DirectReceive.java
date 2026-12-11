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
final class DirectReceive implements ReceiveDestination {
    private static final String PREFIX="direct-pending:",HISTORY="direct-file:";
    static final int ALLOCATION_GROUP=4;
    private final ContentResolver resolver;
    private final DirectJournal records;
    private final String session,owner;
    private final String publicationId=java.util.UUID.randomUUID().toString().replace("-","");
    private final long approved;
    private final SharedInbox.PublicationProgress progress;
    private ParcelFileDescriptor descriptor;
    private Uri uri;
    private JSONObject journal;
    private boolean preserve,completed;
    DirectReceive(Context context,DirectJournal records,String session,long approved,SharedInbox.PublicationProgress progress){
        this.resolver=context.getContentResolver();this.owner=context.getPackageName();this.records=records;this.session=session;this.approved=approved;this.progress=progress;
    }
    private static void validate(String session,String hash,long size)throws IOException{
        if(!session.matches("[a-f0-9]{32}")||!hash.matches("[a-f0-9]{64}")||size<0||size>64L*1024*1024*1024)throw new IOException("Invalid approved destination metadata");
    }
    private String key(){return PREFIX+publicationId;}
    public int prepare(String name,long size,String hash)throws Exception{
        return prepare(name,size,hash,null);
    }
    // A group editor is committed by the caller before any descriptor is
    // handed to Rust. At most one bounded allocation group of hidden, empty rows is unjournaled.
    int prepare(String name,long size,String hash,DirectJournal.Editor group)throws Exception{
        Allocation allocation=plan(name,size,hash);
        if(allocation==null)return -1;
        uri=resolver.insert(allocation.collection,allocation.values);
        if(uri==null)return -1;
        return openAllocated(allocation,group);
    }
    static final class Allocation {
        final String name,mime,folder,hash;
        final long size;
        final Uri collection;
        final ContentValues values;
        Allocation(String name,String mime,String folder,String hash,long size,Uri collection,ContentValues values){
            this.name=name;this.mime=mime;this.folder=folder;this.hash=hash;
            this.size=size;this.collection=collection;this.values=values;
        }
    }
    Allocation plan(String name,long size,String hash)throws Exception{
        validate(session,hash,size);
        if(size!=approved||uri!=null||records.contains(key()))throw new IOException("Destination request already used");
        int outstanding=records.pendingCount();
        if(outstanding>=16)throw new IOException("Recover interrupted files in Activity before receiving more");
        SelectionExtras.safe(name);
        if(name.startsWith(".")||Build.VERSION.SDK_INT<29)return null;
        String mime=SharedInbox.mime(new File(name)),folder;Uri collection;
        if(mime.startsWith("image/")){folder=Environment.DIRECTORY_PICTURES+"/SendNear/";collection=MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);}
        else if(mime.startsWith("video/")){folder=Environment.DIRECTORY_MOVIES+"/SendNear/";collection=MediaStore.Video.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);}
        else{folder=Environment.DIRECTORY_DOWNLOADS+"/SendNear/";collection=MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);}
        ContentValues values=new ContentValues();
        values.put(MediaStore.MediaColumns.DISPLAY_NAME,name);values.put(MediaStore.MediaColumns.MIME_TYPE,mime);
        values.put(MediaStore.MediaColumns.RELATIVE_PATH,folder);values.put(MediaStore.MediaColumns.IS_PENDING,1);
        return new Allocation(name,mime,folder,hash,size,collection,values);
    }
    int openAllocated(Allocation allocation,DirectJournal.Editor group)throws Exception{
        String name=allocation.name,mime=allocation.mime,folder=allocation.folder,hash=allocation.hash;
        long size=allocation.size;
        try{
            journal=new JSONObject().put("uri",uri.toString()).put("name",name).put("mime",mime)
                .put("folder",folder).put("bytes",size).put("date",System.currentTimeMillis()).put("blake3",hash).put("state","allocated");
            if(group==null&&!records.edit().putString(key(),journal.toString()).commit())throw new IOException("Cannot journal pending destination");
            descriptor=resolver.openFileDescriptor(uri,"rw");
            if(descriptor==null||!OsConstants.S_ISREG(Os.fstat(descriptor.getFileDescriptor()).st_mode)||descriptor.getStatSize()!=0)throw new IOException("Destination is not a new seekable file");
            Os.lseek(descriptor.getFileDescriptor(),0,OsConstants.SEEK_SET);
            if(group!=null)group.putString(key(),journal.toString());
            return descriptor.getFd();
        }catch(Exception failure){
            closeDescriptor();
            if(!discardPending(resolver,records,key(),uri,owner))throw new IOException("Cannot remove unused pending destination",failure);
            uri=null;journal=null;return -1;
        }
    }
    // Only locally created pending rows are adopted; no peer can provide a URI.
    static void allocateGroup(java.util.List<DirectReceive> items,java.util.List<Allocation> plans)throws Exception{
        if(items.isEmpty()||items.size()>ALLOCATION_GROUP||items.size()!=plans.size())throw new IOException("Invalid allocation group");
        DirectReceive first=items.get(0);
        java.util.ArrayList<ContentProviderOperation> ops=new java.util.ArrayList<>();
        for(int i=0;i<items.size();i++){
            DirectReceive item=items.get(i);Allocation plan=plans.get(i);
            if(item.records!=first.records||!item.owner.equals(first.owner)||item.uri!=null||plan==null)
                throw new IOException("Invalid allocation ownership");
            ops.add(ContentProviderOperation.newInsert(plan.collection).withValues(plan.values).build());
        }
        ContentProviderResult[] results=first.resolver.applyBatch("media",ops);
        // Do not retry a failed batch: the provider may already have inserted
        // empty pending rows. Such rows expire through MediaStore; never write
        // payload bytes into a row without an exact known URI and journal.
        if(results.length!=items.size())throw new IOException("Incomplete allocation result");
        java.util.HashSet<Uri> unique=new java.util.HashSet<>();
        for(int i=0;i<results.length;i++){
            Uri uri=results[i].uri;
            if(uri==null||!isMedia(uri)||uri.getQuery()!=null||uri.getFragment()!=null||!unique.add(uri))
                throw new IOException("Invalid allocation URI");
            ContentUris.parseId(uri);
            items.get(i).uri=uri;
        }
        queryGroup(items,1);
    }
    private void closeDescriptor()throws IOException{
        if(descriptor!=null){ParcelFileDescriptor fd=descriptor;descriptor=null;fd.close();}
    }
    void sealVerifiedForGroup()throws Exception{
        if(uri==null||journal==null||completed||preserve)throw new IOException("No destination to publish");
        preserve=true;closeDescriptor();
        // The allocated journal was committed before any payload was written.
        // Recovery checks the exact size and digest even for an allocated row.
        journal.put("state","verified");
    }
    void checkpointVerified()throws Exception{
        sealVerifiedForGroup();
        if(!records.edit().putString(key(),journal.toString()).commit())throw new IOException("Cannot checkpoint verified destination");
    }
    public String complete()throws Exception{return completeWithMode("secure_storage");}
    @Override public String completeWithMode(String mode)throws Exception{
        if(!"secure_storage".equals(mode)&&!"fast_transfer".equals(mode))throw new IOException("Unsupported destination completion mode");
        if(journal==null)throw new IOException("Missing destination journal");
        journal.put("storage_verification",mode);
        checkpointVerified();
        if(progress!=null)progress.update("Publishing received file",0,0);
        JSONObject row=publish(resolver,records,key(),journal,true,owner);
        completed=true;return row.toString();
    }
    // Each member already has a durable allocation record and verified bytes.
    // Commit verified states together before publication; interruption at any
    // earlier point is recovered by rechecking the allocated URI and digest.
    static java.util.ArrayList<JSONObject> publishGroup(java.util.List<DirectReceive> group)throws Exception{
        if(group.isEmpty()||group.size()>8)throw new IOException("Invalid publication group");
        DirectReceive first=group.get(0);
        long started=android.os.SystemClock.elapsedRealtime();
        java.util.ArrayList<ContentProviderOperation> ops=new java.util.ArrayList<>();
        DirectJournal.Editor checkpoint=first.records.edit();
        Map<Uri,JSONObject> before=queryGroup(group,1);
        for(DirectReceive item:group){
            if(item.records!=first.records||!item.owner.equals(first.owner)||!item.preserve||item.completed||item.descriptor!=null||
                !"verified".equals(item.journal.optString("state"))||!before.containsKey(item.uri))
                throw new IOException("Unverified or changed group destination");
            checkpoint.putString(item.key(),item.journal.toString());
            ops.add(ContentProviderOperation.newUpdate(item.uri)
                .withValue(MediaStore.MediaColumns.IS_PENDING,0).withExpectedCount(1).build());
        }
        if(!checkpoint.commit())throw new IOException("Cannot checkpoint verified publication group");
        ContentProviderResult[] results=first.resolver.applyBatch("media",ops);
        if(results.length!=group.size())throw new IOException("Incomplete provider publication");
        java.util.ArrayList<JSONObject> rows=new java.util.ArrayList<>();
        DirectJournal.Editor edit=first.records.edit();
        Map<Uri,JSONObject> after=queryGroup(group,0);
        for(DirectReceive item:group){
            JSONObject row=after.get(item.uri);
            if(row==null)throw new IOException("Published destination unavailable");
            String history=HISTORY+item.publicationId;
            edit.putString(history,row.toString()).remove(item.key());
            row.put("historyKey",history);rows.add(row);
        }
        if(!edit.commit())throw new IOException("Cannot commit group publication history");
        for(DirectReceive item:group)item.completed=true;
        android.util.Log.i("SendNearPerf","publication group "+group.size()+" in "+(android.os.SystemClock.elapsedRealtime()-started)+" ms");
        return rows;
    }
    // Query each collection once, rather than two provider round trips per file.
    // A provider that cannot return the exact set falls back to the original
    // per-URI ownership/state checks. Neither path trusts a supplied filename.
    private static Map<Uri,JSONObject> queryGroup(java.util.List<DirectReceive> group,int state)throws Exception{
        if(Build.VERSION.SDK_INT>=30){
            try{
                Map<Uri,java.util.List<DirectReceive>> collections=new java.util.LinkedHashMap<>();
                for(DirectReceive item:group){
                    if(!isMedia(item.uri)||item.uri.getQuery()!=null||item.uri.getFragment()!=null)throw new IOException("Invalid destination URI");
                    long id=ContentUris.parseId(item.uri);
                    if(id<0)throw new IOException("Invalid destination ID");
                    String raw=item.uri.toString();
                    Uri collection=Uri.parse(raw.substring(0,raw.lastIndexOf('/')));
                    collections.computeIfAbsent(collection,k->new java.util.ArrayList<>()).add(item);
                }
                Map<Uri,JSONObject> result=new java.util.HashMap<>();
                for(Map.Entry<Uri,java.util.List<DirectReceive>> collection:collections.entrySet()){
                    java.util.List<DirectReceive> members=collection.getValue();
                    StringBuilder selection=new StringBuilder("_id IN (");
                    String[] args=new String[members.size()];
                    Map<Long,DirectReceive> expected=new java.util.HashMap<>();
                    for(int i=0;i<members.size();i++){
                        if(i>0)selection.append(',');
                        selection.append('?');long id=ContentUris.parseId(members.get(i).uri);
                        args[i]=Long.toString(id);
                        if(expected.put(id,members.get(i))!=null)throw new IOException("Duplicate destination");
                    }
                    selection.append(')');
                    android.os.Bundle query=new android.os.Bundle();
                    query.putString(ContentResolver.QUERY_ARG_SQL_SELECTION,selection.toString());
                    query.putStringArray(ContentResolver.QUERY_ARG_SQL_SELECTION_ARGS,args);
                    query.putInt(MediaStore.QUERY_ARG_MATCH_PENDING,MediaStore.MATCH_INCLUDE);
                    String[] columns={"_id",MediaStore.MediaColumns.OWNER_PACKAGE_NAME,MediaStore.MediaColumns.IS_PENDING,
                        MediaStore.MediaColumns.DISPLAY_NAME,MediaStore.MediaColumns.SIZE};
                    try(android.database.Cursor c=members.get(0).resolver.query(collection.getKey(),columns,query,null)){
                        if(c==null)throw new IOException("No provider cursor");
                        while(c.moveToNext()){
                            DirectReceive item=expected.remove(c.getLong(0));
                            if(item==null||!item.owner.equals(c.getString(1))||c.getInt(2)!=state)throw new IOException("Destination ownership or state changed");
                            JSONObject row=new JSONObject();
                            if(state==0){
                                row=new JSONObject(item.journal.toString());row.remove("blake3");row.remove("state");
                                if(c.getLong(4)!=row.getLong("bytes"))throw new IOException("Published size changed");
                                row.put("name",c.getString(3));
                            }
                            result.put(item.uri,row);
                        }
                    }
                    if(!expected.isEmpty())throw new IOException("Incomplete group query");
                }
                if(result.size()!=group.size())throw new IOException("Incomplete destination set");
                return result;
            }catch(Exception fallback){android.util.Log.i("SendNearPerf","Group query unavailable; checking each destination");}
        }
        Map<Uri,JSONObject> result=new java.util.HashMap<>();
        for(DirectReceive item:group){
            if(pending(item.resolver,item.uri,item.owner)!=state)throw new IOException("Destination state changed");
            result.put(item.uri,state==0?publishedRow(item.resolver,item.uri,item.journal):new JSONObject());
        }
        return result;
    }
    private static boolean isMedia(Uri uri){return ContentResolver.SCHEME_CONTENT.equals(uri.getScheme())&&"media".equals(uri.getAuthority());}
    private static int pending(ContentResolver resolver,Uri uri,String owner)throws IOException{
        if(!isMedia(uri))throw new IOException("Invalid recorded destination");
        try(android.database.Cursor c=resolver.query(uri,new String[]{MediaStore.MediaColumns.IS_PENDING,MediaStore.MediaColumns.OWNER_PACKAGE_NAME},null,null,null)){
            if(c==null||!c.moveToFirst()||!owner.equals(c.getString(1)))throw new IOException("Destination unavailable or ownership changed");
            return c.getInt(0);
        }
    }
    private static boolean discardPending(ContentResolver resolver,DirectJournal records,String key,Uri uri,String owner){
        try{
            if(pending(resolver,uri,owner)!=1||resolver.delete(uri,null,null)!=1)return false;
            return records.edit().remove(key).commit();
        }catch(Exception e){return false;}
    }
    private static JSONObject publish(ContentResolver resolver,DirectJournal records,String key,JSONObject journal,boolean hidden,String owner)throws Exception{
        Uri uri=Uri.parse(journal.getString("uri"));
        if(pending(resolver,uri,owner)!=(hidden?1:0))throw new IOException("Destination state changed");
        if(hidden){
            ContentValues done=new ContentValues();done.put(MediaStore.MediaColumns.IS_PENDING,0);
            if(resolver.update(uri,done,null,null)!=1)throw new IOException("Cannot publish verified file");
        }
        JSONObject row=publishedRow(resolver,uri,journal);
        String history=HISTORY+key.substring(PREFIX.length());
        if(!records.edit().putString(history,row.toString()).remove(key).commit())throw new IOException("Cannot commit publication history");
        row.put("historyKey",history);return row;
    }
    private static JSONObject publishedRow(ContentResolver resolver,Uri uri,JSONObject journal)throws Exception{
        JSONObject row=new JSONObject(journal.toString());row.remove("blake3");row.remove("state");
        try(android.database.Cursor c=resolver.query(uri,new String[]{MediaStore.MediaColumns.DISPLAY_NAME,MediaStore.MediaColumns.SIZE,MediaStore.MediaColumns.IS_PENDING},null,null,null)){
            if(c==null||!c.moveToFirst()||c.getInt(2)!=0||c.getLong(1)!=row.getLong("bytes"))throw new IOException("Published destination unavailable");
            row.put("name",c.getString(0));
        }
        return row;
    }
    static boolean isPendingKey(String key){return key.startsWith(PREFIX);}
    static boolean hasPending(DirectJournal records){return records.pendingCount()!=0;}
    static String recover(Context context,DirectJournal records)throws Exception{
        ContentResolver resolver=context.getContentResolver();String owner=context.getPackageName();
        int recovered=0,discarded=0,retained=0;
        for(Map.Entry<String,String> e:records.pending().entrySet()){
            String key=e.getKey();
            try{
                JSONObject journal=new JSONObject(e.getValue());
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
