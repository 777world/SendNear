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
            if(kind=="file"){if(!File.Exists(value)||(File.GetAttributes(value)&System.IO.FileAttributes.ReparsePoint)!=0)throw new IOException("Received file no longer available");System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(value){UseShellExecute=true});}
            else if(kind=="folder"){if(!Directory.Exists(value))throw new IOException("Receive folder no longer available");System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(value){UseShellExecute=true});}
            else if(kind=="retry"){if(busy||offerDialog||pickerOpen||files.Count==0)return;var d=CurrentDevice(value);if(d==null){Status.Text="Recipient unavailable. Scan again.";return;}selectedDeviceId=value;page="Send";Render();Status.Text="Review your selection, then send again.";}
        }catch(Exception ex){Status.Text=ex.Message;}
    }
    private void AddFeedbackSettings(){
        if(feedback==null)return;Add(Micro("Notifications & sound"));BeginCard();
        void Toggle(string label,string key,bool fallback=true){var t=new ToggleSwitch{Header=label,IsOn=feedback.Get(key,fallback)};t.Toggled+=(s,e)=>{try{feedback.Set(key,t.IsOn);}catch(Exception ex){Status.Text=ex.Message;}};Add(t);}
        Toggle("System notifications","system");Toggle("In-app banners","banners");Toggle("Notification sounds","sounds");Toggle("Silent mode","silent",false);
        var volume=new Slider{Header="Sound volume",Minimum=0,Maximum=100,StepFrequency=1,Value=feedback.Volume};volume.ValueChanged+=(s,e)=>{try{feedback.SetVolume((int)e.NewValue);}catch(Exception ex){Status.Text=ex.Message;}};Add(volume);
        for(int i=0;i<Feedback.Events.Length;i++){string evt=Feedback.Events[i],label=Feedback.Labels[i];var row=new Grid{ColumnSpacing=12};row.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});row.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});var t=new ToggleSwitch{Header=label,IsOn=feedback.Get("event."+evt)};t.Toggled+=(s,e)=>feedback.Set("event."+evt,t.IsOn);row.Children.Add(t);var preview=Button("Preview",(s,e)=>feedback.Preview(evt));Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(preview,"Preview "+label+" sound");Grid.SetColumn(preview,1);row.Children.Add(preview);Add(row);}
        Add(Text("Sound previews respect Windows notification availability and quiet states.",12));if(feedback.Error!="")Add(Text("System notification status: "+feedback.Error,12));EndCard();
    }

    private bool pickerOpen;
    private bool showIdentityDetails;
    private volatile bool presenceReady;
    [DllImport("sendnear_engine.dll",EntryPoint="sendnear_progress",CallingConvention=CallingConvention.Cdecl)]
    private static extern int NativeProgress([Out]ulong[] values);
    private Microsoft.UI.Dispatching.DispatcherQueueTimer? progressTimer,inboxTimer;
    private bool inboxChecking,transferCancelable,cancelRequested;
    private ContentDialog? incomingDialog;
    private string incomingToken="";
    private bool incomingLocal;
    [DllImport("sendnear_engine.dll",EntryPoint="sendnear_cancel",CallingConvention=CallingConvention.Cdecl)]
    private static extern int NativeCancel();
    private void CancelTransfer(object sender,RoutedEventArgs e){
        if(!transferCancelable||cancelRequested)return;
        if(NativeCancel()==0){cancelRequested=true;CancelButton.IsEnabled=false;Status.Text="Cancelling transfer…";}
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
    private string DefaultReceiveDirectory=>Path.Combine(UserDataPaths.GetDefault().Downloads,"SendNear");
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
        Add(Micro("Desktop integration"));
        var trayToggle=new ToggleSwitch{Header=L("Keep running in notification area"),IsOn=tray!=null,IsEnabled=!busy};trayToggle.Toggled+=(s,e)=>{if(trayToggle.IsOn==(tray!=null))return;try{EnableTray(trayToggle.IsOn);SetPref("tray",trayToggle.IsOn?"true":"false");}catch(Exception ex){Status.Text=ex.Message;trayToggle.IsOn=tray!=null;}};Add(trayToggle);
        var start=new ToggleSwitch{Header=L("Launch at Windows sign-in"),IsOn=StartupEnabled(),IsEnabled=!busy&&IsInstalled};start.Toggled+=(s,e)=>{if(start.IsOn==StartupEnabled())return;try{SetStartup(start.IsOn);}catch(Exception ex){Status.Text=ex.Message;start.IsOn=StartupEnabled();}};Add(start);
        var menu=new ToggleSwitch{Header=L("Send from Explorer context menu"),IsOn=ContextEnabled(),IsEnabled=!busy&&IsInstalled};menu.Toggled+=(s,e)=>{if(menu.IsOn==ContextEnabled())return;try{SetContext(menu.IsOn);}catch(Exception ex){Status.Text=ex.Message;menu.IsOn=ContextEnabled();}};Add(menu);
        if(!IsInstalled)Add(Text("Startup and Explorer integration are available from the installed app.",12));
    }
    private readonly HashSet<string> receiveLocations=new(StringComparer.OrdinalIgnoreCase);
    private string ReceiveDirectory=>receiveOverride==""?DefaultReceiveDirectory:receiveOverride;
    private readonly System.Collections.Concurrent.ConcurrentDictionary<string,string> preferenceCache=new(StringComparer.Ordinal);
    private string Pref(string key,string fallback=""){if(preferenceCache.TryGetValue(key,out var cached))return cached=="\0"?fallback:cached;try{var p=Path.Combine(root,key+".txt");if(!File.Exists(p)){preferenceCache.TryAdd(key,"\0");return fallback;}var value=File.ReadAllText(p).Trim();preferenceCache.TryAdd(key,value);return value;}catch{return fallback;}}
    private void SetPref(string key,string value){var p=Path.Combine(root,key+".txt");AtomicPreferences.Write(p,value);preferenceCache[key]=value;}
    private void LoadOptions(){
        if(int.TryParse(Pref("control-port"),out int p)&&p>=1024&&p<=65535)controlPort=p;
        language=Pref("language","en");if(uint.TryParse(Pref("custom-accent"),System.Globalization.NumberStyles.HexNumber,null,out uint custom)&&custom<=0xffffff)customAccent=custom;
        receiveOverride=Pref("receive-folder");quickPeer=Pref("quick-peer");accentChoice=Pref("accent","Slate");oled=Pref("oled")=="true";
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
    private async Task ReceiveOffer(JsonObject offer,bool quick,bool qrAuto=false){
        string key=offer["session"]!.GetValue<string>(),name=offer["name"]!.GetValue<string>();feedback?.Cancel("incoming",key);JsonObject? result=null;string[]? published=null;
        transferCancelable=true;receivingTransfer=true;transferPeer=name;cancelRequested=false;await Work(()=>{var dir=ReceiveDirectory;Directory.CreateDirectory(dir);
            if((File.GetAttributes(dir)&System.IO.FileAttributes.ReparsePoint)!=0)throw new IOException("Receive folder is a link");
            var drive=new DriveInfo(Path.GetPathRoot(dir)!);long bytes=offer["bytes"]!.GetValue<long>();
            if(bytes<0||bytes>Math.Max(0,drive.AvailableFreeSpace-128L*1024*1024))throw new IOException("Not enough free storage");
            result=Request(new(){["op"]="offer_accept",["offer"]=offer.DeepClone(),["receive_dir"]=dir,["quick"]=quick,["qr_auto"]=qrAuto});
            published=ReceivePublication.Publish(result["directory"]!.GetValue<string>(),dir,result["files"]!.AsArray().Select(x=>x!.GetValue<string>()),RecordPublished);
            return "Received "+published.Length+" file(s) - saved to "+dir;
        });
        transferCancelable=false;CancelButton.Visibility=Visibility.Collapsed;if(result==null||published==null){FeedbackEvent("failed",key,cancelRequested?"Transfer cancelled":result==null?"Receive failed":"Receive publication incomplete",name+" - "+Status.Text);return;}
        string folder=ReceiveDirectory;var names=published.Select(x=>Path.GetFileName(x)).ToArray();var actions=new List<(string Label,string Kind,string Value)>();
        if(names.Length==1){string path=published[0];if(path.StartsWith(Path.GetFullPath(folder).TrimEnd(Path.DirectorySeparatorChar)+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase)&&File.Exists(path))actions.Add(("Open file","file",path));}
        actions.Add(("Open folder","folder",folder));FeedbackEvent("received",key,"Files received",(names.Length==1?names[0]:names.Length+" files")+" from "+name,actions.ToArray());
    }
    private bool listener=false, advanced=false, scanning=false, visible=true, offerDialog=false;
    private readonly HashSet<string> seenOffers=new();
    [DllImport("sendnear_engine.dll",EntryPoint="sendnear_presence_stop",CallingConvention=CallingConvention.Cdecl)]
    private static extern int StopPresence();
    private JsonArray nearby=new();
    private StackPanel? deviceRows;
    private Microsoft.UI.Dispatching.DispatcherQueueTimer? discoveryTimer;
    private TextBox? address;
    private ToggleSwitch? listen;
    [DllImport("sendnear_engine.dll",EntryPoint="sendnear_app_request",CallingConvention=CallingConvention.Cdecl)]
    private static extern int Native([In]byte[] root,nuint rootLen,[In]byte[] req,nuint reqLen,[Out]byte[] output,nuint capacity);
    public MainWindow(){
        InitializeComponent();LoadOptions();feedback=new Feedback(root,DispatcherQueue,FeedbackAction);Title="SendNear";AppWindow.Resize(new Windows.Graphics.SizeInt32(1080,760));
        ExtendsContentIntoTitleBar=true;SetTitleBar(TitleRegion);ConfigureNavigationMotion();
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory,"Assets","SendNear.ico"));
        Shell.ActualThemeChanged+=(s,e)=>{UpdateChrome();if(!busy){SaveForm();Render();}};
        if(File.Exists(Path.Combine(root,"appearance.txt"))&&Enum.TryParse<ElementTheme>(File.ReadAllText(Path.Combine(root,"appearance.txt")),out var mode))Shell.RequestedTheme=mode;
        UpdateChrome();
        Shell.SizeChanged+=(s,e)=>{DockColumn.Width=new GridLength(e.NewSize.Width<720?180:246);RailColumn.Width=new GridLength(e.NewSize.Width>=1280?320:0);RailSurface.Visibility=e.NewSize.Width>=1280?Visibility.Visible:Visibility.Collapsed;Body.Padding=new Thickness(e.NewSize.Width<720?12:20);};
        Directory.CreateDirectory(root);LoadFavorites();if(File.Exists(Path.Combine(root,"animations.txt"))&&bool.TryParse(File.ReadAllText(Path.Combine(root,"animations.txt")),out var motion))animations=motion;if(File.Exists(Path.Combine(root,"visibility.txt"))&&bool.TryParse(File.ReadAllText(Path.Combine(root,"visibility.txt")),out var shown))visible=shown;Render();_ = Refresh();
        discoveryTimer=DispatcherQueue.CreateTimer();discoveryTimer.Interval=TimeSpan.FromSeconds(3);discoveryTimer.Tick+=async(s,e)=>{if(!busy&&!offerDialog){DrainExternalSelection();if(!pickerOpen)await RefreshNearby();}};discoveryTimer.Start();inboxTimer=DispatcherQueue.CreateTimer();inboxTimer.Interval=TimeSpan.FromMilliseconds(250);inboxTimer.Tick+=async(s,e)=>await CheckInbox();inboxTimer.Start();progressTimer=DispatcherQueue.CreateTimer();progressTimer.Interval=TimeSpan.FromMilliseconds(250);progressTimer.Tick+=(s,e)=>UpdateProgress();progressTimer.Start();AppWindow.Closing+=(s,e)=>{if(!exiting&&tray!=null){e.Cancel=true;HideWindow();}else if(busy){e.Cancel=true;Status.Text="A transfer is active. Close when it finishes.";}};if(Pref("tray")=="true")try{EnableTray(true);}catch(Exception ex){Status.Text=ex.Message;}Closed+=(s,e)=>{feedback?.Dispose();tray?.Dispose();discoveryTimer.Stop();inboxTimer?.Stop();progressTimer.Stop();if(!busy){foreach(var path in ownedTextFiles.ToArray())ReleaseText(path);}_ = Task.Run(()=>StopPresence());};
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
        ulong[] p=new ulong[3];if(NativeProgress(p)!=0)return;CancelButton.Visibility=transferCancelable&&p[0]>0?Visibility.Visible:Visibility.Collapsed;CancelButton.IsEnabled=!cancelRequested;if(p[0]==0)return;
        bool pending=p[0]==1&&!cancelRequested;
        SetPendingApproval(pending);BusyBar.Visibility=pending?Visibility.Collapsed:Visibility.Visible;
        BusyBar.IsIndeterminate=(p[0]!=3&&p[0]!=5)||p[2]==0||p[1]>=p[2];
        double percent=BusyBar.IsIndeterminate?0:Math.Clamp(100.0*p[1]/p[2],0,99);
        if(!BusyBar.IsIndeterminate)BusyBar.Value=percent;
        TransferPercent.Text=BusyBar.IsIndeterminate||p[0]!=3?"":$"{percent:F0}%";
        string detail=p[0] switch {1=>"Waiting for acceptance",2=>"Preparing and authenticating",4=>receivingTransfer?"Finalizing received file":"Waiting for receiver verification",3 when p[1]>=p[2]=>receivingTransfer?"Finalizing received file":"Waiting for receiver verification",5=>$"Verifying current file · {p[1]/1048576.0:F2} / {p[2]/1048576.0:F2} MiB",_=>$"{p[1]/1048576.0:F2} / {p[2]/1048576.0:F2} MiB"};
        if(!BusyBar.IsIndeterminate)detail+=SpeedText(p[0],p[1],p[2]);else ResetRate();
        if(cancelRequested)detail="Cancelling transfer…";if(ProgressDetail.Text!=detail)ProgressDetail.Text=detail;
        RailProgress.Visibility=pending?Visibility.Collapsed:Visibility.Visible;RailProgress.IsIndeterminate=BusyBar.IsIndeterminate;RailProgress.Value=BusyBar.Value;RailState.Text=ProgressDetail.Text;
    }
    private void UpdateChrome(){
        bool dark=Shell.ActualTheme==ElementTheme.Dark;
        BrandLockup.Source=new Microsoft.UI.Xaml.Media.Imaging.SvgImageSource(new Uri("ms-appx:///Assets/lockup-horizontal-"+(dark?"light":"dark")+".svg"));
        Shell.Background=Tone("surface");foreach(var b in new[]{TitleSurface,NavSurface,DockSurface,StatusSurface,StageHeader,DestinationSurface,RailSurface}){b.Background=Tone("raised");b.BorderBrush=Tone("line");}
        BuildLabel.Foreground=Tone("muted");Status.Foreground=Tone("secondary");ProgressDetail.Foreground=Tone("secondary");ProgressDetail.FontFamily=new FontFamily("Segoe UI");TransferPanel.Background=Tone("raised");TransferPanel.BorderBrush=Tone("line");TransferHeading.Foreground=Tone("ink");TransferPercent.Foreground=Tone("ink");
        BusyBar.Foreground=AccentFill();RailProgress.Foreground=AccentFill();
        foreach(var t in new[]{PageTitle,DestinationName,RailState})t.Foreground=Tone("ink");
        foreach(var t in new[]{SelectionSummary,DestinationLabel,RailHeading})t.Foreground=Tone("secondary");
        DockPair.Background=Tone("raised");DockPair.Foreground=Tone("secondary");DockPair.BorderBrush=Tone("line");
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
    private JsonObject Request(JsonObject req){
        byte[] a=Encoding.UTF8.GetBytes(root),b=Encoding.UTF8.GetBytes(req.ToJsonString()),output=new byte[65536];
        int n=Native(a,(nuint)a.Length,b,(nuint)b.Length,output,(nuint)output.Length);
        if(n<=0||n>output.Length)throw new IOException("Native engine failed");
        JsonNode data=JsonNode.Parse(Encoding.UTF8.GetString(output,0,n))!;
        if(data["ok"]?.GetValue<bool>()!=true)throw new IOException(data["error"]?.GetValue<string>()??"Operation failed");
        return data["data"]!.AsObject();
    }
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
    private void UpdateScanButton(){if(scanButton!=null&&scanButton.IsEnabled==busy)scanButton.IsEnabled=!busy;}
    private JsonObject? CurrentDevice(string id)=>nearby.OfType<JsonObject>().FirstOrDefault(d=>d["id"]?.GetValue<string>()==id)??(manualDevice?["id"]?.GetValue<string>()==id?manualDevice:null);
    private void PopulateDevices(){
        if(deviceRows==null)return;
        RememberDevices();
        if(nearbyCountText!=null){string count=nearby.Count+" devices";if(nearbyCountText.Text!=count)nearbyCountText.Text=count;}
        if(discoveryEmpty!=null){var state=!favoritesOnly&&nearby.Count==0&&manualDevice==null&&favorites.Count==0?Visibility.Visible:Visibility.Collapsed;if(discoveryEmpty.Visibility!=state)discoveryEmpty.Visibility=state;}
        var model=new JsonArray();
        foreach(var dev in observedDevices.Values){string id=dev["id"]!.GetValue<string>();model.Add(new JsonArray(JsonValue.Create(id),JsonValue.Create(dev["name"]?.GetValue<string>()),JsonValue.Create(dev["platform"]?.GetValue<string>()),JsonValue.Create(CurrentDevice(id)!=null),JsonValue.Create(nearby.OfType<JsonObject>().Any(x=>x["id"]?.GetValue<string>()==id))));}
        string key=model.ToJsonString()+"|"+selectedDeviceId+"|"+(files.Count>0)+"|"+busy+"|"+peer+"|"+string.Join(",",missedPeers.Select(k=>k.Key+":"+k.Value));
        if(key!=renderedDevices){
            renderedDevices=key;deviceRows.Children.Clear();
            foreach(var remembered in observedDevices.Values.Where(d=>!favoritesOnly||favorites.ContainsKey(d["id"]!.GetValue<string>())).OrderByDescending(d=>favorites.ContainsKey(d["id"]!.GetValue<string>()))){
                string id=remembered["id"]!.GetValue<string>();var current=CurrentDevice(id);bool online=nearby.OfType<JsonObject>().Any(x=>x["id"]?.GetValue<string>()==id);bool manual=current!=null&&!online;
                var dev=current??remembered;string name=dev["name"]!.GetValue<string>();
                var detail=online?(id==selectedDeviceId?"Selected \u00b7 nearby":files.Count>0?"Nearby \u00b7 tap to send":"Nearby \u00b7 approval required"):manual?"Manual route \u00b7 verify on send":"Not detected";if(verifiedPeers.ContainsKey(id)){int misses=missedPeers.GetValueOrDefault(id,0);detail=misses>=2?"Connection lost":misses==1?"Checking connection":"Connected · verified";}else if(id==peer)detail=online?"Trusted · nearby":"Trusted · not connected";if(favorites.ContainsKey(id))detail+=" \u00b7 Favorite";
                var row=DeviceCard(name,detail,dev["platform"]?.GetValue<string>()=="phone",current!=null?(s,e)=>{var latest=CurrentDevice(id);if(latest!=null)SelectDestination(latest);}:null);
                if(current==null)row.Opacity=.65;
                var item=new Grid{ColumnSpacing=4};item.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});item.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});
                item.Children.Add(row);var info=Button("Details",async(s,e)=>await PeerDetails(id));info.Content=new FontIcon{Glyph="\uE946",FontSize=16};info.Width=38;info.Padding=new Thickness(4);Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(info,"Details for "+name);ToolTipService.SetToolTip(info,"Device details");Grid.SetColumn(info,1);item.Children.Add(info);deviceRows.Children.Add(item);
            }
        }
        if(favoritesOnly&&favorites.Count==0&&deviceRows.Children.Count==0)deviceRows.Children.Add(Text("No favorites yet. Switch to all devices and open device details to add one.",12));
        UpdateScanButton();UpdateDestination();
    }
    // The receive hero and gallery/QR previews share the same visibility-aware animation lifecycle.
    // No UI-thread animation callbacks while the window is hidden, minimized or the visual is off-screen.
    private void BindSignalMotion(FrameworkElement stage,bool animate,string style,double period,List<Action<double>> tracks,bool viewportAware=true){
        if(!animate)return;
        var timer=DispatcherQueue.CreateTimer();
        timer.Interval=TimeSpan.FromMilliseconds(style=="Minimal"?66:16);
        var clock=System.Diagnostics.Stopwatch.StartNew();
        var visibilityTokens=new List<(UIElement Element,long Token)>();
        bool loaded=false, inViewport=true;
        void Sync(){
            bool active=loaded&&inViewport&&Motion&&AppWindow.IsVisible&&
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
            if(!OperatingSystem.IsWindowsVersionAtLeast(10,0,19041)&&!Motion){timer.Stop();return;}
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
            AppWindow.Changed+=WindowChanged;Activated+=WindowActivated;if(OperatingSystem.IsWindowsVersionAtLeast(10,0,19041))motionSettings.AnimationsEnabledChanged+=MotionChanged;
            Sync();
        };
        stage.Unloaded+=(s,e)=>{
            if(!loaded)return;loaded=false;timer.Stop();
            AppWindow.Changed-=WindowChanged;Activated-=WindowActivated;if(OperatingSystem.IsWindowsVersionAtLeast(10,0,19041))motionSettings.AnimationsEnabledChanged-=MotionChanged;
            foreach(var entry in visibilityTokens)entry.Element.UnregisterPropertyChangedCallback(UIElement.VisibilityProperty,entry.Token);
            visibilityTokens.Clear();
        };
    }

    // WaveLink: mirrored signal trajectories and counter-flowing packets.
    private FrameworkElement CreateOrbit(double size,bool animate=true,string? shapeOverride=null){
        string shape=shapeOverride??SignalShape;if(shape!="WaveLink")return CreateSignalVariant(size,animate,shape);
        var stage=new Canvas{Width=size,Height=size*.64,HorizontalAlignment=HorizontalAlignment.Center};
        double left=size*.13,w=size*.74,y=size*.32,h=size*.22;
        double Curve(double t)=>Math.Sin(t*Math.PI)*Math.Sin(t*2*Math.PI);
        string style=AnimationStyle;double period=style=="Minimal"?4200:style=="Pulse"?3000:2400;
        var tracks=new List<Action<double>>();
        void Track(DependencyObject target,string property,Func<double,double> value,int samples=48){
            tracks.Add(t=>{double v=value(t);if(target is CompositeTransform c){switch(property){case "TranslateX":c.TranslateX=v;break;case "TranslateY":c.TranslateY=v;break;case "ScaleX":c.ScaleX=v;break;case "ScaleY":c.ScaleY=v;break;}}else if(target is UIElement e&&property=="Opacity")e.Opacity=v;});
        }
        foreach(int sign in new[]{-1,1}){
            var path=new Microsoft.UI.Xaml.Shapes.Polyline{Stroke=Tone("accent"),Opacity=.23,StrokeThickness=Math.Max(1,size*.012),StrokeLineJoin=PenLineJoin.Round,StrokeStartLineCap=PenLineCap.Round,StrokeEndLineCap=PenLineCap.Round};
            for(int k=0;k<=40;k++){double t=k/40d;path.Points.Add(new Windows.Foundation.Point(left+w*t,y+sign*h*Curve(t)));}
            stage.Children.Add(path);
        }
        var halo=new Border{Width=size*.21,Height=size*.21,Background=AccentFill(),Opacity=.08,CornerRadius=new CornerRadius(size*.034),RenderTransformOrigin=new Windows.Foundation.Point(.5,.5)};
        var haloTransform=new CompositeTransform();halo.RenderTransform=haloTransform;Canvas.SetLeft(halo,size*.395);Canvas.SetTop(halo,y-size*.105);stage.Children.Add(halo);
        double Breath(double t)=>.5-.5*Math.Cos(t*2*Math.PI);
        Track(halo,"Opacity",t=>.055+.06*Breath(t),24);Track(haloTransform,"ScaleX",t=>.9+.17*Breath(t),24);Track(haloTransform,"ScaleY",t=>.9+.17*Breath(t),24);
        var core=new Border{Width=size*.076,Height=size*.076,CornerRadius=new CornerRadius(size*.014),Background=AccentFill(),Opacity=.84,RenderTransformOrigin=new Windows.Foundation.Point(.5,.5),RenderTransform=new RotateTransform{Angle=45}};
        Canvas.SetLeft(core,size*.462);Canvas.SetTop(core,y-size*.038);stage.Children.Add(core);
        for(int i=0;i<2;i++){
            double cx=left+i*w,r=size*.061;
            var endpoint=new Border{Width=2*r,Height=2*r,CornerRadius=new CornerRadius(size*.021),BorderBrush=Tone("line"),BorderThickness=new Thickness(Math.Max(1,size*.012))};Canvas.SetLeft(endpoint,cx-r);Canvas.SetTop(endpoint,y-r);stage.Children.Add(endpoint);
            var dot=new Microsoft.UI.Xaml.Shapes.Ellipse{Width=size*.032,Height=size*.032,Fill=AccentFill(),Opacity=.67};Canvas.SetLeft(dot,cx-size*.016);Canvas.SetTop(dot,y-size*.016);stage.Children.Add(dot);
        }
        for(int i=0;i<6;i++){
            int sign=i<3?1:-1,slot=i%3;double offset=slot*.13+(sign<0?.42:0),radius=size*(slot==0?.024:.012);
            double Phase(double t)=>(t+offset)%1;
            double X(double t){double phase=Phase(t);return w*(sign>0?phase:1-phase);}
            double Y(double t){double phase=Phase(t),u=sign>0?phase:1-phase;return sign*h*Curve(u)+(style=="Glitch"?size*.008*Math.Sin(phase*Math.PI*8):0);}
            double Alpha(double t){double envelope=Math.Sin(Math.PI*Phase(t));return Math.Min(1,envelope*5)*(style=="Minimal"?.75:style=="Flicker"?.68+.3*envelope:.18+.82*envelope);}
            var transform=new CompositeTransform{TranslateX=X(.24),TranslateY=Y(.24)};
            var dot=new Microsoft.UI.Xaml.Shapes.Ellipse{Width=radius*2,Height=radius*2,Fill=AccentFill(),Opacity=Alpha(.24),RenderTransformOrigin=new Windows.Foundation.Point(.5,.5),RenderTransform=transform};
            Canvas.SetLeft(dot,left-radius);Canvas.SetTop(dot,y-radius);stage.Children.Add(dot);
            Track(transform,"TranslateX",X,96);Track(transform,"TranslateY",Y,96);Track(dot,"Opacity",Alpha,96);
            if(style=="Pulse"){Track(transform,"ScaleX",t=>.75+.4*Math.Sin(Math.PI*Phase(t)),48);Track(transform,"ScaleY",t=>.75+.4*Math.Sin(Math.PI*Phase(t)),48);}
        }
        BindSignalMotion(stage,animate,style,period,tracks);
        return stage;
    }
    private FrameworkElement CreateDiscoveryEmpty(){
        var panel=new StackPanel{Spacing=7,Padding=new Thickness(12,12,12,10)};
        panel.Children.Add(CreateOrbit(64));
var heading=Text("Looking for devices",14,true);heading.TextAlignment=TextAlignment.Center;panel.Children.Add(heading);
        var hint=Text("Open SendNear on another device on the same Wi-Fi.",12);hint.TextAlignment=TextAlignment.Center;panel.Children.Add(hint);return panel;
    }
    // Brand-derived mark, with a single breathing ring. No fake transfer percentage.
    private FrameworkElement RequestMark(double size,ContentDialog? owner=null){
        var stage=new Canvas{Width=size,Height=size,HorizontalAlignment=HorizontalAlignment.Center,VerticalAlignment=VerticalAlignment.Center};
        var surface=new Border{Width=size*.76*2/2,Height=size*.66,Background=Tone("accentSoft"),CornerRadius=new CornerRadius(size*.21)};
        Canvas.SetLeft(surface,size*.12);Canvas.SetTop(surface,size*.17);stage.Children.Add(surface);
        var arcs=new Microsoft.UI.Xaml.Shapes.Path{Stroke=Tone("accent"),StrokeThickness=1.5,StrokeStartLineCap=PenLineCap.Round,StrokeEndLineCap=PenLineCap.Round,
            RenderTransformOrigin=new Windows.Foundation.Point(.5,.5),Width=size,Height=size};
        var geometry=new PathGeometry();
        foreach(double degrees in new[]{198.0,18.0}){
            Windows.Foundation.Point Point(double angle){double r=size*.40,a=angle*Math.PI/180;return new(size*.5+r*Math.Cos(a),size*.5+r*Math.Sin(a));}
            var figure=new PathFigure{StartPoint=Point(degrees),IsClosed=false};
            figure.Segments.Add(new ArcSegment{Point=Point(degrees+57),Size=new Windows.Foundation.Size(size*.40,size*.40),SweepDirection=SweepDirection.Clockwise});
            geometry.Figures.Add(figure);
        }
        arcs.Data=geometry;var transform=new CompositeTransform();arcs.RenderTransform=transform;stage.Children.Add(arcs);
        var mark=new Image{Width=size*.47,Height=size*.36,Stretch=Stretch.Uniform,Source=new Microsoft.UI.Xaml.Media.Imaging.SvgImageSource(
            new Uri("ms-appx:///Assets/request-mark-"+(Shell.ActualTheme==ElementTheme.Dark?"light":"dark")+".svg"))};
        Canvas.SetLeft(mark,size*.265);Canvas.SetTop(mark,size*.32);stage.Children.Add(mark);
        var tracks=new List<Action<double>>{t=>{double wave=.5-.5*Math.Cos(t*Math.PI*2);transform.ScaleX=transform.ScaleY=1+.14*wave;arcs.Opacity=.55+.35*wave;}};
        var timer=DispatcherQueue.CreateTimer();timer.Interval=TimeSpan.FromMilliseconds(33);
        var clock=System.Diagnostics.Stopwatch.StartNew();bool mounted=false;
        void Sync(){
            bool active=mounted&&Motion&&AppWindow.IsVisible&&
                !(AppWindow.Presenter is Microsoft.UI.Windowing.OverlappedPresenter p&&p.State==Microsoft.UI.Windowing.OverlappedPresenterState.Minimized);
            if(active&&!timer.IsRunning)timer.Start();else if(!active&&timer.IsRunning)timer.Stop();
        }
        timer.Tick+=(s,e)=>{if(!Motion||!AppWindow.IsVisible){timer.Stop();return;}foreach(var track in tracks)track(clock.Elapsed.TotalMilliseconds%2600/2600);};
        void Changed(Microsoft.UI.Windowing.AppWindow s,Microsoft.UI.Windowing.AppWindowChangedEventArgs e)=>Sync();
        void Activation(object s,WindowActivatedEventArgs e)=>Sync();
        void MotionChanged(Windows.UI.ViewManagement.UISettings s,object e)=>DispatcherQueue.TryEnqueue(Sync);
        void Mount(){if(mounted)return;mounted=true;AppWindow.Changed+=Changed;Activated+=Activation;
            if(OperatingSystem.IsWindowsVersionAtLeast(10,0,19041))motionSettings.AnimationsEnabledChanged+=MotionChanged;Sync();}
        void Unmount(){if(!mounted)return;mounted=false;Sync();AppWindow.Changed-=Changed;Activated-=Activation;
            if(OperatingSystem.IsWindowsVersionAtLeast(10,0,19041))motionSettings.AnimationsEnabledChanged-=MotionChanged;}
        if(owner!=null){owner.Opened+=(s,e)=>Mount();owner.Closed+=(s,e)=>Unmount();}
        else{stage.Loaded+=(s,e)=>Mount();stage.Unloaded+=(s,e)=>Unmount();}
        return stage;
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
                dialog.Resources["ContentDialogMaxWidth"]=460d;
                dialog.Resources["ContentDialogMinWidth"]=Math.Min(360d,Math.Max(260d,Shell.ActualWidth-48));
                dialog.DefaultButton=ContentDialogButton.None;
                var declineStyle=new Style(typeof(Button));declineStyle.Setters.Add(new Setter(Control.BackgroundProperty,Tone("raised")));declineStyle.Setters.Add(new Setter(Control.ForegroundProperty,Tone("ink")));declineStyle.Setters.Add(new Setter(Control.BorderBrushProperty,Tone("line")));declineStyle.Setters.Add(new Setter(Control.CornerRadiusProperty,new CornerRadius(10)));declineStyle.Setters.Add(new Setter(FrameworkElement.MinHeightProperty,44d));dialog.CloseButtonStyle=declineStyle;
                var acceptStyle=new Style(typeof(Button));acceptStyle.Setters.Add(new Setter(Control.BackgroundProperty,AccentFill()));acceptStyle.Setters.Add(new Setter(Control.ForegroundProperty,Tone("accentInk")));acceptStyle.Setters.Add(new Setter(Control.CornerRadiusProperty,new CornerRadius(10)));acceptStyle.Setters.Add(new Setter(FrameworkElement.MinHeightProperty,44d));dialog.PrimaryButtonStyle=acceptStyle;
                incomingDialog=dialog;incomingToken=token;incomingLocal=local;var answer=await ShowStyled(dialog);incomingDialog=null;incomingToken="";incomingLocal=false;if(answer==ContentDialogResult.Primary)await ReceiveOffer(offer,false);else{feedback?.Cancel("incoming",token);while(presenceUpdating)await Task.Delay(20);try{await Task.Run(()=>Request(new(){["op"]="offer_decline",["offer"]=offer.DeepClone()}));}catch{}}
            }finally{offerDialog=false;}return;
        }
    }
    private async Task ChooseDevice(JsonObject dev){
        if(busy||offerDialog)return;if(files.Count==0){Status.Text="Choose files first.";return;}
        var a=new JsonArray();foreach(var f in files)a.Add(new JsonObject{["path"]=f.Path,["name"]=f.Name});
        string name=dev["name"]!.GetValue<string>(),publicCard=dev["card"]!.GetValue<string>(),target=dev["addresses"]!.AsArray()[0]!.GetValue<string>();
        string key=Guid.NewGuid().ToString("N"),summary=files.Count==1?files[0].Name:files.Count+" files";bool sent=false;transferCancelable=true;receivingTransfer=false;transferPeer=name;cancelRequested=false;
        await Work(()=>{
            var prepared=Request(new(){["op"]="offer_prepare",["card"]=publicCard,["files"]=a.DeepClone()});
            DispatcherQueue.TryEnqueue(()=>{Status.Text="Waiting for "+name+" to accept.\nSecurity code: "+prepared["code"];});
            var r=Request(new(){["op"]="offer_send",["card"]=publicCard,["address"]=target,["name"]=alias,["session"]=prepared["session"]!.GetValue<string>(),["files"]=a,["direct"]=dev["control"]?.GetValue<bool>()==true});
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
    private async Task Work(Func<string> job){if(busy)return;ResetRate();busy=true;Status.Text="Preparing…";BusyBar.IsIndeterminate=true;BusyBar.Value=0;BusyBar.Visibility=Visibility.Visible;TransferPanel.Visibility=Visibility.Visible;TransferHeading.Text=transferCancelable?(receivingTransfer?"Receiving from ":"Sending to ")+transferPeer:"Preparing";TransferPercent.Text="";Status.Visibility=receivingTransfer?Visibility.Collapsed:Visibility.Visible;Render();while(presenceUpdating)await Task.Delay(20);try{Status.Text=await Task.Run(job);}catch(Exception ex){Status.Text=ex.Message=="Transfer cancelled"?"Transfer cancelled. Your selection is preserved.":"Error: "+ex.Message;}finally{busy=false;receivingTransfer=false;transferPeer="";SetPendingApproval(false);CancelButton.Visibility=Visibility.Collapsed;BusyBar.Visibility=Visibility.Collapsed;TransferPanel.Visibility=Visibility.Collapsed;Status.Visibility=Visibility.Visible;ProgressDetail.Text="";Render();}}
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
            (false,"surface")=>0xf2f0ea,(true,"surface")=>0x131311,
            (false,"raised")=>0xfaf9f5,(true,"raised")=>0x1b1a17,
            (false,"sunken")=>0xe8e5dd,(true,"sunken")=>0x201f1b,
            (false,"line")=>0xdcd7cc,(true,"line")=>0x2e2c27,
            (false,"ink")=>0x1a1917,(true,"ink")=>0xf3f0e9,
            (false,"secondary")=>0x5b564d,(true,"secondary")=>0xa49d91,
            (false,"muted")=>0x6f6759,(true,"muted")=>0x8b8375,
            (false,"accent")=>0xc0451d,(true,"accent")=>0xff7a45,
            (false,"accentInk")=>0xfff7f3,(true,"accentInk")=>0x24110a,
            (false,"accentSoft")=>0xf2e0d6,(true,"accentSoft")=>0x2c1d15,
            (false,"ok")=>0x3f6b3c,(true,"ok")=>0x86b06d,_=>0x808080};
        if(Dark&&oled)rgb=key switch{"surface"=>0x000000,"raised"=>0x0b0b0b,"sunken"=>0x141414,"line"=>0x303030,_=>rgb};
        if(accentChoice!="Ember")rgb=(accentChoice,Dark,key) switch{
            ("Ocean",false,"accent")=>0x075985,("Ocean",true,"accent")=>0x7dd3fc,("Ocean",false,"accentSoft")=>0xdceef8,("Ocean",true,"accentSoft")=>0x142f40,
            ("Forest",false,"accent")=>0x27653c,("Forest",true,"accent")=>0x86d7a3,("Forest",false,"accentSoft")=>0xe1eddf,("Forest",true,"accentSoft")=>0x183324,
            ("Slate",false,"accent")=>0x3d485b,("Slate",true,"accent")=>0xc6d2e5,("Slate",false,"accentSoft")=>0xe3e7ee,("Slate",true,"accentSoft")=>0x282f3a,
            (_ ,true,"accentInk")=>0x101820,(_,false,"accentInk")=>0xffffff,_=>rgb};
        if(accentChoice=="Custom"){uint custom=CustomPalette.Accent(customAccent,Dark);rgb=key switch{"accent"=>custom,"accentInk"=>CustomPalette.Ink(custom),"accentSoft"=>CustomPalette.Mix(Dark?0x1b1a17u:0xf2f0eau,custom,.16),_=>rgb};}
        if(!toneCache.TryGetValue(rgb,out var brush)){brush=new SolidColorBrush(ColorOf(rgb));toneCache[rgb]=brush;}return brush;
    }
    private TextBlock Text(string s,double size=14,bool bold=false)=>new(){Text=L(s),FontSize=size,Foreground=Tone(size<=12?"secondary":"ink"),FontFamily=new FontFamily("ms-appx:///Assets/Fonts/IBMPlexSans.ttf#IBM Plex Sans"),TextWrapping=TextWrapping.Wrap,FontWeight=bold?Microsoft.UI.Text.FontWeights.SemiBold:Microsoft.UI.Text.FontWeights.Normal};
    private TextBlock Micro(string s){var t=Text(s.ToUpperInvariant(),11,true);t.CharacterSpacing=160;t.FontFamily=new FontFamily("ms-appx:///Assets/Fonts/SpaceGrotesk.ttf#Space Grotesk");t.Foreground=Tone("muted");return t;}
    private readonly Windows.UI.ViewManagement.UISettings motionSettings=new();
    private bool Motion=>animations&&AnimationStyle!="Disabled"&&motionSettings.AnimationsEnabled;
    private Microsoft.UI.Xaml.Media.Animation.Storyboard? transition;
    private void Enter(FrameworkElement view){
        transition?.Stop();view.Opacity=1;view.RenderTransform=null;if(!Motion)return;
        string style=AnimationStyle;int ms=style switch{"Minimal"=>90,"Glitch"=>180,"Flicker"=>210,"Pulse"=>260,_=>220};
        var a=new Microsoft.UI.Xaml.Media.Animation.Storyboard();transition=a;
        var t=new CompositeTransform();view.RenderTransform=t;view.RenderTransformOrigin=new Windows.Foundation.Point(.5,.5);
        void Track(DependencyObject target,string prop,params (double At,double Value)[] points){
            var anim=new Microsoft.UI.Xaml.Media.Animation.DoubleAnimationUsingKeyFrames{Duration=new Duration(TimeSpan.FromMilliseconds(ms)),EnableDependentAnimation=true};
            foreach(var point in points)anim.KeyFrames.Add(new Microsoft.UI.Xaml.Media.Animation.LinearDoubleKeyFrame{KeyTime=Microsoft.UI.Xaml.Media.Animation.KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(ms*point.At)),Value=point.Value});
            Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTarget(anim,target);Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTargetProperty(anim,prop);a.Children.Add(anim);
        }
        switch(style){
            case "Glitch":Track(t,"TranslateX",(0,2),(.3,-1),(.65,.6),(1,0));Track(view,"Opacity",(0,.94),(1,1));break;
            case "Flicker":Track(view,"Opacity",(0,.86),(.55,.96),(1,1));break; // one gentle recovery, never repeated flashing
            case "Pulse":Track(t,"ScaleX",(0,.985),(.55,1.002),(1,1));Track(t,"ScaleY",(0,.985),(.55,1.002),(1,1));Track(view,"Opacity",(0,.96),(1,1));break;
            case "Minimal":Track(view,"Opacity",(0,.985),(1,1));break;
            default:Track(t,"TranslateY",(0,5),(.6,.8),(1,0));Track(view,"Opacity",(0,.94),(.6,.99),(1,1));break;
        }
        a.Completed+=(s,e)=>{if(transition==a){view.Opacity=1;view.RenderTransform=null;transition=null;}};a.Begin();
    }

    private string selectedDeviceId="";

    private readonly Dictionary<string,JsonObject> observedDevices=new();
    private readonly Dictionary<string,JsonObject> favorites=new();
    private bool favoritesOnly, animations=true;
    private string AnimationStyle=>Pref("animation-style","Smooth");
    private static readonly string[] SignalShapes={"WaveLink","Halo","Prism","Bloom","Flux","Constellation"};
    private static readonly string[] SignalDescriptions={"Interwoven signals and a breathing relay","Two tilted orbital paths with counterflow","Layered triangular paths and moving light","Three unfolding petals around a luminous core","Rounded rectangular circuits with flowing packets","A five-point constellation traced by moving stars"};
    private string SignalShape=>SignalShapes.Contains(Pref("signal-shape","Constellation"))?Pref("signal-shape","Constellation"):"Constellation";
    private async Task ChooseSignalShape(){
        if(busy||offerDialog||pickerOpen)return;offerDialog=true;
        try{
            var box=new StackPanel{Spacing=12};var preview=new Grid{Height=166,HorizontalAlignment=HorizontalAlignment.Stretch};
            var caption=Text("",13);caption.TextAlignment=TextAlignment.Center;
            var picker=new ComboBox{Header="Signal shape",ItemsSource=SignalShapes,HorizontalAlignment=HorizontalAlignment.Stretch,SelectedIndex=Array.IndexOf(SignalShapes,SignalShape)};
            void Refresh(){int index=Math.Max(0,picker.SelectedIndex);preview.Children.Clear();preview.Children.Add(CreateOrbit(242,true,SignalShapes[index]));caption.Text=SignalDescriptions[index];}
            picker.SelectionChanged+=(s,e)=>Refresh();box.Children.Add(preview);box.Children.Add(caption);box.Children.Add(picker);box.Children.Add(Text("Your shape follows the accent color and motion settings. Changes are applied when you save.",12));Refresh();
            var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Signal animation",Content=box,PrimaryButtonText="Save",CloseButtonText="Cancel"};
            if(await ShowStyled(dialog)==ContentDialogResult.Primary){SetPref("signal-shape",SignalShapes[Math.Max(0,picker.SelectedIndex)]);Render();}
        }catch(Exception ex){Status.Text=ex.Message;}finally{offerDialog=false;}
    }
    private static (double X,double Y) SignalPoint(string shape,int lane,double t){
        t-=Math.Floor(t);double a=t*2*Math.PI;double angle,r,x,y;
        switch(shape){
            case "Halo":x=.36*Math.Cos(a);y=.105*Math.Sin(a);angle=lane==0?.43:-.43;return(x*Math.Cos(angle)-y*Math.Sin(angle),x*Math.Sin(angle)+y*Math.Cos(angle));
            case "Prism":
                double f=t*3;int k=(int)f;double u=f-k;angle=-Math.PI/2+lane*Math.PI/3;
                double a0=angle+k*2*Math.PI/3,a1=a0+2*Math.PI/3;
                return (.32*((1-u)*Math.Cos(a0)+u*Math.Cos(a1)),.25*((1-u)*Math.Sin(a0)+u*Math.Sin(a1)));
            case "Bloom":angle=lane*2*Math.PI/3-Math.PI/2;r=.18*(1-Math.Cos(a));return (r*Math.Cos(a*.5+angle-Math.PI/2)*.92,r*Math.Sin(a*.5+angle-Math.PI/2)*.72);
            case "Flux":double scale=lane==0?1:.68;return(.36*scale*Math.Sign(Math.Cos(a))*Math.Pow(Math.Abs(Math.Cos(a)),.48),.22*scale*Math.Sign(Math.Sin(a))*Math.Pow(Math.Abs(Math.Sin(a)),.48));
            default:double q=t*5;int z=(int)q;double v=q-z;angle=-Math.PI/2+z*4*Math.PI/5;double next=angle+4*Math.PI/5;return (.35*((1-v)*Math.Cos(angle)+v*Math.Cos(next)),.25*((1-v)*Math.Sin(angle)+v*Math.Sin(next)));
        }
    }
    private FrameworkElement CreateSignalVariant(double size,bool animate,string shape){
        var stage=new Canvas{Width=size,Height=size*.64,HorizontalAlignment=HorizontalAlignment.Center,VerticalAlignment=VerticalAlignment.Center};
        string style=AnimationStyle;double period=style=="Minimal"?4200:style=="Pulse"?3000:2600;
        var tracks=new List<Action<double>>();
        void Track(DependencyObject target,string property,Func<double,double> value){
            tracks.Add(t=>{double v=value(t);if(target is CompositeTransform c){switch(property){case "TranslateX":c.TranslateX=v;break;case "TranslateY":c.TranslateY=v;break;case "ScaleX":c.ScaleX=v;break;case "ScaleY":c.ScaleY=v;break;}}else if(target is UIElement e&&property=="Opacity")e.Opacity=v;});
        }
        int lanes=shape=="Bloom"?3:shape=="Constellation"?1:2;
        for(int j=0;j<lanes;j++){
            var path=new Microsoft.UI.Xaml.Shapes.Polyline{Stroke=Tone("accent"),Opacity=j==0?.32:.21,StrokeThickness=Math.Max(1,size*.012),StrokeLineJoin=PenLineJoin.Round};
            for(int k=0;k<=120;k++){var pt=SignalPoint(shape,j,k/120d);path.Points.Add(new Windows.Foundation.Point(size*(.5+pt.X),size*(.32+pt.Y)));}
            stage.Children.Add(path);
        }
        var core=new Border{Width=size*.085,Height=size*.085,Background=AccentFill(),CornerRadius=new CornerRadius(size*.025),Opacity=.85,RenderTransformOrigin=new Windows.Foundation.Point(.5,.5)};
        var ct=new CompositeTransform{Rotation=shape=="Prism"||shape=="Constellation"?45:0};core.RenderTransform=ct;Canvas.SetLeft(core,size*.4575);Canvas.SetTop(core,size*.2775);stage.Children.Add(core);
        Track(ct,"ScaleX",t=>1+.12*Math.Sin(t*2*Math.PI));Track(ct,"ScaleY",t=>1+.12*Math.Sin(t*2*Math.PI));
        for(int i=0;i<6;i++){
            int lane=i%lanes,slot=i;double radius=size*(i<lanes?.024:.012);
            (double X,double Y) Point(double t){var p=SignalPoint(shape,lane,(lane%2==0?t:-t)+slot*.163);return(p.X*size,p.Y*size+(style=="Glitch"?size*.006*Math.Sin(t*16*Math.PI):0));}
            double Alpha(double t)=>style=="Minimal"?.8:style=="Flicker"?.74+.18*Math.Sin(t*2*Math.PI+slot):.68+.28*Math.Sin(t*2*Math.PI+slot);
            var pt=Point(.24);var transform=new CompositeTransform{TranslateX=pt.X,TranslateY=pt.Y};
            var dot=new Microsoft.UI.Xaml.Shapes.Ellipse{Width=radius*2,Height=radius*2,Fill=AccentFill(),Opacity=Alpha(.24),RenderTransform=transform,RenderTransformOrigin=new Windows.Foundation.Point(.5,.5)};
            Canvas.SetLeft(dot,size*.5-radius);Canvas.SetTop(dot,size*.32-radius);stage.Children.Add(dot);
            tracks.Add(t=>{var position=Point(t);transform.TranslateX=position.X;transform.TranslateY=position.Y;dot.Opacity=Alpha(t);});
            if(style=="Pulse"){Track(transform,"ScaleX",t=>.85+.15*Math.Sin(t*2*Math.PI+slot));Track(transform,"ScaleY",t=>.85+.15*Math.Sin(t*2*Math.PI+slot));}
        }
        BindSignalMotion(stage,animate,style,period,tracks);
        return stage;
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
    private TextBlock? nearbyCountText;
    private Button? scanButton;
    private FrameworkElement? discoveryEmpty;
    private TextBlock? receiveState,receiveHint;
    private void UpdateReceiveState(){if(page!="Receive"||receiveState==null||receiveHint==null)return;receiveState.Text=busy?"Operation in progress":!visible?"Hidden from nearby devices":presenceReady?"Ready to receive":"Waiting for local network";receiveState.Foreground=Tone(visible&&presenceReady&&!busy?"ink":"muted");receiveHint.Text=!visible?"Turn on visibility to receive.":presenceReady?"Keep SendNear open. Incoming files follow your approval settings.":"Check your local network or connection diagnostics.";}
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
            if(action=="Save a copy"){await Export(file);}
            else if(action=="Open file"){
                if(!File.Exists(file))throw new IOException("File no longer exists");
                // Never silently execute received programs or scripts.
                if(new[]{".exe",".msi",".bat",".cmd",".ps1",".com",".scr",".js",".vbs",".lnk",".reg",".apk"}.Contains(Path.GetExtension(file).ToLowerInvariant())){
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
            actions.Children.Add(Button("Open folder",(s,e)=>OpenReceivedFolder()));var clear=Button("Delete history",async(s,e)=>await ClearReceivedHistory());clear.IsEnabled=paths.Length>0&&!busy;actions.Children.Add(clear);host.Children.Add(actions);
            if(paths.Length==0){host.Children.Add(Text("No received files yet.",15));return;}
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
        row.Children.Add(new Border{Width=52,Height=52,CornerRadius=new CornerRadius(10),Background=Tone("sunken"),Child=preview});
        var labels=new StackPanel{Spacing=4,VerticalAlignment=VerticalAlignment.Center};var name=Text(Path.GetFileName(file),14,true);name.MaxLines=1;name.TextTrimming=TextTrimming.CharacterEllipsis;labels.Children.Add(name);labels.Children.Add(Text(File.GetLastWriteTime(file).ToString("g")+"  \u00b7  "+FileSize(file),12));Grid.SetColumn(labels,1);row.Children.Add(labels);
        var more=Button("\u22ee",(s,e)=>{});more.Width=38;more.Padding=new Thickness(6);Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(more,"Actions for "+Path.GetFileName(file));Grid.SetColumn(more,2);row.Children.Add(more);
        more.Click+=async(s,e)=>{if(busy||offerDialog)return;offerDialog=true;string? picked=null;try{
            var options=new StackPanel{Spacing=6};var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title=Path.GetFileName(file),Content=options,CloseButtonText="Cancel"};
            foreach(var action in file.StartsWith(Path.Combine(root,"received")+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase)?new[]{"Save a copy","Open file","Show in folder","Information"}:new[]{"Open file","Show in folder","Information","Delete from history"})options.Children.Add(Button(action,(a,b)=>{picked=action;dialog.Hide();}));
            await ShowStyled(dialog);if(picked!=null)await HistoryAction(file,picked);
        }finally{offerDialog=false;}};
        return row;
    }
    private void OpenReceivedHistory(object sender,RoutedEventArgs e){
        if(busy||offerDialog||pickerOpen)return;
        SaveForm();page="History";Render();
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
            var row=new StackPanel{Orientation=Orientation.Horizontal,Spacing=9,HorizontalAlignment=HorizontalAlignment.Center,VerticalAlignment=VerticalAlignment.Center};var spin=CreateOrbit(42);row.Children.Add(spin);var state=Text("Waiting for scan",14,true);row.Children.Add(state);content.Children.Add(row);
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
        var dev=Destination();DestinationName.Text=dev==null?"Choose a device on the left":dev["name"]!.GetValue<string>();
        SendButton.IsEnabled=!busy&&files.Count>0&&dev!=null;SendButton.Visibility=files.Count>0&&dev!=null?Visibility.Visible:Visibility.Collapsed;SendButton.Content=L("Send");
    }
    private async void SelectDestination(JsonObject dev){if(busy||offerDialog||pickerOpen)return;selectedDeviceId=dev["id"]!.GetValue<string>();if(page!="Send"){SaveForm();page="Send";Render();return;}if(files.Count>0&&AutoSend&&peer!=""&&peer==selectedDeviceId){await ChooseDevice(dev);return;}PopulateDevices();UpdateDestination();Status.Text="Choose files, then tap Send."; }
    private void BuildDock(){
        Dock.Children.Clear();var self=new Border{Padding=new Thickness(16,12,16,12),Child=DeviceCard(alias,"Windows · "+(visible?"Visible":"Hidden"),false,null)};Dock.Children.Add(self);
        var v=new ToggleSwitch{Header=L("Visible nearby"),IsOn=visible,IsEnabled=!busy,OnContent="Everyone on this network",OffContent="Hidden from everyone",FontSize=12};foreach(string k in new[]{"ToggleSwitchFillOn","ToggleSwitchFillOnPointerOver","ToggleSwitchFillOnPressed","ToggleSwitchStrokeOn","ToggleSwitchStrokeOnPointerOver","ToggleSwitchStrokeOnPressed"})v.Resources[k]=Tone("accent");
        v.Toggled+=async(s,e)=>{if(busy||v.IsOn==visible)return;try{AtomicPreferences.Write(Path.Combine(root,"visibility.txt"),v.IsOn.ToString());}catch(Exception ex){Status.Text="Could not save visibility: "+ex.Message;v.IsOn=visible;return;}visible=v.IsOn;if(visible)await Refresh();else await Work(()=>{if(StopPresence()!=0)throw new IOException("Could not hide device");return "Hidden from nearby devices";});};
        Dock.Children.Add(new Border{Height=1,Background=Tone("line")});Dock.Children.Add(new Border{Padding=new Thickness(16,8,16,8),Child=v});Dock.Children.Add(new Border{Height=1,Background=Tone("line")});var label=Micro("Nearby devices");label.Margin=new Thickness(16,12,16,8);Dock.Children.Add(label);
        var filter=Button(favoritesOnly?"Show all devices":"Show favorites",(s,e)=>{favoritesOnly=!favoritesOnly;BuildDock();});filter.Margin=new Thickness(12,0,12,8);Dock.Children.Add(filter);
        renderedDevices="";deviceRows=new StackPanel{Spacing=5};Dock.Children.Add(deviceRows);
        discoveryEmpty=CreateDiscoveryEmpty();Dock.Children.Add(discoveryEmpty);
        scanButton=Button("Scan again",async(s,e)=>{Status.Text="Scanning nearby devices\u2026";await RefreshNearby();});scanButton.Margin=new Thickness(12,8,12,4);Dock.Children.Add(scanButton);
        var manualButton=Button("Connect by address",async(s,e)=>await ManualAddress());manualButton.IsEnabled=!busy;manualButton.Margin=new Thickness(12,0,12,8);Dock.Children.Add(manualButton);PopulateDevices();
    }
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
    private void Add(UIElement e)=>(group??Body).Children.Add(e);
    private SolidColorBrush Brush(byte v)=>new(Windows.UI.Color.FromArgb(255,v,v,v));
    private void BeginCard(){var dark=Shell.ActualTheme==ElementTheme.Dark;var stack=new StackPanel{Spacing=10};var border=new Border{Background=Tone("raised"),BorderBrush=Tone("line"),BorderThickness=new Thickness(1),CornerRadius=new CornerRadius(8),Padding=new Thickness(16),Child=stack};Body.Children.Add(border);group=stack;}
    private void EndCard()=>group=null;
    private Button Button(string label,RoutedEventHandler handler,bool primary=false){bool dark=Shell.ActualTheme==ElementTheme.Dark;var b=new Button{Content=L(label),HorizontalAlignment=HorizontalAlignment.Stretch,Padding=new Thickness(12,9,12,9),CornerRadius=new CornerRadius(5),MinHeight=36,IsEnabled=!busy,Background=Tone("raised"),Foreground=Tone("ink"),BorderBrush=Tone("line"),BorderThickness=new Thickness(1)};if(primary){b.Background=AccentFill();b.Foreground=Tone("accentInk");b.BorderThickness=new Thickness(0);}b.Click+=handler;return b;}
    private FrameworkElement DeviceCard(string name,string detail,bool phone,RoutedEventHandler? action){
        var grid=new Grid{ColumnSpacing=14};grid.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(34)});grid.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});
        var symbol=new FontIcon{Glyph=phone?"\uE8EA":"\uE7F4",FontSize=19,Foreground=Tone("secondary")};grid.Children.Add(new Border{Width=34,Height=34,CornerRadius=new CornerRadius(7),Background=Tone("surface"),BorderBrush=Tone("line"),BorderThickness=new Thickness(1),Child=symbol});
        var labels=new StackPanel{Spacing=4};labels.Children.Add(Text(name,14,true));labels.Children.Add(Text(detail,11));Grid.SetColumn(labels,1);grid.Children.Add(labels);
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
            button.PointerEntered+=(s,e)=>Animate(1.045,-.75);
            button.PointerExited+=(s,e)=>Animate(1,0);
            button.PointerCanceled+=(s,e)=>Animate(1,0);
            button.IsEnabledChanged+=(s,e)=>{if(!button.IsEnabled)Animate(1,0);};
        }
    }
    private void Navigate(object sender,RoutedEventArgs e){if(pickerOpen||(busy&&!receivingTransfer)||(offerDialog&&!receivingTransfer))return;var next=((Button)sender).Tag as string??(string)((Button)sender).Content;next=next=="Activity"?"History":next;if(next==page)return;SaveForm();page=next;var clock=System.Diagnostics.Stopwatch.StartNew();Render();Enter(Body);System.Diagnostics.Debug.WriteLine("SendNear navigation "+page+" "+clock.Elapsed.TotalMilliseconds+" ms");}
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
    private void Render(){receiveState=null;receiveHint=null;nearbyCountText=null;Body.Children.Clear();group=null;deviceRows=null;address=null;listen=null;PageTitle.Text=L(page=="History"?"Activity":page);SelectionSummary.Text=page=="Send"&&files.Count>0?files.Count+" selected":page=="Receive"?"Approval required":"";DestinationSurface.Visibility=page=="Send"?Visibility.Visible:Visibility.Collapsed;RailState.Text=busy?"Preparing…":"No active transfers";RailProgress.Visibility=Visibility.Collapsed;foreach(Button b in Nav.Children){string tag=b.Tag as string??(string)b.Content;b.Tag=tag;b.Content=L(tag);bool active=tag==(page=="History"?"Activity":page);b.Background=Tone(active?"accentSoft":"raised");b.Foreground=Tone(active?"accent":"ink");b.BorderBrush=Tone("line");b.IsEnabled=!busy||receivingTransfer;}ReceiveActions.Visibility=page=="Receive"?Visibility.Visible:Visibility.Collapsed;ReceivedHistoryButton.IsEnabled=DeviceInfoButton.IsEnabled=!busy;BuildDock();
        if(page=="Send"){
            if(files.Count==0){
                var stage=new Grid{MinHeight=Math.Max(340,StageScroll.ActualHeight-40),AllowDrop=true};SizeChangedEventHandler resize=(sender,args)=>{if(stage.IsLoaded)stage.MinHeight=Math.Max(340,args.NewSize.Height-40);};stage.Loaded+=(sender,args)=>{stage.MinHeight=Math.Max(340,StageScroll.ActualHeight-40);StageScroll.SizeChanged+=resize;};stage.Unloaded+=(sender,args)=>StageScroll.SizeChanged-=resize;var dashed=new Microsoft.UI.Xaml.Shapes.Rectangle{Stroke=Tone("line"),StrokeThickness=1,RadiusX=12,RadiusY=12,StrokeDashArray=new DoubleCollection{5,5}};stage.Children.Add(dashed);
                var center=new StackPanel{Spacing=12,HorizontalAlignment=HorizontalAlignment.Center,VerticalAlignment=VerticalAlignment.Center,Padding=new Thickness(24),MaxWidth=520};

                var heading=Text("Drop files here",24,true);heading.TextAlignment=TextAlignment.Center;heading.FontFamily=new FontFamily("ms-appx:///Assets/Fonts/SpaceGrotesk.ttf#Space Grotesk");center.Children.Add(heading);
                var hint=Text("Choose files, then tap a nearby device.",12);hint.TextAlignment=TextAlignment.Center;center.Children.Add(hint);
                center.Children.Add(SelectionActions());

                stage.Children.Add(center);stage.DragOver+=(s,e)=>{if(!busy&&e.DataView.Contains(StandardDataFormats.StorageItems)){e.AcceptedOperation=DataPackageOperation.Copy;dashed.Stroke=Tone("accent");}};stage.DragLeave+=(s,e)=>dashed.Stroke=Tone("line");
                stage.Drop+=async(s,e)=>{var def=e.GetDeferral();try{if(busy)return;var items=await e.DataView.GetStorageItemsAsync();if(items.Any(item=>item is not StorageFile)){Status.Text="Folder selection is not supported yet. Choose individual files.";return;}var added=items.OfType<StorageFile>().Where(item=>!files.Any(f=>string.Equals(f.Path,item.Path,StringComparison.OrdinalIgnoreCase))).DistinctBy(item=>item.Path,StringComparer.OrdinalIgnoreCase).ToArray();if(files.Count+added.Length>32){Status.Text="Select up to 32 files per batch. No files were added.";return;}foreach(var item in added)files.Add((item.Path,item.Name));Render();}catch(Exception ex){Status.Text=ex.Message;}finally{def.Complete();}};Add(stage);
            }else{
                Add(SelectionActions());
                BeginCard();Add(Micro("Selection"));Add(Text(files.Count+" file(s) selected",13,true));Add(Text("Choose a nearby device to send.",12));foreach(var f in files.ToArray()){Add(new Border{Height=1,Background=Tone("line")});Add(FileRow(f));}EndCard();
            }
            UpdateDestination();
        }else if(page=="Receive"){
            var identity=new StackPanel{Spacing=14,HorizontalAlignment=HorizontalAlignment.Center,Margin=new Thickness(12,32,12,24),MaxWidth=420};
            var hero=CreateOrbit(242,visible);identity.Children.Add(hero);
            var who=Text(alias,32,true);who.TextAlignment=TextAlignment.Center;who.FontFamily=new FontFamily("ms-appx:///Assets/Fonts/SpaceGrotesk.ttf#Space Grotesk");identity.Children.Add(who);
            receiveState=Text("",14,true);receiveState.TextAlignment=TextAlignment.Center;identity.Children.Add(receiveState);
            receiveHint=Text("",13);receiveHint.TextAlignment=TextAlignment.Center;identity.Children.Add(receiveHint);UpdateReceiveState();
            var actions=new StackPanel{Orientation=Orientation.Horizontal,Spacing=8,HorizontalAlignment=HorizontalAlignment.Center};actions.Children.Add(Button("Receive via QR · one batch",ShowQr));actions.Children.Add(Button("Open folder",(s,e)=>{try{Directory.CreateDirectory(ReceiveDirectory);System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(ReceiveDirectory){UseShellExecute=true});}catch(Exception ex){Status.Text=ex.Message;}}));identity.Children.Add(actions);Add(identity);
        }else if(page=="History"){
            Add(Micro("Received files"));
            var host=new StackPanel{Spacing=8};Add(host);_ = LoadHistoryPage(host);

        }else{
            Add(Micro("Appearance"));
            var theme=new ComboBox{Header=L("Theme"),HorizontalAlignment=HorizontalAlignment.Stretch,ItemsSource=new[]{"System","Light","Dark"},SelectedIndex=Shell.RequestedTheme==ElementTheme.Light?1:Shell.RequestedTheme==ElementTheme.Dark?2:0,IsEnabled=!busy};
            theme.SelectionChanged+=(s,e)=>{if(busy||offerDialog||pickerOpen||theme.SelectedIndex<0)return;var mode=theme.SelectedIndex==1?ElementTheme.Light:theme.SelectedIndex==2?ElementTheme.Dark:ElementTheme.Default;try{AtomicPreferences.Write(Path.Combine(root,"appearance.txt"),mode.ToString());Shell.RequestedTheme=mode;}catch(Exception ex){Status.Text="Could not save appearance: "+ex.Message;}};Add(theme);
            var motion=new ToggleSwitch{Header=L("Interface animations"),IsOn=animations,IsEnabled=!busy};motion.Toggled+=(s,e)=>{if(busy||animations==motion.IsOn)return;try{AtomicPreferences.Write(Path.Combine(root,"animations.txt"),motion.IsOn.ToString());animations=motion.IsOn;Render();}catch(Exception ex){Status.Text="Could not save appearance: "+ex.Message;motion.IsOn=animations;}};Add(motion);
            string[] styles={"Smooth","Glitch","Flicker","Pulse","Minimal","Disabled"};var style=new ComboBox{Header="Animation style",ItemsSource=styles,SelectedIndex=Math.Max(0,Array.IndexOf(styles,AnimationStyle)),HorizontalAlignment=HorizontalAlignment.Stretch,IsEnabled=!busy};style.SelectionChanged+=(s,e)=>{if(style.SelectedItem is string value&&value!=AnimationStyle){SetPref("animation-style",value);Render();}};Add(style);Add(Button("Signal shape: "+SignalShape,async(s,e)=>await ChooseSignalShape()));
            var oledToggle=new ToggleSwitch{Header=L("Pure black in dark mode"),IsOn=oled,IsEnabled=!busy};oledToggle.Toggled+=(s,e)=>{if(oled==oledToggle.IsOn)return;SetPref("oled",oledToggle.IsOn?"true":"false");oled=oledToggle.IsOn;UpdateChrome();Render();};Add(oledToggle);
            string[] palettes={"Ember","Ocean","Forest","Slate","Custom"};var palette=new ComboBox{Header=L("Accent color"),ItemsSource=palettes,SelectedIndex=Math.Max(0,Array.IndexOf(palettes,accentChoice)),HorizontalAlignment=HorizontalAlignment.Stretch,IsEnabled=!busy};palette.SelectionChanged+=(s,e)=>{if(palette.SelectedItem is not string value||value==accentChoice)return;SetPref("accent",value);accentChoice=value;UpdateChrome();Render();};Add(palette);Add(Button("Custom color: #"+customAccent.ToString("X6"),async(s,e)=>await ChooseCustomAccent()));
            var gradient=new ToggleSwitch{Header="Subtle gradient accents",IsOn=GradientAccent,IsEnabled=!busy};gradient.Toggled+=(s,e)=>{if(gradient.IsOn==GradientAccent)return;SetPref("gradient-accent",gradient.IsOn?"true":"false");UpdateChrome();Render();};Add(gradient);
            var accentPreview=Text("Accent preview",14,true);accentPreview.Foreground=Tone("accentInk");accentPreview.TextAlignment=TextAlignment.Center;Add(new Border{Background=AccentFill(),CornerRadius=new CornerRadius(8),Padding=new Thickness(12),Child=accentPreview});
            var lang=new ComboBox{Header=L("Language"),ItemsSource=new[]{"English","Français"},SelectedIndex=language=="fr"?1:0,HorizontalAlignment=HorizontalAlignment.Stretch,IsEnabled=!busy};lang.SelectionChanged+=(s,e)=>{string value=lang.SelectedIndex==1?"fr":"en";if(value==language)return;SetPref("language",value);language=value;Render();};Add(lang);
            Add(Micro("Receiving"));Add(Text(ReceiveDirectory,12));Add(Button("Choose receive folder",async(s,e)=>await ChooseReceiveFolder()));Add(Button("Reset receive folder",(s,e)=>{try{receiveLocations.Add(ReceiveDirectory);SetPref("receive-locations",System.Text.Json.JsonSerializer.Serialize(receiveLocations));SetPref("receive-folder","");receiveOverride="";Render();}catch(Exception ex){Status.Text=ex.Message;}}));
            Add(Button(quickPeer==""?"Enable trusted quick receive":"Disable trusted quick receive",async(s,e)=>await ToggleQuickReceive()));Add(Text(quickPeer!=""&&quickPeer==peer?"Quick receive enabled for the verified device only.":"Explicit approval is required.",12));
            Add(Micro("General"));
            Add(Text("THIS DEVICE",12,true));Add(DeviceCard(alias,"This PC",false,null));Add(Button("Rename device",async(s,e)=>await RenameDevice()));Add(Button("Pair with a QR code",ShowQr));var visibility=new ToggleSwitch{Header=L("Visible to nearby devices"),IsOn=visible,IsEnabled=!busy};visibility.Toggled+=async(s,e)=>{if(busy||visible==visibility.IsOn)return;try{AtomicPreferences.Write(Path.Combine(root,"visibility.txt"),visibility.IsOn.ToString());}catch(Exception ex){Status.Text="Could not save visibility: "+ex.Message;visibility.IsOn=visible;return;}visible=visibility.IsOn;if(visible)await Refresh();else await Work(()=>{if(StopPresence()!=0)throw new IOException("Could not hide device");return "Hidden from nearby devices";});};Add(visibility);Add(Button(showIdentityDetails?"Hide security details":"Security details",(s,e)=>{showIdentityDetails=!showIdentityDetails;Render();}));if(showIdentityDetails){Add(IdentityMosaic(fingerprint));Add(Text(fingerprint,13));Add(Button("Copy identity (advanced)",(s,e)=>{if(fingerprint=="")return;var d=new DataPackage();d.SetText(fingerprint);Clipboard.SetContent(d);Status.Text="Identity copied";}));}
            Add(Text("TRUSTED DEVICE",12,true));if(verifiedPeers.Count>0&&peer!=verifiedPeers.Keys.First())Add(Button("Trust QR-connected device",async(s,e)=>await TrustConnected()));Add(Button("Trust a verified device card",Pair));
            var autoSend=new ToggleSwitch{Header="Send on selecting trusted recipient",IsOn=AutoSend,IsEnabled=!busy&&peer!=""};autoSend.Toggled+=(s,e)=>{if(autoSend.IsOn==AutoSend)return;SetPref("automatic-send",autoSend.IsOn?"true":"false");};Add(autoSend);Add(Text("Only an explicitly selected, certificate-pinned recipient can receive automatically initiated sends.",12));Add(Text(peer==""?"No saved device":showIdentityDetails?peer:"One saved device",13));Add(Button("Find nearby devices",async(s,e)=>{SaveForm();page="Send";Render();await RefreshNearby();}));
            if(peer!="")Add(Button("Forget device",async(s,e)=>{if(busy||offerDialog)return;offerDialog=true;try{var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Forget trusted device?",Content="Remove its saved identity. Files already received are not affected.",PrimaryButtonText="Forget",CloseButtonText="Cancel"};if(await ShowStyled(dialog)==ContentDialogResult.Primary)await Work(()=>{Request(new(){["op"]="forget"});peer="";SetPref("quick-peer","");quickPeer="";SetPref("automatic-send","false");return "Device forgotten";});}finally{offerDialog=false;}}));
            AddFeedbackSettings();AddIntegrationSettings();Add(Button("Privacy and security",async(s,e)=>{if(offerDialog||busy)return;offerDialog=true;try{await ShowStyled(new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Privacy and security",Content=Text("SendNear discovers devices on the attached local network. Files are encrypted in transit and verified before publication. Favorites do not grant trust. Quick receive is restricted to an explicitly verified certificate. No cloud account is required."),CloseButtonText="Done"});}finally{offerDialog=false;}}));Add(Micro("Connection"));Add(Button("Network port: "+controlPort,async(s,e)=>await ChangePort()));Add(Button("Connection diagnostics",async(s,e)=>await Diagnostics()));Add(Button("Retry visibility",async(s,e)=>await Refresh()));Add(Button("Connect manually",async(s,e)=>await ManualAddress()));
            Add(Text("SendNear internal beta · encrypted transfers with explicit approval. Up to 32 files and 64 GiB per batch, subject to free storage. Keep both apps open.",13));
        }
    }
    private async Task Diagnostics(){await Work(()=>{var local=Request(new(){["op"]="local_addresses"})["addresses"]!.AsArray();var found=Request(new(){["op"]="nearby"})["devices"]!.AsArray();nearby=found;return "Local IPv4 routes: "+local.Count+"; nearby devices: "+found.Count+". "+(!visible?"Visibility is off. Enable it to receive.":!presenceReady?"Visibility was not confirmed. Retry visibility.":local.Count==0?"Connect both devices to the same local network.":found.Count==0?"Open SendNear on the other device on the same network; check isolation or VPN, then scan or connect manually.":"Discovery is working; identity and transfer connectivity are verified on send.");});}
    private FrameworkElement SelectionActions(){
        var grid=new Grid{ColumnSpacing=8,RowSpacing=8,HorizontalAlignment=HorizontalAlignment.Stretch};
        for(int i=0;i<3;i++)grid.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});
        for(int i=0;i<2;i++)grid.RowDefinitions.Add(new RowDefinition{Height=GridLength.Auto});
        string[] labels={"Add files","Media","Paste","Text","Folder","App packages"};
        string[] icons={"\uE8A5","\uEB9F","\uE77F","\uE8D2","\uE8B7","\uE71D"};
        RoutedEventHandler[] handlers={Pick,PickMedia,PasteSelection,AddText,PickFolder,PickPackages};
        for(int i=0;i<labels.Length;i++){
            var tile=Button(labels[i],handlers[i]);var content=new StackPanel{Spacing=5,HorizontalAlignment=HorizontalAlignment.Center};
            content.Children.Add(new FontIcon{Glyph=icons[i],FontSize=19,HorizontalAlignment=HorizontalAlignment.Center});content.Children.Add(Text(labels[i],12,true));tile.Content=content;
            tile.Padding=new Thickness(9,10,9,10);tile.HorizontalAlignment=HorizontalAlignment.Stretch;tile.MinHeight=66;tile.IsEnabled=!busy;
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
        if(files.Count+added.Length>32)throw new IOException("Select up to 32 files per batch");
        const long limit=64L*1024*1024*1024;long total=files.Sum(f=>new FileInfo(f.Path).Length);
        foreach(var f in added){long size=new FileInfo(f.Path).Length;if(size>limit-total)throw new IOException("Transfer exceeds 64 GiB");total+=size;}
        foreach(var f in added)files.Add((f.Path,f.Name));Status.Text=files.Count+" files selected";Render();
    }
    private async void PasteSelection(object s,RoutedEventArgs e){
        if(busy||pickerOpen||offerDialog)return;pickerOpen=true;try{
            var data=Clipboard.GetContent();
            if(data.Contains(StandardDataFormats.StorageItems)){var items=await data.GetStorageItemsAsync();if(items.Any(x=>x is not StorageFile))throw new IOException("Use Folder to add folders");AddSelectedFiles(items.OfType<StorageFile>());return;}
            if(!data.Contains(StandardDataFormats.Text))throw new IOException("Clipboard has no supported file or text");
            string value=await data.GetTextAsync();byte[] bytes=Encoding.UTF8.GetBytes(value);if(bytes.Length==0||bytes.Length>1024*1024||files.Count>=32)throw new IOException("Paste text up to 1 MiB, maximum 32 files");
            if(files.Sum(f=>new FileInfo(f.Path).Length)>64L*1024*1024*1024-bytes.Length)throw new IOException("Transfer exceeds 64 GiB");
            string name="Text-"+Guid.NewGuid().ToString("N")[..8]+".txt",path=Path.Combine(root,name);await File.WriteAllBytesAsync(path,bytes);ownedTextFiles.Add(path);files.Add((path,name));Status.Text="Clipboard text added";Render();
        }catch(Exception ex){Status.Text=ex.Message;}finally{pickerOpen=false;}
    }
    private async void PickFolder(object s,RoutedEventArgs e){
        if(busy||pickerOpen||offerDialog)return;pickerOpen=true;try{
            if(files.Count>=32)throw new IOException("Maximum 32 files");
            var picker=new FolderPicker();WinRT.Interop.InitializeWithWindow.Initialize(picker,WinRT.Interop.WindowNative.GetWindowHandle(this));picker.FileTypeFilter.Add("*");var folder=await picker.PickSingleFolderAsync();if(folder==null)return;
            long total=files.Sum(f=>new FileInfo(f.Path).Length);int available=32-files.Count;
            await Work(()=>{
                var added=new List<(string Path,string Name)>();var names=new HashSet<string>(files.Select(f=>f.Name),StringComparer.OrdinalIgnoreCase);int skipped=0,visited=0;
                void Walk(string dir,string relative,int depth){
                    if(depth>15||(File.GetAttributes(dir)&System.IO.FileAttributes.ReparsePoint)!=0)throw new IOException("Folder nesting or links unsupported");
                    foreach(var item in Directory.EnumerateFileSystemEntries(dir)){
                        if(++visited>10000)throw new IOException("Folder entry limit exceeded");var attr=File.GetAttributes(item);if(FolderSelectionPolicy.Skip(Path.GetFileName(item),attr)){skipped++;continue;}if((attr&System.IO.FileAttributes.ReparsePoint)!=0)throw new IOException("Folder contains a symbolic link");
                        var name=relative+"/"+Path.GetFileName(item);
                        if(Encoding.UTF8.GetByteCount(name)>512||Encoding.UTF8.GetByteCount(Path.GetFileName(item))>180)throw new IOException("Folder path exceeds the transfer limit");
                        if((attr&System.IO.FileAttributes.Directory)!=0){Walk(item,name,depth+1);continue;}
                        if(added.Count>=available)throw new IOException("Folder exceeds the 32-file batch limit");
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
        var added=picked.Where(file=>!files.Any(f=>string.Equals(f.Path,file.Path,StringComparison.OrdinalIgnoreCase))).DistinctBy(file=>file.Path,StringComparer.OrdinalIgnoreCase).ToArray();if(files.Count+added.Length>32){Status.Text="Select up to 32 files per batch. No files were added.";return;}foreach(var file in added)files.Add((file.Path,file.Name));Status.Text=files.Count+" files selected";Render();
    }catch(Exception ex){Status.Text="Error: "+ex.Message;}finally{pickerOpen=false;}}
    private async void AddText(object s,RoutedEventArgs e){if(busy||offerDialog||pickerOpen)return;offerDialog=true;try{SaveForm();var input=new TextBox{AcceptsReturn=true,PlaceholderText="Text or link"};var content=new StackPanel{Spacing=8};content.Children.Add(input);content.Children.Add(Button("Paste clipboard",async(s,e)=>{try{var clip=Clipboard.GetContent();if(!clip.Contains(StandardDataFormats.Text)){Status.Text="Clipboard does not contain text.";return;}var value=await clip.GetTextAsync();if(Encoding.UTF8.GetByteCount(value)>1024*1024){Status.Text="Clipboard text exceeds 1 MiB.";return;}input.Text=value;}catch(Exception ex){Status.Text="Clipboard unavailable: "+ex.Message;}}));var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Add text",Content=content,PrimaryButtonText="Add",CloseButtonText="Cancel"};if(await ShowStyled(dialog)!=ContentDialogResult.Primary)return;if(files.Count>=32){Status.Text="Maximum 32 files";return;}if(string.IsNullOrEmpty(input.Text)||Encoding.UTF8.GetByteCount(input.Text)>1024*1024){Status.Text="Enter text up to 1 MiB.";return;}string name="Text-"+Guid.NewGuid().ToString("N")[..8]+".txt";string path=Path.Combine(root,name);await File.WriteAllTextAsync(path,input.Text);ownedTextFiles.Add(path);files.Add((path,name));Render();}catch(Exception ex){Status.Text="Error: "+ex.Message;}finally{offerDialog=false;}}
    private async void Pair(object s,RoutedEventArgs e){if(busy)return;var input=new TextBox{PlaceholderText="SN1:…",TextWrapping=TextWrapping.Wrap,AcceptsReturn=true};var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Trust a device",Content=new StackPanel{Spacing=8,Children={Text("Paste the card received directly from the other device. Verify its fingerprint independently. Both devices must add each other."),input}},PrimaryButtonText="Trust",CloseButtonText="Cancel"};if(await ShowStyled(dialog)==ContentDialogResult.Primary)await Work(()=>{peer=Request(new(){["op"]="pair",["card"]=input.Text})["peer"]!.GetValue<string>();return "Trusted device added";});}
    private async Task Transfer(bool send){SaveForm();bool manual=advanced;string target=endpoint;bool host=listener;if(manual&&target==""){Status.Text="Enter the local address and port";Render();return;}if(!send){var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Receive from trusted device?",Content="Accept one batch of up to 32 files. Existing files will not be overwritten.",PrimaryButtonText="Receive",CloseButtonText="Cancel"};if(await ShowStyled(dialog)!=ContentDialogResult.Primary){Render();return;}}
        var req=new JsonObject{["op"]=send?"send":"receive"};if(send){var a=new JsonArray();foreach(var f in files)a.Add(new JsonObject{["path"]=f.Path,["name"]=f.Name});req["files"]=a;}
        await Work(()=>{if(!manual){host=!send;if(host){var addresses=Request(new(){["op"]="local_addresses"})["addresses"]!.AsArray();if(addresses.Count!=1)throw new IOException("Choose a local address in Connection options.");target=addresses[0]!.GetValue<string>()+":45842";}else{var addresses=Request(new(){["op"]="discover",["role"]="send"})["addresses"]!.AsArray();if(addresses.Count==0)throw new IOException("Start receiving on your trusted device, then try again.");target=addresses[0]!.GetValue<string>();}}req["address"]=target;req["listen"]=host;var result=Request(req);if(send)files.Clear();return result["message"]!.GetValue<string>()+" · "+result["count"]+" files";});}
    private async Task Export(string source){try{var picker=new FileSavePicker();WinRT.Interop.InitializeWithWindow.Initialize(picker,WinRT.Interop.WindowNative.GetWindowHandle(this));var extension=Path.GetExtension(source);picker.FileTypeChoices.Add("File",new List<string>{string.IsNullOrEmpty(extension)?".bin":extension});picker.SuggestedFileName=Path.GetFileNameWithoutExtension(source);StorageFile target=await picker.PickSaveFileAsync();if(target!=null){await Task.Run(()=>File.Copy(source,target.Path,true));Status.Text="Copy saved";}}catch(Exception ex){Status.Text="Error: "+ex.Message;}}
}
