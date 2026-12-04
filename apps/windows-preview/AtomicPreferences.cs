using System;
using System.IO;
using System.Text;

namespace SendNear.Preview;

// Write only to an exclusively created sibling. Publish only after durable
// staging. Failed staging or replacement never truncates the old preference.
internal static class AtomicPreferences {
    private static readonly object Gate=new();
    internal static void Write(string path,string value)=>
        WriteCore(path,stream=>{
            using var writer=new StreamWriter(stream,new UTF8Encoding(false,true),4096,leaveOpen:true);
            writer.Write(value);
            writer.Flush();
        });
    internal static void WriteCore(string path,Action<FileStream> stage){
        lock(Gate){
            string target=Path.GetFullPath(path);
            string parent=Path.GetDirectoryName(target)??throw new IOException("Invalid preference location");
            string temp=Path.Combine(parent,".sendnear-pref-"+Guid.NewGuid().ToString("N")+".tmp");
            bool owned=false;
            try{
                using(var stream=new FileStream(temp,FileMode.CreateNew,FileAccess.Write,FileShare.None)){
                    owned=true;stage(stream);stream.Flush(flushToDisk:true);
                }
                // Do not overwrite a reparse point or directory as a preference.
                if(File.Exists(target)){
                    if((File.GetAttributes(target)&FileAttributes.ReparsePoint)!=0)
                        throw new IOException("Unsafe preference file");
                    // Windows replacement preserves the existing destination security
                    // metadata; fail rather than ignoring a metadata merge error.
                    File.Replace(temp,target,null,ignoreMetadataErrors:false);
                }else{
                    File.Move(temp,target,overwrite:false);
                }
                owned=false;
            }finally{
                if(owned){try{File.Delete(temp);}catch(IOException){}catch(UnauthorizedAccessException){}}
            }
        }
    }
}
