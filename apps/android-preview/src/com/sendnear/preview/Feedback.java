package com.sendnear.preview;

import android.app.*;
import android.content.*;
import android.media.*;
import android.os.*;
import java.util.*;

/** One notification per transfer batch, silent native channels + controlled original audio. */
final class Feedback {
    static final String[] EVENTS={"incoming","received","sent","connected","failed","disconnected","reconnected"};
    static final String[] LABELS={"Incoming transfer","Files received","Files sent","Device connected","Transfer failed","Device disconnected","Device reconnected"};
    private static final LinkedHashMap<String,Action> actions=new LinkedHashMap<>();
    private static final LinkedHashMap<String,Long> seen=new LinkedHashMap<>();
    private static MediaPlayer player;
    private static long lastSound;
    private final Context ctx;
    private final android.content.SharedPreferences prefs;
    private final NotificationManager manager;
    private final Handler main=new Handler(Looper.getMainLooper());
    static final class Action {final String kind,value;final long expiry;Action(String k,String v){kind=k;value=v;expiry=SystemClock.elapsedRealtime()+86400000L;}}
    Feedback(Context c){ctx=c.getApplicationContext();prefs=ctx.getSharedPreferences("feedback",0);manager=ctx.getSystemService(NotificationManager.class);for(int i=0;i<EVENTS.length;i++){NotificationChannel ch=new NotificationChannel(channel(EVENTS[i]),LABELS[i],NotificationManager.IMPORTANCE_DEFAULT);ch.setSound(null,null);ch.enableVibration(false);ch.setDescription("SendNear "+LABELS[i].toLowerCase(Locale.ROOT));manager.createNotificationChannel(ch);}}
    private String channel(String e){return "sendnear.feedback.v1."+e;}
    boolean get(String key,boolean fallback){return prefs.getBoolean(key,fallback);}
    void set(String key,boolean value){prefs.edit().putBoolean(key,value).apply();if(key.equals("silent")&&value||key.equals("sounds")&&!value)stop();}
    int volume(){return prefs.getInt("volume",65);}
    void volume(int v){prefs.edit().putInt("volume",Math.max(0,Math.min(100,v))).apply();}
    boolean allowed(String e){return get("event."+e,true);}
    boolean permitted(){return manager.areNotificationsEnabled()&&(Build.VERSION.SDK_INT<33||ctx.checkSelfPermission("android.permission.POST_NOTIFICATIONS")==android.content.pm.PackageManager.PERMISSION_GRANTED);}
    static synchronized Action consume(String token){Action a=actions.remove(token);return a!=null&&a.expiry>=SystemClock.elapsedRealtime()?a:null;}
    private PendingIntent action(String kind,String value){
        String token=UUID.randomUUID().toString();
        synchronized(Feedback.class){while(actions.size()>=128)actions.remove(actions.keySet().iterator().next());actions.put(token,new Action(kind,value));}
        Intent i=new Intent(ctx,MainActivity.class).setAction("com.sendnear.preview.FEEDBACK").setData(android.net.Uri.parse("sendnear-feedback:"+token)).putExtra("feedback_token",token).addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP|Intent.FLAG_ACTIVITY_SINGLE_TOP);
        return PendingIntent.getActivity(ctx,token.hashCode(),i,PendingIntent.FLAG_IMMUTABLE|PendingIntent.FLAG_UPDATE_CURRENT);
    }
    private static synchronized boolean first(String key){long now=SystemClock.elapsedRealtime();seen.entrySet().removeIf(e->now-e.getValue()>120000L);if(seen.containsKey(key))return false;while(seen.size()>=128)seen.remove(seen.keySet().iterator().next());seen.put(key,now);return true;}
    boolean emit(String event,String key,String title,String body,Map<String,Action> buttons){
        if(!allowed(event)||!first(event+":"+key))return false;
        if(get("system",true)&&permitted()){
            try{
                Notification.Builder b=new Notification.Builder(ctx,channel(event)).setSmallIcon(ctx.getResources().getIdentifier("ic_sendnear_notification","drawable",ctx.getPackageName())).setContentTitle(title).setContentText(body).setStyle(new Notification.BigTextStyle().bigText(body)).setAutoCancel(true).setOnlyAlertOnce(true).setVisibility(Notification.VISIBILITY_PRIVATE).setGroup("sendnear.transfers").setContentIntent(action("app",""));
                for(Map.Entry<String,Action> item:buttons.entrySet())b.addAction(new Notification.Action.Builder(null,item.getKey(),action(item.getValue().kind,item.getValue().value)).build());
                manager.notify("sendnear:"+key,Math.abs(event.hashCode()),b.build());
            }catch(Exception ignored){}
        }
        if(get("sounds",true)&&!get("silent",false))play(event,false);
        return get("banners",true);
    }
    void cancel(String key,String event){manager.cancel("sendnear:"+key,Math.abs(event.hashCode()));}
    void preview(String event){if(!get("silent",false)&&get("sounds",true))play(event,true);}
    private void play(String event,boolean preview){main.post(()->{
        try{
            AudioManager audio=ctx.getSystemService(AudioManager.class);NotificationChannel ch=manager.getNotificationChannel(channel(event));
            if(audio.getRingerMode()!=AudioManager.RINGER_MODE_NORMAL||audio.getStreamVolume(AudioManager.STREAM_NOTIFICATION)==0||manager.getCurrentInterruptionFilter()!=NotificationManager.INTERRUPTION_FILTER_ALL||!permitted()||ch==null||ch.getImportance()<NotificationManager.IMPORTANCE_DEFAULT||volume()==0)return;
            long now=SystemClock.elapsedRealtime();if(!preview&&(player!=null||now-lastSound<950))return;
            stop();String name=event.equals("reconnected")?"connected":event;int id=ctx.getResources().getIdentifier(name,"raw",ctx.getPackageName());if(id==0)return;
            MediaPlayer p=MediaPlayer.create(ctx,id,new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_NOTIFICATION).setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build(),AudioManager.AUDIO_SESSION_ID_GENERATE);
            if(p==null)return;player=p;float v=volume()/100f;p.setVolume(v,v);p.setOnCompletionListener(x->{if(player==x)stop();});p.setOnErrorListener((x,a,b)->{if(player==x)stop();return true;});p.start();lastSound=now;
        }catch(Exception e){stop();}
    });}
    static void stop(){if(player!=null){try{player.release();}catch(Exception ignored){}player=null;}}
}
