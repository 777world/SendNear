using SendNear.Preview;
using System.Text;
using System.Text.Json;
var dir=Path.Combine(Path.GetTempPath(),"sendnear-prefs-qa-"+Guid.NewGuid().ToString("N"));
Directory.CreateDirectory(dir);
try{
    string file=Path.Combine(dir,"preferences.json");
    string original="{\"visible\":false}";
    AtomicPreferences.Write(file,original);
    void Check(bool ok,string msg){if(!ok)throw new Exception(msg);}
    Check(File.ReadAllText(file)==original,"original write");
    try{AtomicPreferences.WriteCore(file,s=>{s.Write(Encoding.UTF8.GetBytes("{\"partial"));throw new IOException("synthetic write failure");});throw new Exception("write should fail");}
    catch(IOException){}
    Check(File.ReadAllText(file)==original,"failed staging preserves old file");
    Check(Directory.GetFiles(dir,"*.tmp").Length==0,"staging leak");
    // Destination is locked without delete sharing, so replacement must fail on Windows.
    if(OperatingSystem.IsWindows()){
        using(var handle=new FileStream(file,FileMode.Open,FileAccess.Read,FileShare.Read)){
            try{AtomicPreferences.Write(file,"new");throw new Exception("replacement should fail");}catch(IOException){}catch(UnauthorizedAccessException){}
        }
        Check(File.ReadAllText(file)==original,"failed replacement preserves old");
        Check(Directory.GetFiles(dir,"*.tmp").Length==0,"replacement staging leak");
    }
    AtomicPreferences.Write(file,"{\"visible\":true}");
    Check(JsonDocument.Parse(File.ReadAllText(file)).RootElement.GetProperty("visible").GetBoolean(),"replacement");
    var tasks=Enumerable.Range(0,24).Select(i=>Task.Run(()=>AtomicPreferences.Write(file,JsonSerializer.Serialize(new {number=i}))));
    await Task.WhenAll(tasks);
    Check(JsonDocument.Parse(File.ReadAllText(file)).RootElement.GetProperty("number").GetInt32() is >=0 and <24,"serialized writes");
    Check(Directory.GetFiles(dir,"*.tmp").Length==0,"concurrency staging leak");
    string occupied=Path.Combine(dir,"directory");Directory.CreateDirectory(occupied);
    try{AtomicPreferences.Write(occupied,"bad");throw new Exception("directory overwritten");}catch(IOException){}catch(UnauthorizedAccessException){}
    Check(Directory.Exists(occupied),"directory intact");
    Check(Directory.GetFiles(dir,"*.tmp").Length==0,"directory staging leak");
    Console.WriteLine("PASS atomic preferences: initial/replace, simulated write failure, locked target, concurrent writers, directory collision, no temp leaks");
}finally{Directory.Delete(dir,true);}

foreach(string name in new[]{".ssh",".git",".env",".DS_Store","~$report.DOCX","~$budget.xlsm","~$slides.PPTX"})
    if(!FolderSelectionPolicy.Skip(name,FileAttributes.Normal))throw new Exception("Unexpected share: "+name);
foreach(string name in new[]{"readme.txt","report.docx","~$ordinary.txt","normal.pdf","name.with.dot"})
    if(FolderSelectionPolicy.Skip(name,FileAttributes.Normal))throw new Exception("Unexpected exclusion: "+name);
if(!FolderSelectionPolicy.Skip(".git",FileAttributes.Directory)||FolderSelectionPolicy.Skip("~$folder.docx",FileAttributes.Directory))throw new Exception("Directory policy");
if(!FolderSelectionPolicy.Skip("private.txt",FileAttributes.Hidden)||!FolderSelectionPolicy.Skip("system.txt",FileAttributes.System)||!FolderSelectionPolicy.Skip("secret",FileAttributes.Hidden|FileAttributes.Directory))throw new Exception("Windows attribute policy");
Console.WriteLine("PASS Windows implicit folder privacy policy (17 cases)");
