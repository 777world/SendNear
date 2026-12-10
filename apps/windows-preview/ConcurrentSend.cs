using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace SendNear.Preview;

public sealed partial class MainWindow
{
    private readonly Dictionary<string,string> concurrentNames=new(StringComparer.Ordinal);
    private bool CanExchange(JsonObject incoming){
        var d=Destination();
        return page=="Send"&&!busy&&!pickerOpen&&files.Count>0&&!files.Any(f=>ownedTextFiles.Contains(f.Path))
            &&Flag(incoming,"direct")&&Field(incoming,"mode")=="connect"
            &&d!=null&&Flag(d,"control")&&Field(d,"id")!=Field(incoming,"sender");
    }
    // The second dialog explicitly authorizes both directions. Mixed receives
    // use the engine's owned private inbox, not the ordinary custom destination.
    private async Task ConfirmExchange(JsonObject incoming,JsonObject recipient){
        string sender=Field(incoming,"name","Device"),recipientName=DeviceLabel(recipient);
        string token=Field(incoming,"session");
        var panel=new StackPanel{Spacing=10};
        panel.Children.Add(Text("Receive "+Count(incoming,"count")+" file(s) from "+sender+" · "+Bytes(Count(incoming,"bytes")),15,true));
        panel.Children.Add(Text("Security code: "+Field(incoming,"code"),12));
        panel.Children.Add(Text("Send "+files.Count+" selected file(s) to "+recipientName,15,true));
        panel.Children.Add(Text("For this combined operation, received files stay in SendNear's verified inbox. Open Received to save a copy to your chosen folder. The other recipient must approve separately.",13));
        var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Send and receive together",
            Content=panel,PrimaryButtonText="Start both transfers",SecondaryButtonText="Receive only",CloseButtonText="Decline"};
        var choice=await ShowStyled(dialog);
        if(choice==ContentDialogResult.Secondary){await ReceiveOffer(incoming,false);return;}
        if(choice!=ContentDialogResult.Primary){
            feedback?.Cancel("incoming",token);
            while(presenceUpdating)await Task.Delay(20);
            try{await Task.Run(()=>Request(new(){["op"]="offer_decline",["offer"]=incoming.DeepClone()}));}catch(Exception ex){Status.Text="Could not decline: "+ex.Message;}
            return;
        }
        feedback?.Cancel("incoming",token);
        var selection=files.ToArray();
        var sources=new JsonArray(selection.Select(f=>(JsonNode)new JsonObject{["path"]=f.Path,["name"]=f.Name}).ToArray());
        concurrentNames.Clear();concurrentNames[Field(incoming,"sender")]=sender;concurrentNames[Field(recipient,"id")]=recipientName;
        page="History";centerSection="Live";transferCancelable=false;receivingTransfer=false;
        JsonArray? outcomes=null;
        try{
            await Work(()=>{
                string route=VerifiedSendRoute(recipient);
                var prepared=Request(new(){["op"]="offer_prepare",["card"]=recipient["card"]!.DeepClone(),["files"]=sources.DeepClone()});
                var outgoing=new JsonObject{["op"]="offer_send",["card"]=recipient["card"]!.DeepClone(),["address"]=route,
                    ["name"]=alias,["session"]=prepared["session"]!.DeepClone(),["files"]=sources.DeepClone(),["direct"]=true};
                var receive=new JsonObject{["op"]="offer_accept",["offer"]=incoming.DeepClone(),["quick"]=false,["qr_auto"]=false};
                DispatcherQueue.TryEnqueue(()=>Status.Text="Compare outgoing security code: "+Field(prepared,"code"));
                outcomes=Request(new(){["op"]="parallel_exchange",["requests"]=new JsonArray(JsonValue.Create(outgoing.ToJsonString()),JsonValue.Create(receive.ToJsonString()))})["transfers"]!.AsArray();
                return string.Join(" · ",outcomes.OfType<JsonObject>().Select(o=>(Field(o,"direction")=="receive"?"Receive: ":"Send: ")+StateTitle(Field(o,"state"))));
            });
            if(outcomes==null){seenOffers.Remove(token);return;}
            var sent=outcomes.OfType<JsonObject>().FirstOrDefault(o=>Field(o,"direction")=="send");
            if(sent!=null&&Field(sent,"state")=="completed"&&Field(sent,"warning")==""){files.Clear();Render();}
            var resultPanel=new StackPanel{Spacing=10};
            foreach(var o in outcomes.OfType<JsonObject>()){
                bool received=Field(o,"direction")=="receive";
                resultPanel.Children.Add(Text((received?"Receive from "+sender:"Send to "+recipientName)+" · "+StateTitle(Field(o,"state")),15,true));
                if(Field(o,"error") is {Length:>0} error)resultPanel.Children.Add(Text(error,13));
                if(Field(o,"warning") is {Length:>0} warning)resultPanel.Children.Add(Text(warning,13));
                if(received&&Field(o,"state")=="completed")resultPanel.Children.Add(Text("Verified files are available in Received. Save a copy to your desired folder.",13));
            }
            await ShowStyled(new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Transfer results",Content=resultPanel,CloseButtonText="Done"});
        }finally{concurrentNames.Clear();}
    }
    private async Task SendToTwoDevices()
    {
        if(busy||offerDialog||pickerOpen||files.Count==0)return;
        if(files.Any(f=>ownedTextFiles.Contains(f.Path))){
            Status.Text="Save temporary text as a regular file before sending to two devices.";return;
        }
        RememberDevices();
        var candidates=observedDevices.Keys.Select(CurrentDevice).OfType<JsonObject>()
            .Where(d=>Flag(d,"control")&&Field(d,"id").Length==64&&Field(d,"id")!=fingerprint)
            .DistinctBy(d=>Field(d,"id")).Select(d=>(JsonObject)d.DeepClone()).Take(32).ToArray();
        if(candidates.Length<2){Status.Text="Open SendNear on two nearby devices, then scan again.";return;}
        var names=candidates.Select(d=>Field(d,"name","Device")+" · "+ShortId(Field(d,"id"))).ToArray();
        var first=new ComboBox{Header="First recipient",ItemsSource=names,HorizontalAlignment=HorizontalAlignment.Stretch};
        var second=new ComboBox{Header="Second recipient",ItemsSource=names,HorizontalAlignment=HorizontalAlignment.Stretch};
        AutomationProperties.SetName(first,"First recipient");AutomationProperties.SetName(second,"Second recipient");
        var panel=new StackPanel{Spacing=12};
        panel.Children.Add(Text("Send the same selected files to two different devices. Each receiver must approve independently. You can cancel either transfer in Live.",13));
        panel.Children.Add(first);panel.Children.Add(second);
        var dialog=new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Send to two devices",
            Content=panel,PrimaryButtonText="Start both",CloseButtonText="Cancel",IsPrimaryButtonEnabled=false};
        void Validate(){dialog.IsPrimaryButtonEnabled=first.SelectedIndex>=0&&second.SelectedIndex>=0&&first.SelectedIndex!=second.SelectedIndex;}
        first.SelectionChanged+=(s,e)=>Validate();second.SelectionChanged+=(s,e)=>Validate();
        offerDialog=true;ContentDialogResult choice;
        try{choice=await ShowStyled(dialog);}finally{offerDialog=false;}
        if(choice!=ContentDialogResult.Primary||!dialog.IsPrimaryButtonEnabled||busy)return;
        var recipients=new[]{candidates[first.SelectedIndex],candidates[second.SelectedIndex]};
        var labels=recipients.Select(DeviceLabel).ToArray();
        var selection=files.ToArray();
        var sources=new JsonArray(selection.Select(f=>(JsonNode)new JsonObject{["path"]=f.Path,["name"]=f.Name}).ToArray());
        concurrentNames.Clear();
        for(int i=0;i<2;i++)concurrentNames[Field(recipients[i],"id")]=labels[i];
        page="History";centerSection="Live";transferCancelable=false;receivingTransfer=false;
        JsonArray? outcomes=null;
        try{
            await Work(()=>{
                var commands=new JsonArray();var codes=new List<string>();
                for(int i=0;i<2;i++){
                    var dev=recipients[i];string route=VerifiedSendRoute(dev);
                    var prepared=Request(new(){["op"]="offer_prepare",["card"]=dev["card"]!.DeepClone(),["files"]=sources.DeepClone()});
                    var offer=new JsonObject{["op"]="offer_send",["card"]=dev["card"]!.DeepClone(),["address"]=route,
                        ["name"]=alias,["session"]=prepared["session"]!.DeepClone(),["files"]=sources.DeepClone(),["direct"]=true};
                    commands.Add(offer.ToJsonString());codes.Add(labels[i]+": "+Field(prepared,"code"));
                }
                DispatcherQueue.TryEnqueue(()=>Status.Text="Compare each receiver's security code:\n"+string.Join("\n",codes));
                outcomes=Request(new(){["op"]="parallel_send",["requests"]=commands})["transfers"]!.AsArray();
                return string.Join(" · ",outcomes.OfType<JsonObject>().Select((row,i)=>labels[i]+": "+StateTitle(Field(row,"state"))));
            });
            if(outcomes==null)return;
            bool all=outcomes.Count==2&&outcomes.OfType<JsonObject>().Count(o=>Field(o,"state")=="completed"&&Field(o,"warning")=="")==2;
            if(all){files.Clear();Render();}
            var details=new StackPanel{Spacing=10};
            for(int i=0;i<outcomes.Count&&i<2;i++){
                if(outcomes[i] is not JsonObject row)continue;
                details.Children.Add(Text(labels[i]+" · "+StateTitle(Field(row,"state")),16,true));
                if(Field(row,"error") is {Length:>0} error)details.Children.Add(Text(error,13));
                if(Field(row,"warning") is {Length:>0} warning)details.Children.Add(Text(warning,13));
            }
            if(!all)details.Children.Add(Text("Your files remain selected. Retry only recipients that did not complete; do not resend a successful transfer blindly.",13));
            offerDialog=true;
            try{await ShowStyled(new ContentDialog{XamlRoot=Body.XamlRoot,RequestedTheme=Shell.ActualTheme,Title="Transfer results",Content=details,CloseButtonText="Done"});}
            finally{offerDialog=false;}
        }finally{concurrentNames.Clear();}
    }
}
