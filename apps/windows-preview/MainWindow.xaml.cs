using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json.Nodes;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage.Pickers;
using Windows.Storage;

namespace SendNear.Preview;
public sealed partial class MainWindow : Window
{
    private readonly string root=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"SendNear","Beta");
    private readonly List<(string Path,string Name)> files=new();
    private readonly HashSet<string> ownedTextFiles=new(StringComparer.OrdinalIgnoreCase);
    private bool busy;
    private Feedback? feedback;
    private Border? feedbackBanner;
    private readonly Dictionary<string,JsonObject> verifiedPeers=new();
    private readonly Dictionary<string,int> missedPeers=new();
    private DateTimeOffset lastProbe;
    private async Task ProbeConnections(){
        if(busy||offerDialog||pickerOpen||verifiedPeers.Count==0||DateTimeOffset.UtcNow-lastProbe<TimeSpan.FromSeconds(10))return;
        lastProbe=DateTimeOffset.UtcNow;var pair=verifiedPeers.First();var old=pair.Value;var id=pair.Key;var candidate=CurrentDevice(id)??old;
        try{
            var result=await Task.Run(()=>Request(new(){["op"]="device_probe",["card"]=old["card"]!.DeepClone(),["addresses"]=candidate["addresses"]!.DeepClone()}));
            if(!verifiedPeers.ContainsKey(id))return;int misses=missedPeers.GetValueOrDefault(id,0);
            if(result["connected"]?.GetValue<bool>()==true){missedPeers[id]=0;if(misses>=2){manualDevice=(JsonObject)candidate.DeepClone();FeedbackEvent("reconnected",Guid.NewGuid().ToString("N"),"Device reconnected",old["name"]+" - identity verified");}}
            else{missedPeers[id]=Math.Min(2,misses+1);if(misses==1){if(manualDevice?["id"]?.GetValue<string>()==id)manualDevice=null;FeedbackEvent("disconnected",Guid.NewGuid().ToString("N"),"Device disconnected",old["name"]+" is not reachable");}}
        }catch{}finally{if(!busy&&!offerDialog)PopulateDevices();}
    }
    private void FeedbackEvent(string evt,string key,string title,string detail,params (string Label,string Kind,string Value)[] actions){
        if(feedback?.Emit(evt,key,title,detail,actions)!=true)return;
        if(evt=="incoming")return;
        if(feedbackBanner!=null)Shell.Children.Remove(feedbackBanner);
        var stack=new StackPanel{Spacing=6};var heading=new Grid{ColumnSpacing=10};heading.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});heading.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});
        heading.Children.Add(Text(title,15,true));var close=new Button{Content=new FontIcon{Glyph="\uE711",FontSize=12},Padding=new Thickness(8),MinWidth=32,MinHeight=32};Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(close,"Dismiss notification");Grid.SetColumn(close,1);heading.Children.Add(close);stack.Children.Add(heading);stack.Children.Add(Text(detail,12));
        if(actions.Length>0){var row=new StackPanel{Orientation=Orientation.Horizontal,Spacing=8};foreach(var action in actions){var a=action;row.Children.Add(Button(a.Label,(s,e)=>FeedbackAction(a.Kind,a.Value)));}stack.Children.Add(row);}
        var banner=new Border{Child=stack,Padding=new Thickness(16,10,12,12),Background=Tone("raised"),BorderBrush=Tone("line"),BorderThickness=new Thickness(1),CornerRadius=new CornerRadius(12),MaxWidth=390,MinWidth=290,HorizontalAlignment=HorizontalAlignment.Right,VerticalAlignment=VerticalAlignment.Bottom,Margin=new Thickness(12,12,20,20)};
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetLiveSetting(banner,Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        Grid.SetRow(banner,1);Canvas.SetZIndex(banner,10);Shell.Children.Add(banner);feedbackBanner=banner;
        var timer=DispatcherQueue.CreateTimer();timer.IsRepeating=false;timer.Interval=TimeSpan.FromSeconds(7);timer.Tick+=(s,e)=>{Shell.Children.Remove(banner);if(feedbackBanner==banner)feedbackBanner=null;};timer.Start();close.Click+=(s,e)=>{timer.Stop();Shell.Children.Remove(banner);if(feedbackBanner==banner)feedbackBanner=null;};
    }
    private void FeedbackAction(string kind,string value){
        ShowWindow();try{
            if(kind=="file"){if(busy||offerDialog||pickerOpen)return;if(!File.Exists(value)||(File.GetAttributes(value)&System.IO.FileAttributes.ReparsePoint)!=0)throw new IOException("Received file no longer available");_ = HistoryAction(value,Path.GetExtension(value).Equals(".apk",StringComparison.OrdinalIgnoreCase)?"Send to Android":"Open file");}
            else if(kind=="folder"){if(!Directory.Exists(value))throw new IOException("Receive folder no longer available");System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(value){UseShellExecute=true});}
            else if(kind=="retry"){if(busy||offerDialog||pickerOpen||files.Count==0)return;var d=CurrentDevice(value);if(d==null){Status.Text="Recipient unavailable. Scan again.";return;}selectedDeviceId=value;page="Send";Render();Status.Text="Review your selection, then send again.";}
        }catch(Exception ex){Status.Text=ex.Message;}
    }
    private void AddFeedbackSettings(){
        if(feedback==null)return;SettingsSection("Notifications & sound");
        void Toggle(string label,string key,bool fallback=true){var t=new ToggleSwitch{Header=label,IsOn=feedback.Get(key,fallback)};t.Toggled+=(s,e)=>{try{feedback.Set(key,t.IsOn);}catch(Exception ex){Status.Text=ex.Message;}};Add(t);}
        Toggle("System notifications","system");Toggle("In-app banners","banners");Toggle("Notification sounds","sounds");Toggle("Silent mode","silent",false);
        var volume=new Slider{Header="Sound volume",Minimum=0,Maximum=100,StepFrequency=1,Value=feedback.Volume,MaxWidth=360,HorizontalAlignment=HorizontalAlignment.Left};volume.Resources["SliderTrackValueFill"]=Tone("accent");volume.Resources["SliderThumbBackground"]=Tone("accent");volume.ValueChanged+=(s,e)=>{try{feedback.SetVolume((int)e.NewValue);}catch(Exception ex){Status.Text=ex.Message;}};Add(volume);
        for(int i=0;i<Feedback.Events.Length;i++){string evt=Feedback.Events[i],label=Feedback.Labels[i];var row=new Grid{ColumnSpacing=12};row.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});row.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});var t=new ToggleSwitch{IsOn=feedback.Get("event."+evt),HorizontalAlignment=HorizontalAlignment.Right};Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(t,label);t.Toggled+=(s,e)=>feedback.Set("event."+evt,t.IsOn);row.Children.Add(SettingRow(label,t));var preview=Button("Preview",(s,e)=>feedback.Preview(evt));Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(preview,"Preview "+label+" sound");Grid.SetColumn(preview,1);row.Children.Add(preview);Add(row);}
        Add(Text("Sound previews respect Windows notification availability and quiet states.",12));if(feedback.Error!="")Add(Text("System notification status: "+feedback.Error,12));EndCard();
    }

    private bool pickerOpen;
    private bool showIdentityDetails;
    private volatile bool presenceReady;
    private Microsoft.UI.Dispatching.DispatcherQueueTimer? progressTimer,inboxTimer;
    private bool inboxChecking,transferCancelable,cancelRequested;
    private ContentDialog? incomingDialog;
    private string incomingToken="";
    private bool incomingLocal;
    private string? activeTransferId;
    private void CancelTransfer(object sender,RoutedEventArgs e){
        if(!transferCancelable||cancelRequested||activeTransferId==null)return;
        try{if(engine.Cancel(activeTransferId)){cancelRequested=true;CancelButton.IsEnabled=false;Status.Text="Cancelling transfer…";}}
        catch(Exception){Status.Text="Could not request transfer cancellation";}
    }
    private async Task CheckInbox(){
        if(inboxChecking||busy||!visible||!presenceReady||pickerOpen||(offerDialog&&incomingDialog==null))return;
        inboxChecking=true;
        try{
            var data=await Task.Run(()=>Request(new(){["op"]="offer_inbox"}));var offers=data["offers"]!.AsArray();qrReceivePeer=data["qr_peer"]?.GetValue<string>()??"";
            if(busy||pickerOpen)return;
            if(incomingDialog!=null&&incomingLocal&&!offers.OfType<JsonObject>().Any(x=>x["session"]?.GetValue<string>()==incomingToken)){
                incomingDialog.Hide();Status.Text="Incoming transfer withdrawn or expired";return;
            }
            if(!offerDialog&&offers.Count>0)_ = ShowOffer(offers,true);
        }catch{}finally{inboxChecking=false;}
    }

    private string page="Receive", card="", fingerprint="", peer="", endpoint="", alias="SendNear PC";
    private string DefaultReceiveDirectory=>
#if SENDNEAR_UI_QA
        Path.Combine(root,"qa-received");
#else
        Path.Combine(UserDataPaths.GetDefault().Downloads,"SendNear");
