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
    private sealed class FileProgressPane
    {
        internal required StackPanel Surface,Rows;
        internal required TextBlock Caption,Notice;
        internal required Button Previous,Next;
        internal int Offset,RenderedOffset=-1;
        internal readonly Dictionary<int,(TextBlock Name,TextBlock Detail,ProgressBar Bar)> Items=new();
    }

    private FileProgressPane CreateFileProgressPane()
    {
        var surface=new StackPanel{Spacing=8,Visibility=Visibility.Collapsed};
        var header=new Grid{ColumnSpacing=8};
        header.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});
        header.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});
        var caption=Text("Files",14,true);caption.VerticalAlignment=VerticalAlignment.Center;header.Children.Add(caption);
        var navigation=new StackPanel{Orientation=Orientation.Horizontal,Spacing=4};
        var previous=Button("Previous",(s,e)=>{});var next=Button("Next",(s,e)=>{});
        previous.IsEnabled=false;next.IsEnabled=false;previous.MinHeight=32;next.MinHeight=32;
        navigation.Children.Add(previous);navigation.Children.Add(next);Grid.SetColumn(navigation,1);header.Children.Add(navigation);
        var notice=Text("Individual progress · batch controls above",12);
        var rows=new StackPanel{Spacing=8};
        surface.Children.Add(new Border{Height=1,Background=Tone("line")});surface.Children.Add(header);
        surface.Children.Add(notice);surface.Children.Add(rows);
        var pane=new FileProgressPane{Surface=surface,Rows=rows,Caption=caption,Notice=notice,Previous=previous,Next=next};
        previous.Click+=(s,e)=>{if(pane.Offset>=BatchFilePage.PageSize){pane.Offset-=BatchFilePage.PageSize;ResetFilePane(pane);centerNext=0;_ = RefreshTransferCenter(true);}};
        next.Click+=(s,e)=>{if(next.IsEnabled&&pane.Offset+BatchFilePage.PageSize<BatchFilePage.MaxFiles){pane.Offset+=BatchFilePage.PageSize;ResetFilePane(pane);centerNext=0;_ = RefreshTransferCenter(true);}};
        return pane;
    }

    private void ResetFilePane(FileProgressPane pane)
    {
        pane.Rows.Children.Clear();pane.Items.Clear();pane.RenderedOffset=-1;
        pane.Caption.Text="Loading files…";pane.Previous.IsEnabled=pane.Next.IsEnabled=false;
    }

    private void DrawFileProgress(FileProgressPane pane,BatchFilePage data)
    {
        if(data.Offset!=pane.Offset)return;
        pane.Surface.Visibility=Visibility.Visible;
        pane.Caption.Text=data.Total==0?"Preparing file list":$"Files {data.Offset+1}–{data.Offset+data.Rows.Count} of {data.Total}";
        pane.Notice.Text="Individual progress · batch controls above";
        pane.Previous.IsEnabled=data.Offset>0;
        pane.Next.IsEnabled=data.Offset+data.Rows.Count<data.Total&&data.Rows.Count>0;
        pane.Previous.Visibility=data.Total>BatchFilePage.PageSize?Visibility.Visible:Visibility.Collapsed;
        pane.Next.Visibility=pane.Previous.Visibility;
        if(pane.RenderedOffset!=data.Offset||pane.Items.Count!=data.Rows.Count){
            pane.Rows.Children.Clear();pane.Items.Clear();pane.RenderedOffset=data.Offset;
            foreach(var file in data.Rows){
                var row=new Grid{ColumnSpacing=10};
                row.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});
                row.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});
                var glyph=new FontIcon{Glyph="\uE7C3",FontSize=18,Foreground=Tone("secondary"),VerticalAlignment=VerticalAlignment.Top,Margin=new Thickness(0,3,0,0)};
                row.Children.Add(glyph);
                var copy=new StackPanel{Spacing=3};
                var name=Text("",13,true);name.TextWrapping=TextWrapping.NoWrap;name.TextTrimming=TextTrimming.CharacterEllipsis;
                var detail=Text("",12);
                var bar=new ProgressBar{Height=4,Minimum=0,Maximum=100,Foreground=Tone("accent"),CornerRadius=new CornerRadius(2)};
                copy.Children.Add(name);copy.Children.Add(detail);copy.Children.Add(bar);
                Grid.SetColumn(copy,1);row.Children.Add(copy);
                pane.Rows.Children.Add(row);
                pane.Items.Add(file.Index,(name,detail,bar));
            }
        }
        foreach(var file in data.Rows){
            var row=pane.Items[file.Index];
            row.Name.Text=file.Name;ToolTipService.SetToolTip(row.Name,file.Name);
            string amount=file.State=="verifying"?Bytes(file.VerifiedBytes):Bytes(file.Payload);
            row.Detail.Text=$"{file.Status} · {amount} / {Bytes(file.Size)}"+(file.State is "transferring" or "verifying"?$" · {file.Percent:F0}%":"");
            row.Bar.Value=file.Percent;
            row.Bar.IsIndeterminate=file.State=="awaiting_verification";
            row.Bar.Foreground=Tone(file.Verified?"secondary":"accent");
            AutomationProperties.SetName(row.Bar,file.Name+" "+file.Status);
        }
    }

    private async Task RefreshFileProgress(StackPanel host,JsonArray transfers)
    {
        var jobs=transfers.OfType<JsonObject>().Where(r=>Flag(r,"file_tracking_available"))
            .Select(r=>Field(r,"id")).Where(id=>liveCards.ContainsKey(id))
            .Select(id=>(Id:id,Pane:liveCards[id].FilePane,Offset:liveCards[id].FilePane.Offset)).ToArray();
        foreach(var job in jobs){
            if(page!="History"||centerHost!=host||centerSection!="Live")return;
            try{
                var data=await Task.Run(()=>BatchFilePage.Read(Request,job.Id,job.Offset));
                if(page!="History"||centerHost!=host||centerSection!="Live"||!liveCards.TryGetValue(job.Id,out var card)||card.FilePane!=job.Pane||job.Pane.Offset!=job.Offset)continue;
                DrawFileProgress(job.Pane,data);
            }catch(Exception){
                if(page=="History"&&centerHost==host&&centerSection=="Live"&&liveCards.TryGetValue(job.Id,out var card)&&card.FilePane==job.Pane&&job.Pane.Offset==job.Offset){
                    ResetFilePane(job.Pane);job.Pane.Caption.Text="File progress unavailable";job.Pane.Notice.Text="Refreshing automatically";
                }
            }
        }
    }
}
