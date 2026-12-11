using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;

namespace SendNear.Preview;

// The engine's verified batch is private staging until published. Never overwrite
// an existing destination, never merge into an existing directory, never follow links.
internal static class ReceivePublication {
    private static void RegularDirectory(string path){
        var d=new DirectoryInfo(path);
        for(DirectoryInfo? p=d;p!=null;p=p.Parent){
            if(!p.Exists||(p.Attributes&FileAttributes.ReparsePoint)!=0)throw new IOException("Unsafe receive directory");
        }
    }
    private static string Candidate(string name,int attempt,bool folder){
        if(attempt==0)return name;
        string ext=folder?"":Path.GetExtension(name),stem=ext.Length==0?name:Path.GetFileNameWithoutExtension(name);
        string suffix=" ("+attempt+")";
        // Leave space for the suffix even with very long filenames.
        if(stem.Length+ext.Length+suffix.Length>240)stem=stem[..Math.Max(1,240-ext.Length-suffix.Length)];
        return stem+suffix+ext;
    }
    public static string[] Publish(string batch,string destination,IEnumerable<string> names,Action<string> record){
        batch=Path.GetFullPath(batch);destination=Path.GetFullPath(destination);
        RegularDirectory(batch);RegularDirectory(destination);
        if(!string.Equals(Path.GetDirectoryName(batch),destination,StringComparison.OrdinalIgnoreCase))throw new IOException("Invalid verified batch directory");
        var entries=names.Select(n=>{
            var relative=n.Replace('/',Path.DirectorySeparatorChar);var parts=relative.Split(Path.DirectorySeparatorChar);
            if(parts.Length==0||parts.Any(p=>p.Length==0||p=="."||p==".."||p.IndexOfAny(Path.GetInvalidFileNameChars())>=0||p.EndsWith(".")||p.EndsWith(" ")))throw new IOException("Invalid verified filename");
            var path=Path.GetFullPath(Path.Combine(batch,relative));
            if(!path.StartsWith(batch.TrimEnd(Path.DirectorySeparatorChar)+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase)||!File.Exists(path)||(File.GetAttributes(path)&FileAttributes.ReparsePoint)!=0)throw new IOException("Verified source unavailable");
            RegularDirectory(Path.GetDirectoryName(path)!);
            return (Relative:relative,Parts:parts,Source:path);
        }).ToArray();
        // Reject an unexpected object anywhere in the batch before moving even
        // one item. A directory move must not publish unverified siblings.
        if(entries.Length==0||entries.Length>128)throw new IOException("Invalid verified batch size");
        var expectedFiles=new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var expectedDirs=new HashSet<string>(StringComparer.OrdinalIgnoreCase){batch};
        foreach(var item in entries){
            if(!expectedFiles.Add(item.Source))throw new IOException("Duplicate verified source");
            for(string? parent=Path.GetDirectoryName(item.Source);parent!=null&&!string.Equals(parent,batch,StringComparison.OrdinalIgnoreCase);parent=Path.GetDirectoryName(parent))
                expectedDirs.Add(parent);
        }
        var seenFiles=new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var seenDirs=new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var pending=new Stack<string>();pending.Push(batch);
        while(pending.TryPop(out string? directory)){
            if(!expectedDirs.Contains(directory)||!seenDirs.Add(directory))throw new IOException("Unexpected verified directory");
            foreach(string child in Directory.EnumerateFileSystemEntries(directory)){
                var attributes=File.GetAttributes(child);
                if((attributes&FileAttributes.ReparsePoint)!=0)throw new IOException("Unexpected link in verified batch");
                if((attributes&FileAttributes.Directory)!=0){
                    if(!expectedDirs.Contains(child))throw new IOException("Unexpected directory in verified batch");
                    pending.Push(child);
                }else if(!expectedFiles.Contains(child)||!seenFiles.Add(child))throw new IOException("Unexpected file in verified batch");
            }
        }
        if(!seenFiles.SetEquals(expectedFiles)||!seenDirs.SetEquals(expectedDirs))throw new IOException("Verified batch changed");
        var results=new List<string>();
        foreach(var group in entries.GroupBy(x=>x.Parts[0],StringComparer.OrdinalIgnoreCase)){
            bool folder=group.First().Parts.Length>1;string source=Path.Combine(batch,group.Key);string? target=null;
            for(int i=0;i<10000;i++){
                string candidate=Path.Combine(destination,Candidate(group.Key,i,folder));
                if(File.Exists(candidate)||Directory.Exists(candidate))continue;
                try{if(folder)Directory.Move(source,candidate);else File.Move(source,candidate,false);target=candidate;break;}
                catch(IOException) when(File.Exists(candidate)||Directory.Exists(candidate)){continue;}
            }
            if(target==null)throw new IOException("Could not allocate a safe destination filename");
            foreach(var item in group){
                string actual=folder?Path.Combine(target,Path.Combine(item.Parts.Skip(1).ToArray())):target;
                record(actual);results.Add(actual);
            }
        }
        if(!Directory.EnumerateFileSystemEntries(batch).Any())Directory.Delete(batch);
        return results.ToArray();
    }
}
