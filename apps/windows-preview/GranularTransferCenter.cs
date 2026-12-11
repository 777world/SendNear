using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Automation;

namespace SendNear.Preview;

public sealed partial class MainWindow
{
    private StackPanel? granularHost,granularOffers,granularRows;
    private TextBlock? granularNote;
    private Button? granularToggle,granularPrev,granularNext;
    private bool granularEnabled,granularPolling,granularWorking,granularToggleBusy,granularReviewing;
    private int granularOffset,granularTotal;
    private long granularNextPoll;
    private string granularId="",granularOfferSignature="",granularSavedId="";
    private readonly HashSet<int> granularSaved=new();
    private readonly Dictionary<int,GranularRow> granularItems=new();
    private sealed class GranularRow{
        internal required TextBlock Name,Detail;
        internal required ProgressBar Bar;
        internal required Button Pause,Cancel;
        internal JsonObject? Data;
        internal bool Pending;
    }
    private FrameworkElement GranularPanel(){
        granularHost=new StackPanel{Spacing=9};
        granularHost.Children.Add(Text("Individual transfers · Preview",17,true));
        granularHost.Children.Add(Text("Review incoming files and control each file independently.",12));
        granularToggle=Button(granularEnabled?"Stop accepting":"Enable manifest review",async(s,e)=>await SetGranularAvailability(!granularEnabled));
        granularToggle.IsEnabled=!busy&&!granularToggleBusy&&visible&&presenceReady;
        granularHost.Children.Add(granularToggle);
        granularNote=Text("Review incoming files here.",12);granularHost.Children.Add(granularNote);
        granularOffers=new StackPanel{Spacing=5};granularHost.Children.Add(granularOffers);
        granularOfferSignature="";
        var nav=new StackPanel{Orientation=Orientation.Horizontal,Spacing=6};
        granularPrev=Button("Previous",async(s,e)=>{granularOffset=Math.Max(0,granularOffset-16);granularNextPoll=0;await RefreshGranular();});
        granularNext=Button("Next",async(s,e)=>{if(granularOffset+16<granularTotal)granularOffset+=16;granularNextPoll=0;await RefreshGranular();});
        granularPrev.IsEnabled=granularNext.IsEnabled=false;nav.Children.Add(granularPrev);nav.Children.Add(granularNext);granularHost.Children.Add(nav);
        granularRows=new StackPanel{Spacing=8};granularHost.Children.Add(granularRows);granularItems.Clear();
        granularNextPoll=0;_ = RefreshGranular();
        return CenterSurface(granularHost);
    }
    private async Task SetGranularAvailability(bool enabled){
        if(granularToggleBusy)return;
        granularToggleBusy=true;if(granularToggle!=null)granularToggle.IsEnabled=false;
        try{
            await Task.Run(()=>Request(new(){["op"]=enabled?"granular_enable":"granular_disable"}));
            granularEnabled=enabled;
            if(enabled&&(page!="History"||centerSection!="Live"||!AppWindow.IsVisible||!visible)){
                await Task.Run(()=>Request(new(){["op"]="granular_disable"}));granularEnabled=false;
            }
        }catch(Exception ex){Status.Text=ex.Message;}
        finally{granularToggleBusy=false;granularNextPoll=0;_ = RefreshGranular();}
    }
    private void GranularLeave(){
        granularHost=null;granularItems.Clear();
        if(granularEnabled&&!granularToggleBusy)_=SetGranularAvailability(false);
    }
    private async Task RefreshGranular(){
        var host=granularHost;
        if(page!="History"||centerSection!="Live"||!AppWindow.IsVisible||!visible){if(granularEnabled&&!granularToggleBusy)_=SetGranularAvailability(false);if(host==null||!AppWindow.IsVisible)return;}
        if(host==null||page!="History"||centerSection!="Live"||granularPolling||Environment.TickCount64<granularNextPoll)return;
        granularPolling=true;granularNextPoll=Environment.TickCount64+800;
        try{
            int offset=granularOffset;
            var pending=await Task.Run(()=>Request(new(){["op"]="granular_pending"}));
            JsonObject view;
            try{view=await Task.Run(()=>Request(new(){["op"]="granular_view",["offset"]=offset}));}
            catch when(offset!=0){offset=0;view=await Task.Run(()=>Request(new(){["op"]="granular_view",["offset"]=0}));}
            if(granularHost!=host||page!="History"||centerSection!="Live")return;
            if(offset!=granularOffset&&granularOffset!=0){granularOffset=offset;}
            granularEnabled=Flag(pending,"enabled");
            if(granularToggle!=null){granularToggle.Content=granularEnabled?"Stop accepting":"Enable manifest review";granularToggle.IsEnabled=!busy&&!granularToggleBusy&&visible&&presenceReady;}
            var offers=pending["offers"]?.AsArray()??new JsonArray();
            string sig=offers.ToJsonString()+"|"+busy;
            if(granularOffers!=null&&sig!=granularOfferSignature){
                granularOfferSignature=sig;granularOffers.Children.Clear();
                foreach(var item in offers.OfType<JsonObject>()){
                    var reviewed=(JsonObject)item.DeepClone();
                    var b=Button("Review "+Field(item,"name")+" · "+(item["files"]?.AsArray().Count??0)+" files",async(s,e)=>await ReviewGranular(reviewed));
                    b.IsEnabled=!busy&&!granularReviewing;granularOffers.Children.Add(b);
                }
            }
            DrawGranular(view);
        }catch(Exception){
            if(granularHost==host&&granularNote!=null){granularNote.Text="Individual transfer status unavailable. Refreshing automatically.";foreach(var row in granularItems.Values){row.Pause.IsEnabled=row.Cancel.IsEnabled=false;}}
        }finally{granularPolling=false;}
    }
    private void DrawGranular(JsonObject view){
        if(granularRows==null||granularNote==null||granularPrev==null||granularNext==null)return;
        string id=Field(view,"id");
        var rows=view["files"]?.AsArray()??new JsonArray();int start=(int)Count(view,"offset");
        granularTotal=(int)Count(view,"total");
        bool active=Flag(view,"active");
        granularNote.Text=id==""?(granularWorking?"Preparing selected files…":granularEnabled?"Waiting for an explicit manifest review.":"Enable review to receive individual transfers."):
            (active?"Live · ":"Last batch · ")+(Field(view,"direction")=="send"?"Sending":"Receiving")+
            (Flag(view,"failed")?" · Interrupted; recovery review required":"")+" · "+granularTotal+" files";
        granularPrev.IsEnabled=start>0;granularNext.IsEnabled=start+rows.Count<granularTotal;granularPrev.Visibility=granularNext.Visibility=granularTotal>16?Visibility.Visible:Visibility.Collapsed;
        if(id!=granularId||granularItems.Count!=rows.Count||rows.OfType<JsonObject>().Any(r=>!granularItems.ContainsKey((int)Count(r,"index")))){
            granularId=id;granularRows.Children.Clear();granularItems.Clear();
            foreach(var data in rows.OfType<JsonObject>()){
                int index=(int)Count(data,"index");
                var surface=new Grid{ColumnSpacing=8};
                surface.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});
                surface.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});
                var copy=new StackPanel{Spacing=4};var name=Text("",14,true);name.TextWrapping=TextWrapping.NoWrap;name.TextTrimming=TextTrimming.CharacterEllipsis;
                var detail=Text("",12);var bar=new ProgressBar{Height=4,Minimum=0,Maximum=100,Foreground=Tone("accent"),CornerRadius=new CornerRadius(2)};
                copy.Children.Add(name);copy.Children.Add(detail);copy.Children.Add(bar);surface.Children.Add(copy);
                var actions=new StackPanel{Orientation=Orientation.Horizontal,Spacing=4,VerticalAlignment=VerticalAlignment.Center};
                var pause=Button("Pause",(s,e)=>{});var cancel=Button("Cancel",(s,e)=>{});
                pause.MinWidth=48;cancel.MinWidth=48;pause.MinHeight=36;cancel.MinHeight=36;
                actions.Children.Add(pause);actions.Children.Add(cancel);Grid.SetColumn(actions,1);surface.Children.Add(actions);
                var row=new GranularRow{Name=name,Detail=detail,Bar=bar,Pause=pause,Cancel=cancel};
                pause.Click+=async(s,e)=>await GranularAction(row,Flag(row.Data??new(),"resume")?"resume":"pause");
                cancel.Click+=async(s,e)=>await GranularAction(row,"cancel");
                granularRows.Children.Add(surface);granularItems.Add(index,row);
            }
        }
        foreach(var data in rows.OfType<JsonObject>()){
            var row=granularItems[(int)Count(data,"index")];row.Data=(JsonObject)data.DeepClone();
            string state=Field(data,"state"),name=Field(data,"name");
            ulong size=Count(data,"size"),durable=Count(data,"durable");
            string label=state switch{"private_verified"=>id==granularSavedId&&granularSaved.Contains((int)Count(data,"index"))?"Saved to PC":Field(view,"direction")=="send"?"Verified by receiver":"Verified · private inbox","awaiting_status"=>"Awaiting approval / status","pause_requested"=>"Pausing…","cancel_requested"=>"Cancelling…","publication_unknown"=>"Publication needs review",_=>state.Replace('_',' ')};
            row.Name.Text=name;ToolTipService.SetToolTip(row.Name,name);
            row.Detail.Text=label+" · "+Bytes(durable)+" / "+Bytes(size);
            row.Bar.Value=state=="private_verified"?100:size==0?0:Math.Min(99,100.0*durable/size);
            row.Bar.IsIndeterminate=state is "verifying" or "publishing";
            row.Pause.Content=Flag(data,"resume")?"Resume":"Pause";
            row.Pause.Visibility=active&&(Flag(data,"pause")||Flag(data,"resume"))?Visibility.Visible:Visibility.Collapsed;
            row.Cancel.Visibility=active&&Flag(data,"cancel")?Visibility.Visible:Visibility.Collapsed;
            row.Pause.IsEnabled=!row.Pending&&(Flag(data,"pause")||Flag(data,"resume"));row.Cancel.IsEnabled=!row.Pending&&Flag(data,"cancel");
            AutomationProperties.SetName(row.Pause,(string)row.Pause.Content+" "+name);AutomationProperties.SetName(row.Cancel,"Cancel "+name);
        }
    }
    private async Task GranularAction(GranularRow row,string action){
        if(row.Pending||row.Data==null||granularId=="")return;
        var data=row.Data;var req=new JsonObject{["op"]="granular_action",["id"]=granularId,["index"]=Count(data,"index"),["generation"]=Count(data,"generation"),["revision"]=Count(data,"revision"),["action"]=action};
        row.Pending=true;row.Pause.IsEnabled=row.Cancel.IsEnabled=false;
        try{await Task.Run(()=>Request(req));}
        catch(Exception ex){Status.Text=ex.Message;}
        finally{row.Pending=false;granularNextPoll=0;await RefreshGranular();}
    }
    private async Task ReviewGranular(JsonObject item){
        if(busy||granularReviewing||!granularEnabled)return;granularReviewing=true;offerDialog=true;
        try{
            string destination=ReceiveDirectory;
            var list=new StackPanel{Spacing=5};
            list.Children.Add(Text("Verify sender identity and every file before approval.",13));
            list.Children.Add(Text(Field(item,"sender"),12));list.Children.Add(Text("Security code: "+Field(item,"code"),14,true));
            foreach(var f in (item["files"]?.AsArray()??new JsonArray()).OfType<JsonObject>())list.Children.Add(Text(Field(f,"name")+" · "+Bytes(Count(f,"size")),13));
            list.Children.Add(Text("Completed files are saved in a separate batch folder inside: "+destination+". Files that cannot be saved remain private.",12));
            var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Review incoming files",Content=new ScrollViewer{Content=list,MaxHeight=360},PrimaryButtonText="Approve",SecondaryButtonText="Decline",CloseButtonText="Back"};
            var answer=await ShowStyled(dialog);
            var req=new JsonObject{["op"]=answer==ContentDialogResult.Primary?"granular_accept":"granular_decline",["session"]=Field(item,"session"),["review"]=Field(item,"review")};
            if(answer==ContentDialogResult.Primary){req["destination"]=destination;offerDialog=false;await RunGranular(req);}
            else if(answer==ContentDialogResult.Secondary)await Task.Run(()=>Request(req));
        }catch(Exception ex){Status.Text=ex.Message;}
        finally{offerDialog=false;granularReviewing=false;granularNextPoll=0;_ = RefreshGranular();}
    }
    private async Task StartGranularSend(){
        if(busy||offerDialog||files.Count==0)return;
        var dev=Destination();if(dev==null){Status.Text="Select a compatible device first.";return;}
        if(!Flag(dev,"control")){Status.Text="Individual transfers require direct control support.";return;}
        var selection=new JsonArray();foreach(var f in files)selection.Add(new JsonObject{["name"]=f.Name,["path"]=f.Path});
        try{
            var route=await Task.Run(()=>VerifiedSendRoute(dev));
            if(busy||offerDialog)return;
            await RunGranular(new(){["op"]="granular_send",["card"]=Field(dev,"card"),["address"]=route,["name"]=alias,["files"]=selection});
        }catch(Exception ex){Status.Text=ex.Message;}
    }
    private async Task RunGranular(JsonObject req){
        if(busy||granularWorking)return;granularWorking=true;busy=true;transferCancelable=false;receivingTransfer=false;granularOffset=0;
        page="History";centerSection="Live";Render();Status.Text="Preparing individual transfer…";
        try{
            var result=await Task.Run(()=>Request(req));ulong completed=Count(result,"completed");
            if(Field(req,"op")=="granular_accept"){
                granularSavedId=Field(result,"id");granularSaved.Clear();
                foreach(var f in (result["saved_files"]?.AsArray()??new JsonArray()).OfType<JsonObject>())granularSaved.Add((int)Count(f,"index"));
                Status.Text=granularSaved.Count+" of "+completed+" verified files saved to PC."+((ulong)granularSaved.Count!=completed?" Remaining files are in Received.":"");
            }else Status.Text=completed+" files verified by receiver.";
        }
        catch(Exception ex){Status.Text=ex.Message;}
        finally{granularWorking=false;busy=false;granularNextPoll=0;Render();}
    }
}
