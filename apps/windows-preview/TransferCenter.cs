using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace SendNear.Preview;

public sealed partial class MainWindow
{
    private string centerSection="Live";
    private StackPanel? centerHost;
    private bool centerLoading;
    private long centerNext;
    private string centerSignature="";
    private readonly Dictionary<string,LiveTransferCard> liveCards=new();
    private readonly Dictionary<string,string> queuedLabels=new();

    private sealed class LiveTransferCard
    {
        internal required Border Surface;
        internal required TextBlock Title,Detail,Metrics;
        internal required ProgressBar Progress;
        internal required Button Cancel,Pause;
        internal required FileProgressPane FilePane;
        internal readonly TransferEstimate Estimate=new();
    }

    private static string Field(JsonObject row,string key,string fallback="") =>
        row[key] is JsonValue value && value.TryGetValue<string>(out var text)?text:fallback;
    private static ulong Count(JsonObject row,string key) =>
        row[key] is JsonValue value && value.TryGetValue<ulong>(out var number)?number:0;
    private static bool Flag(JsonObject row,string key) =>
        row[key] is JsonValue value && value.TryGetValue<bool>(out var flag)&&flag;
    private static string Bytes(ulong n)=>n>=1073741824?$"{n/1073741824.0:0.00} GiB":n>=1048576?$"{n/1048576.0:0.0} MiB":n>=1024?$"{n/1024.0:0.#} KiB":$"{n} B";
    private static string StateTitle(string state)=>state switch {
        "completed"=>"Completed","failed"=>"Failed","paused"=>"Paused","cancelled"=>"Cancelled",
        "interrupted"=>"Interrupted","running"=>"Running","queued"=>"Queued",_=>"Unknown"
    };
    private static string Stamp(ulong value)=>value is >0 and <=253402300799
        ?DateTimeOffset.FromUnixTimeSeconds((long)value).ToLocalTime().ToString("g"):"";
    private static string ShortId(string id)=>id.Length>8?id[..8]:id;
    private Border CenterSurface(UIElement child)=>new(){Child=child,Padding=new Thickness(16),CornerRadius=new CornerRadius(12),
        Background=Tone("raised"),BorderBrush=Tone("line"),BorderThickness=new Thickness(1)};
    private FrameworkElement CenterEmpty(string heading,string detail,string glyph)
    {
        var panel=new StackPanel{Spacing=8,Padding=new Thickness(12,28,12,28)};
        panel.Children.Add(new FontIcon{Glyph=glyph,FontSize=26,Foreground=Tone("muted"),HorizontalAlignment=HorizontalAlignment.Center});
        var title=Text(heading,19,true);title.TextAlignment=TextAlignment.Center;panel.Children.Add(title);
        var copy=Text(detail,13);copy.TextAlignment=TextAlignment.Center;copy.Foreground=Tone("muted");panel.Children.Add(copy);
        return CenterSurface(panel);
    }
    private void BuildTransferCenter()
    {
        centerHost=null;centerSignature="";liveCards.Clear();centerNext=0;
        var intro=Text("Transfer center",28,true);intro.FontFamily=new Microsoft.UI.Xaml.Media.FontFamily("ms-appx:///Assets/Fonts/SpaceGrotesk.ttf#Space Grotesk");Add(intro);
        var subtitle=Text("Your transfers, queued sends and received files in one place.",13);subtitle.Foreground=Tone("muted");Add(subtitle);
        var tabs=new Grid{ColumnSpacing=6,RowSpacing=6};
        for(int i=0;i<4;i++)tabs.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});
        for(int i=0;i<2;i++)tabs.RowDefinitions.Add(new RowDefinition{Height=GridLength.Auto});
        string[] labels={"Live","Queue","History","Received"};
        for(int i=0;i<labels.Length;i++){
            string tab=labels[i];var b=Button(tab,(s,e)=>{if(centerSection==tab)return;centerSection=tab;Render();});
            b.IsEnabled=true;b.MinWidth=0;b.HorizontalContentAlignment=HorizontalAlignment.Center;
            b.Background=Tone(centerSection==tab?"accentSoft":"raised");b.Foreground=Tone(centerSection==tab?"accent":"ink");
            AutomationProperties.SetItemStatus(b,centerSection==tab?"Selected":"");
            Grid.SetColumn(b,i);Grid.SetRow(b,0);tabs.Children.Add(b);
        }
        void Arrange(){
            bool wide=tabs.ActualWidth>=500;
            for(int i=0;i<4;i++)tabs.ColumnDefinitions[i].Width=new GridLength(wide||i<2?1:0,GridUnitType.Star);
            tabs.RowDefinitions[1].Height=wide?new GridLength(0):GridLength.Auto;
            for(int i=0;i<4;i++){Grid.SetColumn((FrameworkElement)tabs.Children[i],wide?i:i%2);Grid.SetRow((FrameworkElement)tabs.Children[i],wide?0:i/2);}
        }
        tabs.SizeChanged+=(s,e)=>Arrange();
        Add(tabs);
        if(centerSection=="Live"){
            var recovery=Button("Recoverable transfer",async(s,e)=>await RecoveryTransferDialog());
            recovery.HorizontalAlignment=HorizontalAlignment.Left;recovery.IsEnabled=!busy&&!string.IsNullOrEmpty(peer);
            ToolTipService.SetToolTip(recovery,"Single-file recovery between compatible paired devices. Folder recovery is Windows-only.");
            Add(recovery);
            Add(GranularPanel());
        }
        var host=new StackPanel{Spacing=10};centerHost=host;Add(host);
        if(centerSection=="Received"){_ = LoadHistoryPage(host);return;}
        host.Children.Add(Text("Loading…",13));_ = RefreshTransferCenter(true);
    }
    private async Task RefreshTransferCenter(bool force=false)
    {
        _=RefreshGranular();
        var host=centerHost;var section=centerSection;
        if(page!="History"||host==null||section=="Received"||!AppWindow.IsVisible||centerLoading||(!force&&Environment.TickCount64<centerNext))return;
        centerLoading=true;centerNext=Environment.TickCount64+(section=="Live"?750:2000);
        try{
            if(section=="History"&&busy){
                if(centerSignature!="busy"){host.Children.Clear();host.Children.Add(CenterEmpty("Transfer in progress","Completed records become available when the engine is idle.","\uE823"));centerSignature="busy";}
                return;
            }
            var req=new JsonObject{["op"]=section=="Live"?"transfer_active_list":section=="Queue"?"queue_list":"transfer_history"};
            if(section=="History")req["limit"]=50;
            var data=await Task.Run(()=>Request(req));
            if(page!="History"||centerHost!=host||centerSection!=section)return;
            if(section=="Live"){var transfers=data["transfers"]?.AsArray()??new JsonArray();UpdateLiveCards(host,transfers);await RefreshFileProgress(host,transfers);return;}
            string signature=data.ToJsonString()+"|"+busy+"|"+files.Count+"|"+selectedDeviceId;
            if(signature==centerSignature)return;
            centerSignature=signature;host.Children.Clear();
            if(section=="Queue")DrawQueue(host,data["jobs"]?.AsArray()??new JsonArray());
            else DrawAttempts(host,data["attempts"]?.AsArray()??new JsonArray());
        }catch(Exception ex){
            if(page=="History"&&centerHost==host&&centerSection==section&&centerSignature!="error"){
                centerSignature="error";liveCards.Clear();host.Children.Clear();host.Children.Add(CenterEmpty("Temporarily unavailable",ex.Message+"\nThe view will refresh automatically.","\uE783"));
            }
        }finally{centerLoading=false;}
    }
    private void UpdateLiveCards(StackPanel host,JsonArray rows)
    {
        var entries=rows.OfType<JsonObject>().Where(r=>Field(r,"id").Length==32).Take(8).ToArray();
        string signature=string.Join("|",entries.Select(r=>Field(r,"id")))+"|"+busy;
        if(signature!=centerSignature){
            centerSignature=signature;host.Children.Clear();liveCards.Clear();
            if(entries.Length==0){host.Children.Add(CenterEmpty(busy?"Preparing transfer":"No active transfers",busy?"Waiting for the native engine to start.":"Send or receive files and follow their progress here.","\uE8AB"));return;}
            host.Children.Add(Text(entries.Length==1?"1 active transfer":$"{entries.Length} active transfers",15,true));
            foreach(var row in entries){
                string id=Field(row,"id");
                var panel=new StackPanel{Spacing=10};
                var title=Text("",17,true);var detail=Text("",13);var metrics=Text("",12);
                var bar=new ProgressBar{Height=5,Minimum=0,Maximum=100,CornerRadius=new CornerRadius(3),Foreground=Tone("accent")};
                AutomationProperties.SetName(bar,"Transfer progress");
                var actions=new StackPanel{Orientation=Orientation.Horizontal,Spacing=8};
                var pause=Button("Pause",async(s,e)=>await CenterAction("transfer_pause",id,"pause_requested"));
                var cancel=Button("Cancel",async(s,e)=>await CenterAction("transfer_cancel",id,"cancel_requested"));
                AutomationProperties.SetName(cancel,"Cancel transfer "+ShortId(id));AutomationProperties.SetName(pause,"Pause transfer "+ShortId(id));
                actions.Children.Add(pause);actions.Children.Add(cancel);
                panel.Children.Add(title);panel.Children.Add(detail);panel.Children.Add(bar);panel.Children.Add(metrics);panel.Children.Add(actions);
                var filePane=CreateFileProgressPane();panel.Children.Add(filePane.Surface);
                var card=new LiveTransferCard{Surface=CenterSurface(panel),Title=title,Detail=detail,Metrics=metrics,Progress=bar,Cancel=cancel,Pause=pause,FilePane=filePane};
                liveCards[id]=card;host.Children.Add(card.Surface);
            }
        }
        foreach(var row in entries){
            string id=Field(row,"id");if(!liveCards.TryGetValue(id,out var card))continue;
            bool receive=Field(row,"direction")=="receive";ulong phase=Count(row,"phase"),done=Count(row,"completed_bytes"),total=Count(row,"total_bytes");
            string state=Flag(row,"cancel_requested")?"Cancelling":Flag(row,"pause_requested")?"Pausing":Flag(row,"reconnecting")?"Reconnecting":phase switch{1=>Field(row,"recovery_id").Length>0?"Waiting for paired device":"Waiting for approval",2=>"Preparing",3=>"Transferring",4=>"Finalizing",5=>"Verifying",_=>"Preparing"};
            string who=entries.Length==1&&!string.IsNullOrEmpty(transferPeer)?" · "+transferPeer:"";
            if(concurrentNames.TryGetValue(Field(row,"peer"),out var recipient))who=" · "+recipient;
            card.Title.Text=(receive?"Receiving":"Sending")+who;
            card.Detail.Text=state+" · "+ShortId(id)+(total>0?" · "+Bytes(done)+" / "+Bytes(total):"");
            card.Progress.IsIndeterminate=phase!=3&&phase!=5||total==0||Flag(row,"reconnecting");
            if(!card.Progress.IsIndeterminate)card.Progress.Value=Math.Clamp(100.0*done/total,0,99);
            var info=new List<string>();
            if(Count(row,"folder_entries_total")>0)info.Add($"{Count(row,"folder_entries_completed")} / {Count(row,"folder_entries_total")} entries");
            if(Count(row,"reconnects")>0)info.Add($"{Count(row,"reconnects")} reconnects");
            if(Count(row,"stream_buffer_bytes")>0)info.Add(Bytes(Count(row,"stream_buffer_bytes"))+" streaming buffers");
            if(Count(row,"stream_rate_bytes_per_second")>0)info.Add(Bytes(Count(row,"stream_rate_bytes_per_second"))+"/s limit");
            if(phase==3&&total>0&&!Flag(row,"reconnecting")){
                var estimate=card.Estimate.Update(phase,done,total,Environment.TickCount64);
                if(estimate.Status==TransferEstimate.State.Running)info.Insert(0,$"{estimate.BytesPerSecond/1048576:F1} MiB/s · Est. {TransferEstimate.Duration(estimate.Seconds)}");
                else if(estimate.Status==TransferEstimate.State.Stalled)info.Insert(0,"Waiting for progress");
                else if(estimate.Status==TransferEstimate.State.Calculating)info.Insert(0,"Calculating speed");
            }else card.Estimate.Reset();
            card.Metrics.Text=string.Join(" · ",info);card.Metrics.Visibility=info.Count==0?Visibility.Collapsed:Visibility.Visible;
            card.Cancel.IsEnabled=Flag(row,"can_cancel");card.Pause.IsEnabled=Flag(row,"can_pause");
            card.Pause.Visibility=Flag(row,"can_pause")||Flag(row,"pause_requested")?Visibility.Visible:Visibility.Collapsed;
            card.FilePane.Surface.Visibility=Flag(row,"file_tracking_available")?Visibility.Visible:Visibility.Collapsed;
        }
    }
    private async Task CenterAction(string op,string id,string response)
    {
        try{
            var result=await Task.Run(()=>Request(new(){["op"]=op,["id"]=id}));
            if(op=="transfer_cancel"&&Flag(result,response)&&id==activeTransferId)cancelRequested=true;
            Status.Text=Flag(result,response)?op=="transfer_pause"?"Pause requested":op=="queue_cancel"?"Queued send removed":"Cancellation requested":"That transfer is no longer eligible.";
        }catch(Exception ex){Status.Text=ex.Message;}
        centerNext=0;await RefreshTransferCenter(true);
    }
    private void DrawAttempts(StackPanel host,JsonArray rows)
    {
        if(rows.Count==0){host.Children.Add(CenterEmpty("No transfer history","Completed, failed and interrupted attempts appear here.","\uE81C"));return;}
        host.Children.Add(Text("Recent attempts",15,true));
        foreach(var row in rows.OfType<JsonObject>()){
            string state=Field(row,"state"),id=Field(row,"id");
            var panel=new StackPanel{Spacing=4};
            panel.Children.Add(Text((Field(row,"direction")=="receive"?"Receive":"Send")+" · "+StateTitle(state),15,true));
            string time=Stamp(Count(row,"finished"));if(time=="")time=Stamp(Count(row,"started"));
            panel.Children.Add(Text(time+" · "+ShortId(id),12));
            if(Field(row,"recovery_id") is {Length:>0} recovery)panel.Children.Add(Text("Recovery "+ShortId(recovery),12));
            if(state=="paused"||state=="interrupted")panel.Children.Add(Text("Retained data may require an explicit recovery session.",12));
            host.Children.Add(CenterSurface(panel));
        }
    }
    private void DrawQueue(StackPanel host,JsonArray rows)
    {
        var jobs=rows.OfType<JsonObject>().ToArray();
        var pending=jobs.Where(r=>Field(r,"state") is "queued" or "running").ToArray();
        if(pending.Length==0)host.Children.Add(CenterEmpty("Queue is empty","Choose files and a recipient on Send, then select Queue.","\uE8FD"));
        else{
            host.Children.Add(Text($"{pending.Length} pending",15,true));
            host.Children.Add(Text("Select the original files and recipient to dispatch the next queued send. SendNear verifies the saved intent before connecting.",13));
            if(!busy&&(files.Count==0||Destination()==null)){
                var select=Button("Select files and recipient",(s,e)=>{page="Send";Render();});select.HorizontalAlignment=HorizontalAlignment.Left;host.Children.Add(select);
            }
            if(!busy&&pending.Any(r=>Field(r,"state")=="running")){
                var reconcile=Button("Review interrupted queue",async(s,e)=>{
                    try{var data=await Task.Run(()=>Request(new(){["op"]="queue_recover"}));Status.Text=$"Queue reviewed: {Count(data,"reconciled")} reconciled, {Count(data,"interrupted")} interrupted.";}
                    catch(Exception ex){Status.Text=ex.Message;}
                    centerNext=0;await RefreshTransferCenter(true);
                });reconcile.HorizontalAlignment=HorizontalAlignment.Left;host.Children.Add(reconcile);
            }
        }
        string first=Field(pending.FirstOrDefault(r=>Field(r,"state")=="queued")??new JsonObject(),"id");
        foreach(var row in pending.Concat(jobs.Where(r=>Field(r,"state") is not ("queued" or "running")).Reverse().Take(12))){
            string id=Field(row,"id"),state=Field(row,"state");
            var panel=new StackPanel{Spacing=7};
            panel.Children.Add(Text(queuedLabels.GetValueOrDefault(id,"Queued send "+ShortId(id)),15,true));
            panel.Children.Add(Text(StateTitle(state)+" · "+Stamp(Count(row,"created")),12));
            if(state=="queued"){
                var actions=new StackPanel{Orientation=Orientation.Horizontal,Spacing=8};
                var run=Button("Send selected files",async(s,e)=>await DispatchQueue(id));
                run.IsEnabled=!busy&&id==first&&files.Count>0&&Destination()!=null;
                var cancel=Button("Remove",async(s,e)=>await CenterAction("queue_cancel",id,"cancelled"));cancel.IsEnabled=true;
                if(id==first&&files.Count>0&&Destination()!=null)actions.Children.Add(run);
                else if(id!=first)panel.Children.Add(Text("Waiting for earlier queued sends",12));
                actions.Children.Add(cancel);panel.Children.Add(actions);
            }
            host.Children.Add(CenterSurface(panel));
        }
    }
    private JsonObject QueueIntent(JsonObject dev)=>new(){
        ["op"]="offer_send",["card"]=dev["card"]!.DeepClone(),["address"]=dev["addresses"]!.AsArray()[0]!.DeepClone(),
        ["name"]=alias,["session"]=Guid.NewGuid().ToString("N"),["direct"]=dev["control"]?.GetValue<bool>()==true,
        ["files"]=new JsonArray(files.Select(f=>(JsonNode)new JsonObject{["path"]=f.Path,["name"]=f.Name}).ToArray())
    };
    private async void QueueSelection(object sender,RoutedEventArgs e)
    {
        if(busy||offerDialog||pickerOpen||files.Count==0||Destination() is not JsonObject dev)return;
        if(files.Any(f=>ownedTextFiles.Contains(f.Path))){Status.Text="Save temporary text as a regular file before queuing it.";return;}
        var intent=QueueIntent(dev);string label=(files.Count==1?files[0].Name:files.Count+" files")+" · "+Field(dev,"name","Device");
        await Work(()=>{
            var result=Request(new(){["op"]="queue_enqueue",["request_json"]=intent.ToJsonString()});
            string id=Field(result,"id");DispatcherQueue.TryEnqueue(()=>{queuedLabels[id]=label;centerSection="Queue";page="History";Render();});
            return "Added to queue. Your current selection is preserved.";
        });
    }
    private async Task DispatchQueue(string id)
    {
        if(busy||offerDialog||pickerOpen||files.Count==0||Destination() is not JsonObject dev)return;
        await ChooseDevice(dev,id);
    }
}
