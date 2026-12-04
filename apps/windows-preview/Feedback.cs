using System;
using System.IO;
using System.Linq;
using System.Collections.Generic;
using System.Text.Json;
using System.Runtime.InteropServices;
using Microsoft.Windows.AppNotifications;
using Microsoft.Windows.AppNotifications.Builder;
using Microsoft.UI.Dispatching;
using Windows.Media.Core;
using Windows.Media.Playback;

namespace SendNear.Preview;
internal sealed class Feedback : IDisposable {
    public static readonly string[] Events={"incoming","received","sent","connected","failed","disconnected","reconnected"};
    public static readonly string[] Labels={"Incoming transfer","Files received","Files sent","Device connected","Transfer failed","Device disconnected","Device reconnected"};
    private readonly string settings;
    private readonly DispatcherQueue dispatcher;
    private readonly Action<string,string> invoke;
    private readonly Dictionary<string,(string Kind,string Value,DateTimeOffset Expires)> actions=new();
    private readonly Dictionary<string,DateTimeOffset> seen=new();
    private readonly Dictionary<string,bool> prefs=new();
    private MediaPlayer? player;
    private DateTimeOffset lastSound;
    private bool registered;
    public string Error {get;private set;}="";
    public int Volume {get;private set;}=65;
    private sealed class Saved {public int Volume{get;set;}=65;public Dictionary<string,bool> Preferences{get;set;}=new();}
    public Feedback(string root,DispatcherQueue dispatcher,Action<string,string> invoke){
        settings=Path.Combine(root,"feedback.json");this.dispatcher=dispatcher;this.invoke=invoke;
        try{if(File.Exists(settings)&&JsonSerializer.Deserialize<Saved>(File.ReadAllText(settings)) is Saved saved){Volume=Math.Clamp(saved.Volume,0,100);foreach(var p in saved.Preferences)prefs[p.Key]=p.Value;}}catch{}
        try{AppNotificationManager.Default.NotificationInvoked+=Invoked;AppNotificationManager.Default.Register();registered=true;}catch(Exception e){Error=e.Message;}
    }
    public bool Get(string key,bool fallback=true)=>prefs.TryGetValue(key,out var v)?v:fallback;
    public void Set(string key,bool value){prefs[key]=value;Save();if((key=="silent"&&value)||(key=="sounds"&&!value))Stop();}
    public void SetVolume(int v){Volume=Math.Clamp(v,0,100);Save();}
    private void Save(){Directory.CreateDirectory(Path.GetDirectoryName(settings)!);var tmp=settings+".tmp";File.WriteAllText(tmp,JsonSerializer.Serialize(new Saved{Volume=Volume,Preferences=prefs}));File.Move(tmp,settings,true);}
    private string Token(string kind,string value){while(actions.Count>=128)actions.Remove(actions.Keys.First());string token=Guid.NewGuid().ToString("N");actions[token]=(kind,value,DateTimeOffset.UtcNow.AddDays(1));return token;}
    private void Invoked(AppNotificationManager sender,AppNotificationActivatedEventArgs args){
        dispatcher.TryEnqueue(()=>{if(args.Arguments.TryGetValue("token",out var token)&&actions.Remove(token,out var a)&&a.Expires>DateTimeOffset.UtcNow)invoke(a.Kind,a.Value);else invoke("app","");});
    }
    public bool Emit(string evt,string key,string title,string body,params (string Label,string Kind,string Value)[] buttons){
        if(!Get("event."+evt))return false;
        var now=DateTimeOffset.UtcNow;foreach(var k in seen.Where(k=>now-k.Value>TimeSpan.FromMinutes(2)).Select(k=>k.Key).ToArray())seen.Remove(k);
        string id=evt+":"+key;if(seen.ContainsKey(id))return false;while(seen.Count>=128)seen.Remove(seen.Keys.First());seen[id]=now;
        if(Get("system")&&registered){
            try{
                var b=new AppNotificationBuilder().AddArgument("token",Token("app","")).AddText(title).AddText(body).MuteAudio();
                foreach(var item in buttons)b.AddButton(new AppNotificationButton(item.Label).AddArgument("token",Token(item.Kind,item.Value)));
                var n=b.BuildNotification();n.Tag=key.Length>16?key[..16]:key;n.Group=evt;AppNotificationManager.Default.Show(n);
            }catch(Exception e){Error=e.Message;}
        }
        if(Get("sounds")&&!Get("silent",false))Play(evt,false);
        return Get("banners");
    }
    public void Cancel(string evt,string key){if(registered)try{_ = AppNotificationManager.Default.RemoveByTagAndGroupAsync(key.Length>16?key[..16]:key,evt);}catch{}}
    [DllImport("shell32.dll")]private static extern int SHQueryUserNotificationState(out int state);
    private bool CanPlay(){
        // Don't bypass disabled system notifications or quiet/presentation/full-screen states.
        try{return registered&&AppNotificationManager.Default.Setting==AppNotificationSetting.Enabled&&SHQueryUserNotificationState(out int state)==0&&state==5&&Volume>0;}catch{return false;}
    }
    public void Preview(string evt){if(Get("sounds")&&!Get("silent",false))Play(evt,true);}
    private async void Play(string evt,bool preview){
        if(!CanPlay()||(!preview&&(player!=null||DateTimeOffset.UtcNow-lastSound<TimeSpan.FromMilliseconds(950))))return;
        Stop();var p=new MediaPlayer();player=p;lastSound=DateTimeOffset.UtcNow;
        try{
            string name=evt=="reconnected"?"connected":evt;
            var file=await Windows.Storage.StorageFile.GetFileFromPathAsync(Path.Combine(AppContext.BaseDirectory,"Assets","Sounds",name+".wav"));
            if(player!=p)return;p.Source=MediaSource.CreateFromStorageFile(file);p.Volume=Volume/100d;
            p.MediaEnded+=(s,e)=>dispatcher.TryEnqueue(()=>{if(player==p)Stop();});p.MediaFailed+=(s,e)=>dispatcher.TryEnqueue(()=>{if(player==p)Stop();});p.Play();
        }catch(Exception e){Error=e.Message;if(player==p)Stop();}
    }
    private void Stop(){var p=player;player=null;if(p!=null){try{p.Pause();p.Dispose();}catch{}}}
    public void Dispose(){Stop();if(registered){try{AppNotificationManager.Default.NotificationInvoked-=Invoked;AppNotificationManager.Default.Unregister();}catch{}registered=false;}}
}
