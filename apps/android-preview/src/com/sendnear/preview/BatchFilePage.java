package com.sendnear.preview;

import java.io.IOException;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONObject;

/** Strict, bounded read-only legacy file telemetry. */
final class BatchFilePage {
    static final int PAGE_SIZE=32,MAX_FILES=128;
    interface Request { JSONObject call(JSONObject request) throws Exception; }
    static final class Row {
        final int index;
        final String name,state;
        final long size,payload,verified;
        Row(int index,String name,long size,long payload,long verified,String state){
            this.index=index;this.name=name;this.size=size;this.payload=payload;this.verified=verified;this.state=state;
        }
        boolean complete(){return state.equals("verified")||state.equals("published");}
        int progress(){return complete()?1000:size==0?0:(int)Math.min(990,1000.0*(state.equals("verifying")?verified:payload)/size);}
        String status(){
            switch(state){
                case "queued":return "Queued";
                case "transferring":return "Transferring";
                case "awaiting_verification":return "Awaiting verification";
                case "verifying":return "Verifying";
                case "verified":return "Verified";
                case "published":return "Saved";
                default:return "Unavailable";
            }
        }
    }
    final int total,offset;
    final List<Row> rows;
    private BatchFilePage(int total,int offset,List<Row> rows){this.total=total;this.offset=offset;this.rows=Collections.unmodifiableList(rows);}
    static BatchFilePage read(Request request,String id,int offset) throws Exception {
        if(id==null||!id.matches("[0-9a-f]{32}")||offset<0||offset>=MAX_FILES||offset%PAGE_SIZE!=0)throw new IOException("Invalid file progress page");
        JSONObject response=request.call(new JSONObject().put("op","transfer_file_list").put("id",id).put("offset",offset).put("limit",PAGE_SIZE));
        int total=response.getInt("total"),start=response.getInt("offset");JSONArray data=response.getJSONArray("files");
        if(!id.equals(response.getString("id"))||response.getBoolean("individual_controls")||total<0||total>MAX_FILES||start!=offset||data.length()!=Math.min(PAGE_SIZE,Math.max(0,total-offset)))throw new IOException("Invalid file progress response");
        ArrayList<Row> rows=new ArrayList<>(data.length());
        for(int i=0;i<data.length();i++){
            JSONObject file=data.getJSONObject(i);int index=file.getInt("index");String name=file.getString("name"),state=file.getString("state");
            long size=file.getLong("size"),payload=file.getLong("payload_bytes"),verified=file.getLong("verification_bytes");
            if(index!=offset+i||name.isEmpty()||name.length()>4096||size<0||size>64L*1024*1024*1024||payload<0||payload>size||verified<0||verified>size||
               !(state.equals("queued")||state.equals("transferring")||state.equals("awaiting_verification")||state.equals("verifying")||state.equals("verified")||state.equals("published")))throw new IOException("Invalid file progress row");
            rows.add(new Row(index,name,size,payload,verified,state));
        }
        return new BatchFilePage(total,offset,rows);
    }
}
