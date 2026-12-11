using System;
using System.IO;
using System.IO.Pipes;
using System.Linq;
using System.Security.Principal;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;

namespace SendNear.Preview;
public partial class App : Application
{
    private MainWindow? window;
    private Mutex? instance;
    private readonly CancellationTokenSource shutdown=new();
    private string pipeName="SendNear-"+WindowsIdentity.GetCurrent().User!.Value;
    public App()=>InitializeComponent();
    protected override async void OnLaunched(LaunchActivatedEventArgs args)
    {
#if SENDNEAR_UI_QA
        // An explicitly separate QA build, no live app mutex, preferences or history.
        string qaRoot=Environment.GetEnvironmentVariable("SENDNEAR_UI_QA_ROOT")??throw new InvalidOperationException("QA root required");
        if(!Path.IsPathFullyQualified(qaRoot)||!Directory.Exists(qaRoot)||!File.Exists(Path.Combine(qaRoot,".sendnear-uiqa")))throw new InvalidOperationException("Isolated QA root required");
        window=new MainWindow(qaRoot);window.Activate();await Task.CompletedTask;return;
#else
        var paths=Environment.GetCommandLineArgs().Skip(1).ToArray();
        paths=paths.Length>1&&paths[0]=="--select"?paths.Skip(1).Take(128).ToArray():Array.Empty<string>();
        instance=new Mutex(true,@"Local\"+pipeName,out bool first);
        if(!first){
            try{
                using var client=new NamedPipeClientStream(".",pipeName,PipeDirection.Out,PipeOptions.Asynchronous);
                using var timeout=new CancellationTokenSource(TimeSpan.FromSeconds(5));
                await client.ConnectAsync(timeout.Token);
                var payload=JsonSerializer.SerializeToUtf8Bytes(paths);if(payload.Length>1048576)throw new IOException("Selection is too large");
                await client.WriteAsync(payload,timeout.Token);
            }catch(Exception ex){MessageBox(IntPtr.Zero,"SendNear could not forward the selection: "+ex.Message,"SendNear",0x10);}
            Exit();return;
        }
        window=new MainWindow();window.Closed+=(s,e)=>{shutdown.Cancel();instance?.ReleaseMutex();instance?.Dispose();};
        window.Activate();window.QueueExternalSelection(paths);
        _=Serve();
#endif
    }
    [System.Runtime.InteropServices.DllImport("user32.dll",CharSet=System.Runtime.InteropServices.CharSet.Unicode,EntryPoint="MessageBoxW")]
    private static extern int MessageBox(IntPtr h,string message,string title,uint type);
    private async Task Serve(){
        while(!shutdown.IsCancellationRequested){
            try{
                using var server=new NamedPipeServerStream(pipeName,PipeDirection.In,1,PipeTransmissionMode.Byte,PipeOptions.Asynchronous|PipeOptions.CurrentUserOnly);
                await server.WaitForConnectionAsync(shutdown.Token);
                using var deadline=CancellationTokenSource.CreateLinkedTokenSource(shutdown.Token);deadline.CancelAfter(TimeSpan.FromSeconds(5));
                using var stream=new MemoryStream();byte[] buffer=new byte[4096];int n;
                while((n=await server.ReadAsync(buffer,deadline.Token))!=0){if(stream.Length+n>1048576)throw new IOException("Selection too large");stream.Write(buffer,0,n);}
                var paths=JsonSerializer.Deserialize<string[]>(stream.ToArray());
                if(paths!=null&&paths.Length<=128)window?.DispatcherQueue.TryEnqueue(()=>window.QueueExternalSelection(paths));
            }catch(OperationCanceledException){if(shutdown.IsCancellationRequested)return;}
            catch(Exception){await Task.Delay(250);}
        }
    }
}
