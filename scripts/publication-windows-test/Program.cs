using SendNear.Preview;
var root=Path.Combine(Path.GetTempPath(),"sendnear-publication-"+Guid.NewGuid().ToString("N"));
Directory.CreateDirectory(root);
void Check(bool value,string name){if(!value)throw new Exception(name);}
void Reject(Action run){try{run();throw new Exception("Unsafe batch accepted");}catch(IOException){}}
string Batch(){string p=Path.Combine(root,Guid.NewGuid().ToString("N"));Directory.CreateDirectory(p);return p;}
try{
    string b=Batch();Directory.CreateDirectory(Path.Combine(b,"Folder"));
    File.WriteAllText(Path.Combine(b,"Folder","a.txt"),"verified");
    File.WriteAllText(Path.Combine(b,"Folder","extra.txt"),"unexpected");
    Reject(()=>ReceivePublication.Publish(b,root,new[]{"Folder/a.txt"},_=>throw new Exception("Premature history")));
    Check(!Directory.Exists(Path.Combine(root,"Folder")),"Unexpected file published");
    File.Delete(Path.Combine(b,"Folder","extra.txt"));
    Directory.CreateDirectory(Path.Combine(b,"Folder","empty"));
    Reject(()=>ReceivePublication.Publish(b,root,new[]{"Folder/a.txt"},_=>{}));
    Directory.Delete(Path.Combine(b,"Folder","empty"));
    Reject(()=>ReceivePublication.Publish(b,root,new[]{"Folder/a.txt","Folder/a.txt"},_=>{}));
    Reject(()=>ReceivePublication.Publish(b,root,new[]{"../escape.txt"},_=>{}));
    Reject(()=>ReceivePublication.Publish(b,root,Array.Empty<string>(),_=>{}));
    Directory.CreateDirectory(Path.Combine(root,"Folder"));
    File.WriteAllText(Path.Combine(root,"Folder","a.txt"),"original");
    List<string> recorded=new();
    var output=ReceivePublication.Publish(b,root,new[]{"Folder/a.txt"},recorded.Add);
    Check(output.Length==1&&recorded.SequenceEqual(output),"History");
    Check(File.ReadAllText(output[0])=="verified","Published contents");
    Check(File.ReadAllText(Path.Combine(root,"Folder","a.txt"))=="original","No overwrite");
    Check(!Directory.Exists(b),"Staging removed");
    Console.WriteLine("PASS exact verified tree, unexpected file/dir, duplicate, traversal, empty manifest, collision and history");
}finally{Directory.Delete(root,true);}
