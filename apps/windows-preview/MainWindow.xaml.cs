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
    private bool pickerOpen;
    private bool showIdentityDetails;
    private volatile bool presenceReady;
    [DllImport("sendnear_engine.dll",EntryPoint="sendnear_progress",CallingConvention=CallingConvention.Cdecl)]
    private static extern int NativeProgress([Out]ulong[] values);
    private Microsoft.UI.Dispatching.DispatcherQueueTimer? progressTimer;
    private string page="Send", card="", fingerprint="", peer="", endpoint="", alias="SendNear PC";
    private string ReceiveDirectory=>Path.Combine(UserDataPaths.GetDefault().Downloads,"SendNear");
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
        InitializeComponent();Title="SendNear";AppWindow.Resize(new Windows.Graphics.SizeInt32(1080,760));
        ExtendsContentIntoTitleBar=true;SetTitleBar(TitleRegion);
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory,"Assets","SendNear.ico"));
        Shell.ActualThemeChanged+=(s,e)=>{UpdateChrome();if(!busy){SaveForm();Render();}};
        if(File.Exists(Path.Combine(root,"appearance.txt"))&&Enum.TryParse<ElementTheme>(File.ReadAllText(Path.Combine(root,"appearance.txt")),out var mode))Shell.RequestedTheme=mode;
        UpdateChrome();
        Shell.SizeChanged+=(s,e)=>{DockColumn.Width=new GridLength(e.NewSize.Width<720?180:246);RailColumn.Width=new GridLength(e.NewSize.Width>=1280?320:0);RailSurface.Visibility=e.NewSize.Width>=1280?Visibility.Visible:Visibility.Collapsed;Body.Padding=new Thickness(e.NewSize.Width<720?12:20);};
        Directory.CreateDirectory(root);if(File.Exists(Path.Combine(root,"visibility.txt"))&&bool.TryParse(File.ReadAllText(Path.Combine(root,"visibility.txt")),out var shown))visible=shown;Render();_ = Refresh();
        discoveryTimer=DispatcherQueue.CreateTimer();discoveryTimer.Interval=TimeSpan.FromSeconds(3);discoveryTimer.Tick+=async(s,e)=>{if(!busy&&!offerDialog)await RefreshNearby();};discoveryTimer.Start();progressTimer=DispatcherQueue.CreateTimer();progressTimer.Interval=TimeSpan.FromMilliseconds(250);progressTimer.Tick+=(s,e)=>UpdateProgress();progressTimer.Start();Closed+=(s,e)=>{discoveryTimer.Stop();progressTimer.Stop();if(!busy){foreach(var path in ownedTextFiles.ToArray())ReleaseText(path);}_ = Task.Run(()=>StopPresence());};
    }
    private void UpdateProgress(){
        if(!busy)return;
        ulong[] p=new ulong[3];if(NativeProgress(p)!=0||p[0]==0)return;
        BusyBar.IsIndeterminate=p[0]<3||p[2]==0;
        if(!BusyBar.IsIndeterminate)BusyBar.Value=100.0*p[1]/p[2];
        ProgressDetail.Text=p[0] switch {1=>"Waiting for acceptance",2=>"Preparing and authenticating",4=>"Connected · verifying file",_=>$"Connected · {p[1]/1048576.0:F2} / {p[2]/1048576.0:F2} MiB"};
        RailProgress.Visibility=Visibility.Visible;RailProgress.IsIndeterminate=BusyBar.IsIndeterminate;RailProgress.Value=BusyBar.Value;RailState.Text=ProgressDetail.Text;
    }
    private void UpdateChrome(){
        bool dark=Shell.ActualTheme==ElementTheme.Dark;
        BrandLockup.Source=new Microsoft.UI.Xaml.Media.Imaging.SvgImageSource(new Uri("ms-appx:///Assets/lockup-horizontal-"+(dark?"light":"dark")+".svg"));
        Shell.Background=Tone("surface");foreach(var b in new[]{TitleSurface,NavSurface,DockSurface,StatusSurface,StageHeader,DestinationSurface,RailSurface}){b.Background=Tone("raised");b.BorderBrush=Tone("line");}
        BuildLabel.Foreground=Tone("muted");Status.Foreground=Tone("secondary");ProgressDetail.Foreground=Tone("secondary");ProgressDetail.FontFamily=new FontFamily("ms-appx:///Assets/Fonts/IBMPlexMono.ttf#IBM Plex Mono");
        BusyBar.Foreground=Tone("accent");RailProgress.Foreground=Tone("accent");
        foreach(var t in new[]{PageTitle,DestinationName,RailState})t.Foreground=Tone("ink");
        foreach(var t in new[]{SelectionSummary,DestinationLabel,RailHeading})t.Foreground=Tone("secondary");
        DockPair.Background=Tone("raised");DockPair.Foreground=Tone("secondary");DockPair.BorderBrush=Tone("line");
        SendButton.Background=Tone("accent");SendButton.Foreground=Tone("accentInk");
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
    private async Task Refresh()=>await Work(()=>{var data=Request(new(){["op"]="identity"});card=data["card"]!.GetValue<string>();fingerprint=data["fingerprint"]!.GetValue<string>();var aliasPath=Path.Combine(root,"device-alias.txt");alias=File.Exists(aliasPath)?File.ReadAllText(aliasPath).Trim():data["alias"]?.GetValue<string>()??"SendNear PC";peer=data["peer"]?.GetValue<string>()??"";presenceReady=false;if(visible){Request(new(){["op"]="presence_start",["name"]=alias});presenceReady=true;}nearby=Request(new(){["op"]="nearby"})["devices"]!.AsArray();return visible?"Visible to nearby SendNear devices":"Hidden from nearby devices";});
    private async Task RefreshNearby(){
        if(busy||pickerOpen||offerDialog)return;if(scanning){Status.Text="Scanning nearby devices…";return;}scanning=true;
        JsonArray? offers=null;try{var found=await Task.Run(()=>{if(visible)offers=Request(new(){["op"]="offer_list"})["offers"]!.AsArray();return Request(new(){["op"]="nearby"})["devices"]!.AsArray();});bool changed=nearby.ToJsonString()!=found.ToJsonString();nearby=found;scanning=false;if(!busy&&!pickerOpen&&(changed||nearby.Count==0))PopulateDevices();if(!busy&&Status.Text=="Scanning nearby devices…")Status.Text=nearby.Count==0?"No devices found":"Nearby devices updated";}catch(Exception ex){if(!busy)Status.Text="Discovery error: "+ex.Message;}
        finally{scanning=false;}
        if(!busy&&!offerDialog&&!pickerOpen&&offers!=null)await ShowOffer(offers);
    }
    private void PopulateDevices(){
        if(deviceRows==null)return;
        deviceRows.Children.Clear();RememberDevices();if(nearbyCountText!=null)nearbyCountText.Text=nearby.Count+" devices";
        foreach(var dev in observedDevices.Values){string name=dev["name"]!.GetValue<string>(),id=dev["id"]!.GetValue<string>();bool online=nearby.OfType<JsonObject>().Any(x=>x["id"]?.GetValue<string>()==id);bool manual=manualDevice?["id"]?.GetValue<string>()==id;
            var row=DeviceCard(name,online?(id==selectedDeviceId?"Selected · nearby":files.Count>0?"Nearby · tap to send":"Nearby · approval required"):manual?"Manual route · verify on send":"Not detected",dev["platform"]?.GetValue<string>()=="phone",(online||manual)?(s,e)=>SelectDestination(dev):null);
            if(!online&&!manual)row.Opacity=.55;deviceRows.Children.Add(row); }
        if(observedDevices.Count==0){var empty=Text(scanning?"Searching the local network…":"No devices nearby. Open SendNear on the other device.",12);empty.Margin=new Thickness(16,8,16,8);deviceRows.Children.Add(empty);}
        var refresh=Button("Scan again",async(s,e)=>await RefreshNearby());refresh.IsEnabled=!busy;refresh.Margin=new Thickness(12,8,12,8);deviceRows.Children.Add(refresh);UpdateDestination();
    }
    private async Task ShowOffer(JsonArray offers){
        foreach(var item in offers){
            if(item is not JsonObject offer)continue;string token=offer["session"]!.GetValue<string>();
            if(seenOffers.Contains(token))continue;if(seenOffers.Count>=64)seenOffers.Clear();seenOffers.Add(token);
            offerDialog=true;
            try{
                var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Receive from "+offer["name"]+"?",Content=Text(offer["count"]+" file(s) · "+offer["bytes"]+" bytes\n\nCheck that the sender displays the same security code:\n"+offer["code"]),PrimaryButtonText="Accept",CloseButtonText="Decline"};
                if(await dialog.ShowAsync()==ContentDialogResult.Primary)await Work(()=>{var dir=ReceiveDirectory;Directory.CreateDirectory(dir);
                    var drive=new DriveInfo(Path.GetPathRoot(dir)!);long bytes=offer["bytes"]!.GetValue<long>();
                    if(bytes<0||bytes>Math.Max(0,drive.AvailableFreeSpace-128L*1024*1024))throw new IOException("Not enough free storage");
                    var r=Request(new(){["op"]="offer_accept",["offer"]=offer.DeepClone(),["receive_dir"]=dir});return "Received "+r["count"]+" file(s) · saved to Downloads / SendNear";});
            }finally{offerDialog=false;}return;
        }
    }
    private async Task ChooseDevice(JsonObject dev){
        if(busy||offerDialog)return;if(files.Count==0){Status.Text="Choose files first.";return;}
        var a=new JsonArray();foreach(var f in files)a.Add(new JsonObject{["path"]=f.Path,["name"]=f.Name});
        string name=dev["name"]!.GetValue<string>(),publicCard=dev["card"]!.GetValue<string>(),target=dev["addresses"]!.AsArray()[0]!.GetValue<string>();
        await Work(()=>{
            var prepared=Request(new(){["op"]="offer_prepare",["card"]=publicCard,["files"]=a.DeepClone()});
            DispatcherQueue.TryEnqueue(()=>{Status.Text="Waiting for "+name+" to accept.\nSecurity code: "+prepared["code"];});
            var r=Request(new(){["op"]="offer_send",["card"]=publicCard,["address"]=target,["name"]=alias,["session"]=prepared["session"]!.GetValue<string>(),["files"]=a,["direct"]=dev["control"]?.GetValue<bool>()==true});
            foreach(var file in files)ReleaseText(file.Path);files.Clear();return "Sent "+r["count"]+" file(s) · verified";
        });
    }
    private async Task LegacyChooseDevice(JsonObject dev){
        if(busy||scanning)return;
        string id=dev["id"]!.GetValue<string>(),name=dev["name"]!.GetValue<string>(),publicCard=dev["card"]!.GetValue<string>();
        if(id==peer){Status.Text="Selected "+name;if(page=="Send"&&files.Count>0)await Transfer(true);return;}
        if(peer!=""){Status.Text="Forget your existing trusted device in Settings first.";return;}
        var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Verify "+name,Content=Text("On the other device, open Settings and check that its identity matches exactly:\n\n"+id+"\n\nThen select this PC on that device and verify its identity too. Never trust a name alone."),PrimaryButtonText="Trust device",CloseButtonText="Cancel"};
        if(await dialog.ShowAsync()==ContentDialogResult.Primary)await Work(()=>{peer=Request(new(){["op"]="pair",["card"]=publicCard})["peer"]!.GetValue<string>();return name+" trusted. Confirm this PC on the other device too.";});
    }
    private async Task Work(Func<string> job){if(busy)return;busy=true;Status.Text="Preparing…";BusyBar.IsIndeterminate=true;BusyBar.Value=0;BusyBar.Visibility=Visibility.Visible;Render();while(scanning)await Task.Delay(50);try{Status.Text=await Task.Run(job);}catch(Exception ex){Status.Text="Error: "+ex.Message;}finally{busy=false;BusyBar.Visibility=Visibility.Collapsed;ProgressDetail.Text="";Render();}}
    private void SaveForm(){if(address!=null){endpoint=address.Text.Trim();listener=listen?.IsOn??false;}address=null;listen=null;}
    private bool Dark=>Shell.ActualTheme==ElementTheme.Dark;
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
        return new SolidColorBrush(Windows.UI.Color.FromArgb(255,(byte)(rgb>>16),(byte)(rgb>>8),(byte)rgb));
    }
    private TextBlock Text(string s,double size=14,bool bold=false)=>new(){Text=s,FontSize=size,Foreground=Tone(size<=12?"secondary":"ink"),FontFamily=new FontFamily("ms-appx:///Assets/Fonts/IBMPlexSans.ttf#IBM Plex Sans"),TextWrapping=TextWrapping.Wrap,FontWeight=bold?Microsoft.UI.Text.FontWeights.SemiBold:Microsoft.UI.Text.FontWeights.Normal};
    private TextBlock Micro(string s){var t=Text(s.ToUpperInvariant(),11,true);t.CharacterSpacing=160;t.FontFamily=new FontFamily("ms-appx:///Assets/Fonts/SpaceGrotesk.ttf#Space Grotesk");t.Foreground=Tone("muted");return t;}
    private bool Motion=>new Windows.UI.ViewManagement.UISettings().AnimationsEnabled;
    private void Enter(FrameworkElement view){if(!Motion)return;var a=new Microsoft.UI.Xaml.Media.Animation.Storyboard();var fade=new Microsoft.UI.Xaml.Media.Animation.DoubleAnimation{From=0.35,To=1,Duration=new Duration(TimeSpan.FromMilliseconds(180))};Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTarget(fade,view);Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTargetProperty(fade,"Opacity");a.Children.Add(fade);a.Begin();}
    private void ChangeTheme(object sender,RoutedEventArgs e){if(busy||offerDialog||pickerOpen)return;Shell.RequestedTheme=Dark?ElementTheme.Light:ElementTheme.Dark;File.WriteAllText(Path.Combine(root,"appearance.txt"),Shell.RequestedTheme.ToString());}
    private string selectedDeviceId="";

    private readonly Dictionary<string,JsonObject> observedDevices=new();
    private JsonObject? manualDevice;
    private TextBlock? nearbyCountText;
    private void RememberDevices(){if(manualDevice!=null)observedDevices[manualDevice["id"]!.GetValue<string>()]=(JsonObject)manualDevice.DeepClone();foreach(var dev in nearby.OfType<JsonObject>())observedDevices[dev["id"]!.GetValue<string>()]=(JsonObject)dev.DeepClone();while(observedDevices.Count>32)observedDevices.Remove(observedDevices.Keys.First());}
    private async void SendSelected(object sender,RoutedEventArgs e){var dev=Destination();if(dev!=null)await ChooseDevice(dev);}
    private async Task ManualAddress(){
        if(busy||offerDialog)return;offerDialog=true;try{
            var input=new TextBox{Header="Local IPv4 address",PlaceholderText="192.168.1.10"};
            var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Connect manually",Content=input,PrimaryButtonText="Find device",CloseButtonText="Cancel"};
            if(await dialog.ShowAsync()!=ContentDialogResult.Primary)return;
            if(!System.Net.IPAddress.TryParse(input.Text.Trim(),out var ip)||ip.AddressFamily!=System.Net.Sockets.AddressFamily.InterNetwork)throw new IOException("Enter a local IPv4 address");
            string endpoint=ip+":45843";while(scanning)await Task.Delay(50);
            var identity=await Task.Run(()=>Request(new(){["op"]="fetch_identity",["address"]=endpoint}));
            string publicCard=identity["card"]!.GetValue<string>();var inspected=await Task.Run(()=>Request(new(){["op"]="inspect_card",["card"]=publicCard}));string id=inspected["id"]!.GetValue<string>();
            if(id==fingerprint)throw new IOException("This is your own device");
            var confirm=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Verify device",Content=Text("Check this identity on the other device. Transfers still require approval.\n\n"+id),PrimaryButtonText="Use device",CloseButtonText="Cancel"};
            if(await confirm.ShowAsync()!=ContentDialogResult.Primary)return;
            manualDevice=new JsonObject{["name"]="Device "+ip,["id"]=id,["card"]=publicCard,["addresses"]=new JsonArray(JsonValue.Create(endpoint)),["platform"]="unknown"};selectedDeviceId=id;page="Send";Render();
        }catch(Exception ex){Status.Text="Connection error: "+ex.Message;}finally{offerDialog=false;}
    }
    private async void ShowQr(object sender,RoutedEventArgs e){
        if(busy||offerDialog||pickerOpen)return;offerDialog=true;
        try{
            while(scanning)await Task.Delay(50);
            var q=await Task.Run(()=>Request(new(){["op"]="identity_qr"}));
            var rows=q["rows"]!.AsArray().Select(v=>v!.GetValue<string>()).ToArray();int n=rows.Length;if(n<21||n>177||rows.Any(v=>v.Length!=n))throw new IOException("Invalid QR matrix");
            var canvas=new Canvas{Width=(n+8)*3,Height=(n+8)*3,Background=new SolidColorBrush(Microsoft.UI.Colors.White)};
            for(int y=0;y<n;y++){int pos=0;while(pos<n){if(rows[y][pos]!='1'){pos++;continue;}int start=pos;while(pos<n&&rows[y][pos]=='1')pos++;var r=new Microsoft.UI.Xaml.Shapes.Rectangle{Width=(pos-start)*3,Height=3,Fill=new SolidColorBrush(Microsoft.UI.Colors.Black)};Canvas.SetLeft(r,(start+4)*3);Canvas.SetTop(r,(y+4)*3);canvas.Children.Add(r);}}
            var content=new StackPanel{Spacing=12};content.Children.Add(Text("Scan this code directly from your other device. It contains only this device's public identity.",13));canvas.HorizontalAlignment=HorizontalAlignment.Center;content.Children.Add(canvas);content.Children.Add(Text(alias,16,true));content.Children.Add(Text("Transfers still require explicit approval.",12));
            var addresses=await Task.Run(()=>Request(new(){["op"]="local_addresses"}));content.Children.Add(Text("Local addresses: "+string.Join(", ",addresses["addresses"]!.AsArray().Select(a=>a!.GetValue<string>())),12));
            var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Pair a device",Content=content,PrimaryButtonText="Enter address",CloseButtonText="Done"};if(await dialog.ShowAsync()==ContentDialogResult.Primary){offerDialog=false;await ManualAddress();}
        }catch(Exception ex){Status.Text="QR error: "+ex.Message;}finally{offerDialog=false;}
    }
    private JsonObject? Destination()=>nearby.OfType<JsonObject>().FirstOrDefault(d=>d["id"]?.GetValue<string>()==selectedDeviceId)??(manualDevice?["id"]?.GetValue<string>()==selectedDeviceId?manualDevice:null);
    private void UpdateDestination(){
        var dev=Destination();DestinationName.Text=dev==null?"Choose a device on the left":dev["name"]!.GetValue<string>();
        SendButton.IsEnabled=!busy&&files.Count>0&&dev!=null;SendButton.Visibility=files.Count>0&&dev!=null?Visibility.Visible:Visibility.Collapsed;SendButton.Content="Send";
    }
    private async void SelectDestination(JsonObject dev){if(busy||offerDialog||pickerOpen)return;selectedDeviceId=dev["id"]!.GetValue<string>();if(page!="Send"){SaveForm();page="Send";Render();return;}if(files.Count>0){await ChooseDevice(dev);return;}PopulateDevices();UpdateDestination();Status.Text="Choose files, then tap Send."; }
    private void BuildDock(){
        Dock.Children.Clear();var self=new Border{Padding=new Thickness(16,12,16,12),Child=DeviceCard(alias,"Windows · "+(visible?"Visible":"Hidden"),false,null)};Dock.Children.Add(self);
        var v=new ToggleSwitch{Header="Visible nearby",IsOn=visible,IsEnabled=!busy,OnContent="Everyone on this network",OffContent="Hidden from everyone",FontSize=12};foreach(string k in new[]{"ToggleSwitchFillOn","ToggleSwitchFillOnPointerOver","ToggleSwitchFillOnPressed","ToggleSwitchStrokeOn","ToggleSwitchStrokeOnPointerOver","ToggleSwitchStrokeOnPressed"})v.Resources[k]=Tone("accent");
        v.Toggled+=async(s,e)=>{if(busy||v.IsOn==visible)return;visible=v.IsOn;File.WriteAllText(Path.Combine(root,"visibility.txt"),visible.ToString());if(visible)await Refresh();else await Work(()=>{if(StopPresence()!=0)throw new IOException("Could not hide device");return "Hidden from nearby devices";});};
        Dock.Children.Add(new Border{Height=1,Background=Tone("line")});Dock.Children.Add(new Border{Padding=new Thickness(16,8,16,8),Child=v});Dock.Children.Add(new Border{Height=1,Background=Tone("line")});var label=Micro("Nearby devices");label.Margin=new Thickness(16,12,16,8);Dock.Children.Add(label);
        deviceRows=new StackPanel{Spacing=5};Dock.Children.Add(deviceRows);PopulateDevices();
    }
    private void ReleaseText(string path){
        if(!ownedTextFiles.Contains(path))return;
        try{File.Delete(path);ownedTextFiles.Remove(path);}catch(IOException){}catch(UnauthorizedAccessException){}
    }
    private string FileSize(string p){try{double n=new FileInfo(p).Length;string[] u={"B","KiB","MiB","GiB"};int i=0;while(n>=1024&&i<u.Length-1){n/=1024;i++;}return $"{n:0.##} {u[i]}";}catch{return "Unavailable";}}
    private FrameworkElement FileRow((string Path,string Name) f){
        var grid=new Grid{ColumnSpacing=10,Padding=new Thickness(2,8,2,8)};grid.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(28)});grid.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});grid.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});
        var icon=new FontIcon{Glyph="",FontSize=17,Foreground=Tone("secondary")};grid.Children.Add(icon);
        var labels=new StackPanel{Spacing=3};labels.Children.Add(Text(f.Name,14,true));var size=Text(FileSize(f.Path),11);size.FontFamily=new FontFamily("ms-appx:///Assets/Fonts/IBMPlexMono.ttf#IBM Plex Mono");labels.Children.Add(size);Grid.SetColumn(labels,1);grid.Children.Add(labels);
        var remove=Button("Remove",(s,e)=>{SaveForm();files.Remove(f);ReleaseText(f.Path);Render();});remove.HorizontalAlignment=HorizontalAlignment.Right;Grid.SetColumn(remove,2);grid.Children.Add(remove);return grid;
    }
    private StackPanel? group;
    private void Add(UIElement e)=>(group??Body).Children.Add(e);
    private SolidColorBrush Brush(byte v)=>new(Windows.UI.Color.FromArgb(255,v,v,v));
    private void BeginCard(){var dark=Shell.ActualTheme==ElementTheme.Dark;var stack=new StackPanel{Spacing=10};var border=new Border{Background=Tone("raised"),BorderBrush=Tone("line"),BorderThickness=new Thickness(1),CornerRadius=new CornerRadius(8),Padding=new Thickness(16),Child=stack};Body.Children.Add(border);group=stack;}
    private void EndCard()=>group=null;
    private Button Button(string label,RoutedEventHandler handler,bool primary=false){bool dark=Shell.ActualTheme==ElementTheme.Dark;var b=new Button{Content=label,HorizontalAlignment=HorizontalAlignment.Stretch,Padding=new Thickness(12,9,12,9),CornerRadius=new CornerRadius(5),MinHeight=36,IsEnabled=!busy,Background=Tone("raised"),Foreground=Tone("ink"),BorderBrush=Tone("line"),BorderThickness=new Thickness(1)};if(primary){b.Background=Tone("accent");b.Foreground=Tone("accentInk");b.BorderThickness=new Thickness(0);}b.Click+=handler;return b;}
    private FrameworkElement DeviceCard(string name,string detail,bool phone,RoutedEventHandler? action){
        var grid=new Grid{ColumnSpacing=14};grid.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(34)});grid.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});
        var symbol=new FontIcon{Glyph=phone?"\uE8EA":"\uE7F4",FontSize=19,Foreground=Tone("secondary")};grid.Children.Add(new Border{Width=34,Height=34,CornerRadius=new CornerRadius(7),Background=Tone("surface"),BorderBrush=Tone("line"),BorderThickness=new Thickness(1),Child=symbol});
        var labels=new StackPanel{Spacing=4};labels.Children.Add(Text(name,14,true));labels.Children.Add(Text(detail,11));Grid.SetColumn(labels,1);grid.Children.Add(labels);
        if(action==null)return grid;var button=new Button{Content=grid,HorizontalAlignment=HorizontalAlignment.Stretch,HorizontalContentAlignment=HorizontalAlignment.Stretch,Padding=new Thickness(8),CornerRadius=new CornerRadius(5),Background=Tone(detail.StartsWith("Selected")?"accentSoft":"raised"),Foreground=Tone("ink"),BorderBrush=Tone(detail.StartsWith("Selected")?"accent":"line"),BorderThickness=new Thickness(1),IsEnabled=!busy};Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button,name+", "+detail);button.Click+=action;return button;
    }
    private async Task RenameDevice(){
        if(busy||offerDialog||pickerOpen)return;offerDialog=true;try{var input=new TextBox{Text=alias,MaxLength=48};var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Device name",Content=input,PrimaryButtonText="Save",CloseButtonText="Cancel"};
        if(await dialog.ShowAsync()!=ContentDialogResult.Primary)return;string n=input.Text.Trim();
        if(!System.Text.RegularExpressions.Regex.IsMatch(n,@"^[\p{L}\p{N}][\p{L}\p{N} -]{0,47}$")||Encoding.UTF8.GetByteCount(n)>64){Status.Text="Use 1–48 letters, numbers, spaces or hyphens.";return;}
        File.WriteAllText(Path.Combine(root,"device-alias.txt"),n);await Refresh();}catch(Exception ex){Status.Text="Error: "+ex.Message;}finally{offerDialog=false;}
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
    private void Navigate(object sender,RoutedEventArgs e){if(busy)return;SaveForm();page=((Button)sender).Tag as string??(string)((Button)sender).Content;page=page=="Activity"?"History":page;Render();Enter(Body);}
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
    private void Render(){nearbyCountText=null;Body.Children.Clear();group=null;deviceRows=null;address=null;listen=null;PageTitle.Text=page=="History"?"Activity":page;SelectionSummary.Text=page=="Send"&&files.Count>0?files.Count+" selected":page=="Receive"?"Approval required":"";DestinationSurface.Visibility=page=="Send"?Visibility.Visible:Visibility.Collapsed;RailState.Text=busy?"Preparing…":"No active transfers";RailProgress.Visibility=Visibility.Collapsed;foreach(Button b in Nav.Children){bool active=(string)b.Content==(page=="History"?"Activity":page);b.Background=Tone(active?"sunken":"raised");b.Foreground=Tone(active?"accent":"ink");b.BorderBrush=Tone("line");b.IsEnabled=!busy;}ThemeButton.IsEnabled=!busy;BuildDock();
        if(page=="Send"){
            if(files.Count==0){
                var stage=new Grid{MinHeight=Math.Max(340,StageScroll.ActualHeight-40),AllowDrop=true};SizeChangedEventHandler resize=(sender,args)=>{if(stage.IsLoaded)stage.MinHeight=Math.Max(340,args.NewSize.Height-40);};stage.Loaded+=(sender,args)=>{stage.MinHeight=Math.Max(340,StageScroll.ActualHeight-40);StageScroll.SizeChanged+=resize;};stage.Unloaded+=(sender,args)=>StageScroll.SizeChanged-=resize;var dashed=new Microsoft.UI.Xaml.Shapes.Rectangle{Stroke=Tone("line"),StrokeThickness=1,RadiusX=12,RadiusY=12,StrokeDashArray=new DoubleCollection{5,5}};stage.Children.Add(dashed);
                var center=new StackPanel{Spacing=12,HorizontalAlignment=HorizontalAlignment.Center,VerticalAlignment=VerticalAlignment.Center,Padding=new Thickness(24),MaxWidth=520};
                var plus=Text("+",28);plus.TextAlignment=TextAlignment.Center;var plusFrame=new Border{Width=56,Height=56,CornerRadius=new CornerRadius(10),BorderBrush=Tone("line"),BorderThickness=new Thickness(1),Child=plus};center.Children.Add(plusFrame);
                var heading=Text("Drop files here",19,true);heading.TextAlignment=TextAlignment.Center;heading.FontFamily=new FontFamily("ms-appx:///Assets/Fonts/SpaceGrotesk.ttf#Space Grotesk");center.Children.Add(heading);
                var hint=Text("Choose files, then tap a nearby device.",12);hint.TextAlignment=TextAlignment.Center;center.Children.Add(hint);
                var actions=new StackPanel{Orientation=Orientation.Horizontal,HorizontalAlignment=HorizontalAlignment.Center,Spacing=8};actions.Children.Add(Button("Add files",Pick));actions.Children.Add(Button("Media",PickMedia));actions.Children.Add(Button("Text",AddText));center.Children.Add(actions);
                var stats=new Grid{ColumnSpacing=1,Margin=new Thickness(0,20,0,0)};string[] keys={"Saved to","Nearby","Incoming"};string[] values={"Downloads / SendNear",nearby.Count+" devices","Ask me first"};for(int i=0;i<3;i++){stats.ColumnDefinitions.Add(new ColumnDefinition());var cell=new StackPanel{Spacing=7,Padding=new Thickness(10),Background=Tone("raised")};cell.Children.Add(Micro(keys[i]));var value=Text(values[i],11);if(i==1)nearbyCountText=value;cell.Children.Add(value);Grid.SetColumn(cell,i);stats.Children.Add(cell);}center.Children.Add(stats);
                stage.Children.Add(center);stage.DragOver+=(s,e)=>{if(!busy&&e.DataView.Contains(StandardDataFormats.StorageItems)){e.AcceptedOperation=DataPackageOperation.Copy;dashed.Stroke=Tone("accent");}};stage.DragLeave+=(s,e)=>dashed.Stroke=Tone("line");
                stage.Drop+=async(s,e)=>{var def=e.GetDeferral();try{if(busy)return;var items=await e.DataView.GetStorageItemsAsync();if(items.Any(item=>item is not StorageFile)){Status.Text="Folder selection is not supported yet. Choose individual files.";return;}var added=items.OfType<StorageFile>().Where(item=>!files.Any(f=>string.Equals(f.Path,item.Path,StringComparison.OrdinalIgnoreCase))).DistinctBy(item=>item.Path,StringComparer.OrdinalIgnoreCase).ToArray();if(files.Count+added.Length>32){Status.Text="Select up to 32 files per batch. No files were added.";return;}foreach(var item in added)files.Add((item.Path,item.Name));Render();}catch(Exception ex){Status.Text=ex.Message;}finally{def.Complete();}};Add(stage);
            }else{
                var actions=new StackPanel{Orientation=Orientation.Horizontal,Spacing=6};actions.Children.Add(Button("Add files",Pick));actions.Children.Add(Button("Media",PickMedia));actions.Children.Add(Button("Text",AddText));Add(actions);
                BeginCard();Add(Micro("Selected files"));Add(Text("Tap a nearby device to send.",13));foreach(var f in files.ToArray()){Add(new Border{Height=1,Background=Tone("line")});Add(FileRow(f));}EndCard();
            }
            UpdateDestination();
        }else if(page=="Receive"){
            var identity=new StackPanel{Spacing=14,HorizontalAlignment=HorizontalAlignment.Center,Margin=new Thickness(12,40,12,24),MaxWidth=420};
            identity.Children.Add(new Border{Width=84,Height=84,CornerRadius=new CornerRadius(18),Background=Tone("raised"),BorderBrush=Tone("line"),BorderThickness=new Thickness(1),HorizontalAlignment=HorizontalAlignment.Center,Child=new FontIcon{Glyph="\uE7F4",FontSize=40,Foreground=Tone("accent")}});
            var who=Text(alias,32,true);who.TextAlignment=TextAlignment.Center;who.FontFamily=new FontFamily("ms-appx:///Assets/Fonts/SpaceGrotesk.ttf#Space Grotesk");identity.Children.Add(who);
            var state=Text(busy?"Operation in progress":!visible?"Hidden from nearby devices":presenceReady?"Visible · waiting for requests":"Visibility not confirmed",14,true);state.TextAlignment=TextAlignment.Center;state.Foreground=Tone(visible&&presenceReady&&!busy?"ok":"muted");identity.Children.Add(state);
            var help=Text(!visible?"Turn on visibility in the device dock to receive.":presenceReady?"Keep SendNear open. Incoming files require your approval.":"Try connection diagnostics or scan again.",13);help.TextAlignment=TextAlignment.Center;identity.Children.Add(help);
            var actions=new StackPanel{Orientation=Orientation.Horizontal,Spacing=8,HorizontalAlignment=HorizontalAlignment.Center};actions.Children.Add(Button("Show pairing code",ShowQr));actions.Children.Add(Button("Open folder",(s,e)=>{try{Directory.CreateDirectory(ReceiveDirectory);System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(ReceiveDirectory){UseShellExecute=true});}catch(Exception ex){Status.Text=ex.Message;}}));identity.Children.Add(actions);Add(identity);
        }else if(page=="History"){
            Add(Micro("Transfer history"));
            var saved=ReceiveDirectory;var legacy=Path.Combine(root,"received");
            var paths=new[]{saved,legacy}.Where(Directory.Exists).SelectMany(dir=>Directory.EnumerateDirectories(dir).Where(p=>System.Text.RegularExpressions.Regex.IsMatch(Path.GetFileName(p),"^[a-f0-9]{32}$")&&(File.GetAttributes(p)&System.IO.FileAttributes.ReparsePoint)==0).SelectMany(p=>Directory.EnumerateFiles(p))).Where(p=>!Path.GetFileName(p).StartsWith(".")&&(File.GetAttributes(p)&System.IO.FileAttributes.ReparsePoint)==0).OrderByDescending(File.GetLastWriteTimeUtc).Take(50).ToArray();
            if(paths.Length==0)Add(Text("No received files yet."));
            int previewCount=0;foreach(var f in paths){BeginCard();var header=new Grid{ColumnSpacing=12};header.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});header.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});
                var labels=new StackPanel{Spacing=4};labels.Children.Add(Text(Path.GetFileName(f),16,true));labels.Children.Add(Text(new FileInfo(f).Length.ToString("N0")+" bytes · "+File.GetLastWriteTime(f).ToString("g"),12));Grid.SetColumn(labels,1);header.Children.Add(labels);
                if(previewCount<12&&new[]{".png",".jpg",".jpeg",".webp",".gif",".mp4",".mov"}.Contains(Path.GetExtension(f).ToLowerInvariant())){previewCount++;var image=new Image{Width=60,Height=60,Stretch=Stretch.UniformToFill};var frame=new Border{CornerRadius=new CornerRadius(10),Background=Tone("sunken"),Child=image};header.Children.Add(frame);image.Loaded+=async(s,e)=>await PreviewImage(image,f);}
                Add(header);bool old=f.StartsWith(legacy+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase);Add(Text(old?"Private copy from an earlier build":"Saved in Downloads / SendNear",12));if(old)Add(Button("Save a copy",async(s,e)=>await Export(f)));else Add(Button("Show in folder",(s,e)=>{try{System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("explorer.exe"){UseShellExecute=true,Arguments="/select,\""+f+"\""});}catch(Exception ex){Status.Text=ex.Message;}}));EndCard();}
        }else{
            Add(Micro("General"));
            Add(Text("THIS DEVICE",12,true));Add(DeviceCard(alias,"This PC",false,null));Add(Button("Rename device",async(s,e)=>await RenameDevice()));Add(Button("Pair with a QR code",ShowQr));var visibility=new ToggleSwitch{Header="Visible to nearby devices",IsOn=visible,IsEnabled=!busy};visibility.Toggled+=async(s,e)=>{if(busy||visible==visibility.IsOn)return;visible=visibility.IsOn;File.WriteAllText(Path.Combine(root,"visibility.txt"),visible.ToString());if(visible)await Refresh();else await Work(()=>{if(StopPresence()!=0)throw new IOException("Could not hide device");return "Hidden from nearby devices";});};Add(visibility);Add(Button(showIdentityDetails?"Hide security details":"Security details",(s,e)=>{showIdentityDetails=!showIdentityDetails;Render();}));if(showIdentityDetails){Add(Text(fingerprint,13));Add(Button("Copy identity (advanced)",(s,e)=>{if(fingerprint=="")return;var d=new DataPackage();d.SetText(fingerprint);Clipboard.SetContent(d);Status.Text="Identity copied";}));}
            Add(Text("TRUSTED DEVICE",12,true));Add(Text(peer==""?"No saved device":showIdentityDetails?peer:"One saved device",13));Add(Button("Find nearby devices",async(s,e)=>{SaveForm();page="Send";Render();await RefreshNearby();}));
            if(peer!="")Add(Button("Forget device",async(s,e)=>{if(busy||offerDialog)return;offerDialog=true;try{var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Forget trusted device?",Content="Remove its saved identity. Files already received are not affected.",PrimaryButtonText="Forget",CloseButtonText="Cancel"};if(await dialog.ShowAsync()==ContentDialogResult.Primary)await Work(()=>{Request(new(){["op"]="forget"});peer="";return "Device forgotten";});}finally{offerDialog=false;}}));
            Add(Micro("Connection"));Add(Button("Connection diagnostics",async(s,e)=>await Diagnostics()));Add(Button("Retry visibility",async(s,e)=>await Refresh()));Add(Button("Connect manually",async(s,e)=>await ManualAddress()));
            Add(Text("SendNear internal beta · encrypted transfers with explicit approval. Up to 32 files and 64 GiB per batch, subject to free storage. Keep both apps open.",13));
        }
    }
    private async Task Diagnostics(){await Work(()=>{var local=Request(new(){["op"]="local_addresses"})["addresses"]!.AsArray();var found=Request(new(){["op"]="nearby"})["devices"]!.AsArray();nearby=found;return "Local IPv4 routes: "+local.Count+"; nearby devices: "+found.Count+". "+(!visible?"Visibility is off. Enable it to receive.":!presenceReady?"Visibility was not confirmed. Retry visibility.":local.Count==0?"Connect both devices to the same local network.":found.Count==0?"Open SendNear on the other device on the same network; check isolation or VPN, then scan or connect manually.":"Discovery is working; identity and transfer connectivity are verified on send.");});}
    private async void Pick(object s,RoutedEventArgs e)=>await PickFiles(false);
    private async void PickMedia(object s,RoutedEventArgs e)=>await PickFiles(true);
    private async Task PickFiles(bool media){if(busy||pickerOpen)return;pickerOpen=true;SaveForm();try{
        var picker=new FileOpenPicker();WinRT.Interop.InitializeWithWindow.Initialize(picker,WinRT.Interop.WindowNative.GetWindowHandle(this));foreach(var ext in media?new[]{".jpg",".jpeg",".png",".webp",".heic",".gif",".mp4",".mkv",".mov",".webm",".avi"}:new[]{"*"})picker.FileTypeFilter.Add(ext);var picked=await picker.PickMultipleFilesAsync();
        var added=picked.Where(file=>!files.Any(f=>string.Equals(f.Path,file.Path,StringComparison.OrdinalIgnoreCase))).DistinctBy(file=>file.Path,StringComparer.OrdinalIgnoreCase).ToArray();if(files.Count+added.Length>32){Status.Text="Select up to 32 files per batch. No files were added.";return;}foreach(var file in added)files.Add((file.Path,file.Name));Status.Text=files.Count+" files selected";Render();
    }catch(Exception ex){Status.Text="Error: "+ex.Message;}finally{pickerOpen=false;}}
    private async void AddText(object s,RoutedEventArgs e){if(busy||offerDialog||pickerOpen)return;offerDialog=true;try{SaveForm();var input=new TextBox{AcceptsReturn=true,PlaceholderText="Text or link"};var content=new StackPanel{Spacing=8};content.Children.Add(input);content.Children.Add(Button("Paste clipboard",async(s,e)=>{try{var clip=Clipboard.GetContent();if(!clip.Contains(StandardDataFormats.Text)){Status.Text="Clipboard does not contain text.";return;}var value=await clip.GetTextAsync();if(Encoding.UTF8.GetByteCount(value)>1024*1024){Status.Text="Clipboard text exceeds 1 MiB.";return;}input.Text=value;}catch(Exception ex){Status.Text="Clipboard unavailable: "+ex.Message;}}));var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Add text",Content=content,PrimaryButtonText="Add",CloseButtonText="Cancel"};if(await dialog.ShowAsync()!=ContentDialogResult.Primary)return;if(files.Count>=32){Status.Text="Maximum 32 files";return;}if(string.IsNullOrEmpty(input.Text)||Encoding.UTF8.GetByteCount(input.Text)>1024*1024){Status.Text="Enter text up to 1 MiB.";return;}string name="Text-"+Guid.NewGuid().ToString("N")[..8]+".txt";string path=Path.Combine(root,name);await File.WriteAllTextAsync(path,input.Text);ownedTextFiles.Add(path);files.Add((path,name));Render();}catch(Exception ex){Status.Text="Error: "+ex.Message;}finally{offerDialog=false;}}
    private async void Pair(object s,RoutedEventArgs e){if(busy)return;var input=new TextBox{PlaceholderText="SN1:…",TextWrapping=TextWrapping.Wrap,AcceptsReturn=true};var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Trust a device",Content=new StackPanel{Spacing=8,Children={Text("Paste the card received directly from the other device. Verify its fingerprint independently. Both devices must add each other."),input}},PrimaryButtonText="Trust",CloseButtonText="Cancel"};if(await dialog.ShowAsync()==ContentDialogResult.Primary)await Work(()=>{peer=Request(new(){["op"]="pair",["card"]=input.Text})["peer"]!.GetValue<string>();return "Trusted device added";});}
    private async Task Transfer(bool send){SaveForm();bool manual=advanced;string target=endpoint;bool host=listener;if(manual&&target==""){Status.Text="Enter the local address and port";Render();return;}if(!send){var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Receive from trusted device?",Content="Accept one batch of up to 32 files. Existing files will not be overwritten.",PrimaryButtonText="Receive",CloseButtonText="Cancel"};if(await dialog.ShowAsync()!=ContentDialogResult.Primary){Render();return;}}
        var req=new JsonObject{["op"]=send?"send":"receive"};if(send){var a=new JsonArray();foreach(var f in files)a.Add(new JsonObject{["path"]=f.Path,["name"]=f.Name});req["files"]=a;}
        await Work(()=>{if(!manual){host=!send;if(host){var addresses=Request(new(){["op"]="local_addresses"})["addresses"]!.AsArray();if(addresses.Count!=1)throw new IOException("Choose a local address in Connection options.");target=addresses[0]!.GetValue<string>()+":45842";}else{var addresses=Request(new(){["op"]="discover",["role"]="send"})["addresses"]!.AsArray();if(addresses.Count==0)throw new IOException("Start receiving on your trusted device, then try again.");target=addresses[0]!.GetValue<string>();}}req["address"]=target;req["listen"]=host;var result=Request(req);if(send)files.Clear();return result["message"]!.GetValue<string>()+" · "+result["count"]+" files";});}
    private async Task Export(string source){try{var picker=new FileSavePicker();WinRT.Interop.InitializeWithWindow.Initialize(picker,WinRT.Interop.WindowNative.GetWindowHandle(this));var extension=Path.GetExtension(source);picker.FileTypeChoices.Add("File",new List<string>{string.IsNullOrEmpty(extension)?".bin":extension});picker.SuggestedFileName=Path.GetFileNameWithoutExtension(source);StorageFile target=await picker.PickSaveFileAsync();if(target!=null){await Task.Run(()=>File.Copy(source,target.Path,true));Status.Text="Copy saved";}}catch(Exception ex){Status.Text="Error: "+ex.Message;}}
}
