using System;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Sockets;
using System.Text.Json.Nodes;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage.Pickers;

namespace SendNear.Preview;

public sealed partial class MainWindow
{
    // This is deliberately an explicit paired-device workflow, separate from the
    // ordinary Nearby offer path (which also interoperates with Android).
    private async Task RecoveryTransferDialog()
    {
        if(busy||offerDialog||pickerOpen||string.IsNullOrEmpty(peer))return;
        offerDialog=true;
        JsonObject? approved=null;
        bool send=true,folder=false,alive=true,preparing=false;
        string selectedPath="";
        try{
            var form=new StackPanel{Spacing=10};
            var role=new ComboBox{Header="Direction",ItemsSource=new[]{"Send","Receive"},SelectedIndex=0,HorizontalAlignment=HorizontalAlignment.Stretch};
            var type=new ComboBox{Header="Content",ItemsSource=new[]{"Single file (byte-level resume)","Folder (file-level resume)"},SelectedIndex=0,HorizontalAlignment=HorizontalAlignment.Stretch};
            var source=Text("No source selected",12);
            var descriptor=new TextBox{Header="Approved transfer descriptor",PlaceholderText="Create on sender, paste on receiver or when resuming",AcceptsReturn=true,TextWrapping=TextWrapping.Wrap,MaxLength=4096,MinHeight=82};
            var addressBox=new TextBox{Header="Receiver IPv4 address and port",PlaceholderText="192.168.1.10:45842",MaxLength=64};
            var fallback=new TextBox{Header="Alternate receiver addresses (optional)",PlaceholderText="One IPv4 address:port per line, up to 3",AcceptsReturn=true,TextWrapping=TextWrapping.Wrap,MaxLength=192,MinHeight=65};
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(fallback,"Alternate receiver addresses");
            var resume=new CheckBox{Content="Resume existing received data",IsChecked=false};
            var reconnect=new CheckBox{Content="Retry temporary network failures (up to 3)",IsChecked=true};
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(role,"Recovery direction");
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(type,"Recovery content");
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(descriptor,"Approved transfer descriptor");
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(addressBox,"Receiver IPv4 address and port");
            var error=Text("",12);error.Foreground=Tone("accent");
            ContentDialog dialog=new(){XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Recoverable transfer",PrimaryButtonText="Start transfer",CloseButtonText="Cancel"};
            var choose=Button("Choose source",async(s,e)=>{
                if(preparing||!send)return;
                pickerOpen=true;dialog.IsPrimaryButtonEnabled=false;
                try{
                    string path="";
                    if(folder){
                        var picker=new FolderPicker();picker.FileTypeFilter.Add("*");
                        WinRT.Interop.InitializeWithWindow.Initialize(picker,WinRT.Interop.WindowNative.GetWindowHandle(this));
                        var result=await picker.PickSingleFolderAsync();path=result?.Path??"";
                    }else{
                        var picker=new FileOpenPicker();picker.FileTypeFilter.Add("*");
                        WinRT.Interop.InitializeWithWindow.Initialize(picker,WinRT.Interop.WindowNative.GetWindowHandle(this));
                        var result=await picker.PickSingleFileAsync();path=result?.Path??"";
                    }
                    if(alive&&path!=""){selectedPath=path;source.Text=Path.GetFileName(path.TrimEnd(Path.DirectorySeparatorChar));descriptor.Text="";error.Text="";}
                }catch(Exception ex){if(alive)error.Text=ex.Message;}
                finally{pickerOpen=false;if(alive)dialog.IsPrimaryButtonEnabled=true;}
            });
            var prepare=Button("Create descriptor",async(s,e)=>{
                if(preparing||!send||selectedPath==""){error.Text="Choose a source first.";return;}
                preparing=true;dialog.IsPrimaryButtonEnabled=false;role.IsEnabled=type.IsEnabled=choose.IsEnabled=false;
                try{
                    while(presenceUpdating)await Task.Delay(20);
                    var q=new JsonObject{["op"]=folder?"folder_plan":"checkpoint_plan",["path"]=selectedPath};
                    if(!folder)q["name"]=Path.GetFileName(selectedPath);
                    error.Text="Hashing selected content…";
                    var result=await Task.Run(()=>Request(q));
                    if(!alive)return;
                    var plan=new JsonObject();
                    foreach(string key in folder?new[]{"folder_id","entries","bytes","hash"}:new[]{"recovery_id","name","size","hash"})plan[key]=result[key]!.DeepClone();
                    descriptor.Text=plan.ToJsonString();error.Text="Descriptor ready. Copy it to your paired device.";
                }catch(Exception ex){if(alive)error.Text=ex.Message;}
                finally{preparing=false;if(alive){dialog.IsPrimaryButtonEnabled=true;role.IsEnabled=type.IsEnabled=choose.IsEnabled=true;}}
            });
            var copy=Button("Copy descriptor",(s,e)=>{
                if(string.IsNullOrWhiteSpace(descriptor.Text)){error.Text="Create or paste a descriptor first.";return;}
                var data=new DataPackage();data.SetText(descriptor.Text);Clipboard.SetContent(data);error.Text="Descriptor copied.";
            });
            var local=Button("Use my local address",async(s,e)=>{
                if(send||preparing)return;
                try{
                    while(presenceUpdating)await Task.Delay(20);
                    var result=await Task.Run(()=>Request(new(){["op"]="local_addresses"}));
                    if(!alive)return;
                    var routes=result["addresses"]?.AsArray();
                    if(routes?.Count!=1){error.Text="Enter the intended local IPv4 address manually.";return;}
                    addressBox.Text=routes[0]!.GetValue<string>()+":45842";
                }catch(Exception ex){if(alive)error.Text=ex.Message;}
            });
            void UpdateMode(){
                send=role.SelectedIndex==0;folder=type.SelectedIndex==1;
                selectedPath="";source.Text="No source selected";descriptor.Text="";error.Text="";
                choose.Visibility=prepare.Visibility=source.Visibility=send?Visibility.Visible:Visibility.Collapsed;
                local.Visibility=resume.Visibility=send?Visibility.Collapsed:Visibility.Visible;
                reconnect.Visibility=folder?Visibility.Collapsed:Visibility.Visible;
                fallback.Visibility=send&&!folder?Visibility.Visible:Visibility.Collapsed;
                fallback.IsEnabled=reconnect.IsChecked==true;
            }
            reconnect.Checked+=(s,e)=>fallback.IsEnabled=true;reconnect.Unchecked+=(s,e)=>fallback.IsEnabled=false;
            role.SelectionChanged+=(s,e)=>UpdateMode();type.SelectionChanged+=(s,e)=>UpdateMode();
            form.Children.Add(Text("Both devices must already trust each other. Single-file recovery supports compatible Windows and Android builds; folder recovery is Windows-only. Share the descriptor directly with the intended recipient.",13));
            form.Children.Add(role);form.Children.Add(type);form.Children.Add(choose);form.Children.Add(source);form.Children.Add(prepare);
            form.Children.Add(descriptor);form.Children.Add(copy);form.Children.Add(addressBox);form.Children.Add(local);
            form.Children.Add(resume);form.Children.Add(reconnect);form.Children.Add(fallback);
            form.Children.Add(Text("Start the receiver first. For recovery, reuse the original descriptor and reselect the original source. Received data is never overwritten.",12));
            form.Children.Add(error);UpdateMode();
            dialog.Content=new ScrollViewer{Content=form,MaxHeight=450,VerticalScrollBarVisibility=ScrollBarVisibility.Auto};
            dialog.PrimaryButtonClick+=(s,e)=>{
                e.Cancel=true;
                if(preparing||pickerOpen)return;
                try{
                    if(send&&selectedPath=="")throw new IOException("Choose the original source.");
                    string route=addressBox.Text.Trim();
                    if(!IPEndPoint.TryParse(route,out var endpoint)||endpoint.AddressFamily!=AddressFamily.InterNetwork||endpoint.Port<1024)throw new IOException("Enter a valid IPv4 address and port (1024–65535).");
                    var spec=JsonNode.Parse(descriptor.Text) as JsonObject??throw new IOException("Paste an approved descriptor.");
                    string idKey=folder?"folder_id":"recovery_id";
                    string id=Field(spec,idKey),digest=Field(spec,"hash");
                    if(id.Length!=32||!id.All(Uri.IsHexDigit)||digest.Length!=64||!digest.All(Uri.IsHexDigit))throw new IOException("Invalid descriptor identity or digest.");
                    var keys=folder?new[]{"folder_id","entries","bytes","hash"}:new[]{"recovery_id","name","size","hash"};
                    var request=new JsonObject();
                    foreach(string key in keys)request[key]=spec[key]?.DeepClone()??throw new IOException("Descriptor is missing "+key+".");
                    if(folder){
                        if(request["entries"]!.GetValue<uint>()>4096||request["bytes"]!.GetValue<ulong>()>64UL*1024*1024*1024)throw new IOException("Folder exceeds the supported limit.");
                        request["op"]=send?"folder_send":"folder_receive";
                        if(!send)request["resume"]=resume.IsChecked==true;
                    }else{
                        string name=request["name"]!.GetValue<string>();
                        if(string.IsNullOrWhiteSpace(name)||name.Contains('/')||name.Contains('\\')||request["size"]!.GetValue<ulong>()>64UL*1024*1024*1024)throw new IOException("Invalid file descriptor.");
                        request["op"]=send?"checkpoint_send":resume.IsChecked==true?"checkpoint_resume_receive":"checkpoint_receive";
                        request["reconnect_attempts"]=reconnect.IsChecked==true?3:0;
                        if(send&&reconnect.IsChecked==true&&!string.IsNullOrWhiteSpace(fallback.Text)){
                            var routes=new JsonArray();var seen=new System.Collections.Generic.HashSet<IPEndPoint>{endpoint};
                            foreach(var line in fallback.Text.Split(new[]{'\r','\n'},StringSplitOptions.RemoveEmptyEntries)){
                                if(!IPEndPoint.TryParse(line.Trim(),out var alternative)||alternative.AddressFamily!=AddressFamily.InterNetwork||alternative.Port<1024||!seen.Add(alternative)||routes.Count>=3)
                                    throw new IOException("Use up to three distinct alternate IPv4 addresses with valid ports.");
                                routes.Add(alternative.ToString());
                            }
                            if(routes.Count>0)request["fallback_addresses"]=routes;
                        }
                    }
                    request["address"]=route;
                    if(send)request["path"]=selectedPath;
                    approved=request;e.Cancel=false;
                }catch(Exception ex){error.Text=ex is System.Text.Json.JsonException?"Invalid descriptor JSON.":ex.Message;}
            };
            dialog.Closing+=(s,e)=>{if(preparing||pickerOpen)e.Cancel=true;};
            var outcome=await ShowStyled(dialog);alive=false;
            if(outcome!=ContentDialogResult.Primary||approved==null)return;
        }catch(Exception ex){Status.Text="Recovery: "+ex.Message;return;}
        finally{alive=false;offerDialog=false;}
        if(approved==null)return;
        centerSection="Live";transferCancelable=true;receivingTransfer=!send;transferPeer="paired device";cancelRequested=false;
        JsonObject? resultData=null;
        await Work(()=>{
            resultData=Request(approved);
            return Field(resultData,"message","Transfer completed");
        });
        transferCancelable=false;
        if(resultData!=null){
            string dir=Field(resultData,"directory");
            if(!send&&Directory.Exists(dir))FeedbackEvent("received",Guid.NewGuid().ToString("N"),"Recovery transfer complete","Verified content received.",("Open folder","folder",dir));
            else FeedbackEvent("sent",Guid.NewGuid().ToString("N"),"Recovery transfer complete","Verified content sent.");
        }
    }
}
