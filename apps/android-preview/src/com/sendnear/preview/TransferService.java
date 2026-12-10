package com.sendnear.preview;
import android.app.*;
import android.content.*;
import android.os.IBinder;

/** Keeps an already active, user-authorized transfer alive while its activity is backgrounded. */
public final class TransferService extends Service {
    private static final String CHANNEL="sendnear.active.transfer";
    @Override public void onCreate(){super.onCreate();NotificationManager nm=getSystemService(NotificationManager.class);
        NotificationChannel channel=new NotificationChannel(CHANNEL,"Active transfers",NotificationManager.IMPORTANCE_LOW);channel.setSound(null,null);channel.enableVibration(false);nm.createNotificationChannel(channel);
        PendingIntent open=PendingIntent.getActivity(this,81,new Intent(this,MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP|Intent.FLAG_ACTIVITY_CLEAR_TOP),PendingIntent.FLAG_IMMUTABLE|PendingIntent.FLAG_UPDATE_CURRENT);
        Notification notification=new Notification.Builder(this,CHANNEL).setSmallIcon(getResources().getIdentifier("ic_sendnear_notification","drawable",getPackageName())).setContentTitle("SendNear transfer in progress").setContentText("Encrypted transfer running. Tap to return to SendNear.").setContentIntent(open).setOngoing(true).setOnlyAlertOnce(true).setVisibility(Notification.VISIBILITY_PRIVATE).build();
        startForeground(81,notification);
    }
    @Override public int onStartCommand(Intent i,int flags,int startId){return START_NOT_STICKY;}
    @Override public IBinder onBind(Intent i){return null;}
    @Override public void onDestroy(){stopForeground(STOP_FOREGROUND_REMOVE);super.onDestroy();}
}