#endif
    private string receiveOverride="",quickPeer="",accentChoice="Slate";
    private bool oled;
    private string language="en";private uint customAccent=0xc0451d;
    private string L(string s)=>PresentationText.Translate(s,language);
    private int controlPort=45843;
    private TrayIcon? tray;
    private bool exiting;
    private readonly Queue<string[]> externalSelections=new();
    private string InstalledExecutable=>Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"Programs","SendNear","SendNear.exe");
    private bool IsInstalled=>string.Equals(Environment.ProcessPath,InstalledExecutable,StringComparison.OrdinalIgnoreCase)&&File.Exists(InstalledExecutable);
    private const string RunKey=@"Software\Microsoft\Windows\CurrentVersion\Run";
    private const string ShellKey=@"Software\Classes\*\shell\SendNear";
    private string LaunchCommand=>"\""+InstalledExecutable+"\"";
    private bool StartupEnabled(){using var key=Microsoft.Win32.Registry.CurrentUser.OpenSubKey(RunKey);return (key?.GetValue("SendNear") as string)==LaunchCommand;}
    private bool ContextEnabled(){using var key=Microsoft.Win32.Registry.CurrentUser.OpenSubKey(ShellKey+@"\command");return (key?.GetValue("") as string)==LaunchCommand+" --select \"%1\"";}
    private void SetStartup(bool enabled){
        if(enabled&&!IsInstalled)throw new IOException("Install SendNear before enabling startup integration");
        using var key=Microsoft.Win32.Registry.CurrentUser.CreateSubKey(RunKey);
        if(enabled)key.SetValue("SendNear",LaunchCommand);else key.DeleteValue("SendNear",false);
    }
    private void SetContext(bool enabled){
        if(enabled&&!IsInstalled)throw new IOException("Install SendNear before enabling Explorer integration");
        if(!enabled){Microsoft.Win32.Registry.CurrentUser.DeleteSubKeyTree(ShellKey,false);return;}
        using var key=Microsoft.Win32.Registry.CurrentUser.CreateSubKey(ShellKey);key.SetValue("","Send with SendNear");key.SetValue("Icon",InstalledExecutable);
        using var command=key.CreateSubKey("command");command.SetValue("",LaunchCommand+" --select \"%1\"");
    }
    private void ShowWindow(){AppWindow.Show();Activate();}
    private void HideWindow(){if(!busy&&!offerDialog&&!pickerOpen&&tray!=null)AppWindow.Hide();}
    private void EnableTray(bool enabled){
        if(enabled&&tray==null)tray=new TrayIcon(this,ShowWindow,HideWindow,()=>{if(busy||offerDialog||pickerOpen){ShowWindow();return;}exiting=true;Close();});
        if(!enabled){ShowWindow();tray?.Dispose();tray=null;}
    }
    internal void QueueExternalSelection(string[] paths){
        ShowWindow();if(paths.Length==0)return;if(externalSelections.Count>=8){Status.Text="Too many external selections. Try again.";return;}
        externalSelections.Enqueue(paths);DrainExternalSelection();
    }
    private async void DrainExternalSelection(){
        if(busy||offerDialog||pickerOpen||externalSelections.Count==0)return;
        var paths=externalSelections.Dequeue();pickerOpen=true;
        try{
            var items=new List<StorageFile>();foreach(string path in paths){if(!Path.IsPathFullyQualified(path)||!File.Exists(path))throw new IOException("Choose existing local files");var drive=new DriveInfo(Path.GetPathRoot(path)!);if(drive.DriveType!=DriveType.Fixed&&drive.DriveType!=DriveType.Removable)throw new IOException("Only local files can be queued");items.Add(await StorageFile.GetFileFromPathAsync(path));}
            AddSelectedFiles(items);page="Send";selectedDeviceId="";Render();Status.Text="Selection added. Choose a device to send.";
        }catch(Exception ex){Status.Text="Explorer selection: "+ex.Message;}finally{pickerOpen=false;}
    }
    private async Task ChooseCustomAccent(){
        if(busy||offerDialog||pickerOpen)return;offerDialog=true;try{
            var picker=new ColorPicker{Color=Windows.UI.Color.FromArgb(255,(byte)(customAccent>>16),(byte)(customAccent>>8),(byte)customAccent),ColorSpectrumShape=ColorSpectrumShape.Ring,IsHexInputVisible=true,IsColorChannelTextInputVisible=true,IsAlphaEnabled=false,IsColorPreviewVisible=true,IsMoreButtonVisible=false,MaxWidth=310};
            var preview=Text("",14,true);preview.Padding=new Thickness(12);preview.TextAlignment=TextAlignment.Center;
            var sample=new Border{CornerRadius=new CornerRadius(8),Child=preview};
            void UpdatePreview(){uint raw=Rgb(picker.Color),adjusted=CustomPalette.Accent(raw,Dark);preview.Text="Live preview · #"+adjusted.ToString("X6");preview.Foreground=new SolidColorBrush(ColorOf(CustomPalette.Ink(adjusted)));sample.Background=AccentBrush(adjusted,CustomPalette.Ink(adjusted),GradientAccent);}
            bool active=true;var sampleButton=new Button{Content="Eyedropper · 3s",HorizontalAlignment=HorizontalAlignment.Stretch,MinHeight=40};
            sampleButton.Click+=async(s,e)=>{sampleButton.IsEnabled=false;try{for(int i=3;i>0;i--){if(!active)return;sampleButton.Content="Point at color · "+i;await Task.Delay(1000);}if(active)picker.Color=SampleCursor();}catch(Exception ex){if(active)preview.Text=ex.Message;}finally{if(active){sampleButton.Content="Eyedropper · 3s";sampleButton.IsEnabled=true;}}};
            picker.ColorChanged+=(s,e)=>UpdatePreview();UpdatePreview();
            var side=new StackPanel{Spacing=10};side.Children.Add(sample);side.Children.Add(sampleButton);side.Children.Add(Text("Choose a color from the wheel, enter HEX or RGB, or sample a screen pixel. Point at the desired color before the countdown ends. The preview adapts to your theme.",12));
            FrameworkElement content;
            if(Shell.ActualWidth>=700){var layout=new Grid{ColumnSpacing=16};layout.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(310)});layout.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(176)});layout.Children.Add(picker);Grid.SetColumn(side,1);layout.Children.Add(side);content=layout;}
            else{var layout=new StackPanel{Spacing=10};layout.Children.Add(side);layout.Children.Add(picker);content=layout;}
            var d=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title=L("Custom accent"),Content=new ScrollViewer{Content=content,MaxHeight=470,VerticalScrollBarVisibility=ScrollBarVisibility.Auto},PrimaryButtonText=L("Save"),CloseButtonText=L("Cancel")};
            if(Shell.ActualWidth>=700){d.Resources["ContentDialogMaxWidth"]=590d;d.Resources["ContentDialogMinWidth"]=560d;}var choice=await ShowStyled(d);active=false;if(choice!=ContentDialogResult.Primary)return;var color=picker.Color;uint value=((uint)color.R<<16)|((uint)color.G<<8)|color.B;
            SetPref("custom-accent",value.ToString("X6"));SetPref("accent","Custom");customAccent=value;accentChoice="Custom";UpdateChrome();Render();
        }catch(Exception ex){Status.Text=ex.Message;}finally{offerDialog=false;}
    }
    private void AddIntegrationSettings(){
        SettingsSection("Desktop integration");
        var trayToggle=new ToggleSwitch{Header=L("Keep running in notification area"),IsOn=tray!=null,IsEnabled=!busy};trayToggle.Toggled+=(s,e)=>{if(trayToggle.IsOn==(tray!=null))return;try{EnableTray(trayToggle.IsOn);SetPref("tray",trayToggle.IsOn?"true":"false");}catch(Exception ex){Status.Text=ex.Message;trayToggle.IsOn=tray!=null;}};Add(trayToggle);
        var start=new ToggleSwitch{Header=L("Launch at Windows sign-in"),IsOn=StartupEnabled(),IsEnabled=!busy&&IsInstalled};start.Toggled+=(s,e)=>{if(start.IsOn==StartupEnabled())return;try{SetStartup(start.IsOn);}catch(Exception ex){Status.Text=ex.Message;start.IsOn=StartupEnabled();}};Add(start);
        var menu=new ToggleSwitch{Header=L("Send from Explorer context menu"),IsOn=ContextEnabled(),IsEnabled=!busy&&IsInstalled};menu.Toggled+=(s,e)=>{if(menu.IsOn==ContextEnabled())return;try{SetContext(menu.IsOn);}catch(Exception ex){Status.Text=ex.Message;menu.IsOn=ContextEnabled();}};Add(menu);
        if(!IsInstalled)Add(Text("Startup and Explorer integration are available from the installed app.",12));EndCard();
    }
    private readonly HashSet<string> receiveLocations=new(StringComparer.OrdinalIgnoreCase);
    private string ReceiveDirectory=>receiveOverride==""?DefaultReceiveDirectory:receiveOverride;
    private readonly System.Collections.Concurrent.ConcurrentDictionary<string,string> preferenceCache=new(StringComparer.Ordinal);
    private string Pref(string key,string fallback=""){if(preferenceCache.TryGetValue(key,out var cached))return cached=="\0"?fallback:cached;try{var p=Path.Combine(root,key+".txt");if(!File.Exists(p)){preferenceCache.TryAdd(key,"\0");return fallback;}var value=File.ReadAllText(p).Trim();preferenceCache.TryAdd(key,value);return value;}catch{return fallback;}}
    private void SetPref(string key,string value){var p=Path.Combine(root,key+".txt");AtomicPreferences.Write(p,value);preferenceCache[key]=value;}
    private void LoadOptions(){
        if(int.TryParse(Pref("control-port"),out int p)&&p>=1024&&p<=65535)controlPort=p;
        language=Pref("language","en");if(uint.TryParse(Pref("custom-accent"),System.Globalization.NumberStyles.HexNumber,null,out uint custom)&&custom<=0xffffff)customAccent=custom;
        receiveOverride=Pref("receive-folder");quickPeer=Pref("quick-peer");accentChoice=Pref("accent","Slate");oled=Pref("oled","false")=="true";
        if(!Path.IsPathFullyQualified(receiveOverride))receiveOverride="";
        try{foreach(var path in System.Text.Json.JsonSerializer.Deserialize<string[]>(Pref("receive-locations","[]"))??Array.Empty<string>())if(Path.IsPathFullyQualified(path))receiveLocations.Add(path);}catch{}
    }
    private async Task ChooseReceiveFolder(){
        if(busy||pickerOpen||offerDialog)return;pickerOpen=true;
        try{var p=new FolderPicker();p.FileTypeFilter.Add("*");WinRT.Interop.InitializeWithWindow.Initialize(p,WinRT.Interop.WindowNative.GetWindowHandle(this));var f=await p.PickSingleFolderAsync();if(f==null)return;
            var dir=Path.Combine(f.Path,"SendNear");Directory.CreateDirectory(dir);
            if((File.GetAttributes(dir)&System.IO.FileAttributes.ReparsePoint)!=0)throw new IOException("Choose a regular local directory");
            if(new DriveInfo(Path.GetPathRoot(dir)!).DriveType!=DriveType.Fixed&&new DriveInfo(Path.GetPathRoot(dir)!).DriveType!=DriveType.Removable)throw new IOException("Choose local storage");
            receiveLocations.Add(ReceiveDirectory);SetPref("receive-locations",System.Text.Json.JsonSerializer.Serialize(receiveLocations));SetPref("receive-folder",dir);receiveOverride=dir;Status.Text="Receive folder updated";Render();
        }catch(Exception ex){Status.Text="Receive folder: "+ex.Message;}finally{pickerOpen=false;}
    }
    private bool AutoSend=>Pref("automatic-send")=="true";
    private async Task TrustConnected(){
        if(busy||offerDialog||pickerOpen||verifiedPeers.Count==0)return;
        var pair=verifiedPeers.First();var id=pair.Key;var dev=pair.Value;
        if(missedPeers.GetValueOrDefault(id,0)>=2){Status.Text="Reconnect with a fresh QR code first.";return;}
        if(peer!=""&&peer!=id){Status.Text="Forget the previous trusted device before replacing it.";return;}
        offerDialog=true;try{
            var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Trust "+dev["name"]+"?",Content=Text("This identity was authenticated by a live QR connection. Save it only if you recognize the other device. Quick receive remains separately opt-in.\n\n"+id),PrimaryButtonText="Trust device",CloseButtonText="Cancel"};
            if(await ShowStyled(dialog)!=ContentDialogResult.Primary)return;
            await Work(()=>{var probe=Request(new(){["op"]="device_probe",["card"]=dev["card"]!.DeepClone(),["addresses"]=dev["addresses"]!.DeepClone()});if(probe["connected"]?.GetValue<bool>()!=true)throw new IOException("Device is no longer authenticated and reachable");
                peer=Request(new(){["op"]="pair",["card"]=dev["card"]!.DeepClone()})["peer"]!.GetValue<string>();return "Trusted device saved";});
        }finally{offerDialog=false;Render();}
    }
    private async Task ToggleQuickReceive(){
        if(busy||offerDialog||pickerOpen)return;
        if(quickPeer!=""){SetPref("quick-peer","");quickPeer="";Render();return;}
        if(peer==""){Status.Text="Verify and trust a device first.";return;}
        offerDialog=true;try{var d=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Enable trusted quick receive?",Content=Text("Only the currently verified certificate can send without a prompt, up to 1 GiB per batch. All transfers still require encrypted identity verification. Never enable this for a shared or unfamiliar device.\n\n"+peer),PrimaryButtonText="Enable",CloseButtonText="Cancel"};
            if(await ShowStyled(d)==ContentDialogResult.Primary){SetPref("quick-peer",peer);quickPeer=peer;Render();}
        }catch(Exception ex){Status.Text=ex.Message;}finally{offerDialog=false;}
    }
    private string qrReceivePeer="";
    private bool QuickEligible(JsonObject offer)=>visible&&peer!=""&&peer==quickPeer&&offer["sender"]?.GetValue<string>()==peer&&offer["bytes"]?.GetValue<long>() is long n&&n>=0&&n<=1073741824L;
    private bool receivingTransfer;
    private string transferPeer="";
    private string ReceiveDurability=>"fast_transfer"==Pref("receive-durability","fast_transfer")?"fast_transfer":"secure_storage";
    private async Task ReceiveOffer(JsonObject offer,bool quick,bool qrAuto=false){
        string durability=ReceiveDurability;
        string key=offer["session"]!.GetValue<string>(),name=offer["name"]!.GetValue<string>();feedback?.Cancel("incoming",key);JsonObject? result=null;string[]? published=null;
        transferCancelable=true;receivingTransfer=true;transferPeer=name;cancelRequested=false;await Work(()=>{var dir=ReceiveDirectory;Directory.CreateDirectory(dir);
            if((File.GetAttributes(dir)&System.IO.FileAttributes.ReparsePoint)!=0)throw new IOException("Receive folder is a link");
            var drive=new DriveInfo(Path.GetPathRoot(dir)!);long bytes=offer["bytes"]!.GetValue<long>();
            if(bytes<0||bytes>Math.Max(0,drive.AvailableFreeSpace-128L*1024*1024))throw new IOException("Not enough free storage");
            result=Request(new(){["op"]="offer_accept",["offer"]=offer.DeepClone(),["receive_dir"]=dir,["quick"]=quick,["qr_auto"]=qrAuto,["receive_durability"]=durability});
            published=ReceivePublication.Publish(result["directory"]!.GetValue<string>(),dir,result["files"]!.AsArray().Select(x=>x!.GetValue<string>()),RecordPublished);
            string appliedMode=result["storage_verification"]?.GetValue<string>()=="fast_transfer"?"Fast Mode":"Regular Mode";
            return "Received "+published.Length+" file(s) - "+appliedMode+" - saved to "+dir;
        });
        transferCancelable=false;CancelButton.Visibility=Visibility.Collapsed;if(result==null||published==null){FeedbackEvent("failed",key,cancelRequested?"Transfer cancelled":result==null?"Receive failed":"Receive publication incomplete",name+" - "+Status.Text);return;}
        string folder=ReceiveDirectory;var names=published.Select(x=>Path.GetFileName(x)).ToArray();var actions=new List<(string Label,string Kind,string Value)>();
        if(names.Length==1){string path=published[0];if(path.StartsWith(Path.GetFullPath(folder).TrimEnd(Path.DirectorySeparatorChar)+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase)&&File.Exists(path))actions.Add(("Open file","file",path));}
        actions.Add(("Open folder","folder",folder));FeedbackEvent("received",key,"Files received",(names.Length==1?names[0]:names.Length+" files")+" from "+name,actions.ToArray());
    }
    private bool listener=false, advanced=false, scanning=false, visible=true, offerDialog=false;
    private readonly HashSet<string> seenOffers=new();
    private JsonArray nearby=new();
    private StackPanel? deviceRows;
    private Microsoft.UI.Dispatching.DispatcherQueueTimer? discoveryTimer;
    private TextBox? address;
    private ToggleSwitch? listen;
    private readonly EngineClient engine;
    public MainWindow():this(null){}
    internal MainWindow(string? qaRoot){
        if(qaRoot!=null)root=qaRoot;
        engine=new EngineClient(root);
        InitializeComponent();LoadOptions();feedback=new Feedback(root,DispatcherQueue,FeedbackAction);Title="SendNear";AppWindow.Resize(new Windows.Graphics.SizeInt32(1080,760));
        ExtendsContentIntoTitleBar=true;SetTitleBar(TitleRegion);ConfigureNavigationMotion();
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory,"Assets","SendNear.ico"));
        Shell.ActualThemeChanged+=(s,e)=>{UpdateChrome();if(!busy){SaveForm();Render();}};
        Shell.RequestedTheme=ElementTheme.Dark;
        if(Enum.TryParse<ElementTheme>(Pref("appearance","Dark"),out var mode)&&Enum.IsDefined(mode))Shell.RequestedTheme=mode;
        UpdateChrome();
        Shell.SizeChanged+=(s,e)=>{UpdateWorkspaceLayout();UpdateTransferRail();Body.Padding=new Thickness(e.NewSize.Width<720?12:24);};
        StageScroll.SizeChanged+=(s,e)=>UpdateBodyWidth();
        Directory.CreateDirectory(root);LoadFavorites();if(File.Exists(Path.Combine(root,"animations.txt"))&&bool.TryParse(File.ReadAllText(Path.Combine(root,"animations.txt")),out var motion))animations=motion;if(File.Exists(Path.Combine(root,"visibility.txt"))&&bool.TryParse(File.ReadAllText(Path.Combine(root,"visibility.txt")),out var shown))visible=shown;Render();_ = Refresh();
        discoveryTimer=DispatcherQueue.CreateTimer();discoveryTimer.Interval=TimeSpan.FromSeconds(3);discoveryTimer.Tick+=async(s,e)=>{if(!busy&&!offerDialog){DrainExternalSelection();if(!pickerOpen)await RefreshNearby();}};discoveryTimer.Start();inboxTimer=DispatcherQueue.CreateTimer();inboxTimer.Interval=TimeSpan.FromMilliseconds(250);inboxTimer.Tick+=async(s,e)=>await CheckInbox();inboxTimer.Start();progressTimer=DispatcherQueue.CreateTimer();progressTimer.Interval=TimeSpan.FromMilliseconds(250);progressTimer.Tick+=(s,e)=>{UpdateProgress();_ = RefreshTransferCenter();};progressTimer.Start();AppWindow.Closing+=(s,e)=>{if(!exiting&&tray!=null){e.Cancel=true;HideWindow();}else if(busy){e.Cancel=true;Status.Text="A transfer is active. Close when it finishes.";}};if(Pref("tray")=="true")try{EnableTray(true);}catch(Exception ex){Status.Text=ex.Message;}Closed+=(s,e)=>{feedback?.Dispose();tray?.Dispose();discoveryTimer.Stop();inboxTimer?.Stop();progressTimer.Stop();if(!busy){foreach(var path in ownedTextFiles.ToArray())ReleaseText(path);}_ = Task.Run(()=>EngineClient.StopPresence());};
    }
    private readonly TransferEstimate transferEstimate=new();
    private void ResetRate(){transferEstimate.Reset();}
    private string SpeedText(ulong phase,ulong done,ulong total){
        var sample=transferEstimate.Update(phase,done,total,Environment.TickCount64);
        return sample.Status switch {
            TransferEstimate.State.Finalizing=>"  ·  Finalizing…",
            TransferEstimate.State.Stalled=>"  ·  Waiting for progress…",
            TransferEstimate.State.Calculating=>"  ·  Calculating estimate…",
            _=>$"  ·  {sample.BytesPerSecond/1048576:F1} MiB/s  ·  {sample.Remaining/1048576.0:F1} MiB left  ·  Est. {TransferEstimate.Duration(sample.Seconds)}"
        };
    }
    private void UpdateProgress(){
        if(!busy)return;
        ulong[] p=new ulong[3];if(EngineClient.ReadProgress(p)!=0)return;
        if(transferCancelable&&p[0]>0&&activeTransferId==null){try{activeTransferId=engine.ActiveTransferId();}catch(Exception){activeTransferId=null;}}
        CancelButton.Visibility=transferCancelable&&p[0]>0&&activeTransferId!=null?Visibility.Visible:Visibility.Collapsed;CancelButton.IsEnabled=!cancelRequested;if(p[0]==0)return;
        bool pending=p[0]==1&&!cancelRequested;
        SetPendingApproval(pending);BusyBar.Visibility=pending?Visibility.Collapsed:Visibility.Visible;
        BusyBar.IsIndeterminate=(p[0]!=3&&p[0]!=5)||p[2]==0||p[1]>=p[2];
        double percent=BusyBar.IsIndeterminate?0:Math.Clamp(100.0*p[1]/p[2],0,99);
        if(!BusyBar.IsIndeterminate)BusyBar.Value=percent;
        TransferPercent.Text=BusyBar.IsIndeterminate||p[0]!=3?"":$"{percent:F0}%";
        string detail=p[0] switch {1=>"Waiting for acceptance",2=>"Preparing and authenticating",4=>receivingTransfer?"Finalizing received file":"Waiting for receiver verification",3 when p[1]>=p[2]=>receivingTransfer?"Finalizing received file":"Waiting for receiver verification",5=>$"Verifying current file · {p[1]/1048576.0:F2} / {p[2]/1048576.0:F2} MiB",_=>$"{p[1]/1048576.0:F2} / {p[2]/1048576.0:F2} MiB"};
        if(!BusyBar.IsIndeterminate)detail+=SpeedText(p[0],p[1],p[2]);else ResetRate();
        if(cancelRequested)detail="Cancelling transfer…";if(ProgressDetail.Text!=detail)ProgressDetail.Text=detail;
        UpdateTransferRail();
        RailProgress.Visibility=pending?Visibility.Collapsed:Visibility.Visible;RailProgress.IsIndeterminate=BusyBar.IsIndeterminate;RailProgress.Value=BusyBar.Value;RailState.Text=ProgressDetail.Text;RailPercent.Text=TransferPercent.Text;
        railSignalProgress=p[0]==3&&p[2]>0&&!cancelRequested?Math.Clamp((double)p[1]/p[2],0,1):-1;
        railSignalUpdate?.Invoke(railSignalProgress);
        homeSignalUpdate?.Invoke(railSignalProgress);
    }
    private bool railDismissed;
    private double railSignalProgress=-1;
    private Action<double>? railSignalUpdate;
    private Action<double>? homeSignalUpdate;
    private void ToggleTransferRail(object sender,RoutedEventArgs args){
        if(!busy||!transferCancelable)return;
        railDismissed=!railDismissed;UpdateTransferRail();
    }
    private void UpdateTransferRail(){
        bool available=page!="History"&&busy&&transferCancelable&&Shell.ActualWidth>=1360;
        bool open=available&&!railDismissed;
        RailToggle.Visibility=available?Visibility.Visible:Visibility.Collapsed;
        RailToggle.Background=Tone(open?"accentSoft":"raised");
        RailToggle.Foreground=Tone(open?"accent":"ink");
        RailColumn.Width=new GridLength(open?288:0);
        RailSurface.Visibility=open?Visibility.Visible:Visibility.Collapsed;
        if(open){
            RailTitle.Text=TransferHeading.Text;
            if(RailMotionHost.Child==null){
                RailMotionHost.Child=CreateTransferSignal(224,SignalShape,false,receivingTransfer,null,update=>railSignalUpdate=update);
                railSignalUpdate?.Invoke(railSignalProgress);
            }
        }else if(RailMotionHost.Child!=null){
            RailMotionHost.Child=null;railSignalUpdate=null;
        }
    }
    private void UpdateChrome(){
        bool dark=Shell.ActualTheme==ElementTheme.Dark;
        BrandLockup.Source=new Microsoft.UI.Xaml.Media.Imaging.SvgImageSource(new Uri("ms-appx:///Assets/lockup-horizontal-"+(dark?"light":"dark")+".svg"));
        Shell.Background=Tone("surface");foreach(var b in new[]{TitleSurface,NavSurface,DockSurface,StatusSurface,StageHeader,DestinationSurface,RailSurface}){b.Background=Tone("raised");b.BorderBrush=Tone("line");}
        BuildLabel.Foreground=Tone("muted");Status.Foreground=Tone("secondary");ProgressDetail.Foreground=Tone("secondary");ProgressDetail.FontFamily=new FontFamily("Segoe UI");TransferPanel.Background=Tone("raised");TransferPanel.BorderBrush=Tone("line");TransferHeading.Foreground=Tone("ink");TransferPercent.Foreground=Tone("ink");
        BusyBar.Foreground=AccentFill();RailProgress.Foreground=AccentFill();Shell.Resources["AccentFillColorDefaultBrush"]=Tone("accent");Shell.Resources["AccentFillColorSecondaryBrush"]=Tone("accent");Shell.Resources["AccentFillColorTertiaryBrush"]=Tone("accentSoft");Shell.Resources["TextOnAccentFillColorPrimaryBrush"]=Tone("accentInk");
        foreach(var t in new[]{PageTitle,DestinationName,RailState,RailTitle,RailPercent})t.Foreground=Tone("ink");
        foreach(var t in new[]{SelectionSummary,DestinationLabel,RailHeading})t.Foreground=Tone("secondary");
        DockConnections.BorderBrush=Tone("line");
        foreach(var action in new[]{DockAddress,DockPair}){action.Background=Tone("raised");action.Foreground=Tone("ink");}
        SendButton.Background=AccentFill();SendButton.Foreground=Tone("accentInk");
        Shell.Resources["ButtonBackgroundPointerOver"]=Tone("sunken");Shell.Resources["ButtonForegroundPointerOver"]=Tone("ink");foreach(string k in new[]{"ToggleSwitchFillOn","ToggleSwitchFillOnPointerOver","ToggleSwitchFillOnPressed","ToggleSwitchStrokeOn","ToggleSwitchStrokeOnPointerOver","ToggleSwitchStrokeOnPressed"})Shell.Resources[k]=Tone("accent");
        var bar=AppWindow.TitleBar;
        bar.ButtonBackgroundColor=Microsoft.UI.Colors.Transparent;
        bar.ButtonInactiveBackgroundColor=Microsoft.UI.Colors.Transparent;
        bar.ButtonForegroundColor=dark?Microsoft.UI.Colors.White:Microsoft.UI.Colors.Black;
        bar.ButtonInactiveForegroundColor=dark?Microsoft.UI.Colors.Gray:Microsoft.UI.Colors.DimGray;
        bar.ButtonHoverBackgroundColor=dark?Windows.UI.Color.FromArgb(255,48,48,48):Windows.UI.Color.FromArgb(255,230,230,230);
        bar.ButtonHoverForegroundColor=bar.ButtonForegroundColor;
        bar.ButtonPressedBackgroundColor=dark?Windows.UI.Color.FromArgb(255,65,65,65):Windows.UI.Color.FromArgb(255,210,210,210);
        bar.ButtonPressedForegroundColor=bar.ButtonForegroundColor;
    }
    private JsonObject Request(JsonObject req)=>engine.Request(req);
    private async Task Refresh(){await Work(()=>{var data=Request(new(){["op"]="identity"});card=data["card"]!.GetValue<string>();fingerprint=data["fingerprint"]!.GetValue<string>();var aliasPath=Path.Combine(root,"device-alias.txt");alias=File.Exists(aliasPath)?File.ReadAllText(aliasPath).Trim():data["alias"]?.GetValue<string>()??"SendNear PC";peer=data["peer"]?.GetValue<string>()??"";presenceReady=false;if(visible){Request(new(){["op"]="presence_start",["name"]=alias,["port"]=controlPort});presenceReady=true;}return visible?"Visible to nearby SendNear devices":"Hidden from nearby devices";});_ = RefreshNearby();}
    private volatile bool presenceUpdating;
    private async Task RefreshNearby(){
        if(busy||pickerOpen||offerDialog||scanning)return;
        scanning=true;presenceUpdating=visible;UpdateScanButton();
        JsonArray? offers=null;
        string? warning=null;
        try{
            var manual=manualDevice?.DeepClone();
            var found=await Task.Run(()=>{
                if(visible){
                    try{
                        Request(new(){["op"]="presence_start",["name"]=alias,["port"]=controlPort});
                        presenceReady=true;
                    }catch(Exception ex){
                        presenceReady=false;
                        warning="Visibility error: "+ex.Message;
                    }finally{presenceUpdating=false;}
                    if(presenceReady){
                        try{var peers=Request(new(){["op"]="nearby"})["devices"]!.AsArray();if(manual is JsonObject md&&!peers.OfType<JsonObject>().Any(d=>d["id"]?.GetValue<string>()==md["id"]?.GetValue<string>()))peers.Add(md.DeepClone());offers=Request(new(){["op"]="offer_list",["peers"]=peers.DeepClone()})["offers"]!.AsArray();if(manual is JsonObject m)foreach(var x in peers.OfType<JsonObject>().Where(d=>d["id"]?.GetValue<string>()==m["id"]?.GetValue<string>()&&d["platform"]?.GetValue<string>()=="unknown").ToArray())peers.Remove(x);return peers;}
                        catch(Exception ex){warning="Incoming requests unavailable: "+ex.Message;}
                    }
                }
                // A local visibility error must not prevent finding other devices.
                return Request(new(){["op"]="nearby"})["devices"]!.AsArray();
            });
            scanning=false;
            nearby=found;
            if(!busy&&!pickerOpen)PopulateDevices();
            if(!busy){
                if(warning!=null)Status.Text=warning;
                else if(Status.Text=="Scanning nearby devices…"||Status.Text.StartsWith("Discovery error:")||Status.Text.StartsWith("Visibility error:")||Status.Text.StartsWith("Incoming requests unavailable:"))
                    Status.Text=nearby.Count==0?"No devices found":"Nearby devices updated";
            }
        }catch(Exception ex){
            scanning=false;
            if(nearby.Count>0){nearby=new JsonArray();if(!busy&&!pickerOpen)PopulateDevices();}
            if(!busy)Status.Text="Discovery error: "+ex.Message;
        }finally{presenceUpdating=false;scanning=false;UpdateScanButton();UpdateReceiveState();}
        if(!busy&&!offerDialog&&!pickerOpen&&offers!=null)await ShowOffer(offers);
        if(!busy&&!offerDialog&&!pickerOpen)await ProbeConnections();
    }
    private void UpdateScanButton(){
        if(scanButton!=null){
            scanButton.IsEnabled=!busy&&!scanning;
            AutomationProperties.SetItemStatus(scanButton,scanning?L("Scanning…"):"");
        }
        if(discoveryHeading!=null)discoveryHeading.Text=L(scanning?"Searching nearby":"No devices nearby");
        SignalStateChanged?.Invoke();
    }
    private JsonObject? CurrentDevice(string id)=>nearby.OfType<JsonObject>().FirstOrDefault(d=>d["id"]?.GetValue<string>()==id)??(manualDevice?["id"]?.GetValue<string>()==id?manualDevice:null);
    private void PopulateDevices(){
        if(deviceRows==null)return;
        RememberDevices();
        var detected=nearby.OfType<JsonObject>().Select(d=>d["id"]!.GetValue<string>()).ToHashSet();
        if(discoveryEmpty!=null){var state=!favoritesOnly&&nearby.Count==0&&observedDevices.Count==0?Visibility.Visible:Visibility.Collapsed;if(discoveryEmpty.Visibility!=state)discoveryEmpty.Visibility=state;}
        var model=new JsonArray();
        foreach(var dev in observedDevices.Values){string id=dev["id"]!.GetValue<string>();model.Add(new JsonArray(JsonValue.Create(id),JsonValue.Create(dev["name"]?.GetValue<string>()),JsonValue.Create(dev["platform"]?.GetValue<string>()),JsonValue.Create(CurrentDevice(id)!=null),JsonValue.Create(detected.Contains(id))));}
        string key=model.ToJsonString()+"|"+manualDevice?["id"]?.GetValue<string>()+"|"+favoritesOnly+"|"+selectedDeviceId+"|"+(files.Count>0)+"|"+busy+"|"+peer+"|"+string.Join(",",missedPeers.Select(k=>k.Key+":"+k.Value));
        if(key!=renderedDevices){
            var focused=Shell.XamlRoot==null?null:Microsoft.UI.Xaml.Input.FocusManager.GetFocusedElement(Shell.XamlRoot) as Button;
            string? focusedTag=focused?.FocusState==FocusState.Keyboard?focused.Tag as string:null;
            renderedDevices=key;deviceRows.Children.Clear();
            int Section(string id){
                if(id==manualDevice?["id"]?.GetValue<string>())return 1;
                if(detected.Contains(id))return 0;
                return favorites.ContainsKey(id)||id==peer?2:3;
            }
            string[] headings={"Nearby devices","Direct connections","Saved devices","Previously seen"};
            int previous=-1;
            foreach(var entry in observedDevices.Where(e=>!favoritesOnly||favorites.ContainsKey(e.Key))
                .OrderBy(e=>Section(e.Key)).ThenByDescending(e=>favorites.ContainsKey(e.Key))){
                string id=entry.Key;var remembered=entry.Value;var current=CurrentDevice(id);
                int section=Section(id);bool online=section==0,manual=section==1;
                if(section!=previous){
                    var heading=Text(headings[section],12,true);
                    heading.Margin=new Thickness(2,8,0,0);
                    AutomationProperties.SetHeadingLevel(heading,Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
                    deviceRows.Children.Add(heading);previous=section;
                }
                var dev=current??remembered;string name=DeviceLabel(dev);
                var detail=online?(id==selectedDeviceId?"Selected \u00b7 nearby":"Nearby"):manual?"Manual route \u00b7 verify on send":"Not detected";if(verifiedPeers.ContainsKey(id)){int misses=missedPeers.GetValueOrDefault(id,0);detail=misses>=2?"Connection lost":misses==1?"Checking connection":"Connected · verified";}else if(id==peer)detail=online?"Trusted · nearby":"Trusted · not connected";if(favorites.ContainsKey(id))detail+=" \u00b7 Favorite";
                var row=DeviceCard(name,detail,dev["platform"]?.GetValue<string>()=="phone",current!=null?(s,e)=>{var latest=CurrentDevice(id);if(latest!=null)SelectDestination(latest);}:null);
                row.Tag="recipient:"+id;
                if(row is Button recipient && id==selectedDeviceId){
                    recipient.Background=Tone("accentSoft");recipient.BorderBrush=Tone("accent");
                    AutomationProperties.SetItemStatus(recipient,L("Selected"));
                }
                var item=new Grid{ColumnSpacing=4};item.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});item.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});
                item.Children.Add(row);var info=Button("Details",async(s,e)=>await PeerDetails(id));info.Content=new FontIcon{Glyph="\uE946",FontSize=16};info.Width=38;info.Padding=new Thickness(4);Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(info,"Details for "+name);ToolTipService.SetToolTip(info,"Device details");info.Tag="details:"+id;Grid.SetColumn(info,1);item.Children.Add(info);deviceRows.Children.Add(item);
                if(focusedTag==(string)row.Tag)(row as Button??info).Focus(FocusState.Keyboard);
                else if(focusedTag==(string)info.Tag)info.Focus(FocusState.Keyboard);
            }
        }
        if(favoritesOnly&&favorites.Count==0&&deviceRows.Children.Count==0)deviceRows.Children.Add(Text("No favorites yet. Switch to all devices and open device details to add one.",12));
        UpdateScanButton();UpdateDestination();
    }
    // The receive hero and gallery/QR previews share the same visibility-aware animation lifecycle.
    // No UI-thread animation callbacks while the window is hidden, minimized or the visual is off-screen.
    private void BindSignalMotion(FrameworkElement stage,bool animate,string style,double period,List<Action<double>> tracks,bool viewportAware=true,Func<bool>? condition=null){
        if(!animate)return;
        var timer=DispatcherQueue.CreateTimer();
        timer.Interval=TimeSpan.FromMilliseconds(style=="Minimal"?66:16);
        var clock=System.Diagnostics.Stopwatch.StartNew();
        var visibilityTokens=new List<(UIElement Element,long Token)>();
        bool loaded=false, inViewport=true;
        void Sync(){
            bool active=loaded&&inViewport&&Motion&&(condition?.Invoke()??true)&&AppWindow.IsVisible&&
                !(AppWindow.Presenter is Microsoft.UI.Windowing.OverlappedPresenter presenter&&
                  presenter.State==Microsoft.UI.Windowing.OverlappedPresenterState.Minimized);
            for(DependencyObject? p=stage;active&&p!=null;p=VisualTreeHelper.GetParent(p))
                if(p is UIElement element&&element.Visibility!=Visibility.Visible)active=false;
            if(active&&!timer.IsRunning)timer.Start();
            else if(!active&&timer.IsRunning)timer.Stop();
        }
        void WindowChanged(Microsoft.UI.Windowing.AppWindow sender,Microsoft.UI.Windowing.AppWindowChangedEventArgs args)=>Sync();
        void WindowActivated(object sender,WindowActivatedEventArgs args)=>Sync();
        void MotionChanged(Windows.UI.ViewManagement.UISettings sender,object args)=>DispatcherQueue.TryEnqueue(Sync);
        timer.Tick+=(s,e)=>{
            // Some window-state changes do not raise a XAML visibility event.
            // Check native state before performing any visual writes.
            if(!Motion||!(condition?.Invoke()??true)){timer.Stop();return;}
            if(!AppWindow.IsVisible||(AppWindow.Presenter is Microsoft.UI.Windowing.OverlappedPresenter p&&
                p.State==Microsoft.UI.Windowing.OverlappedPresenterState.Minimized)){timer.Stop();return;}
            double t=clock.Elapsed.TotalMilliseconds%period/period;
            foreach(var track in tracks)track(t);
        };
        if(viewportAware)stage.EffectiveViewportChanged+=(s,e)=>{
            var v=e.EffectiveViewport;
            inViewport=v.Width>0&&v.Height>0&&v.Right>0&&v.Bottom>0&&v.X<stage.ActualWidth&&v.Y<stage.ActualHeight;
            Sync();
        };
        stage.Loaded+=(s,e)=>{
            if(loaded)return;loaded=true;inViewport=true;
            for(DependencyObject? p=stage;p!=null;p=VisualTreeHelper.GetParent(p))
                if(p is UIElement element)
                    visibilityTokens.Add((element,element.RegisterPropertyChangedCallback(UIElement.VisibilityProperty,(a,b)=>Sync())));
            SignalStateChanged+=Sync;AppWindow.Changed+=WindowChanged;Activated+=WindowActivated;if(OperatingSystem.IsWindowsVersionAtLeast(10,0,19041))motionSettings.AnimationsEnabledChanged+=MotionChanged;
            Sync();
        };
        stage.Unloaded+=(s,e)=>{
            if(!loaded)return;loaded=false;timer.Stop();
            SignalStateChanged-=Sync;AppWindow.Changed-=WindowChanged;Activated-=WindowActivated;if(OperatingSystem.IsWindowsVersionAtLeast(10,0,19041))motionSettings.AnimationsEnabledChanged-=MotionChanged;
            foreach(var entry in visibilityTokens)entry.Element.UnregisterPropertyChangedCallback(UIElement.VisibilityProperty,entry.Token);
            visibilityTokens.Clear();
        };
    }

    // Directional device-to-device illustration. Preview time is never used as transfer progress.
    private FrameworkElement CreateOrbit(double size,bool animate=true,string? shapeOverride=null,Func<bool>? condition=null)
        =>CreateTransferSignal(size,shapeOverride??SignalShape,animate,true,condition);
    private FrameworkElement CreateTransferSignal(double size,string shape,bool animate,bool incoming,Func<bool>? condition=null,Action<Action<double>>? bindProgress=null,bool ready=false){
        var stage=new Canvas{Width=size,Height=size*.64,HorizontalAlignment=HorizontalAlignment.Center,VerticalAlignment=VerticalAlignment.Center,IsHitTestVisible=false};
        double U(double v)=>v*size;
        var ink=Tone("secondary");var accent=Tone("accent");var fill=AccentFill();
        void Place(FrameworkElement e,double x,double y){Canvas.SetLeft(e,U(x));Canvas.SetTop(e,U(y));stage.Children.Add(e);}
        Border Block(double x,double y,double w,double h,double radius,Brush? bg=null,Brush? stroke=null,double opacity=1){
            var e=new Border{Width=U(w),Height=U(h),CornerRadius=new CornerRadius(U(radius)),Background=bg,BorderBrush=stroke,BorderThickness=stroke==null?new Thickness(0):new Thickness(Math.Max(1,U(.007))),Opacity=opacity};
            Place(e,x,y);return e;
        }
        void Line(double x1,double y1,double x2,double y2,Brush color,double alpha=.45,double weight=.008){
            var e=new Microsoft.UI.Xaml.Shapes.Line{X1=U(x1),Y1=U(y1),X2=U(x2),Y2=U(y2),Stroke=color,StrokeThickness=Math.Max(1,U(weight)),Opacity=alpha,StrokeStartLineCap=PenLineCap.Round,StrokeEndLineCap=PenLineCap.Round};stage.Children.Add(e);
        }
        // The endpoints identify the source and destination without implying a relay server.
        double phoneX=incoming?.055:.775,pcX=incoming?.73:.035;
        Block(phoneX,.175,.17,.29,.032,Tone("raised"),ink);
        Block(phoneX+.026,.207,.118,.213,.014,Tone("sunken"));
        Block(phoneX+.061,.437,.048,.009,.004,ink);
        Block(pcX,.209,.235,.183,.023,Tone("raised"),ink);
        Block(pcX+.023,.232,.189,.131,.010,Tone("sunken"));
        Line(pcX+.1175,.393,pcX+.1175,.431,ink,.8);
        Line(pcX+.053,.433,pcX+.182,.433,ink,.8);
        double left=incoming?.25:.29,right=incoming?.70:.75;
        int lanes=shape=="Tunnel"?3:shape=="Handshake"?2:1;
        int count=shape=="Minimal"?1:shape=="Tunnel"?6:shape=="Stack"?3:shape=="Handshake"?2:4;
        double Y(double u,int lane)=>shape switch{
            "Bridge"=>.32-.115*Math.Sin(Math.PI*u),
            "Stack"=>.32+.065*Math.Sin(2*Math.PI*u),
            "Tunnel"=>.32+(lane-1)*.072,
            "Handshake"=>.32+(lane==0?-1:1)*.066*Math.Sin(Math.PI*u),
            _=>.32
        };
        for(int lane=0;lane<lanes;lane++){
            var path=new Microsoft.UI.Xaml.Shapes.Polyline{Stroke=accent,Opacity=shape=="Minimal"?.25:.33,StrokeThickness=Math.Max(1,U(.007)),StrokeLineJoin=PenLineJoin.Round,StrokeStartLineCap=PenLineCap.Round,StrokeEndLineCap=PenLineCap.Round};
            for(int i=0;i<=48;i++){double t=i/48d;path.Points.Add(new Windows.Foundation.Point(U(left+(right-left)*t),U(Y(t,lane))));}stage.Children.Add(path);
        }
        if(shape=="Stack"){
            // Discrete file outlines communicate a sequence of files, not a network intermediary.
            for(int i=0;i<3;i++)Block(.445+i*.027,.19+i*.024,.09,.12,.014,Tone("surface"),ink,.28+i*.15);
        }else if(shape=="Bridge"){
            Line(.37,.25,.37,.385,ink,.28);Line(.61,.25,.61,.385,ink,.28);
        }else if(shape=="Tunnel"){
            for(int i=0;i<3;i++)Line(.35+i*.14,.215,.35+i*.14,.425,ink,.18);
        }else if(shape=="Handshake"){
            Block(.47,.29,.06,.06,.018,Tone("raised"),accent,.75);
        }
        var packets=new List<(Border Item,CompositeTransform Transform,int Lane,int Index)>();
        for(int i=0;i<count;i++){
            double w=shape=="Tunnel"?.049:shape=="Minimal"?.05:.065,h=shape=="Tunnel"?.021:.046;
            var transform=new CompositeTransform();
            var packet=Block(0,0,w,h,.009,fill);packet.RenderTransform=transform;
            packets.Add((packet,transform,i%lanes,i));
        }
        void Draw(double progress,bool measured){
            bool active=progress>=0;
            foreach(var item in packets){
                double offset=item.Index/(double)count;
                double u=measured?Math.Clamp(progress-offset*.33,0,1):((Math.Max(0,progress)+offset)%1);
                if(!active)u=.2+offset*.62;
                // Preserve the visible left-to-right source/destination mapping for both directions.
                double x=left+(right-left)*u,y=Y(u,item.Lane);
                item.Transform.TranslateX=U(x)-item.Item.Width/2;
                item.Transform.TranslateY=U(y)-item.Item.Height/2;
                item.Item.Opacity=!active?.36:measured?(.55+.45*Math.Sin(Math.PI*u)):Math.Min(1,.22+4*Math.Sin(Math.PI*u))*(ready?.68:1);
            }
        }
        Draw(-1,false);
        if(bindProgress!=null)bindProgress(value=>Draw(Motion?value:-1,true));
        else if(animate){
            string style=AnimationStyle;double period=style=="Minimal"?4000:style=="Settle"?2600:style=="Snap"?1650:2200;
            var tracks=new List<Action<double>>{t=>Draw(t,false)};
            BindSignalMotion(stage,true,style,ready?period*1.35:period,tracks,condition:condition);
        }
        return stage;
    }
    private FrameworkElement CreateDiscoveryEmpty(){
        var panel=new StackPanel{Spacing=7,Padding=new Thickness(12,12,12,10)};
        panel.Children.Add(CreateOrbit(64,condition:()=>scanning&&!busy));
        discoveryHeading=Text(scanning?"Searching nearby":"No devices nearby",14,true);discoveryHeading.TextAlignment=TextAlignment.Center;panel.Children.Add(discoveryHeading);
        var hint=Text("Open SendNear on another device on the same Wi-Fi.",12);hint.TextAlignment=TextAlignment.Center;panel.Children.Add(hint);return panel;
    }
    // Approved monochrome request symbol, uniform geometry, no decorative orbit.
    private FrameworkElement RequestMark(double size,ContentDialog? owner=null){
        return new Image{Width=size*.76,Height=size*.76,Stretch=Stretch.Uniform,
            HorizontalAlignment=HorizontalAlignment.Center,VerticalAlignment=VerticalAlignment.Center,
            Source=new Microsoft.UI.Xaml.Media.Imaging.SvgImageSource(
                new Uri("ms-appx:///Assets/request-mark-"+(Shell.ActualTheme==ElementTheme.Dark?"light":"dark")+".svg"))};
    }
    private FrameworkElement IncomingRequestContent(JsonObject offer,ContentDialog owner){
        var box=new StackPanel{Spacing=12,MinWidth=260,MaxWidth=440};
        var visual=new Grid{Height=110};
        visual.Children.Add(new Border{Background=Tone("sunken"),CornerRadius=new CornerRadius(14)});
        visual.Children.Add(RequestMark(96,owner));box.Children.Add(visual);
        int count=offer["count"]?.GetValue<int>()??0;
        double bytes=offer["bytes"]?.GetValue<long>()??0;
        string[] units={"B","KiB","MiB","GiB"};int unit=0;
        while(bytes>=1024&&unit<units.Length-1){bytes/=1024;unit++;}
        var summary=Text(count+(count==1?" file":" files")+" · "+bytes.ToString("0.##")+" "+units[unit],19,true);
        summary.FontSize=24;summary.FontFamily=new FontFamily("ms-appx:///Assets/Fonts/SpaceGrotesk.ttf#Space Grotesk");summary.TextAlignment=TextAlignment.Center;box.Children.Add(summary);
        box.Children.Add(new Border{Height=1,Background=Tone("line"),Margin=new Thickness(0,2,0,0)});
        var caption=Text("Match the security code on both devices.",12);caption.TextAlignment=TextAlignment.Center;
        box.Children.Add(caption);
        var code=Text(offer["code"]?.ToString()??"",12);
        code.Foreground=Tone("ink");code.TextAlignment=TextAlignment.Center;code.IsTextSelectionEnabled=true;code.CharacterSpacing=0;
        code.FontFamily=new FontFamily("ms-appx:///Assets/Fonts/IBMPlexMono.ttf#IBM Plex Mono");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(code,"Security code: "+code.Text);
        box.Children.Add(code);
        return box;
    }
    private void SetPendingApproval(bool pending){
        if(pending){
            ApprovalMarkHost.Visibility=Visibility.Visible;
            if(ApprovalMarkHost.Child==null)ApprovalMarkHost.Child=RequestMark(38);
        }else{
            ApprovalMarkHost.Visibility=Visibility.Collapsed;
            ApprovalMarkHost.Child=null;
        }
    }
    private async Task ShowOffer(JsonArray offers,bool local=false){
        foreach(var item in offers){
            if(item is not JsonObject offer)continue;string token=offer["session"]!.GetValue<string>();
            if(seenOffers.Contains(token))continue;if(seenOffers.Count>=64)seenOffers.Clear();seenOffers.Add(token);
            offerDialog=true;
            try{
                if(local&&offer["direct"]?.GetValue<bool>()==true&&qrReceivePeer!=""&&offer["sender"]?.GetValue<string>()==qrReceivePeer&&offer["bytes"]?.GetValue<long>() is long size&&size>=0&&size<=1073741824L){qrReceivePeer="";await ReceiveOffer(offer,false,true);return;}if(QuickEligible(offer)){await ReceiveOffer(offer,true);return;}FeedbackEvent("incoming",token,"Incoming transfer",offer["count"]+" file(s) from "+offer["name"]);ShowWindow();
                var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Receive from "+offer["name"]+"?",PrimaryButtonText="Accept",CloseButtonText="Decline"};
                dialog.Content=IncomingRequestContent(offer,dialog);
                var outgoing=local&&CanExchange(offer)?(JsonObject)Destination()!.DeepClone():null;
                if(outgoing!=null){
                    dialog.SecondaryButtonText="Accept and send";
                    if(dialog.Content is StackPanel content)
                        content.Children.Add(Text("Optional: also send your current selection to "+DeviceLabel(outgoing)+". Review both actions before starting.",12));
                }
                dialog.Resources["ContentDialogMaxWidth"]=460d;
                dialog.Resources["ContentDialogMinWidth"]=Math.Min(360d,Math.Max(260d,Shell.ActualWidth-48));
                dialog.DefaultButton=ContentDialogButton.None;
                var declineStyle=new Style(typeof(Button));declineStyle.Setters.Add(new Setter(Control.BackgroundProperty,Tone("raised")));declineStyle.Setters.Add(new Setter(Control.ForegroundProperty,Tone("ink")));declineStyle.Setters.Add(new Setter(Control.BorderBrushProperty,Tone("line")));declineStyle.Setters.Add(new Setter(Control.CornerRadiusProperty,new CornerRadius(10)));declineStyle.Setters.Add(new Setter(FrameworkElement.MinHeightProperty,44d));dialog.CloseButtonStyle=declineStyle;
                var acceptStyle=new Style(typeof(Button));acceptStyle.Setters.Add(new Setter(Control.BackgroundProperty,AccentFill()));acceptStyle.Setters.Add(new Setter(Control.ForegroundProperty,Tone("accentInk")));acceptStyle.Setters.Add(new Setter(Control.CornerRadiusProperty,new CornerRadius(10)));acceptStyle.Setters.Add(new Setter(FrameworkElement.MinHeightProperty,44d));dialog.PrimaryButtonStyle=acceptStyle;
                incomingDialog=dialog;incomingToken=token;incomingLocal=local;var answer=await ShowStyled(dialog);incomingDialog=null;incomingToken="";incomingLocal=false;if(answer==ContentDialogResult.Primary)await ReceiveOffer(offer,false);else if(answer==ContentDialogResult.Secondary&&outgoing!=null){await ConfirmExchange(offer,outgoing);}else{feedback?.Cancel("incoming",token);while(presenceUpdating)await Task.Delay(20);try{await Task.Run(()=>Request(new(){["op"]="offer_decline",["offer"]=offer.DeepClone()}));}catch{}}
            }finally{offerDialog=false;}return;
        }
    }
    private string VerifiedSendRoute(JsonObject dev){
        var routes=dev["addresses"]!.AsArray();
        if(routes.Count==0)throw new IOException("No local address for this device. Scan again.");
        if(dev["control"]?.GetValue<bool>()!=true)return routes[0]!.GetValue<string>();
        var probe=Request(new(){["op"]="device_probe",["card"]=dev["card"]!.DeepClone(),["addresses"]=routes.DeepClone()});
        string route=Field(probe,"address");
        if(!Flag(probe,"connected")||!routes.Any(a=>a?.GetValue<string>()==route))
            throw new IOException("Device is not reachable with the expected identity. Open SendNear on the other device and scan again, or use its local address.");
        return route;
    }
    private async Task ChooseDevice(JsonObject dev,string? queueId=null){
        if(busy||offerDialog)return;if(files.Count==0){Status.Text="Choose files first.";return;}
        var a=new JsonArray();foreach(var f in files)a.Add(new JsonObject{["path"]=f.Path,["name"]=f.Name});
        string name=dev["name"]!.GetValue<string>(),publicCard=dev["card"]!.GetValue<string>();
        string key=Guid.NewGuid().ToString("N"),summary=files.Count==1?files[0].Name:files.Count+" files";bool sent=false;transferCancelable=true;receivingTransfer=false;transferPeer=name;cancelRequested=false;
        await Work(()=>{
            string target=VerifiedSendRoute(dev);
            var prepared=Request(new(){["op"]="offer_prepare",["card"]=publicCard,["files"]=a.DeepClone()});
            DispatcherQueue.TryEnqueue(()=>{Status.Text="Waiting for "+name+" to accept.\nSecurity code: "+prepared["code"];});
            var offer=new JsonObject{["op"]="offer_send",["card"]=publicCard,["address"]=target,["name"]=alias,["session"]=prepared["session"]!.GetValue<string>(),["files"]=a,["direct"]=dev["control"]?.GetValue<bool>()==true};
            var r=Request(queueId==null?offer:new JsonObject{["op"]="queue_run",["id"]=queueId,["request_json"]=offer.ToJsonString()});
            sent=true;foreach(var file in files)ReleaseText(file.Path);files.Clear();return "Sent "+r["count"]+" file(s) · verified";
        });
        transferCancelable=false;CancelButton.Visibility=Visibility.Collapsed;if(sent)FeedbackEvent("sent",key,"Files sent",summary+" to "+name);else FeedbackEvent("failed",key,cancelRequested?"Transfer cancelled":"Transfer failed",summary+" to "+name+" - "+Status.Text,("Retry","retry",dev["id"]!.GetValue<string>()));
    }
    private async Task LegacyChooseDevice(JsonObject dev){
        if(busy||scanning)return;
        string id=dev["id"]!.GetValue<string>(),name=dev["name"]!.GetValue<string>(),publicCard=dev["card"]!.GetValue<string>();
        if(id==peer){Status.Text="Selected "+name;if(page=="Send"&&files.Count>0)await Transfer(true);return;}
        if(peer!=""){Status.Text="Forget your existing trusted device in Settings first.";return;}
        var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Verify "+name,Content=Text("On the other device, open Settings and check that its identity matches exactly:\n\n"+id+"\n\nThen select this PC on that device and verify its identity too. Never trust a name alone."),PrimaryButtonText="Trust device",CloseButtonText="Cancel"};
        if(await ShowStyled(dialog)==ContentDialogResult.Primary)await Work(()=>{peer=Request(new(){["op"]="pair",["card"]=publicCard})["peer"]!.GetValue<string>();return name+" trusted. Confirm this PC on the other device too.";});
    }
    private async Task Work(Func<string> job){if(busy)return;activeTransferId=null;ResetRate();railDismissed=false;railSignalProgress=-1;busy=true;ProgressDetail.Text="";Status.Text="Preparing…";BusyBar.IsIndeterminate=true;BusyBar.Value=0;BusyBar.Visibility=Visibility.Visible;TransferPanel.Visibility=Visibility.Visible;TransferHeading.Text=transferCancelable?(receivingTransfer?"Receiving from ":"Sending to ")+transferPeer:"Preparing";TransferPercent.Text="";Status.Visibility=receivingTransfer?Visibility.Collapsed:Visibility.Visible;Render();while(presenceUpdating)await Task.Delay(20);try{Status.Text=await Task.Run(job);}catch(Exception ex){Status.Text=ex.Message=="Transfer cancelled"?"Transfer cancelled. Your selection is preserved.":"Error: "+ex.Message;}finally{busy=false;receivingTransfer=false;transferPeer="";SetPendingApproval(false);CancelButton.Visibility=Visibility.Collapsed;BusyBar.Visibility=Visibility.Collapsed;TransferPanel.Visibility=Visibility.Collapsed;Status.Visibility=Visibility.Visible;ProgressDetail.Text="";Render();}}
    private void SaveForm(){if(address!=null){endpoint=address.Text.Trim();listener=listen?.IsOn??false;}address=null;listen=null;}
    private bool Dark=>Shell.ActualTheme==ElementTheme.Dark;
    private bool GradientAccent=>Pref("gradient-accent","true")=="true";
    private static uint Rgb(Windows.UI.Color c)=>(uint)c.R<<16|(uint)c.G<<8|c.B;
    private static Windows.UI.Color ColorOf(uint c)=>Windows.UI.Color.FromArgb(255,(byte)(c>>16),(byte)(c>>8),(byte)c);
    private Brush AccentBrush(uint color,uint ink,bool enabled){
        if(!enabled)return new SolidColorBrush(ColorOf(color));
        uint edge=CustomPalette.GradientEnd(color,ink);
        var b=new LinearGradientBrush{StartPoint=new Windows.Foundation.Point(0,0),EndPoint=new Windows.Foundation.Point(1,1)};
        b.GradientStops.Add(new GradientStop{Offset=0,Color=ColorOf(color)});b.GradientStops.Add(new GradientStop{Offset=1,Color=ColorOf(edge)});return b;
    }
    private Brush AccentFill()=>AccentBrush(Rgb(Tone("accent").Color),Rgb(Tone("accentInk").Color),GradientAccent);
    [StructLayout(LayoutKind.Sequential)] private struct SamplePoint{public int X,Y;}
    [DllImport("user32.dll")] private static extern bool GetCursorPos(out SamplePoint p);
    [DllImport("user32.dll")] private static extern IntPtr GetDC(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern int ReleaseDC(IntPtr hwnd,IntPtr dc);
    [DllImport("gdi32.dll")] private static extern uint GetPixel(IntPtr dc,int x,int y);
    private static Windows.UI.Color SampleCursor(){
        if(!GetCursorPos(out var p))throw new IOException("Cursor unavailable");
        var dc=GetDC(IntPtr.Zero);if(dc==IntPtr.Zero)throw new IOException("Screen color unavailable");
        try{uint v=GetPixel(dc,p.X,p.Y);if(v==0xffffffff)throw new IOException("This surface cannot be sampled");return Windows.UI.Color.FromArgb(255,(byte)v,(byte)(v>>8),(byte)(v>>16));}finally{ReleaseDC(IntPtr.Zero,dc);}
    }
    private readonly Dictionary<uint,SolidColorBrush> toneCache=new();
    private SolidColorBrush Tone(string key){
        uint rgb=(Dark,key) switch {
            (false,"surface")=>0xf2f0ea,(true,"surface")=>OfficialDark.Surface,
            (false,"raised")=>0xfaf9f5,(true,"raised")=>OfficialDark.Raised,
            (false,"sunken")=>0xe8e5dd,(true,"sunken")=>OfficialDark.Sunken,
            (false,"line")=>0xdcd7cc,(true,"line")=>OfficialDark.Line,
            (false,"ink")=>0x1a1917,(true,"ink")=>OfficialDark.Ink,
            (false,"secondary")=>0x5b564d,(true,"secondary")=>OfficialDark.Secondary,
            (false,"muted")=>0x6f6759,(true,"muted")=>OfficialDark.Muted,
            (false,"accent")=>0xc0451d,(true,"accent")=>0xff7a45,
            (false,"accentInk")=>0xfff7f3,(true,"accentInk")=>0x24110a,
            (false,"accentSoft")=>0xf2e0d6,(true,"accentSoft")=>0x2c1d15,
            (false,"ok")=>0x3f6b3c,(true,"ok")=>0x86b06d,_=>0x808080};
        if(Dark&&oled)rgb=key switch{"surface"=>0x000000,"raised"=>0x0b0b0b,"sunken"=>0x141414,"line"=>0x303030,_=>rgb};
        if(accentChoice!="Ember")rgb=(accentChoice,Dark,key) switch{
            ("Ocean",false,"accent")=>0x075985,("Ocean",true,"accent")=>0x7dd3fc,("Ocean",false,"accentSoft")=>0xdceef8,("Ocean",true,"accentSoft")=>0x142f40,
            ("Forest",false,"accent")=>0x27653c,("Forest",true,"accent")=>0x86d7a3,("Forest",false,"accentSoft")=>0xe1eddf,("Forest",true,"accentSoft")=>0x183324,
            ("Slate",false,"accent")=>0x3d485b,("Slate",true,"accent")=>OfficialDark.Accent,("Slate",false,"accentSoft")=>0xe3e7ee,("Slate",true,"accentSoft")=>OfficialDark.AccentSoft,
            (_ ,true,"accentInk")=>OfficialDark.AccentInk,(_,false,"accentInk")=>0xffffff,_=>rgb};
        if(accentChoice=="Custom"){uint custom=CustomPalette.Accent(customAccent,Dark);rgb=key switch{"accent"=>custom,"accentInk"=>CustomPalette.Ink(custom),"accentSoft"=>CustomPalette.Mix(Dark?OfficialDark.Raised:0xf2f0eau,custom,.16),_=>rgb};}
        if(!toneCache.TryGetValue(rgb,out var brush)){brush=new SolidColorBrush(ColorOf(rgb));toneCache[rgb]=brush;}return brush;
    }
    private TextBlock Text(string s,double size=14,bool bold=false)=>new(){Text=L(s),FontSize=size,Foreground=Tone(size<=12?"secondary":"ink"),FontFamily=new FontFamily("ms-appx:///Assets/Fonts/IBMPlexSans.ttf#IBM Plex Sans"),TextWrapping=TextWrapping.Wrap,FontWeight=bold?Microsoft.UI.Text.FontWeights.SemiBold:Microsoft.UI.Text.FontWeights.Normal};
    private TextBlock Micro(string s){var t=Text(s.ToUpperInvariant(),11,true);t.CharacterSpacing=160;t.FontFamily=new FontFamily("ms-appx:///Assets/Fonts/SpaceGrotesk.ttf#Space Grotesk");t.Foreground=Tone("muted");return t;}
    private readonly Windows.UI.ViewManagement.UISettings motionSettings=new();
    private bool Motion=>animations&&AnimationStyle!="Disabled"&&motionSettings.AnimationsEnabled;
    private Microsoft.UI.Xaml.Media.Animation.Storyboard? transition;
    private FrameworkElement? transitionView;
    private void Enter(FrameworkElement view){
        transition?.Stop();if(transitionView!=null){transitionView.Opacity=1;transitionView.RenderTransform=null;}transition=null;transitionView=null;view.Opacity=1;view.RenderTransform=null;if(!Motion)return;
        string style=AnimationStyle;int ms=style switch{"Minimal"=>110,"Snap"=>180,"Fade"=>220,"Settle"=>280,_=>240};
        var a=new Microsoft.UI.Xaml.Media.Animation.Storyboard();transition=a;transitionView=view;
        var t=new CompositeTransform();view.RenderTransform=t;view.RenderTransformOrigin=new Windows.Foundation.Point(.5,.5);
        void Track(DependencyObject target,string prop,params (double At,double Value)[] points){
            var anim=new Microsoft.UI.Xaml.Media.Animation.DoubleAnimationUsingKeyFrames{Duration=new Duration(TimeSpan.FromMilliseconds(ms)),EnableDependentAnimation=true};
            foreach(var point in points)anim.KeyFrames.Add(new Microsoft.UI.Xaml.Media.Animation.EasingDoubleKeyFrame{KeyTime=Microsoft.UI.Xaml.Media.Animation.KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(ms*point.At)),Value=point.Value,EasingFunction=new Microsoft.UI.Xaml.Media.Animation.CubicEase{EasingMode=Microsoft.UI.Xaml.Media.Animation.EasingMode.EaseOut}});
            Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTarget(anim,target);Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTargetProperty(anim,prop);a.Children.Add(anim);
        }
        switch(style){
            case "Snap":Track(t,"TranslateX",(0,8),(1,0));Track(view,"Opacity",(0,.84),(1,1));break;
            case "Fade":Track(view,"Opacity",(0,.68),(1,1));break;
            case "Settle":Track(t,"ScaleX",(0,.98),(1,1));Track(t,"ScaleY",(0,.98),(1,1));Track(view,"Opacity",(0,.86),(1,1));break;
            case "Minimal":Track(view,"Opacity",(0,.90),(1,1));break;
            default:Track(t,"TranslateY",(0,12),(.65,2),(1,0));Track(view,"Opacity",(0,.74),(.65,.97),(1,1));break;
        }
        a.Completed+=(s,e)=>{if(transition==a){view.Opacity=1;view.RenderTransform=null;transition=null;transitionView=null;}};a.Begin();
    }

    private string selectedDeviceId="";

    private readonly Dictionary<string,JsonObject> observedDevices=new();
    private readonly Dictionary<string,JsonObject> favorites=new();
    private bool favoritesOnly, animations=true;
    private static readonly string[] MotionStyles={"Fluid","Snap","Fade","Settle","Minimal","Disabled"};
    private string AnimationStyle=>Pref("animation-style","Fluid") switch{
        "Fluid" or "Snap" or "Fade" or "Settle" or "Minimal" or "Disabled"=>Pref("animation-style","Fluid"),
        "Glitch"=>"Snap","Flicker"=>"Fade","Pulse"=>"Settle",_=>"Fluid"
    };
    private string MotionDescription=>!animations?"Interface animations are off.":!motionSettings.AnimationsEnabled?"Windows reduced motion is enabled.":AnimationStyle switch{
        "Snap"=>"A quick horizontal transition.",
        "Fade"=>"A quiet opacity transition.",
        "Settle"=>"A gentle scale transition.",
        "Minimal"=>"A brief fade with less signal movement.",
        "Disabled"=>"No interface or signal animation.",
        _=>"A soft upward transition and fade."
    };
    private void AddMotionPreview(){
        var example=new StackPanel{Spacing=6,HorizontalAlignment=HorizontalAlignment.Center};
        example.Children.Add(CreateOrbit(108));
        var title=Text("Motion preview",14,true);title.TextAlignment=TextAlignment.Center;example.Children.Add(title);
        var frame=new Border{Background=Tone("surface"),BorderBrush=Tone("line"),BorderThickness=new Thickness(1),CornerRadius=new CornerRadius(10),Padding=new Thickness(14),Child=example};
        Add(frame);Add(Text(MotionDescription,12));
        var replay=Button("Replay animation",(sender,args)=>Enter(example));replay.IsEnabled=!busy&&Motion;Add(replay);
        example.Loaded+=(sender,args)=>{if(Motion)Enter(example);};
    }
    private static readonly string[] SignalShapes={"Flow","Bridge","Stack","Tunnel","Handshake","Minimal"};
    private static readonly string[] SignalDescriptions={"File packets travel directly between devices.","A curved path links the source and destination.","A sequence of files moves between devices.","Parallel lanes illustrate a stream of file data.","Two paths illustrate a device connection.","A single packet on a quiet, direct path."};
    private string SignalShape=>Pref("signal-shape","Flow") switch {
        "Flow" or "Bridge" or "Stack" or "Tunnel" or "Handshake" or "Minimal"=>Pref("signal-shape","Flow"),
        "Halo"=>"Bridge","Prism"=>"Stack","Bloom"=>"Handshake","Flux"=>"Tunnel",_=>"Flow"
    };
    private async Task ChooseSignalShape(){
        if(busy||offerDialog||pickerOpen)return;offerDialog=true;
        try{
            var box=new StackPanel{Spacing=12};var preview=new Grid{Height=166,HorizontalAlignment=HorizontalAlignment.Stretch};
            var caption=Text("",13);caption.TextAlignment=TextAlignment.Center;
            var picker=new ComboBox{Header="Signal shape",ItemsSource=SignalShapes,HorizontalAlignment=HorizontalAlignment.Stretch,SelectedIndex=Array.IndexOf(SignalShapes,SignalShape)};
            void Refresh(){int index=Math.Max(0,picker.SelectedIndex);preview.Children.Clear();preview.Children.Add(CreateOrbit(242,true,SignalShapes[index]));caption.Text=SignalDescriptions[index];}
            picker.SelectionChanged+=(s,e)=>Refresh();box.Children.Add(preview);box.Children.Add(caption);box.Children.Add(picker);box.Children.Add(Text("Preview only. Your selected style follows the accent and motion settings. Save to apply.",12));Refresh();
            var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Signal animation",Content=box,PrimaryButtonText="Save",CloseButtonText="Cancel"};
            if(await ShowStyled(dialog)==ContentDialogResult.Primary){SetPref("signal-shape",SignalShapes[Math.Max(0,picker.SelectedIndex)]);Render();}
        }catch(Exception ex){Status.Text=ex.Message;}finally{offerDialog=false;}
    }
    private string FavoritesPath=>Path.Combine(root,"favorites.json");
    private void LoadFavorites(){
        try{if(!File.Exists(FavoritesPath))return;foreach(var d in JsonNode.Parse(File.ReadAllText(FavoritesPath))!.AsArray().OfType<JsonObject>().Take(32)){
            string id=d["id"]?.GetValue<string>()??"";if(id.Length==64&&id.All(Uri.IsHexDigit))favorites[id]=d;
        }}catch(Exception ex){Status.Text="Favorites could not be loaded: "+ex.Message;favorites.Clear();}
    }
    private void ToggleFavorite(string id,JsonObject device){
        var next=new Dictionary<string,JsonObject>(favorites);
        if(!next.Remove(id)){if(next.Count>=32)throw new IOException("Maximum 32 favorites");next[id]=new JsonObject{["id"]=id,["name"]=device["name"]?.GetValue<string>()??"Device",["platform"]=device["platform"]?.GetValue<string>()??"unknown"};}
        var data=new JsonArray();foreach(var d in next.Values)data.Add(d.DeepClone());
        AtomicPreferences.Write(FavoritesPath,data.ToJsonString());
        favorites.Clear();foreach(var entry in next)favorites.Add(entry.Key,entry.Value);
        if(!favorites.ContainsKey(id)&&CurrentDevice(id)==null)observedDevices.Remove(id);renderedDevices="";PopulateDevices();
    }
    // A lossless 8x8 grid of hexadecimal nibbles; each tile encodes four bits.
    // The same mapping and bit order are used on Android. Visual comparison is supplemental.
    private FrameworkElement IdentityMosaic(string id){
        if(id.Length!=64||!id.All(Uri.IsHexDigit))return Text("Fingerprint unavailable",12);
        var canvas=new Canvas{Width=184,Height=184,HorizontalAlignment=HorizontalAlignment.Center};
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(canvas,"Visual fingerprint; compare the full text as well");
        for(int i=0;i<64;i++){
            int value=Convert.ToInt32(id[i].ToString(),16);
            for(int bit=0;bit<4;bit++){
                var dot=new Microsoft.UI.Xaml.Shapes.Rectangle{Width=8,Height=8,RadiusX=2,RadiusY=2,Fill=Tone((value&(8>>bit))!=0?"ink":"line")};
                Canvas.SetLeft(dot,2+i%8*23+bit%2*10);Canvas.SetTop(dot,2+i/8*23+bit/2*10);canvas.Children.Add(dot);
            }
        }
        return new Border{Padding=new Thickness(12),CornerRadius=new CornerRadius(8),Background=Tone("sunken"),HorizontalAlignment=HorizontalAlignment.Center,Child=canvas};
    }
    private async Task PeerDetails(string id){
        if(busy||offerDialog||pickerOpen||!observedDevices.TryGetValue(id,out var remembered))return;
        offerDialog=true;try{
            var live=CurrentDevice(id);var device=live??remembered;var name=device["name"]?.GetValue<string>()??"Device";
            var content=new StackPanel{Spacing=10};content.Children.Add(Text(live==null?"Offline":nearby.OfType<JsonObject>().Any(x=>x["id"]?.GetValue<string>()==id)?"Detected on local network":"Manual route; verify on send",13,true));
            content.Children.Add(Text("Platform: "+(device["platform"]?.GetValue<string>()??"unknown")));
            content.Children.Add(Text("Address: "+(live?["addresses"] is JsonArray addresses?string.Join(", ",addresses.Select(x=>x?.GetValue<string>())):"Not currently available")));
            content.Children.Add(Text("Security fingerprint",12,true));content.Children.Add(IdentityMosaic(id));var identity=Text(id,13);identity.IsTextSelectionEnabled=true;content.Children.Add(identity);
            content.Children.Add(Text("Compare the entire fingerprint with Security details on the other device. Discovery and favorites do not establish trust. Transfers require approval.",12));
            content.Children.Add(Button("Copy fingerprint",(s,e)=>{var data=new DataPackage();data.SetText(id);Clipboard.SetContent(data);Status.Text="Fingerprint copied";}));
            var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title=name,Content=content,PrimaryButtonText=favorites.ContainsKey(id)?"Remove favorite":"Add favorite",CloseButtonText="Done"};
            if(await ShowStyled(dialog)==ContentDialogResult.Primary)ToggleFavorite(id,device);
        }catch(Exception ex){Status.Text="Device details: "+ex.Message;}finally{offerDialog=false;}
    }
    private JsonObject? manualDevice;
    private Button? scanButton;
    private FrameworkElement? discoveryEmpty;
    private TextBlock? discoveryHeading;
    private event Action? SignalStateChanged;
    private TextBlock? receiveState,receiveHint;
    private void UpdateReceiveState(){SignalStateChanged?.Invoke();if(page!="Receive"||receiveState==null||receiveHint==null)return;receiveState.Text=busy?"Operation in progress":!visible?"Hidden from nearby devices":presenceReady?"Ready to receive":"Waiting for local network";receiveState.Foreground=Tone(visible&&presenceReady&&!busy?"ink":"muted");receiveHint.Text=L(!visible?"Turn on visibility to receive.":busy?"See transfer status below.":presenceReady?"Choose this PC from SendNear on another PC or phone.":"Check your network connection.");}
    private string DeviceLabel(JsonObject dev){
        string name=Field(dev,"name","Device"),id=Field(dev,"id");
        return id.Length>=8&&observedDevices.Values.Count(d=>string.Equals(Field(d,"name"),name,StringComparison.OrdinalIgnoreCase))>1?name+" · "+id[..8]:name;
    }
    private string renderedDevices="";
    private void RememberDevices(){if(manualDevice!=null)observedDevices[manualDevice["id"]!.GetValue<string>()]=(JsonObject)manualDevice.DeepClone();foreach(var dev in nearby.OfType<JsonObject>())observedDevices[dev["id"]!.GetValue<string>()]=(JsonObject)dev.DeepClone();foreach(var entry in favorites)if(!observedDevices.ContainsKey(entry.Key))observedDevices[entry.Key]=(JsonObject)entry.Value.DeepClone();while(observedDevices.Count>favorites.Count+32){var stale=observedDevices.Keys.FirstOrDefault(k=>!favorites.ContainsKey(k));if(stale==null)break;observedDevices.Remove(stale);}}
    private async void SendSelected(object sender,RoutedEventArgs e){var dev=Destination();if(dev!=null)await ChooseDevice(dev);}
    private async Task ChangePort(){
        if(busy||offerDialog||pickerOpen)return;offerDialog=true;try{
            var input=new TextBox{Header="Local control port (1024-65535)",Text=controlPort.ToString()};
            var d=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Network port",Content=input,PrimaryButtonText="Save",CloseButtonText="Cancel"};
            if(await ShowStyled(d)!=ContentDialogResult.Primary)return;if(!int.TryParse(input.Text,out int port)||port<1024||port>65535){Status.Text="Use port 1024-65535";return;}
            int old=controlPort;
            await Work(()=>{try{if(visible)Request(new(){["op"]="presence_start",["name"]=alias,["port"]=port});SetPref("control-port",port.ToString());controlPort=port;presenceReady=visible;return "Control port updated";}catch{if(visible)try{Request(new(){["op"]="presence_start",["name"]=alias,["port"]=old});presenceReady=true;}catch{presenceReady=false;}throw;}});
        }finally{offerDialog=false;}
    }
    private async Task ManualAddress(){
        if(busy||offerDialog)return;offerDialog=true;try{
            var input=new TextBox{Header="Local IPv4 address and optional port",PlaceholderText="192.168.1.10:45843"};
            var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Connect manually",Content=input,PrimaryButtonText="Find device",CloseButtonText="Cancel"};
            if(await ShowStyled(dialog)!=ContentDialogResult.Primary)return;
            var parts=input.Text.Trim().Split(':');if(parts.Length>2||!System.Net.IPAddress.TryParse(parts[0],out var ip)||ip.AddressFamily!=System.Net.Sockets.AddressFamily.InterNetwork)throw new IOException("Enter a local IPv4 address");int port=45843;if(parts.Length==2&&(!int.TryParse(parts[1],out port)||port<1024||port>65535))throw new IOException("Use port 1024-65535");
            string endpoint=ip+":"+port;while(presenceUpdating)await Task.Delay(20);
            var identity=await Task.Run(()=>Request(new(){["op"]="fetch_identity",["address"]=endpoint}));
            string publicCard=identity["card"]!.GetValue<string>();var inspected=await Task.Run(()=>Request(new(){["op"]="inspect_card",["card"]=publicCard}));string id=inspected["id"]!.GetValue<string>();
            if(id==fingerprint)throw new IOException("This is your own device");
            var confirm=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Verify device",Content=Text("Check this identity on the other device. Transfers still require approval.\n\n"+id),PrimaryButtonText="Use device",CloseButtonText="Cancel"};
            if(await ShowStyled(confirm)!=ContentDialogResult.Primary)return;
            manualDevice=new JsonObject{["name"]="Device "+ip,["id"]=id,["card"]=publicCard,["addresses"]=new JsonArray(JsonValue.Create(endpoint)),["platform"]="unknown",["control"]=true};selectedDeviceId=id;page="Send";Render();
        }catch(Exception ex){Status.Text="Connection error: "+ex.Message;}finally{offerDialog=false;}
    }
    private async Task<ContentDialogResult> ShowStyled(ContentDialog dialog){
        if(dialog.Title is string title)dialog.Title=L(title);dialog.PrimaryButtonText=L(dialog.PrimaryButtonText);dialog.CloseButtonText=L(dialog.CloseButtonText);dialog.SecondaryButtonText=L(dialog.SecondaryButtonText);
        dialog.Background=Tone("raised");dialog.Foreground=Tone("ink");dialog.BorderBrush=Tone("line");
        dialog.BorderThickness=new Thickness(1);dialog.CornerRadius=new CornerRadius(16);
        dialog.FontFamily=new FontFamily("ms-appx:///Assets/Fonts/IBMPlexSans.ttf#IBM Plex Sans");
        dialog.Resources["ContentDialogBackground"]=Tone("raised");
        dialog.Resources["ContentDialogBorderBrush"]=Tone("line");
        dialog.Resources["ContentDialogForeground"]=Tone("ink");
        dialog.Resources["AccentFillColorDefaultBrush"]=AccentFill();
        dialog.Resources["AccentFillColorSecondaryBrush"]=AccentFill();
        dialog.Resources["AccentFillColorTertiaryBrush"]=Tone("accentSoft");
        dialog.Resources["TextOnAccentFillColorPrimaryBrush"]=Tone("accentInk");
        dialog.Resources["ControlCornerRadius"]=new CornerRadius(8);
        return await dialog.ShowAsync();
    }
    private string HiddenHistoryPath=>Path.Combine(root,"hidden-history.json");
    private HashSet<string> ReadHiddenHistory(){
        if(!File.Exists(HiddenHistoryPath))return new(StringComparer.OrdinalIgnoreCase);
        try{return new(System.Text.Json.JsonSerializer.Deserialize<string[]>(File.ReadAllText(HiddenHistoryPath))??Array.Empty<string>(),StringComparer.OrdinalIgnoreCase);}
        catch(Exception ex){throw new IOException("Cannot read history preferences",ex);}
    }
    private void HideHistory(IEnumerable<string> paths){
        var hidden=ReadHiddenHistory();hidden.UnionWith(paths);
        Directory.CreateDirectory(root);AtomicPreferences.Write(HiddenHistoryPath,System.Text.Json.JsonSerializer.Serialize(hidden.OrderBy(x=>x,StringComparer.OrdinalIgnoreCase)));
    }
    private string PublicationIndex=>Path.Combine(root,"published-history.jsonl");
    private void RecordPublished(string path){File.AppendAllText(PublicationIndex,System.Text.Json.JsonSerializer.Serialize(path)+Environment.NewLine);}
    private IEnumerable<string> IndexedReceived(){if(!File.Exists(PublicationIndex))yield break;foreach(string line in File.ReadLines(PublicationIndex)){string? path=null;try{path=System.Text.Json.JsonSerializer.Deserialize<string>(line);}catch{}if(path!=null&&Path.IsPathFullyQualified(path)&&File.Exists(path))yield return path;}}
    private string[] ReceivedPaths(){
        var hidden=ReadHiddenHistory();
        return receiveLocations.Concat(new[]{ReceiveDirectory,DefaultReceiveDirectory,Path.Combine(root,"received")}).Distinct(StringComparer.OrdinalIgnoreCase).Where(Directory.Exists)
            .SelectMany(dir=>Directory.EnumerateDirectories(dir).Where(p=>System.Text.RegularExpressions.Regex.IsMatch(Path.GetFileName(p),"^[a-f0-9]{32}$")&&(File.GetAttributes(p)&System.IO.FileAttributes.ReparsePoint)==0)
                .SelectMany(p=>Directory.EnumerateFiles(p, "*", new EnumerationOptions{RecurseSubdirectories=true,AttributesToSkip=System.IO.FileAttributes.ReparsePoint,IgnoreInaccessible=true}))).Concat(IndexedReceived()).Distinct(StringComparer.OrdinalIgnoreCase)
            .Where(p=>!Path.GetFileName(p).StartsWith(".")&&(File.GetAttributes(p)&System.IO.FileAttributes.ReparsePoint)==0&&!hidden.Contains(p))
            .OrderByDescending(File.GetLastWriteTimeUtc).ToArray();
    }
    private void OpenReceivedFolder(string? file=null){
        try{
            if(file==null){Directory.CreateDirectory(ReceiveDirectory);System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(ReceiveDirectory){UseShellExecute=true});}
            else{if(!File.Exists(file))throw new IOException("File no longer exists");System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("explorer.exe"){UseShellExecute=true,Arguments="/select,\""+file+"\""});}
        }catch(Exception ex){Status.Text="Cannot open folder: "+ex.Message;}
    }
    private async Task HistoryAction(string file,string action){
        try{
            if(action=="Send to Android"||action=="Send again"){
                if(busy||offerDialog||pickerOpen)return;
                if(!File.Exists(file)||(File.GetAttributes(file)&System.IO.FileAttributes.ReparsePoint)!=0)throw new IOException("Package is no longer available");
                var selected=await StorageFile.GetFileFromPathAsync(file);
                if(busy||offerDialog||pickerOpen)return;
                page="Send";selectedDeviceId="";AddSelectedFiles(new[]{selected});Status.Text="Choose a PC or phone, then select Send.";
            }
            else if(action=="Save a copy"){await Export(file);}
            else if(action=="Open file"){
                if(!File.Exists(file)||(File.GetAttributes(file)&System.IO.FileAttributes.ReparsePoint)!=0)throw new IOException("File no longer available");
                // Never silently execute received programs or scripts.
                if(new[]{".exe",".msi",".msix",".msixbundle",".appx",".appxbundle",".bat",".cmd",".ps1",".com",".scr",".js",".vbs",".lnk",".reg",".apk"}.Contains(Path.GetExtension(file).ToLowerInvariant())){
                    var confirm=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Open downloaded application?",Content=Text("Only open executable files from sources you trust."),PrimaryButtonText="Open",CloseButtonText="Cancel"};
                    if(await ShowStyled(confirm)!=ContentDialogResult.Primary)return;
                }
                var item=await StorageFile.GetFileFromPathAsync(file);if(!await Windows.System.Launcher.LaunchFileAsync(item))throw new IOException("No compatible app is installed");
            }else if(action=="Show in folder")OpenReceivedFolder(file);
            else if(action=="Information"){
                var f=new FileInfo(file);var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="File information",Content=Text(f.Name+"\n"+FileSize(file)+"\n"+f.LastWriteTime.ToString("g")+"\n"+f.DirectoryName),CloseButtonText="Done"};await ShowStyled(dialog);
            }else if(action=="Delete from history"){HideHistory(new[]{file});Render();}
        }catch(Exception ex){Status.Text="History: "+ex.Message;}
    }
    private async Task ClearReceivedHistory(){
        if(busy||offerDialog)return;offerDialog=true;
        try{
            var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Clear received history?",Content=Text("This removes history records only. Saved files will remain."),PrimaryButtonText="Clear",CloseButtonText="Cancel"};
            if(await ShowStyled(dialog)==ContentDialogResult.Primary){HideHistory(ReceivedPaths().Where(p=>!p.StartsWith(Path.Combine(root,"received")+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase)));Render();}
        }catch(Exception ex){Status.Text=ex.Message;}finally{offerDialog=false;}
    }
    private async Task LoadHistoryPage(StackPanel host){
        host.Children.Add(Text("Loading received files…",13));
        try{
            var paths=await Task.Run(ReceivedPaths);
            if(page!="History"||!Body.Children.Contains(host))return;
            host.Children.Clear();var actions=new StackPanel{Orientation=Orientation.Horizontal,Spacing=8};
            actions.Children.Add(Button("Open folder",(s,e)=>OpenReceivedFolder()));var clear=Button("Clear history",async(s,e)=>await ClearReceivedHistory());clear.IsEnabled=paths.Length>0&&!busy;actions.Children.Add(clear);host.Children.Add(actions);
            if(paths.Length==0){host.Children.Add(Text("No received files yet",18,true));host.Children.Add(Text("Files you receive will appear here.",13));return;}
            int shown=0;Button? more=null;
            void Append(){if(more!=null)host.Children.Remove(more);int end=Math.Min(paths.Length,shown+20);for(;shown<end;shown++)host.Children.Add(HistoryRow(paths[shown]));if(shown<paths.Length){more=Button("Show more received files",(s,e)=>Append());host.Children.Add(more);}}
            Append();
        }catch(Exception ex){if(page=="History"&&Body.Children.Contains(host)){host.Children.Clear();host.Children.Add(Text("History unavailable: "+ex.Message,13));}}
    }
    private FrameworkElement HistoryRow(string file){
        var row=new Grid{ColumnSpacing=12,Padding=new Thickness(0,8,0,8)};row.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(52)});row.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});row.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});
        var preview=new Grid{Width=52,Height=52};
        string ext=Path.GetExtension(file).ToLowerInvariant();
        if(ext==".apk"){
            var android=new Canvas{Width=28,Height=28,HorizontalAlignment=HorizontalAlignment.Center,VerticalAlignment=VerticalAlignment.Center};
            var ink=Tone("secondary");
            void Line(double x1,double y1,double x2,double y2){android.Children.Add(new Microsoft.UI.Xaml.Shapes.Line{X1=x1,Y1=y1,X2=x2,Y2=y2,Stroke=ink,StrokeThickness=1.7,StrokeStartLineCap=PenLineCap.Round,StrokeEndLineCap=PenLineCap.Round});}
            var head=new Border{Width=20,Height=13,CornerRadius=new CornerRadius(10,10,3,3),BorderBrush=ink,BorderThickness=new Thickness(1.7)};Canvas.SetLeft(head,4);Canvas.SetTop(head,8);android.Children.Add(head);
            Line(8,9,5,4);Line(20,9,23,4);
            foreach(double x in new[]{10d,17d}){var eye=new Microsoft.UI.Xaml.Shapes.Ellipse{Width=2,Height=2,Fill=ink};Canvas.SetLeft(eye,x);Canvas.SetTop(eye,13);android.Children.Add(eye);}
            preview.Children.Add(android);
        }else preview.Children.Add(new FontIcon{Glyph="\uE7C3",FontSize=24,Foreground=Tone("secondary"),HorizontalAlignment=HorizontalAlignment.Center,VerticalAlignment=VerticalAlignment.Center});
        if(new[]{".png",".jpg",".jpeg",".webp",".gif",".bmp",".heic",".heif",".mp4",".mov",".mkv",".webm"}.Contains(ext)){var image=new Image{Width=52,Height=52,Stretch=Stretch.UniformToFill};preview.Children.Add(image);image.Loaded+=async(s,e)=>await PreviewImage(image,file);}
        var main=new Grid{ColumnSpacing=12};main.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(52)});main.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});
        main.Children.Add(new Border{Width=52,Height=52,CornerRadius=new CornerRadius(10),Background=Tone("sunken"),Child=preview});
        var labels=new StackPanel{Spacing=4,VerticalAlignment=VerticalAlignment.Center};var name=Text(Path.GetFileName(file),14,true);name.MaxLines=1;name.TextTrimming=TextTrimming.CharacterEllipsis;labels.Children.Add(name);labels.Children.Add(Text(File.GetLastWriteTime(file).ToString("g")+"  \u00b7  "+FileSize(file),12));Grid.SetColumn(labels,1);main.Children.Add(labels);
        string primary=ext==".apk"?"Send to Android":"Open file";
        if(ext==".apk")labels.Children.Add(Text("Android package · Send to phone",12));
        var open=Button(primary,async(s,e)=>{if(!busy&&!offerDialog&&!pickerOpen)await HistoryAction(file,primary);});
        open.Content=main;open.HorizontalContentAlignment=HorizontalAlignment.Stretch;open.Padding=new Thickness(4,6,4,6);open.BorderThickness=new Thickness(0);open.Background=Tone("surface");
        AutomationProperties.SetName(open,primary+": "+Path.GetFileName(file));Grid.SetColumnSpan(open,2);row.Children.Add(open);
        var more=Button("\u22ee",(s,e)=>{});more.Width=38;more.Padding=new Thickness(6);Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(more,"Actions for "+Path.GetFileName(file));Grid.SetColumn(more,2);row.Children.Add(more);
        more.Click+=async(s,e)=>{if(busy||offerDialog)return;offerDialog=true;string? picked=null;try{
            var options=new StackPanel{Spacing=6};var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title=Path.GetFileName(file),Content=options,CloseButtonText="Cancel"};
            foreach(var action in file.StartsWith(Path.Combine(root,"received")+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase)?new[]{"Save a copy",primary,"Send again","Show in folder","Information"}.Distinct():new[]{primary,"Send again","Show in folder","Information","Delete from history"}.Distinct())options.Children.Add(Button(action,(a,b)=>{picked=action;dialog.Hide();}));
            await ShowStyled(dialog);offerDialog=false;if(picked!=null)await HistoryAction(file,picked);
        }finally{offerDialog=false;}};
        return row;
    }
    private void OpenReceivedHistory(object sender,RoutedEventArgs e){
        if(busy||offerDialog||pickerOpen)return;
        SaveForm();centerSection="Received";page="History";Render();
    }
    private async void ShowDeviceInfo(object sender,RoutedEventArgs e){
        if(busy||offerDialog||pickerOpen)return;offerDialog=true;
        bool pairing=false;
        try{
            while(presenceUpdating)await Task.Delay(20);
            var addresses=await Task.Run(()=>Request(new(){["op"]="local_addresses"})["addresses"]!.AsArray().Select(x=>x!.GetValue<string>()).ToArray());
            var content=new StackPanel{Spacing=6};
            void Row(string label,string value){var heading=Micro(label);heading.Margin=new Thickness(0,10,0,0);content.Children.Add(heading);var data=Text(value,15);data.IsTextSelectionEnabled=true;content.Children.Add(data);}
            Row("Device name",alias);Row("Local IP",addresses.Length==0?"No local IPv4 address":string.Join("\n",addresses));
            Row("Port",visible&&presenceReady?controlPort.ToString():"Not listening");
            Row("Visibility",!visible?"Hidden":presenceReady?"Ready to receive":"Not confirmed");
            Row("Identity",fingerprint==""?"Not available":fingerprint);
            var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Device information",Content=content,PrimaryButtonText="Pairing code",CloseButtonText="Done"};
            pairing=await ShowStyled(dialog)==ContentDialogResult.Primary;
        }catch(Exception ex){Status.Text="Device information unavailable: "+ex.Message;}
        finally{offerDialog=false;}
        if(pairing)ShowQr(sender,e);
    }
    private async void ShowQr(object sender,RoutedEventArgs e){
        if(busy||offerDialog||pickerOpen)return;if(!visible){Status.Text="Enable nearby visibility before showing a live QR code.";return;}offerDialog=true;
        bool receiveNext=sender is Button button&&button.Content?.ToString()=="Receive via QR · one batch";
        string token="";bool finished=false,polling=false;Microsoft.UI.Dispatching.DispatcherQueueTimer? poll=null;
        try{
            while(presenceUpdating)await Task.Delay(20);
            var q=await Task.Run(()=>{Request(new(){["op"]="presence_start",["name"]=alias,["port"]=controlPort});presenceReady=true;return Request(new(){["op"]="qr_open",["name"]=alias,["receive_next"]=receiveNext});});
            token=q["token"]!.GetValue<string>();var rows=q["rows"]!.AsArray().Select(v=>v!.GetValue<string>()).ToArray();int n=rows.Length;
            if(n<21||n>177||rows.Any(v=>v.Length!=n))throw new IOException("Invalid QR matrix");
            int scale=Math.Max(3,300/(n+8));var canvas=new Canvas{Width=(n+8)*scale,Height=(n+8)*scale,Background=new SolidColorBrush(Microsoft.UI.Colors.White)};
            for(int y=0;y<n;y++){int pos=0;while(pos<n){if(rows[y][pos]!='1'){pos++;continue;}int first=pos;while(pos<n&&rows[y][pos]=='1')pos++;var rect=new Microsoft.UI.Xaml.Shapes.Rectangle{Width=(pos-first)*scale,Height=scale,Fill=new SolidColorBrush(Microsoft.UI.Colors.Black)};Canvas.SetLeft(rect,(first+4)*scale);Canvas.SetTop(rect,(y+4)*scale);canvas.Children.Add(rect);}}
            var content=new StackPanel{Spacing=10,HorizontalAlignment=HorizontalAlignment.Stretch};
            var title=Text(alias,20,true);title.TextAlignment=TextAlignment.Center;content.Children.Add(title);
            var instruction=Text(receiveNext?"Let the sender scan. One incoming batch up to 1 GiB will be accepted for 2 minutes.":"Open SendNear on your phone and scan this code.",13);instruction.TextAlignment=TextAlignment.Center;content.Children.Add(instruction);
            var tile=new Border{Background=new SolidColorBrush(Microsoft.UI.Colors.White),CornerRadius=new CornerRadius(12),Padding=new Thickness(8),HorizontalAlignment=HorizontalAlignment.Center,Child=canvas};content.Children.Add(tile);
            var row=new StackPanel{Orientation=Orientation.Horizontal,Spacing=9,HorizontalAlignment=HorizontalAlignment.Center,VerticalAlignment=VerticalAlignment.Center};var spin=CreateOrbit(64,true,"Handshake");row.Children.Add(spin);var state=Text("Waiting for scan",14,true);row.Children.Add(state);content.Children.Add(row);
            var hint=Text("Code expires in 2:00. Transfers require approval.",12);hint.TextAlignment=TextAlignment.Center;content.Children.Add(hint);
            var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Connect with QR",Content=new ScrollViewer{Content=content,VerticalScrollBarVisibility=ScrollBarVisibility.Auto,MaxHeight=520},CloseButtonText="Done"};
            var start=DateTimeOffset.UtcNow;
            poll=DispatcherQueue.CreateTimer();poll.Interval=TimeSpan.FromMilliseconds(400);
            poll.Tick+=async(s,e)=>{
                if(finished||polling)return;polling=true;
                try{
                    var result=await Task.Run(()=>Request(new(){["op"]="qr_status",["token"]=token}));
                    if(finished)return;var phase=result["state"]!.GetValue<string>();
                    if(phase=="connected"&&result["device"] is JsonObject dev){
                        finished=true;poll.Stop();manualDevice=(JsonObject)dev.DeepClone();selectedDeviceId=dev["id"]!.GetValue<string>();var name=dev["name"]!.GetValue<string>();
                        tile.Background=Tone("accentSoft");tile.Child=new FontIcon{Glyph="\uE73E",FontSize=58,Foreground=Tone("accent"),HorizontalAlignment=HorizontalAlignment.Center,VerticalAlignment=VerticalAlignment.Center};tile.Width=190;tile.Height=190;
                        spin.Visibility=Visibility.Collapsed;state.Text="Connected to "+name;state.Foreground=Tone("accent");instruction.Text="Device identity verified";hint.Text=receiveNext?"One incoming batch authorized.":"Ready to transfer. Approval is still required.";if(receiveNext)dialog.Hide();Status.Text="Connected to "+name;verifiedPeers.Clear();missedPeers.Clear();verifiedPeers[selectedDeviceId]=(JsonObject)dev.DeepClone();missedPeers[selectedDeviceId]=0;FeedbackEvent("connected",Guid.NewGuid().ToString("N"),"Device connected",name+" - identity verified");
                    }else if(phase=="expired"){
                        finished=true;poll.Stop();tile.Visibility=Visibility.Collapsed;spin.Visibility=Visibility.Collapsed;state.Text="Code expired";hint.Text="Close this panel and open a new code.";
                    }else{var left=Math.Max(0,120-(int)(DateTimeOffset.UtcNow-start).TotalSeconds);hint.Text=$"Code expires in {left/60}:{left%60:00}."+(receiveNext?" One batch authorized on scan.":" Transfers require approval.");}
                }catch(Exception){if(!finished)state.Text="Checking connection…";}finally{polling=false;}
            };
            poll.Start();await ShowStyled(dialog);
        }catch(Exception ex){Status.Text="QR connection: "+ex.Message;}
        finally{
            finished=true;poll?.Stop();while(polling)await Task.Delay(20);
            if(token!="")try{await Task.Run(()=>Request(new(){["op"]="qr_close",["token"]=token}));}catch{}
            offerDialog=false;Render();
        }
    }
    private JsonObject? Destination()=>nearby.OfType<JsonObject>().FirstOrDefault(d=>d["id"]?.GetValue<string>()==selectedDeviceId)??(manualDevice?["id"]?.GetValue<string>()==selectedDeviceId?manualDevice:null);
    private void UpdateDestination(){
        var dev=Destination();DestinationName.Text=dev==null?"Choose device":DeviceLabel(dev);
        SendButton.IsEnabled=QueueButton.IsEnabled=!busy&&files.Count>0&&dev!=null;SendButton.Visibility=Visibility.Visible;SendButton.Content=L("Send");
    }
    private async void SelectDestination(JsonObject dev){if(busy||offerDialog||pickerOpen)return;selectedDeviceId=dev["id"]!.GetValue<string>();if(page!="Send"){SaveForm();page="Send";Render();return;}if(files.Count>0&&AutoSend&&peer!=""&&peer==selectedDeviceId){await ChooseDevice(dev);return;}PopulateDevices();UpdateDestination();Status.Text=L(files.Count==0?"Choose files, then select Send.":"Recipient selected."); }
    private string settingsPage="Appearance";
    private static readonly (string Name,string Icon,string Hint)[] SettingsPages={
        ("Appearance","\uE790","Theme, accent and motion"),
        ("Receiving","\uE896","Save location and approval"),
        ("Device & trust","\uE7F4","Name, visibility and trusted devices"),
        ("Notifications & sound","\uE7ED","Alerts, sounds and volume"),
        ("Desktop integration","\uE8A7","Tray, startup and Explorer"),
        ("Privacy","\uE72E","How your data is handled"),
        ("Connection","\uE968","Network and diagnostics")
    };
    private void UpdateWorkspaceLayout(){
        bool center=page=="History";
        DockSurface.Visibility=center?Visibility.Collapsed:Visibility.Visible;
        StageHeader.Visibility=center?Visibility.Collapsed:Visibility.Visible;
        StageHeaderRow.Height=new GridLength(center?0:56);
        DockColumn.Width=new GridLength(center?0:Shell.ActualWidth<720?180:246);
    }
    private void UpdateBodyWidth(){
        Body.HorizontalAlignment=page=="Settings"?HorizontalAlignment.Left:page=="History"?HorizontalAlignment.Center:HorizontalAlignment.Stretch;
        Body.MaxWidth=page=="History"?920:double.PositiveInfinity;
        Body.Width=(page=="Settings"||page=="History")&&StageScroll.ActualWidth>32?Math.Min(page=="Settings"?760:920,StageScroll.ActualWidth-16):double.NaN;
    }
    private void BuildSettingsDock(){
        Dock.Children.Clear();deviceRows=null;discoveryEmpty=null;scanButton=null;
        DockConnections.Visibility=Visibility.Collapsed;
        var title=Micro("Settings");title.Margin=new Thickness(16,18,16,12);Dock.Children.Add(title);
        foreach(var item in SettingsPages){
            var entry=item;
            var button=Button(entry.Name,(sender,args)=>{
                if(busy||offerDialog||pickerOpen||settingsPage==entry.Name)return;
                settingsPage=entry.Name;Render();StageScroll.ChangeView(null,0,null,true);Enter(Body);
            });
            var row=new Grid{ColumnSpacing=10};row.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});row.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});
            var icon=new FontIcon{Glyph=entry.Icon,FontSize=16,Foreground=Tone(settingsPage==entry.Name?"accent":"secondary"),VerticalAlignment=VerticalAlignment.Center};
            row.Children.Add(icon);var label=Text(entry.Name,13,true);label.VerticalAlignment=VerticalAlignment.Center;Grid.SetColumn(label,1);row.Children.Add(label);
            button.Content=row;button.HorizontalContentAlignment=HorizontalAlignment.Stretch;button.Margin=new Thickness(10,2,10,2);
            button.Background=Tone(settingsPage==entry.Name?"accentSoft":"raised");button.BorderThickness=new Thickness(0);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button,L(entry.Name));
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetHelpText(button,L(entry.Hint));Dock.Children.Add(button);
        }
    }
    private void BuildDock(){
        if(page=="Settings"){BuildSettingsDock();return;}
        DockConnections.Visibility=Visibility.Visible;
        DockAddress.IsEnabled=DockPair.IsEnabled=!busy;
        DockAddressLabel.Text=L("Connect by address");DockPairLabel.Text=L("Pair with a QR code");
        AutomationProperties.SetName(DockAddress,DockAddressLabel.Text);AutomationProperties.SetName(DockPair,DockPairLabel.Text);
        Dock.Children.Clear();var self=new Border{Padding=new Thickness(16,12,16,12),Child=DeviceCard(alias,"Windows",false,null)};Dock.Children.Add(self);
        var v=new ToggleSwitch{Header=L("Visible nearby"),IsOn=visible,IsEnabled=!busy,OnContent=Text("Everyone on this network",12),OffContent=Text("Hidden from everyone",12),FontSize=12};foreach(string k in new[]{"ToggleSwitchFillOn","ToggleSwitchFillOnPointerOver","ToggleSwitchFillOnPressed","ToggleSwitchStrokeOn","ToggleSwitchStrokeOnPointerOver","ToggleSwitchStrokeOnPressed"})v.Resources[k]=Tone("accent");
        v.Toggled+=async(s,e)=>{if(busy||v.IsOn==visible)return;try{AtomicPreferences.Write(Path.Combine(root,"visibility.txt"),v.IsOn.ToString());}catch(Exception ex){Status.Text="Could not save visibility: "+ex.Message;v.IsOn=visible;return;}visible=v.IsOn;if(visible)await Refresh();else await Work(()=>{if(EngineClient.StopPresence()!=0)throw new IOException("Could not hide device");return "Hidden from nearby devices";});};
        AutomationProperties.SetName(v,L("Visible nearby"));
        Dock.Children.Add(new Border{Padding=new Thickness(16,0,12,10),Child=v});
        Dock.Children.Add(new Border{Height=1,Background=Tone("line")});
        var tools=new Grid{Margin=new Thickness(12,8,12,0),ColumnSpacing=2};
        tools.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});
        tools.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});
        tools.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});
        var heading=Text(favoritesOnly?"Favorites":"Devices",15,true);heading.VerticalAlignment=VerticalAlignment.Center;
        tools.Children.Add(heading);
        var filter=new ToggleButton{Content=new FontIcon{Glyph="\uE734",FontSize=16},IsChecked=favoritesOnly,
            Width=34,Height=34,Padding=new Thickness(0),BorderThickness=new Thickness(0),IsEnabled=!busy};
        AutomationProperties.SetName(filter,L("Show favorites"));
        ToolTipService.SetToolTip(filter,L("Show favorites"));
        void StyleFilter(){filter.Background=Tone(favoritesOnly?"accentSoft":"raised");filter.Foreground=Tone(favoritesOnly?"accent":"secondary");}
        StyleFilter();filter.Click+=(s,e)=>{favoritesOnly=filter.IsChecked==true;StyleFilter();heading.Text=L(favoritesOnly?"Favorites":"Devices");PopulateDevices();};
        Grid.SetColumn(filter,1);tools.Children.Add(filter);
        scanButton=Button("Scan again",async(s,e)=>{Status.Text="Scanning nearby devices…";await RefreshNearby();});
        scanButton.Content=new FontIcon{Glyph="\uE72C",FontSize=16};scanButton.Width=34;scanButton.MinHeight=34;scanButton.Padding=new Thickness(0);scanButton.BorderThickness=new Thickness(0);
        AutomationProperties.SetName(scanButton,L("Scan again"));ToolTipService.SetToolTip(scanButton,L("Scan again"));
        Grid.SetColumn(scanButton,2);tools.Children.Add(scanButton);Dock.Children.Add(tools);
        renderedDevices="";deviceRows=new StackPanel{Spacing=6,Margin=new Thickness(12,0,12,0)};Dock.Children.Add(deviceRows);
        discoveryEmpty=CreateDiscoveryEmpty();Dock.Children.Add(discoveryEmpty);
        PopulateDevices();
    }
    private async void OpenDockAddress(object sender,RoutedEventArgs e)=>await ManualAddress();
    private void ReleaseText(string path){
        if(!ownedTextFiles.Contains(path))return;
        try{File.Delete(path);ownedTextFiles.Remove(path);}catch(IOException){}catch(UnauthorizedAccessException){}
    }
    private string FileSize(string p){try{double n=new FileInfo(p).Length;string[] u={"B","KiB","MiB","GiB"};int i=0;while(n>=1024&&i<u.Length-1){n/=1024;i++;}return $"{n:0.##} {u[i]}";}catch{return "Unavailable";}}
    private FrameworkElement FileRow((string Path,string Name) f){
        var grid=new Grid{ColumnSpacing=12,Padding=new Thickness(2,8,2,8)};grid.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(60)});grid.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});grid.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});
        var thumbnail=new Grid{Width=56,Height=56};
        string ext=Path.GetExtension(f.Name).TrimStart('.').ToUpperInvariant();var type=Text(ext.Length is >0 and <=5?ext:"FILE",10,true);type.HorizontalAlignment=HorizontalAlignment.Center;type.VerticalAlignment=VerticalAlignment.Center;thumbnail.Children.Add(type);
        if(new[]{".png",".jpg",".jpeg",".webp",".gif",".bmp",".heic",".heif",".mp4",".mov",".mkv",".webm"}.Contains(Path.GetExtension(f.Name).ToLowerInvariant())){
            var image=new Image{Width=56,Height=56,Stretch=Stretch.UniformToFill};Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(image,"Preview of "+f.Name);thumbnail.Children.Add(image);image.Loaded+=async(s,e)=>{await PreviewImage(image,f.Path);if(image.Source!=null)type.Visibility=Visibility.Collapsed;};
        }
        grid.Children.Add(new Border{Width=56,Height=56,CornerRadius=new CornerRadius(7),Background=Tone("sunken"),Child=thumbnail});
        var labels=new StackPanel{Spacing=3,VerticalAlignment=VerticalAlignment.Center};var filename=Text(f.Name,14,true);filename.MaxLines=2;filename.TextTrimming=TextTrimming.CharacterEllipsis;labels.Children.Add(filename);labels.Children.Add(Text(FileSize(f.Path),11));Grid.SetColumn(labels,1);grid.Children.Add(labels);
        var remove=Button("Remove",(s,e)=>{SaveForm();files.Remove(f);ReleaseText(f.Path);Render();});Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(remove,"Remove "+f.Name);Grid.SetColumn(remove,2);grid.Children.Add(remove);return grid;
    }
    private StackPanel? group;
    private void Add(UIElement e){
        if(page=="Settings"&&group!=null){
            // Native controls retain the existing handlers and preference state.
            // Use a single row layout for labels and compact inputs.
            if(e is ComboBox combo && combo.Header is string label){
                combo.Header=null;combo.MinWidth=140;combo.MaxWidth=220;combo.HorizontalAlignment=HorizontalAlignment.Right;
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(combo,label);
                e=SettingRow(label,combo);
            }else if(e is ToggleSwitch toggle && toggle.Header is string caption){
                toggle.Header=null;toggle.HorizontalAlignment=HorizontalAlignment.Right;
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(toggle,caption);
                e=SettingRow(caption,toggle);
            }else if(e is Button button){
                button.HorizontalAlignment=HorizontalAlignment.Left;button.HorizontalContentAlignment=HorizontalAlignment.Center;
            }
        }
        (group??Body).Children.Add(e);
    }
    private FrameworkElement SettingRow(string label,FrameworkElement control){
        var row=new Grid{ColumnSpacing=16,MinHeight=46,VerticalAlignment=VerticalAlignment.Center};
        row.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});
        row.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});
        var text=Text(label,14);text.VerticalAlignment=VerticalAlignment.Center;
        if(control is Control c && !c.IsEnabled)text.Foreground=Tone("muted");
        row.Children.Add(text);control.VerticalAlignment=VerticalAlignment.Center;Grid.SetColumn(control,1);row.Children.Add(control);
        return row;
    }
    private void SettingsSection(string title){
        EndCard();var label=Text(title,24,true);label.FontFamily=new FontFamily("ms-appx:///Assets/Fonts/SpaceGrotesk.ttf#Space Grotesk");label.Margin=new Thickness(0,4,0,0);Add(label);
        var hint=SettingsPages.FirstOrDefault(x=>x.Name==title).Hint;
        if(!string.IsNullOrEmpty(hint))Add(Text(hint,13));
        BeginCard();
    }
    private SolidColorBrush Brush(byte v)=>new(Windows.UI.Color.FromArgb(255,v,v,v));
    private void BeginCard(){var dark=Shell.ActualTheme==ElementTheme.Dark;var stack=new StackPanel{Spacing=12};var border=new Border{Background=Tone("raised"),BorderBrush=Tone("line"),BorderThickness=new Thickness(1),CornerRadius=new CornerRadius(12),Padding=new Thickness(18),Child=stack};Body.Children.Add(border);group=stack;}
    private void EndCard()=>group=null;
    private Button Button(string label,RoutedEventHandler handler,bool primary=false){bool dark=Shell.ActualTheme==ElementTheme.Dark;var b=new Button{Content=L(label),HorizontalAlignment=HorizontalAlignment.Stretch,Padding=new Thickness(12,9,12,9),CornerRadius=new CornerRadius(8),MinHeight=40,IsEnabled=!busy,Background=Tone("raised"),Foreground=Tone("ink"),BorderBrush=Tone("line"),BorderThickness=new Thickness(1)};if(primary){b.Background=AccentFill();b.Foreground=Tone("accentInk");b.BorderThickness=new Thickness(0);}b.Click+=handler;return b;}
    private FrameworkElement DeviceCard(string name,string detail,bool phone,RoutedEventHandler? action){
        var grid=new Grid{ColumnSpacing=10};grid.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(36)});grid.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});
        var symbol=new FontIcon{Glyph=phone?"\uE8EA":"\uE7F4",FontSize=19,Foreground=Tone("secondary")};grid.Children.Add(new Border{Width=34,Height=34,CornerRadius=new CornerRadius(7),Background=Tone("surface"),BorderBrush=Tone("line"),BorderThickness=new Thickness(1),Child=symbol});
        var labels=new StackPanel{Spacing=3,VerticalAlignment=VerticalAlignment.Center};labels.Children.Add(Text(name,14,true));labels.Children.Add(Text(detail,12));Grid.SetColumn(labels,1);grid.Children.Add(labels);
        if(action==null)return grid;var button=new Button{Content=grid,HorizontalAlignment=HorizontalAlignment.Stretch,HorizontalContentAlignment=HorizontalAlignment.Stretch,Padding=new Thickness(8),CornerRadius=new CornerRadius(5),Background=Tone(detail.StartsWith("Selected")?"accentSoft":"raised"),Foreground=Tone("ink"),BorderBrush=Tone(detail.StartsWith("Selected")?"accent":"line"),BorderThickness=new Thickness(1),IsEnabled=!busy};Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button,name+", "+detail);button.Click+=action;return button;
    }
    private async Task RenameDevice(){
        if(busy||offerDialog||pickerOpen)return;offerDialog=true;try{var input=new TextBox{Text=alias,MaxLength=48};var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Device name",Content=input,PrimaryButtonText="Save",CloseButtonText="Cancel"};
        if(await ShowStyled(dialog)!=ContentDialogResult.Primary)return;string n=input.Text.Trim();
        if(!System.Text.RegularExpressions.Regex.IsMatch(n,@"^[\p{L}\p{N}][\p{L}\p{N} -]{0,47}$")||Encoding.UTF8.GetByteCount(n)>64){Status.Text="Use 1–48 letters, numbers, spaces or hyphens.";return;}
        AtomicPreferences.Write(Path.Combine(root,"device-alias.txt"),n);await Refresh();}catch(Exception ex){Status.Text="Error: "+ex.Message;}finally{offerDialog=false;}
    }
    private readonly System.Threading.SemaphoreSlim previewSlots=new(2);
    private async Task PreviewImage(Image image,string path){
        await previewSlots.WaitAsync();
        try{
            if(!image.IsLoaded)return;
            var file=await StorageFile.GetFileFromPathAsync(path);
            using var thumbnail=await file.GetThumbnailAsync(Windows.Storage.FileProperties.ThumbnailMode.SingleItem,120);
            if(thumbnail==null||!image.IsLoaded)return;
            var bitmap=new Microsoft.UI.Xaml.Media.Imaging.BitmapImage();await bitmap.SetSourceAsync(thumbnail);if(image.IsLoaded)image.Source=bitmap;
        }catch(Exception){/* Missing or unsupported media: show no preview. */}
        finally{previewSlots.Release();}
    }
    private void Heading(string title,string caption){Add(Text(title,24,true));Add(Text(caption,13));}
    private void ConfigureNavigationMotion(){
        foreach(Button button in Nav.Children){
            var transform=new CompositeTransform();button.RenderTransform=transform;button.RenderTransformOrigin=new Windows.Foundation.Point(.5,.5);
            Microsoft.UI.Xaml.Media.Animation.Storyboard? running=null;
            void Animate(double scale,double offset){
                if(running!=null){running.Stop();running=null;}
                if(!Motion){transform.ScaleX=transform.ScaleY=1;transform.TranslateY=0;return;}
                var story=new Microsoft.UI.Xaml.Media.Animation.Storyboard();
                void AddMotion(string property,double value){
                    var anim=new Microsoft.UI.Xaml.Media.Animation.DoubleAnimation{To=value,Duration=new Duration(TimeSpan.FromMilliseconds(155)),EasingFunction=new Microsoft.UI.Xaml.Media.Animation.CubicEase{EasingMode=Microsoft.UI.Xaml.Media.Animation.EasingMode.EaseOut},EnableDependentAnimation=true};
                    Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTarget(anim,transform);Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTargetProperty(anim,property);story.Children.Add(anim);
                }
                AddMotion("ScaleX",scale);AddMotion("ScaleY",scale);AddMotion("TranslateY",offset);running=story;story.Begin();
            }
            button.PointerEntered+=(s,e)=>Animate(1.012,0);
            button.PointerPressed+=(s,e)=>Animate(.98,0);
            button.PointerReleased+=(s,e)=>Animate(1.012,0);
            button.PointerExited+=(s,e)=>Animate(1,0);
            button.PointerCanceled+=(s,e)=>Animate(1,0);
            button.IsEnabledChanged+=(s,e)=>{if(!button.IsEnabled)Animate(1,0);};
        }
    }
    private void Navigate(object sender,RoutedEventArgs e){var next=((Button)sender).Tag as string??(string)((Button)sender).Content;next=next=="Activity"?"History":next;if(pickerOpen||(busy&&!receivingTransfer&&next!="History")||(offerDialog&&!receivingTransfer))return;if(next==page)return;SaveForm();page=next;var clock=System.Diagnostics.Stopwatch.StartNew();Render();Enter(Body);System.Diagnostics.Debug.WriteLine("SendNear navigation "+page+" "+clock.Elapsed.TotalMilliseconds+" ms");}
    private async Task Discover(){
        await Work(()=>{var data=Request(new(){["op"]="discover",["role"]=page=="Receive"?"receive":"send"});var addresses=data["addresses"]!.AsArray();if(addresses.Count==0)return "No matching listener found. Start the opposite transfer on the paired device, or use a manual address.";endpoint=addresses[0]!.GetValue<string>();listener=false;return addresses.Count+" candidate address(es) found. Identity is verified when connecting.";});
    }
    private async Task UseLocalAddress(){
        await Work(()=>{var data=Request(new(){["op"]="local_addresses"});var addresses=data["addresses"]!.AsArray();if(addresses.Count==0)return "No local private IPv4 address found.";endpoint=addresses[0]!.GetValue<string>()+":45842";listener=true;return "Listening address selected. Start the transfer, then find this device on the other app.";});
    }
    private void Connection(){
        Add(Text("NEARBY DEVICES",12,true));Add(Text("Tap a device to send."));
        deviceRows=new StackPanel{Spacing=8};Add(deviceRows);PopulateDevices();if(page!="Settings")return;
        Add(Button(advanced?"Hide connection options":"Connection options",(s,e)=>{SaveForm();advanced=!advanced;Render();}));if(!advanced)return;
        var find=Button("Find nearby trusted device",async(s,e)=>await Discover());find.IsEnabled=!busy;Add(find);
        Add(Button("Use my local address",async(s,e)=>await UseLocalAddress()));
        address=new TextBox{Header="Manual address and port",PlaceholderText="192.168.1.10:45842",Text=endpoint,IsEnabled=!busy};Add(address);
        listen=new ToggleSwitch{Header="Connection role",OnContent="Listen on this device",OffContent="Connect to other device",IsOn=listener,IsEnabled=!busy};Add(listen);
        Add(Text("One device listens on its own IP; the other connects to that address.",12));
    }
    private bool homeModeEffectPending;
    private void SelectReceiveMode(bool fast){
        if(busy||offerDialog||pickerOpen)return;
        string value=fast?"fast_transfer":"secure_storage";
        if(value==ReceiveDurability)return;
        try{SetPref("receive-durability",value);homeModeEffectPending=page=="Receive";Render();}
        catch(Exception ex){Status.Text="Could not save transfer preference: "+ex.Message;}
    }
    private FrameworkElement ReceiveModeIcon(bool fast,SolidColorBrush ink){
        var canvas=new Canvas{Width=24,Height=24,IsHitTestVisible=false};
        void Stroke(params double[] xy){
            var path=new Microsoft.UI.Xaml.Shapes.Polyline{Stroke=ink,StrokeThickness=1.8,StrokeLineJoin=PenLineJoin.Round,StrokeStartLineCap=PenLineCap.Round,StrokeEndLineCap=PenLineCap.Round};
            for(int i=0;i<xy.Length;i+=2)path.Points.Add(new Windows.Foundation.Point(xy[i],xy[i+1]));
            canvas.Children.Add(path);
        }
        if(fast)Stroke(13,2,4,13,11,13,10,22,20,10,13,10,13,2);
        else{Stroke(12,3,20,6,19,14,16,18,12,21,8,18,5,14,4,6,12,3);Stroke(8,12,11,15,16,9);}
        return new Viewbox{Width=15,Height=15,Child=canvas,IsHitTestVisible=false};
    }
    private void PlayHomeModeEffect(FrameworkElement view,bool fast){
        if(!Motion||busy)return;
        int ms=fast?150:260;bool quiet=AnimationStyle=="Minimal"||AnimationStyle=="Fade";
        var t=new CompositeTransform();view.RenderTransform=t;view.RenderTransformOrigin=new Windows.Foundation.Point(.5,.5);
        var story=new Microsoft.UI.Xaml.Media.Animation.Storyboard();
        void Track(DependencyObject target,string prop,params (double At,double Value)[] points){
            var anim=new Microsoft.UI.Xaml.Media.Animation.DoubleAnimationUsingKeyFrames{Duration=new Duration(TimeSpan.FromMilliseconds(ms)),EnableDependentAnimation=true};
            foreach(var point in points)anim.KeyFrames.Add(new Microsoft.UI.Xaml.Media.Animation.EasingDoubleKeyFrame{KeyTime=Microsoft.UI.Xaml.Media.Animation.KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(ms*point.At)),Value=point.Value,EasingFunction=new Microsoft.UI.Xaml.Media.Animation.CubicEase{EasingMode=Microsoft.UI.Xaml.Media.Animation.EasingMode.EaseOut}});
            Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTarget(anim,target);Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTargetProperty(anim,prop);story.Children.Add(anim);
        }
        Track(view,"Opacity",(0,fast?.74:.88),(1,1));
        if(!quiet){
            if(fast)Track(t,"TranslateX",(0,-4),(1,0));
            else{Track(t,"ScaleX",(0,.94),(1,1));Track(t,"ScaleY",(0,.94),(1,1));}
        }
        void Reset(){view.Opacity=1;view.RenderTransform=null;}
        story.Completed+=(s,e)=>Reset();view.Unloaded+=(s,e)=>{story.Stop();Reset();};story.Begin();
    }
    private FrameworkElement HomeReceiveMode(){
        bool fast=ReceiveDurability=="fast_transfer",effect=homeModeEffectPending;homeModeEffectPending=false;
        var section=new StackPanel{Spacing=4,MaxWidth=232,HorizontalAlignment=HorizontalAlignment.Stretch};
        var label=Text("Receive mode",11,true);label.TextAlignment=TextAlignment.Center;section.Children.Add(label);
        var segments=new Grid{ColumnSpacing=2,Padding=new Thickness(2)};
        segments.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});
        segments.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});
        for(int i=0;i<2;i++){
            bool choice=i==0,active=choice==fast;
            string name=choice?"Fast Mode":"Regular Mode";var ink=Tone(active?"accent":"secondary");
            var b=Button(name,(s,e)=>SelectReceiveMode(choice));
            b.Background=Tone(active?"accentSoft":"sunken");b.Foreground=ink;
            b.BorderThickness=new Thickness(0);b.Padding=new Thickness(5,5,5,5);
            b.MinHeight=32;b.MinWidth=0;b.CornerRadius=new CornerRadius(15);
            var content=new StackPanel{Orientation=Orientation.Horizontal,Spacing=4,HorizontalAlignment=HorizontalAlignment.Center,VerticalAlignment=VerticalAlignment.Center};
            content.Children.Add(ReceiveModeIcon(choice,ink));var caption=Text(name,12,true);caption.Foreground=ink;content.Children.Add(caption);b.Content=content;
            b.IsEnabled=!busy&&!offerDialog&&!pickerOpen;
            AutomationProperties.SetName(b,"Home "+name);
            AutomationProperties.SetItemStatus(b,active?"Selected":"Not selected");
            if(active&&effect){RoutedEventHandler? loaded=null;loaded=(s,e)=>{b.Loaded-=loaded;PlayHomeModeEffect(b,choice);};b.Loaded+=loaded;}
            Grid.SetColumn(b,i);segments.Children.Add(b);
        }
        section.Children.Add(new Border{Background=Tone("sunken"),BorderBrush=Tone("line"),BorderThickness=new Thickness(1),CornerRadius=new CornerRadius(19),Child=segments});
        return section;
    }
    private void Render(){if(page!="History"||centerSection!="Live")GranularLeave();centerHost=null;transition?.Stop();if(transitionView!=null){transitionView.Opacity=1;transitionView.RenderTransform=null;}transition=null;transitionView=null;homeSignalUpdate=null;receiveState=null;receiveHint=null;discoveryHeading=null;Body.Children.Clear();group=null;deviceRows=null;address=null;listen=null;PageTitle.Text=L(page=="History"?"Transfers":page);SelectionSummary.Text=page=="Send"&&files.Count>0?files.Count+" selected":page=="Receive"?L(quickPeer!=""&&quickPeer==peer?"Trusted quick receive":"Approval required"):"";DestinationSurface.Visibility=page=="Send"?Visibility.Visible:Visibility.Collapsed;RailState.Text=busy?"Preparing…":"";RailPercent.Text="";RailProgress.Visibility=Visibility.Collapsed;UpdateTransferRail();foreach(Button b in Nav.Children){string tag=b.Tag as string??(string)b.Content;b.Tag=tag;b.Content=L(tag=="Activity"?"Transfers":tag);bool active=tag==(page=="History"?"Activity":page);b.Background=Tone(active?"accentSoft":"raised");b.Foreground=Tone(active?"accent":"ink");b.BorderBrush=Tone("line");b.IsEnabled=!busy||receivingTransfer||tag=="Activity";AutomationProperties.SetItemStatus(b,active?L("Selected"):"");}AutomationProperties.SetItemStatus(SettingsButton,page=="Settings"?L("Selected"):"");SettingsButton.Background=Tone(page=="Settings"?"accentSoft":"raised");SettingsButton.Foreground=Tone(page=="Settings"?"accent":"ink");SettingsButton.IsEnabled=!busy||receivingTransfer;UpdateWorkspaceLayout();UpdateBodyWidth();if(busy){TransferPanel.Visibility=page=="History"&&centerSection=="Live"?Visibility.Collapsed:Visibility.Visible;Status.Visibility=page=="History"||!receivingTransfer?Visibility.Visible:Visibility.Collapsed;}ReceiveActions.Visibility=page=="Receive"?Visibility.Visible:Visibility.Collapsed;ReceivedHistoryButton.IsEnabled=DeviceInfoButton.IsEnabled=!busy;BuildDock();
        if(page=="Send"){
            if(files.Count==0){
                var stage=new Grid{MinHeight=Math.Max(340,StageScroll.ActualHeight-48),AllowDrop=true};SizeChangedEventHandler resize=(sender,args)=>{if(stage.IsLoaded)stage.MinHeight=Math.Max(340,args.NewSize.Height-48);};stage.Loaded+=(sender,args)=>{stage.MinHeight=Math.Max(340,StageScroll.ActualHeight-48);StageScroll.SizeChanged+=resize;};stage.Unloaded+=(sender,args)=>StageScroll.SizeChanged-=resize;var dashed=new Microsoft.UI.Xaml.Shapes.Rectangle{Stroke=Tone("line"),StrokeThickness=1,RadiusX=12,RadiusY=12,StrokeDashArray=new DoubleCollection{5,5}};stage.Children.Add(dashed);
                var center=new StackPanel{Spacing=16,HorizontalAlignment=HorizontalAlignment.Stretch,VerticalAlignment=VerticalAlignment.Center,Padding=new Thickness(20),MaxWidth=520};

                var heading=Text("Drop files here",24,true);heading.TextAlignment=TextAlignment.Center;heading.FontFamily=new FontFamily("ms-appx:///Assets/Fonts/SpaceGrotesk.ttf#Space Grotesk");center.Children.Add(heading);
                var hint=Text("Add files, then select a nearby device.",13);hint.TextAlignment=TextAlignment.Center;center.Children.Add(hint);
                center.Children.Add(SelectionActions());

                stage.Children.Add(center);stage.DragOver+=(s,e)=>{if(!busy&&e.DataView.Contains(StandardDataFormats.StorageItems)){e.AcceptedOperation=DataPackageOperation.Copy;dashed.Stroke=Tone("accent");}};stage.DragLeave+=(s,e)=>dashed.Stroke=Tone("line");
                stage.Drop+=async(s,e)=>{var def=e.GetDeferral();try{if(busy)return;var items=await e.DataView.GetStorageItemsAsync();if(items.Any(item=>item is not StorageFile)){Status.Text="Folder selection is not supported yet. Choose individual files.";return;}var added=items.OfType<StorageFile>().Where(item=>!files.Any(f=>string.Equals(f.Path,item.Path,StringComparison.OrdinalIgnoreCase))).DistinctBy(item=>item.Path,StringComparer.OrdinalIgnoreCase).ToArray();if(files.Count+added.Length>128){Status.Text="Select up to 128 files per batch. No files were added.";return;}foreach(var item in added)files.Add((item.Path,item.Name));Render();}catch(Exception ex){Status.Text=ex.Message;}finally{def.Complete();}};Add(stage);
            }else{
                BeginCard();
                Add(Text(files.Count==1?"1 file selected":files.Count+" files selected",18,true));
                Add(SelectionActions(true));
                var two=Button("Send to two devices",async(s,e)=>await SendToTwoDevices());
                two.HorizontalAlignment=HorizontalAlignment.Left;Add(two);
                var granular=Button("Send with individual controls · Preview",async(s,e)=>await StartGranularSend());granular.IsEnabled=!busy&&files.Count>0;Add(granular);
                foreach(var f in files.ToArray()){Add(new Border{Height=1,Background=Tone("line")});Add(FileRow(f));}
                EndCard();
            }
            UpdateDestination();
        }else if(page=="Receive"){
            var identity=new StackPanel{Spacing=16,HorizontalAlignment=HorizontalAlignment.Center,Margin=new Thickness(12,44,12,24),MaxWidth=460};
            // Ready-state motion is illustrative; actual transfer motion uses only measured engine bytes.
            var hero=busy&&transferCancelable
                ?CreateTransferSignal(242,SignalShape,false,receivingTransfer,null,update=>homeSignalUpdate=update)
                :CreateTransferSignal(242,SignalShape,true,true,()=>page=="Receive"&&!busy&&visible&&presenceReady,ready:true);
            homeSignalUpdate?.Invoke(railSignalProgress);
            identity.Children.Add(hero);
            var who=Text(alias,32,true);who.TextAlignment=TextAlignment.Center;who.FontFamily=new FontFamily("ms-appx:///Assets/Fonts/SpaceGrotesk.ttf#Space Grotesk");identity.Children.Add(who);
            receiveState=Text("",14,true);receiveState.TextAlignment=TextAlignment.Center;identity.Children.Add(receiveState);
            receiveHint=Text("",13);receiveHint.TextAlignment=TextAlignment.Center;identity.Children.Add(receiveHint);UpdateReceiveState();
            identity.Children.Add(HomeReceiveMode());
            var actions=new StackPanel{Orientation=Orientation.Horizontal,Spacing=8,HorizontalAlignment=HorizontalAlignment.Center};StageScroll.SizeChanged+=ResizeActions;
            void ResizeActions(object sender,SizeChangedEventArgs e)=>actions.Orientation=e.NewSize.Width<392?Orientation.Vertical:Orientation.Horizontal;
            actions.Orientation=StageScroll.ActualWidth<392?Orientation.Vertical:Orientation.Horizontal;
            actions.Unloaded+=(s,e)=>StageScroll.SizeChanged-=ResizeActions;
            actions.Children.Add(Button("Receive via QR · one batch",ShowQr,true));actions.Children.Add(Button("Open folder",(s,e)=>{try{Directory.CreateDirectory(ReceiveDirectory);System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(ReceiveDirectory){UseShellExecute=true});}catch(Exception ex){Status.Text=ex.Message;}}));identity.Children.Add(actions);Add(identity);
        }else if(page=="History"){
            BuildTransferCenter();

        }else{
            if(settingsPage=="Appearance"){
            SettingsSection("Appearance");
            var theme=new ComboBox{Header=L("Theme"),HorizontalAlignment=HorizontalAlignment.Stretch,ItemsSource=new[]{"System","Light","Dark"},SelectedIndex=Shell.RequestedTheme==ElementTheme.Light?1:Shell.RequestedTheme==ElementTheme.Dark?2:0,IsEnabled=!busy};
            theme.SelectionChanged+=(s,e)=>{if(busy||offerDialog||pickerOpen||theme.SelectedIndex<0)return;var mode=theme.SelectedIndex==1?ElementTheme.Light:theme.SelectedIndex==2?ElementTheme.Dark:ElementTheme.Default;try{AtomicPreferences.Write(Path.Combine(root,"appearance.txt"),mode.ToString());Shell.RequestedTheme=mode;}catch(Exception ex){Status.Text="Could not save appearance: "+ex.Message;}};Add(theme);
            var motion=new ToggleSwitch{Header=L("Interface animations"),IsOn=animations,IsEnabled=!busy};motion.Toggled+=(s,e)=>{if(busy||animations==motion.IsOn)return;try{AtomicPreferences.Write(Path.Combine(root,"animations.txt"),motion.IsOn.ToString());animations=motion.IsOn;Render();}catch(Exception ex){Status.Text="Could not save appearance: "+ex.Message;motion.IsOn=animations;}};Add(motion);
            var style=new ComboBox{Header="Animation style",ItemsSource=MotionStyles,SelectedIndex=Math.Max(0,Array.IndexOf(MotionStyles,AnimationStyle)),HorizontalAlignment=HorizontalAlignment.Stretch,IsEnabled=!busy};style.SelectionChanged+=(s,e)=>{if(style.SelectedItem is string value&&value!=AnimationStyle){try{SetPref("animation-style",value);Render();}catch(Exception ex){Status.Text="Could not save animation style: "+ex.Message;}}};Add(style);Add(Button("Signal shape: "+SignalShape,async(s,e)=>await ChooseSignalShape()));AddMotionPreview();
            var oledToggle=new ToggleSwitch{Header=L("Pure black in dark mode"),IsOn=oled,IsEnabled=!busy};oledToggle.Toggled+=(s,e)=>{if(oled==oledToggle.IsOn)return;SetPref("oled",oledToggle.IsOn?"true":"false");oled=oledToggle.IsOn;UpdateChrome();Render();};Add(oledToggle);
            string[] palettes={"Ember","Ocean","Forest","Slate","Custom"};var palette=new ComboBox{Header=L("Accent color"),ItemsSource=palettes,SelectedIndex=Math.Max(0,Array.IndexOf(palettes,accentChoice)),HorizontalAlignment=HorizontalAlignment.Stretch,IsEnabled=!busy};palette.SelectionChanged+=(s,e)=>{if(palette.SelectedItem is not string value||value==accentChoice)return;SetPref("accent",value);accentChoice=value;UpdateChrome();Render();};Add(palette);Add(Button("Custom color: #"+customAccent.ToString("X6"),async(s,e)=>await ChooseCustomAccent()));
            var gradient=new ToggleSwitch{Header="Subtle gradient accents",IsOn=GradientAccent,IsEnabled=!busy};gradient.Toggled+=(s,e)=>{if(gradient.IsOn==GradientAccent)return;SetPref("gradient-accent",gradient.IsOn?"true":"false");UpdateChrome();Render();};Add(gradient);
            var swatchRow=new Grid{ColumnSpacing=12};swatchRow.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});swatchRow.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});
            var swatchInfo=new StackPanel{Spacing=3,VerticalAlignment=VerticalAlignment.Center};swatchInfo.Children.Add(Text("Accent preview",14));swatchInfo.Children.Add(Text("#"+Rgb(Tone("accent").Color).ToString("X6")+(GradientAccent?" · Gradient":" · Solid"),12));swatchRow.Children.Add(swatchInfo);
            var swatch=new Border{Width=74,Height=30,CornerRadius=new CornerRadius(4),Background=AccentFill(),BorderBrush=Tone("line"),BorderThickness=new Thickness(1),IsHitTestVisible=false,VerticalAlignment=VerticalAlignment.Center};Grid.SetColumn(swatch,1);swatchRow.Children.Add(swatch);Add(swatchRow);
            var lang=new ComboBox{Header=L("Language"),ItemsSource=new[]{"English","Français"},SelectedIndex=language=="fr"?1:0,HorizontalAlignment=HorizontalAlignment.Stretch,IsEnabled=!busy};lang.SelectionChanged+=(s,e)=>{string value=lang.SelectedIndex==1?"fr":"en";if(value==language)return;SetPref("language",value);language=value;Render();};Add(lang);
            EndCard();}
            else if(settingsPage=="Receiving"){
            SettingsSection("Receiving");
            var durability=new ComboBox{Header="Transfer mode",ItemsSource=new[]{"Fast Mode","Regular Mode"},SelectedIndex=ReceiveDurability=="fast_transfer"?0:1,HorizontalAlignment=HorizontalAlignment.Stretch,IsEnabled=!busy};
            durability.SelectionChanged+=(s,e)=>{if(durability.SelectedIndex>=0)SelectReceiveMode(durability.SelectedIndex==0);};
            Add(durability);
            Add(Text(ReceiveDurability=="fast_transfer"?"Encrypted and stream-verified. Normal storage writeback; no full disk readback. A sudden power loss may affect saved data.":"Encrypted, synchronized to storage and read back in full for verification.",12));
            Add(Text("Fast Mode applies to ordinary single files. Batches, folders and recovery use Regular Mode.",12));
            Add(Text("Save received files to",14,true));Add(Text(ReceiveDirectory,13));Add(Button("Choose receive folder",async(s,e)=>await ChooseReceiveFolder()));Add(Button("Reset receive folder",(s,e)=>{try{receiveLocations.Add(ReceiveDirectory);SetPref("receive-locations",System.Text.Json.JsonSerializer.Serialize(receiveLocations));SetPref("receive-folder","");receiveOverride="";Render();}catch(Exception ex){Status.Text=ex.Message;}}));
            Add(Button(quickPeer==""?"Enable trusted quick receive":"Disable trusted quick receive",async(s,e)=>await ToggleQuickReceive()));Add(Text(quickPeer!=""&&quickPeer==peer?"Quick receive enabled for the verified device only.":"Explicit approval is required.",12));
            EndCard();}
            else if(settingsPage=="Device & trust"){
            SettingsSection("Device & trust");
            Add(Text("THIS DEVICE",12,true));Add(DeviceCard(alias,"This PC",false,null));Add(Button("Rename device",async(s,e)=>await RenameDevice()));Add(Button("Pair with a QR code",ShowQr));var visibility=new ToggleSwitch{Header=L("Visible to nearby devices"),IsOn=visible,IsEnabled=!busy};visibility.Toggled+=async(s,e)=>{if(busy||visible==visibility.IsOn)return;try{AtomicPreferences.Write(Path.Combine(root,"visibility.txt"),visibility.IsOn.ToString());}catch(Exception ex){Status.Text="Could not save visibility: "+ex.Message;visibility.IsOn=visible;return;}visible=visibility.IsOn;if(visible)await Refresh();else await Work(()=>{if(EngineClient.StopPresence()!=0)throw new IOException("Could not hide device");return "Hidden from nearby devices";});};Add(visibility);Add(Button(showIdentityDetails?"Hide security details":"Security details",(s,e)=>{showIdentityDetails=!showIdentityDetails;Render();}));if(showIdentityDetails){Add(IdentityMosaic(fingerprint));Add(Text(fingerprint,13));Add(Button("Copy identity (advanced)",(s,e)=>{if(fingerprint=="")return;var d=new DataPackage();d.SetText(fingerprint);Clipboard.SetContent(d);Status.Text="Identity copied";}));}
            Add(Text("TRUSTED DEVICE",12,true));if(verifiedPeers.Count>0&&peer!=verifiedPeers.Keys.First())Add(Button("Trust QR-connected device",async(s,e)=>await TrustConnected()));Add(Button("Trust a verified device card",Pair));
            var autoSend=new ToggleSwitch{Header="Send on selecting trusted recipient",IsOn=AutoSend,IsEnabled=!busy&&peer!=""};autoSend.Toggled+=(s,e)=>{if(autoSend.IsOn==AutoSend)return;SetPref("automatic-send",autoSend.IsOn?"true":"false");};Add(autoSend);Add(Text("Only an explicitly selected, certificate-pinned recipient can receive automatically initiated sends.",12));Add(Text(peer==""?"No saved device":showIdentityDetails?peer:"One saved device",13));Add(Button("Find nearby devices",async(s,e)=>{SaveForm();page="Send";Render();await RefreshNearby();}));
            if(peer!="")Add(Button("Forget device",async(s,e)=>{if(busy||offerDialog)return;offerDialog=true;try{var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Forget trusted device?",Content="Remove its saved identity. Files already received are not affected.",PrimaryButtonText="Forget",CloseButtonText="Cancel"};if(await ShowStyled(dialog)==ContentDialogResult.Primary)await Work(()=>{Request(new(){["op"]="forget"});peer="";SetPref("quick-peer","");quickPeer="";SetPref("automatic-send","false");return "Device forgotten";});}finally{offerDialog=false;}}));
            EndCard();}
            else if(settingsPage=="Notifications & sound")AddFeedbackSettings();
            else if(settingsPage=="Desktop integration")AddIntegrationSettings();
            else if(settingsPage=="Privacy"){SettingsSection("Privacy");Add(Button("Privacy and security",async(s,e)=>{if(offerDialog||busy)return;offerDialog=true;try{await ShowStyled(new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Privacy and security",Content=Text("SendNear discovers devices on the attached local network. Files are encrypted in transit and verified before publication. Favorites do not grant trust. Quick receive is restricted to an explicitly verified certificate. No cloud account is required."),CloseButtonText="Done"});}finally{offerDialog=false;}}));EndCard();}
            else if(settingsPage=="Connection"){SettingsSection("Connection");Add(Button("Network port: "+controlPort,async(s,e)=>await ChangePort()));Add(Button("Connection diagnostics",async(s,e)=>await Diagnostics()));Add(Button("Retry visibility",async(s,e)=>await Refresh()));Add(Button("Connect manually",async(s,e)=>await ManualAddress()));
            EndCard();Add(Text("Transfers use your local network. Up to 128 files and 64 GiB per batch, subject to available storage.",13));}
        }
    }
    private async Task Diagnostics(){await Work(()=>{var local=Request(new(){["op"]="local_addresses"})["addresses"]!.AsArray();var found=Request(new(){["op"]="nearby"})["devices"]!.AsArray();nearby=found;return "Local IPv4 routes: "+local.Count+"; nearby devices: "+found.Count+". "+(!visible?"Visibility is off. Enable it to receive.":!presenceReady?"Visibility was not confirmed. Retry visibility.":local.Count==0?"Connect both devices to the same local network.":found.Count==0?"Open SendNear on the other device on the same network; check isolation or VPN, then scan or connect manually.":"Discovery is working; identity and transfer connectivity are verified on send.");});}
    private FrameworkElement SelectionActions(bool compact=false){
        var grid=new Grid{ColumnSpacing=8,RowSpacing=8,HorizontalAlignment=HorizontalAlignment.Stretch,MaxWidth=compact?560:480};
        for(int i=0;i<3;i++)grid.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});
        for(int i=0;i<2;i++)grid.RowDefinitions.Add(new RowDefinition{Height=GridLength.Auto});
        string[] labels={"Add files","Media","Paste","Text","Folder","App packages"};
        string[] icons={"\uE8A5","\uEB9F","\uE77F","\uE8D2","\uE8B7","\uE71D"};
        RoutedEventHandler[] handlers={Pick,PickMedia,PasteSelection,AddText,PickFolder,PickPackages};
        for(int i=0;i<labels.Length;i++){
            var tile=Button(labels[i],handlers[i]);var content=new StackPanel{Spacing=compact?3:7,HorizontalAlignment=HorizontalAlignment.Center,VerticalAlignment=VerticalAlignment.Center};
            content.Children.Add(new FontIcon{Glyph=icons[i],FontSize=compact?17:22,Foreground=Tone("ink"),HorizontalAlignment=HorizontalAlignment.Center});var caption=Text(labels[i],compact?12:13,true);caption.TextAlignment=TextAlignment.Center;content.Children.Add(caption);tile.Content=content;
            tile.Padding=compact?new Thickness(6,6,6,6):new Thickness(10,14,10,14);tile.HorizontalAlignment=HorizontalAlignment.Stretch;tile.HorizontalContentAlignment=HorizontalAlignment.Stretch;tile.MinHeight=compact?58:88;tile.MinWidth=0;tile.IsEnabled=!busy;
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(tile,labels[i]);Grid.SetColumn(tile,i%3);Grid.SetRow(tile,i/3);grid.Children.Add(tile);
        }return grid;
    }
    private async void PickPackages(object s,RoutedEventArgs e){
        if(busy||pickerOpen||offerDialog)return;pickerOpen=true;try{
            var picker=new FileOpenPicker();WinRT.Interop.InitializeWithWindow.Initialize(picker,WinRT.Interop.WindowNative.GetWindowHandle(this));
            foreach(string ext in new[]{".apk",".apks",".aab",".msix",".msixbundle",".appx",".appxbundle",".msi",".exe",".zip"})picker.FileTypeFilter.Add(ext);
            var picked=await picker.PickMultipleFilesAsync();AddSelectedFiles(picked);
        }catch(Exception ex){Status.Text="Cannot add app packages: "+ex.Message;}finally{pickerOpen=false;}
    }
    private void AddSelectedFiles(IEnumerable<StorageFile> items){
        var added=items.Where(f=>!files.Any(x=>string.Equals(x.Path,f.Path,StringComparison.OrdinalIgnoreCase))).DistinctBy(f=>f.Path,StringComparer.OrdinalIgnoreCase).ToArray();
        if(files.Count+added.Length>128)throw new IOException("Select up to 128 files per batch");
        const long limit=64L*1024*1024*1024;long total=files.Sum(f=>new FileInfo(f.Path).Length);
        foreach(var f in added){long size=new FileInfo(f.Path).Length;if(size>limit-total)throw new IOException("Transfer exceeds 64 GiB");total+=size;}
        foreach(var f in added)files.Add((f.Path,f.Name));Status.Text=files.Count+" files selected";Render();
    }
    private async void PasteSelection(object s,RoutedEventArgs e){
        if(busy||pickerOpen||offerDialog)return;pickerOpen=true;try{
            var data=Clipboard.GetContent();
            if(data.Contains(StandardDataFormats.StorageItems)){var items=await data.GetStorageItemsAsync();if(items.Any(x=>x is not StorageFile))throw new IOException("Use Folder to add folders");AddSelectedFiles(items.OfType<StorageFile>());return;}
            if(!data.Contains(StandardDataFormats.Text))throw new IOException("Clipboard has no supported file or text");
            string value=await data.GetTextAsync();byte[] bytes=Encoding.UTF8.GetBytes(value);if(bytes.Length==0||bytes.Length>1024*1024||files.Count>=128)throw new IOException("Paste text up to 1 MiB, maximum 128 files");
            if(files.Sum(f=>new FileInfo(f.Path).Length)>64L*1024*1024*1024-bytes.Length)throw new IOException("Transfer exceeds 64 GiB");
            string name="Text-"+Guid.NewGuid().ToString("N")[..8]+".txt",path=Path.Combine(root,name);await File.WriteAllBytesAsync(path,bytes);ownedTextFiles.Add(path);files.Add((path,name));Status.Text="Clipboard text added";Render();
        }catch(Exception ex){Status.Text=ex.Message;}finally{pickerOpen=false;}
    }
    private async void PickFolder(object s,RoutedEventArgs e){
        if(busy||pickerOpen||offerDialog)return;pickerOpen=true;try{
            if(files.Count>=128)throw new IOException("Maximum 128 files");
            var picker=new FolderPicker();WinRT.Interop.InitializeWithWindow.Initialize(picker,WinRT.Interop.WindowNative.GetWindowHandle(this));picker.FileTypeFilter.Add("*");var folder=await picker.PickSingleFolderAsync();if(folder==null)return;
            long total=files.Sum(f=>new FileInfo(f.Path).Length);int available=128-files.Count;
            await Work(()=>{
                var added=new List<(string Path,string Name)>();var names=new HashSet<string>(files.Select(f=>f.Name),StringComparer.OrdinalIgnoreCase);int skipped=0,visited=0;
                void Walk(string dir,string relative,int depth){
                    if(depth>15||(File.GetAttributes(dir)&System.IO.FileAttributes.ReparsePoint)!=0)throw new IOException("Folder nesting or links unsupported");
                    foreach(var item in Directory.EnumerateFileSystemEntries(dir)){
                        if(++visited>10000)throw new IOException("Folder entry limit exceeded");var attr=File.GetAttributes(item);if(FolderSelectionPolicy.Skip(Path.GetFileName(item),attr)){skipped++;continue;}if((attr&System.IO.FileAttributes.ReparsePoint)!=0)throw new IOException("Folder contains a symbolic link");
                        var name=relative+"/"+Path.GetFileName(item);
                        if(Encoding.UTF8.GetByteCount(name)>512||Encoding.UTF8.GetByteCount(Path.GetFileName(item))>180)throw new IOException("Folder path exceeds the transfer limit");
                        if((attr&System.IO.FileAttributes.Directory)!=0){Walk(item,name,depth+1);continue;}
                        if(added.Count>=available)throw new IOException("Folder exceeds the 128-file batch limit");
                        if(!names.Add(name))throw new IOException("Conflicting file paths in selection");
                        long bytes=new FileInfo(item).Length;if(bytes>64L*1024*1024*1024-total)throw new IOException("Transfer exceeds 64 GiB");total+=bytes;added.Add((item,name));
                    }
                }
                Walk(folder.Path,folder.Name,1);if(added.Count==0)throw new IOException(skipped>0?"No shareable files; hidden or temporary entries excluded":"Empty folders cannot be sent");files.AddRange(added);return added.Count+" folder files selected"+(skipped>0?$" · {skipped} hidden or temporary entries skipped":"");
            });
        }catch(Exception ex){Status.Text=ex.Message;}finally{pickerOpen=false;}
    }
    private static void BuildFolderArchive(string source,string target,long total){
        const long limit=64L*1024*1024*1024,reserve=128L*1024*1024;long left=Math.Min(limit-total,new DriveInfo(Path.GetPathRoot(target)!).AvailableFreeSpace-reserve);
        if(left<=0)throw new IOException("Not enough storage");int count=0,visited=0;bool owned=false;var names=new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        void Entry(string name){if(++count>10000||!names.Add(name))throw new IOException("Too many entries or conflicting names");}
        string Safe(string name){if(string.IsNullOrWhiteSpace(name)||name=="."||name==".."||name.IndexOfAny(Path.GetInvalidFileNameChars())>=0||name.EndsWith(".")||name.EndsWith(" "))throw new IOException("Invalid archive name");return name;}
        try{
            using(var output=new FileStream(target,FileMode.CreateNew,FileAccess.Write,FileShare.None)){
            owned=true;using(var zip=new System.IO.Compression.ZipArchive(output,System.IO.Compression.ZipArchiveMode.Create)){
                void Walk(string dir,string prefix,int depth){
                    if(depth>32||(File.GetAttributes(dir)&System.IO.FileAttributes.ReparsePoint)!=0)throw new IOException("Folder nesting or symbolic link unsupported");
                    Entry(prefix);zip.CreateEntry(prefix);
                    foreach(var item in Directory.EnumerateFileSystemEntries(dir)){
                        if(++visited>10000)throw new IOException("Folder entry limit exceeded");var attr=File.GetAttributes(item);if(FolderSelectionPolicy.Skip(Path.GetFileName(item),attr))continue;if((attr&System.IO.FileAttributes.ReparsePoint)!=0)throw new IOException("Symbolic links are not included; choose a normal folder");
                        string name=prefix+Safe(Path.GetFileName(item));if((attr&System.IO.FileAttributes.Directory)!=0){Walk(item,name+"/",depth+1);continue;}
                        Entry(name);using var input=new FileStream(item,FileMode.Open,FileAccess.Read,FileShare.Read);using var dest=zip.CreateEntry(name,System.IO.Compression.CompressionLevel.NoCompression).Open();byte[] buffer=new byte[262144];int n;while((n=input.Read(buffer,0,buffer.Length))>0){left-=n;if(left<0)throw new IOException("Folder exceeds storage or transfer limit");dest.Write(buffer,0,n);}
                    }
                }
                Walk(source,Safe(Path.GetFileName(Path.TrimEndingDirectorySeparator(source)))+"/",0);
            }}
            if(new FileInfo(target).Length>limit-total)throw new IOException("Transfer exceeds 64 GiB");
        }catch{if(owned)File.Delete(target);throw;}
    }
    private async void Pick(object s,RoutedEventArgs e)=>await PickFiles(false);
    private async void PickMedia(object s,RoutedEventArgs e)=>await PickFiles(true);
    private async Task PickFiles(bool media){if(busy||pickerOpen)return;pickerOpen=true;SaveForm();try{
        var picker=new FileOpenPicker();WinRT.Interop.InitializeWithWindow.Initialize(picker,WinRT.Interop.WindowNative.GetWindowHandle(this));foreach(var ext in media?new[]{".jpg",".jpeg",".png",".webp",".heic",".gif",".mp4",".mkv",".mov",".webm",".avi"}:new[]{"*"})picker.FileTypeFilter.Add(ext);var picked=await picker.PickMultipleFilesAsync();
        var added=picked.Where(file=>!files.Any(f=>string.Equals(f.Path,file.Path,StringComparison.OrdinalIgnoreCase))).DistinctBy(file=>file.Path,StringComparer.OrdinalIgnoreCase).ToArray();if(files.Count+added.Length>128){Status.Text="Select up to 128 files per batch. No files were added.";return;}foreach(var file in added)files.Add((file.Path,file.Name));Status.Text=files.Count+" files selected";Render();
    }catch(Exception ex){Status.Text="Error: "+ex.Message;}finally{pickerOpen=false;}}
    private async void AddText(object s,RoutedEventArgs e){if(busy||offerDialog||pickerOpen)return;offerDialog=true;try{SaveForm();var input=new TextBox{AcceptsReturn=true,PlaceholderText="Text or link"};var content=new StackPanel{Spacing=8};content.Children.Add(input);content.Children.Add(Button("Paste clipboard",async(s,e)=>{try{var clip=Clipboard.GetContent();if(!clip.Contains(StandardDataFormats.Text)){Status.Text="Clipboard does not contain text.";return;}var value=await clip.GetTextAsync();if(Encoding.UTF8.GetByteCount(value)>1024*1024){Status.Text="Clipboard text exceeds 1 MiB.";return;}input.Text=value;}catch(Exception ex){Status.Text="Clipboard unavailable: "+ex.Message;}}));var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Add text",Content=content,PrimaryButtonText="Add",CloseButtonText="Cancel"};if(await ShowStyled(dialog)!=ContentDialogResult.Primary)return;if(files.Count>=128){Status.Text="Maximum 128 files";return;}if(string.IsNullOrEmpty(input.Text)||Encoding.UTF8.GetByteCount(input.Text)>1024*1024){Status.Text="Enter text up to 1 MiB.";return;}string name="Text-"+Guid.NewGuid().ToString("N")[..8]+".txt";string path=Path.Combine(root,name);await File.WriteAllTextAsync(path,input.Text);ownedTextFiles.Add(path);files.Add((path,name));Render();}catch(Exception ex){Status.Text="Error: "+ex.Message;}finally{offerDialog=false;}}
    private async void Pair(object s,RoutedEventArgs e){if(busy)return;var input=new TextBox{PlaceholderText="SN1:…",TextWrapping=TextWrapping.Wrap,AcceptsReturn=true};var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Trust a device",Content=new StackPanel{Spacing=8,Children={Text("Paste the card received directly from the other device. Verify its fingerprint independently. Both devices must add each other."),input}},PrimaryButtonText="Trust",CloseButtonText="Cancel"};if(await ShowStyled(dialog)==ContentDialogResult.Primary)await Work(()=>{peer=Request(new(){["op"]="pair",["card"]=input.Text})["peer"]!.GetValue<string>();return "Trusted device added";});}
    private async Task Transfer(bool send){SaveForm();bool manual=advanced;string target=endpoint;bool host=listener;if(manual&&target==""){Status.Text="Enter the local address and port";Render();return;}if(!send){var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Receive from trusted device?",Content="Accept one batch of up to 128 files. Existing files will not be overwritten.",PrimaryButtonText="Receive",CloseButtonText="Cancel"};if(await ShowStyled(dialog)!=ContentDialogResult.Primary){Render();return;}}
        var req=new JsonObject{["op"]=send?"send":"receive"};if(send){var a=new JsonArray();foreach(var f in files)a.Add(new JsonObject{["path"]=f.Path,["name"]=f.Name});req["files"]=a;}
        await Work(()=>{if(!manual){host=!send;if(host){var addresses=Request(new(){["op"]="local_addresses"})["addresses"]!.AsArray();if(addresses.Count!=1)throw new IOException("Choose a local address in Connection options.");target=addresses[0]!.GetValue<string>()+":45842";}else{var addresses=Request(new(){["op"]="discover",["role"]="send"})["addresses"]!.AsArray();if(addresses.Count==0)throw new IOException("Start receiving on your trusted device, then try again.");target=addresses[0]!.GetValue<string>();}}req["address"]=target;req["listen"]=host;var result=Request(req);if(send)files.Clear();return result["message"]!.GetValue<string>()+" · "+result["count"]+" files";});}
    private async Task Export(string source){try{var picker=new FileSavePicker();WinRT.Interop.InitializeWithWindow.Initialize(picker,WinRT.Interop.WindowNative.GetWindowHandle(this));var extension=Path.GetExtension(source);picker.FileTypeChoices.Add("File",new List<string>{string.IsNullOrEmpty(extension)?".bin":extension});picker.SuggestedFileName=Path.GetFileNameWithoutExtension(source);StorageFile target=await picker.PickSaveFileAsync();if(target!=null){await Task.Run(()=>File.Copy(source,target.Path,true));Status.Text="Copy saved";}}catch(Exception ex){Status.Text="Error: "+ex.Message;}}
}
