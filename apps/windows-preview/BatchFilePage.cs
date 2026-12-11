using System;
using System.Collections.Generic;
using System.IO;
using System.Text.Json.Nodes;

namespace SendNear.Preview;

/// <summary>Validated read-only telemetry; legacy digest ACKs are not destination receipts.</summary>
internal sealed record BatchFileRow(int Index,string Name,ulong Size,ulong Payload,ulong VerifiedBytes,string State)
{
    internal bool Verified => State is "verified" or "published";
    internal bool Published => State=="published";
    internal double Percent => Verified?100:Size==0?0:Math.Min(99,100.0*(State=="verifying"?VerifiedBytes:Payload)/Size);
    internal string Status => State switch {
        "queued"=>"Queued","transferring"=>"Transferring","awaiting_verification"=>"Awaiting verification",
        "verifying"=>"Verifying","verified"=>"Verified","published"=>"Saved",_=>"Unavailable"
    };
}
internal sealed record BatchFilePage(int Total,int Offset,IReadOnlyList<BatchFileRow> Rows)
{
    internal const int PageSize=32;
    internal const int MaxFiles=128;
    internal static BatchFilePage Read(Func<JsonObject,JsonObject> request,string id,int offset)
    {
        if(id.Length!=32||offset<0||offset>=MaxFiles||offset%PageSize!=0)throw new IOException("Invalid file progress page");
        var data=request(new(){["op"]="transfer_file_list",["id"]=id,["offset"]=offset,["limit"]=PageSize});
        int total=data["total"]!.GetValue<int>(),start=data["offset"]!.GetValue<int>();
        if(data["id"]?.GetValue<string>()!=id||data["individual_controls"]?.GetValue<bool>()!=false||
            total<0||total>MaxFiles||start!=offset||data["files"] is not JsonArray array||
            array.Count!=Math.Min(PageSize,Math.Max(0,total-offset)))throw new IOException("Invalid file progress response");
        var rows=new List<BatchFileRow>(array.Count);
        foreach(var node in array){
            if(node is not JsonObject row)throw new IOException("Invalid file progress row");
            int index=row["index"]!.GetValue<int>();string name=row["name"]!.GetValue<string>();
            ulong size=row["size"]!.GetValue<ulong>(),payload=row["payload_bytes"]!.GetValue<ulong>(),verified=row["verification_bytes"]!.GetValue<ulong>();
            string state=row["state"]!.GetValue<string>();
            if(index!=offset+rows.Count||string.IsNullOrEmpty(name)||name.Length>4096||size>64UL*1024*1024*1024||
                payload>size||verified>size||state is not ("queued" or "transferring" or "awaiting_verification" or "verifying" or "verified" or "published"))
                throw new IOException("Invalid file progress row");
            rows.Add(new(index,name,size,payload,verified,state));
        }
        return new(total,offset,rows);
    }
}
