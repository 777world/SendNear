package com.sendnear.preview;

import android.app.*;
import android.os.Bundle;
import android.content.*;
import android.content.res.Configuration;
import android.database.Cursor;
import android.provider.OpenableColumns;
import android.net.Uri;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.view.View;
import android.widget.*;
import java.io.*;
import java.util.*;
import java.util.concurrent.*;
import org.json.*;

public final class MainActivity extends Activity {
    private static final ExecutorService worker=EngineLifecycle.REQUESTS;
    private final ArrayList<JSONObject> selected=new ArrayList<>();
    private LinearLayout body,bar,root;
    private TextView subtitle,status;
    private int bg,fg,muted,panel,line,accent,accentInk,accentSoft,sunken;
    private boolean darkAppearance;
    private ScrollView pageScroll;
    private String renderedTab="";
    private LinearLayout cachedSettings;
    private boolean brandRevealed;
    private View approvalIndicator;
    private LinearLayout[] cachedSendChoices;
    private android.animation.AnimatorSet navigationAnimation;
    private View animatedPage;
    private String cachedSettingsState="";
    private boolean navigationRender;
    private volatile int renderGeneration;
    private final android.util.LruCache<String,android.graphics.Bitmap> thumbnailCache=new android.util.LruCache<String,android.graphics.Bitmap>(3*1024*1024){
        @Override protected int sizeOf(String key,android.graphics.Bitmap value){return value.getAllocationByteCount();}
    };
    private String settingsState(){return visible+"|"+presenceReady+"|"+busy+"|"+alias+"|"+peer+"|"+verifiedPeers.keySet()+"|"+feedback.permitted();}
    private static void detach(View view){
        if(view!=null&&view.getParent() instanceof android.view.ViewGroup)
            ((android.view.ViewGroup)view.getParent()).removeView(view);
    }
    private void cancelNavigationMotion(){
        android.animation.AnimatorSet previous=navigationAnimation; navigationAnimation=null;
        if(previous!=null)previous.cancel();
        View page=animatedPage;animatedPage=null;
        if(page!=null){page.setAlpha(1);page.setTranslationX(0);page.setTranslationY(0);page.setScaleX(1);page.setScaleY(1);}
    }
    private void navigateTab(String next){if((busy&&!transferRunning)||tab.equals(next))return;saveForm();tab=next;navigationRender=true;try{render();enter(body);}finally{navigationRender=false;}if(next.equals("Send")&&!busy)refreshNearby(false);}

    private final Map<String,Integer> scrollPositions=new HashMap<>();
    private String uiLanguage="en";
    private String L(String text){return PresentationText.translate(text,uiLanguage);}
    private Typeface bodyFont,displayFont,monoFont;
    private final LinkedHashMap<String,JSONObject> observedDevices=new LinkedHashMap<>();
    private boolean historyTab=true;
    private boolean showIdentityDetails;
    private volatile boolean presenceReady;
    private boolean busy=false;
    private ProgressBar transferBar;
    private TextView transferDetail;
    private Button cancelTransferButton;
    private boolean cancelRequested,inboxChecking;
    private String qrReceivePeer="";
    private static final class SavingProgress {
        final String phase; final long done,total;
        SavingProgress(String phase,long done,long total){this.phase=phase;this.done=done;this.total=total;}
    }
    private volatile SavingProgress saving=new SavingProgress("",0,0);
    private android.app.Dialog incomingDialog;
    private String incomingToken="";
    private boolean incomingLocal;
    private final java.util.concurrent.ExecutorService inboxWorker=java.util.concurrent.Executors.newSingleThreadExecutor();
    private final Runnable inboxTick=new Runnable(){public void run(){
        if(!foreground||destroyed)return;
        if(!inboxChecking&&!busy&&visible&&presenceReady&&!pickerOpen&&(!offerDialog||incomingDialog!=null)){
            inboxChecking=true;
            inboxWorker.execute(()->{JSONArray result=null;String allowed="";try{JSONObject data=request(obj("offer_inbox"));result=data.getJSONArray("offers");allowed=data.optString("qr_peer","");}catch(Exception|LinkageError ignored){}
                final JSONArray offers=result;final String authorized=allowed;
                runOnUiThread(()->{inboxChecking=false;if(destroyed||!foreground||busy||pickerOpen||offers==null)return;
                    if(incomingDialog!=null&&incomingLocal){boolean found=false;for(int i=0;i<offers.length();i++){JSONObject o=offers.optJSONObject(i);if(o!=null&&incomingToken.equals(o.optString("session")))found=true;}if(!found){incomingDialog.dismiss();message="Incoming transfer withdrawn or expired";render();return;}}
                    qrReceivePeer=authorized;if(!offerDialog&&offers.length()>0)showOffer(offers,true);
                });
            });
        }discoveryHandler.postDelayed(this,300);
    }};
    private void cancelTransfer(){if(!transferRunning||cancelRequested)return;try{if(Engine.cancel()){cancelRequested=true;message="Cancelling transfer…";updateStatus();if(cancelTransferButton!=null)cancelTransferButton.setEnabled(false);}}catch(LinkageError ignored){}}

    private final TransferEstimate transferEstimate=new TransferEstimate();
    private void resetTransferRate(){transferEstimate.reset();}
    private String transferMetrics(String phase,long done,long total){
        TransferEstimate.Sample sample=transferEstimate.update(phase,done,total,android.os.SystemClock.elapsedRealtime());
        switch(sample.state){
            case FINALIZING:return "\nFinalizing…";
            case STALLED:return "\nWaiting for progress…";
            case CALCULATING:return "\nCalculating estimate…";
            default:return String.format(java.util.Locale.ROOT,"\n%.1f MiB/s · %s left · Est. %s",sample.bytesPerSecond/1048576,
                android.text.format.Formatter.formatFileSize(this,sample.remaining),TransferEstimate.duration(sample.seconds));
        }
    }
    private final Runnable progressTick=new Runnable(){public void run(){
        if(!foreground)return;
        if(busy&&transferBar!=null){try{
            long[] p=Engine.progress();if(cancelTransferButton!=null){cancelTransferButton.setVisibility(transferRunning&&p!=null&&p[0]>0?View.VISIBLE:View.GONE);cancelTransferButton.setEnabled(!cancelRequested);}
            SavingProgress saved=saving;
            measuredSignal=p!=null&&p.length>=3?TransferMotion.measured(p[0],p[1],p[2],cancelRequested||!saved.phase.isEmpty()):-1;
            if(receiveOrbit!=null&&transferRunning)receiveOrbit.setMeasured(true,receivingTransfer,measuredSignal);
            if(receivingTransfer&&!saved.phase.isEmpty()){
                int value=saved.total>0?(int)Math.min(990,1000.0*saved.done/saved.total):0;
                if(transferPercent!=null)transferPercent.setText("");
                transferBar.setVisibility(View.VISIBLE);transferBar.setIndeterminate(saved.total<=0);transferBar.setProgress(value);
                if(approvalIndicator!=null)approvalIndicator.setVisibility(View.GONE);
                if(cancelTransferButton!=null)cancelTransferButton.setVisibility(View.GONE);
                String detail=saved.phase+(saved.total>0?" · "+android.text.format.Formatter.formatFileSize(MainActivity.this,saved.done)+" / "+android.text.format.Formatter.formatFileSize(MainActivity.this,saved.total)+transferMetrics(saved.phase,saved.done,saved.total):"");if(saved.total<=0)resetTransferRate();
                if(!detail.contentEquals(transferDetail.getText()))transferDetail.setText(detail);
            }else if(p!=null&&p[0]>0){
                boolean known=(p[0]==3||p[0]==5)&&p[2]>0&&p[1]<p[2];int permille=known?(int)Math.max(0,Math.min(1000,1000.0*p[1]/p[2])):0;
                boolean pending=p[0]==1&&!cancelRequested;
                if(transferPercent!=null)transferPercent.setText(known&&p[0]==3?String.format(java.util.Locale.ROOT,"%d%%",Math.min(99,permille/10)):"");
                lastTransferPermille=p[0]==3?Math.min(990,permille):0;
                int barVisibility=pending?View.GONE:View.VISIBLE;
                if(transferBar.getVisibility()!=barVisibility)transferBar.setVisibility(barVisibility);
                if(approvalIndicator!=null&&approvalIndicator.getVisibility()!=(pending?View.VISIBLE:View.GONE))approvalIndicator.setVisibility(pending?View.VISIBLE:View.GONE);
                if(transferBar.isIndeterminate()==known)transferBar.setIndeterminate(!known);
                if(known&&transferBar.getProgress()!=Math.min(990,permille))transferBar.setProgress(Math.min(990,permille),animationAllowed());
                String detail=p[0]==1?"Waiting for acceptance":p[0]==2?"Preparing and authenticating":p[0]==5?"Verifying current file · "+android.text.format.Formatter.formatFileSize(MainActivity.this,p[1])+" / "+android.text.format.Formatter.formatFileSize(MainActivity.this,p[2]):(p[0]==4||p[0]==3&&p[1]>=p[2])?(receivingTransfer?"Finalizing received file":"Waiting for receiver verification"):android.text.format.Formatter.formatFileSize(MainActivity.this,p[1])+" / "+android.text.format.Formatter.formatFileSize(MainActivity.this,p[2]);
                if(known)detail+=transferMetrics(p[0]==5?"native verification":"network",p[1],p[2]);else resetTransferRate();
                  if(cancelRequested)detail="Cancelling transfer…";if(!detail.contentEquals(transferDetail.getText()))transferDetail.setText(detail);
            }
        }catch(LinkageError ignored){}}
        discoveryHandler.postDelayed(this,250);
    }};

    private String tab="Receive",card="",fingerprint="",peer="";
    private EditText address;
    private Switch listen;
    private String endpoint="";
    private boolean listener=false, advanced=false;
    private JSONArray candidates=new JSONArray(), nearby=new JSONArray();
    private volatile boolean foreground=false, visible=true, destroyed=false;
    private boolean scanning=false, offerDialog=false;
    private final LinkedHashSet<String> seenOffers=new LinkedHashSet<>();
    private final Object visibilityToken=new Object();
    private final ExecutorService visibilityWorker=Executors.newSingleThreadExecutor();
    private final ExecutorService discoveryWorker=Executors.newSingleThreadExecutor();
    private final ExecutorService legacyOfferWorker=Executors.newSingleThreadExecutor();
    private final ExecutorService probeWorker=Executors.newSingleThreadExecutor();
    private boolean legacyOfferChecking;
    private android.net.wifi.WifiManager.MulticastLock visibilityMulticast;
    private LinearLayout deviceRows;
    private TextView nearbyCountLabel;
    private View scanButton;
    private TextView discoveryHeading;
    private DiscoveryOrbit discoverySignal;
    private LinearLayout discoveryEmpty;
    private TextView receiveState,receiveHint;
    private DiscoveryOrbit receiveOrbit;
    private float measuredSignal=-1f;
    private String renderedDevices="";
    private final android.os.Handler discoveryHandler=new android.os.Handler(android.os.Looper.getMainLooper());
    private final Runnable discoverTick=new Runnable(){public void run(){if(!foreground)return;if(!busy&&!offerDialog&&!pickerOpen){if(fingerprint.isEmpty())refreshIdentity();else refreshNearby(false);}discoveryHandler.postDelayed(this,1000);}};
    private File export;
    private File appRoot;
    private SharedInbox sharedInbox;
    private Feedback feedback;
    private View feedbackBanner;
    private final Map<String,JSONObject> verifiedPeers=new LinkedHashMap<>();
    private final Map<String,Integer> missedPeers=new HashMap<>();
    private long lastProbe;
    private volatile boolean transferRunning;
    private boolean receivingTransfer;
    private String transferPeer="";
    private TextView transferTitle,transferPercent;
    private int lastTransferPermille;
    private void beginTransfer(){cancelRequested=false;transferRunning=true;try{startForegroundService(new Intent(this,TransferService.class));}catch(Exception ex){android.util.Log.w("SendNear","Cannot start foreground transfer service",ex);}}
    private void endTransfer(){transferRunning=false;receivingTransfer=false;transferPeer="";stopService(new Intent(this,TransferService.class));if(!foreground&&!destroyed)stopVisibility();}
    private void probeConnections(){
        if(busy||offerDialog||pickerOpen||!foreground||verifiedPeers.isEmpty()||android.os.SystemClock.elapsedRealtime()-lastProbe<10000)return;
        lastProbe=android.os.SystemClock.elapsedRealtime();
        Map.Entry<String,JSONObject> entry=verifiedPeers.entrySet().iterator().next();String id=entry.getKey();JSONObject old=entry.getValue();JSONObject candidate=currentDevice(id);JSONObject dev=candidate!=null?candidate:old;
        probeWorker.execute(()->{try{JSONObject q=obj("device_probe");q.put("card",old.getString("card"));q.put("addresses",dev.getJSONArray("addresses"));boolean connected=request(q).optBoolean("connected");
            runOnUiThread(()->{if(destroyed||!foreground||!verifiedPeers.containsKey(id))return;int misses=missedPeers.getOrDefault(id,0);
                if(connected){missedPeers.put(id,0);if(misses>=2){manualDevice=dev;feedbackEvent("reconnected",UUID.randomUUID().toString(),"Device reconnected",old.optString("name")+" · identity verified",Collections.emptyMap());}}
                else{missedPeers.put(id,Math.min(2,misses+1));if(misses==1){if(manualDevice!=null&&id.equals(manualDevice.optString("id")))manualDevice=null;feedbackEvent("disconnected",UUID.randomUUID().toString(),"Device disconnected",old.optString("name")+" is not reachable",Collections.emptyMap());}}
            if(!busy&&!offerDialog)populateDevices();
            });}catch(Exception ignored){}});
    }
    private void feedbackEvent(String event,String key,String title,String detail,Map<String,Feedback.Action> actions){
        if(feedback==null)return;
        boolean notified=feedback.emit(event,key,title,detail,actions);
        if((!notified&&!event.equals("received")&&!event.equals("failed"))||!foreground||destroyed||root==null)return;
        if(event.equals("incoming"))return;
        if(feedbackBanner!=null&&feedbackBanner.getParent() instanceof android.view.ViewGroup)((android.view.ViewGroup)feedbackBanner.getParent()).removeView(feedbackBanner);
        LinearLayout tile=new LinearLayout(this);tile.setGravity(android.view.Gravity.CENTER_VERTICAL);tile.setPadding(dp(12),dp(9),dp(6),dp(9));tile.setBackground(shape(panel,12,true));
        UiGlyph glyph=new UiGlyph(this,event.equals("failed")?"info":event.equals("incoming")?"receive":"check",event.equals("failed")?accent:fg);tile.addView(glyph,new LinearLayout.LayoutParams(dp(22),dp(22)));
        LinearLayout copy=stack();LinearLayout.LayoutParams cp=new LinearLayout.LayoutParams(0,-2,1);cp.leftMargin=dp(10);tile.addView(copy,cp);add(copy,text(title,14,fg,true),0);TextView d=text(detail,12,muted,false);d.setMaxLines(3);d.setEllipsize(android.text.TextUtils.TruncateAt.END);add(copy,d,2);
        tile.addView(iconAction("close","Dismiss notification",()->{if(tile.getParent() instanceof android.view.ViewGroup)((android.view.ViewGroup)tile.getParent()).removeView(tile);}),new LinearLayout.LayoutParams(dp(44),dp(44)));
        if(!actions.isEmpty()){Feedback.Action action=actions.values().iterator().next();tile.setOnClickListener(v->runFeedbackAction(action));tile.setFocusable(true);}
        LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-1,-2);lp.setMargins(dp(16),dp(4),dp(16),dp(4));root.addView(tile,Math.min(1,root.getChildCount()),lp);feedbackBanner=tile;tile.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        discoveryHandler.postDelayed(()->{if(tile.getParent() instanceof android.view.ViewGroup)((android.view.ViewGroup)tile.getParent()).removeView(tile);},6500);
    }
    private void runFeedbackAction(Feedback.Action action){
        if(action==null)return;try{
            if(action.kind.equals("file")){for(JSONObject row:sharedInbox.history())if(row.optString("historyKey").equals(action.value)&&sharedInbox.available(row)){sharedInbox.open(row);return;}throw new IOException("Received file is no longer available");}
            if(action.kind.equals("folder")){sharedInbox.openFolder(action.value);return;}
            if(action.kind.equals("retry")){if(busy||offerDialog||pickerOpen||selected.isEmpty())return;JSONObject d=currentDevice(action.value);if(d==null){message="Recipient is not available. Scan again.";render();return;}selectedDeviceId=action.value;tab="Send";message="Review your selection, then send again.";render();return;}
            if(action.kind.equals("history")){tab="History";render();}
        }catch(Exception ex){message=ex.getMessage();render();}
    }
    private void handleFeedbackIntent(Intent intent){if(intent!=null&&"com.sendnear.preview.FEEDBACK".equals(intent.getAction())){Feedback.Action a=Feedback.consume(intent.getStringExtra("feedback_token"));setIntent(new Intent(this,MainActivity.class));runFeedbackAction(a);}}
    private void feedbackSettings(){
        section("NOTIFICATIONS & SOUND");LinearLayout c=box();
        add(c,feedbackSwitch("System notifications","system",true),0);add(c,feedbackSwitch("In-app banners","banners",true),8);
        add(c,feedbackSwitch("Notification sounds","sounds",true),8);add(c,feedbackSwitch("Silent mode","silent",false),8);
        TextView volumeLabel=text("Sound volume: "+feedback.volume()+"%",13,fg,true);add(c,volumeLabel,10);SeekBar slider=new SeekBar(this);slider.setMax(100);slider.setProgress(feedback.volume());slider.setProgressTintList(android.content.res.ColorStateList.valueOf(accent));slider.setThumbTintList(android.content.res.ColorStateList.valueOf(accent));slider.setContentDescription("Notification sound volume");slider.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener(){public void onProgressChanged(SeekBar s,int v,boolean user){volumeLabel.setText("Sound volume: "+v+"%");if(user)feedback.volume(v);}public void onStartTrackingTouch(SeekBar s){}public void onStopTrackingTouch(SeekBar s){}});add(c,slider,4);
        if(!feedback.permitted())add(c,settingRow("Allow system notifications","Permission required",()->{if(android.os.Build.VERSION.SDK_INT>=33&&checkSelfPermission("android.permission.POST_NOTIFICATIONS")!=android.content.pm.PackageManager.PERMISSION_GRANTED)requestPermissions(new String[]{"android.permission.POST_NOTIFICATIONS"},19);else openNotificationSettings();}),8);
        add(c,settingRow("System notification settings","",this::openNotificationSettings),4);
        for(int i=0;i<Feedback.EVENTS.length;i++){final String event=Feedback.EVENTS[i];LinearLayout row=new LinearLayout(this);row.setGravity(android.view.Gravity.CENTER_VERTICAL);Switch toggle=feedbackSwitch(Feedback.LABELS[i],"event."+event,true);row.addView(toggle,new LinearLayout.LayoutParams(0,-2,1));Button preview=button("Preview",false,()->feedback.preview(event));preview.setContentDescription("Preview "+Feedback.LABELS[i]+" sound");row.addView(preview,new LinearLayout.LayoutParams(dp(92),-2));add(c,row,6);}
        add(c,text("Sound previews respect device silent mode, Do Not Disturb and notification permissions.",12,muted,false),8);add(body,c,8);
    }
    private Switch feedbackSwitch(String label,String key,boolean fallback){Switch s=new Switch(this);tintSwitch(s);s.setText(label);s.setTextColor(fg);s.setChecked(feedback.get(key,fallback));s.setOnCheckedChangeListener((v,on)->feedback.set(key,on));return s;}
    private void openNotificationSettings(){try{startActivity(new Intent(android.provider.Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(android.provider.Settings.EXTRA_APP_PACKAGE,getPackageName()));}catch(Exception ignored){}}

    private boolean pickerOpen=false;
    private final ArrayDeque<Runnable> pendingPicker=new ArrayDeque<>();
    private static final long MAX=64L*1024*1024*1024,TOTAL=MAX;
    private Typeface loadFont(String n){try{return Typeface.createFromAsset(getAssets(),"fonts/"+n);}catch(Exception e){return Typeface.DEFAULT;}}
    private int dp(float n){return Math.round(n*getResources().getDisplayMetrics().density);}
    private TextView text(String s,int size,int color,boolean bold){TextView v=new TextView(this);v.setText(L(s));v.setTextSize(size);v.setTextColor(color);v.setTypeface(bodyFont==null?Typeface.DEFAULT:bodyFont,bold?Typeface.BOLD:Typeface.NORMAL);return v;}
    private boolean gradientAccent(){return getPreferences(0).getBoolean("gradient_accent",true);}
    private GradientDrawable accentFill(int radius){
        GradientDrawable d=new GradientDrawable();if(gradientAccent()){int end=CustomPalette.gradientEnd(accent,accentInk);d.setOrientation(GradientDrawable.Orientation.TL_BR);d.setColors(new int[]{accent,0xff000000|end});}else d.setColor(accent);d.setCornerRadius(dp(radius));return d;
    }
    private GradientDrawable shape(int c,int radius,boolean outline){GradientDrawable d=new GradientDrawable();d.setColor(c);d.setCornerRadius(dp(radius));if(outline)d.setStroke(dp(1),line);return d;}
    private LinearLayout stack(){LinearLayout l=new LinearLayout(this);l.setOrientation(1);return l;}
    private void add(LinearLayout p,View v,int top){LinearLayout.LayoutParams q=new LinearLayout.LayoutParams(-1,-2);q.topMargin=dp(top);p.addView(v,q);}
    private Button button(String label,boolean primary,Runnable r){Button b=new Button(this);b.setAllCaps(false);b.setText(L(label));b.setTextSize(13);b.setTypeface(bodyFont,Typeface.NORMAL);b.setMinHeight(dp(48));b.setPadding(dp(12),dp(8),dp(12),dp(8));b.setGravity(17);b.setMaxLines(3);b.setBreakStrategy(android.text.Layout.BREAK_STRATEGY_SIMPLE);b.setTextColor(new android.content.res.ColorStateList(new int[][]{new int[]{-android.R.attr.state_enabled},new int[]{}},new int[]{muted,primary?accentInk:fg}));b.setStateListAnimator(null);b.setElevation(0);if(primary){android.graphics.drawable.StateListDrawable states=new android.graphics.drawable.StateListDrawable();states.addState(new int[]{-android.R.attr.state_enabled},shape(sunken,8,true));states.addState(new int[]{},accentFill(8));b.setBackground(new android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(0x24808080),states,null));}else b.setBackground(new android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(0x24808080),shape(panel,8,true),null));b.setOnClickListener(v->r.run());b.setEnabled(!busy);return b;}
    private View settingRow(String label,String value,Runnable action){
        LinearLayout row=new LinearLayout(this);row.setGravity(android.view.Gravity.CENTER_VERTICAL);row.setMinimumHeight(dp(54));row.setPadding(0,dp(10),dp(4),dp(10));
        row.setBackground(new android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(0x24808080),shape(Color.TRANSPARENT,8,false),null));
        LinearLayout copy=stack();copy.setMinimumWidth(0);row.addView(copy,new LinearLayout.LayoutParams(0,-2,1));TextView title=text(label,14,fg,true);add(copy,title,0);
        if(value!=null&&!value.isEmpty()){TextView current=text(value,12,muted,false);current.setMaxLines(2);current.setEllipsize(android.text.TextUtils.TruncateAt.END);add(copy,current,3);}
        row.addView(new UiGlyph(this,"chevron",muted),new LinearLayout.LayoutParams(dp(18),dp(18)));
        boolean safe=label.equals("Animation style");
        row.setContentDescription(L(label)+(value==null||value.isEmpty()?"":": "+L(value)));row.setFocusable(true);row.setOnClickListener(v->{if(!busy||(transferRunning&&safe))action.run();});row.setEnabled(!busy||(transferRunning&&safe));return row;
    }
    private void title(String a,String b){add(body,text(a,24,fg,true),0);add(body,text(b,13,muted,false),5);}
    private LinearLayout box(){LinearLayout l=stack();l.setPadding(dp(16),dp(14),dp(16),dp(14));l.setBackground(shape(panel,10,true));return l;}
    private void markHeading(TextView label){
        if(android.os.Build.VERSION.SDK_INT>=28)label.setAccessibilityHeading(true);
    }
    private void section(String s){TextView label=text(s,12,muted,true);label.setTypeface(displayFont,Typeface.BOLD);label.setLetterSpacing(.08f);markHeading(label);if(tab.equals("Settings"))label.setTag("settings-section:"+s);add(body,label,16);}
    private void settingsIndex(){
        if(!tab.equals("Settings")||offerDialog||pickerOpen)return;
        String[] names={"Appearance","Motion","Notifications & sound","Receiving","This device","Trusted device","System integration","About","Connection"};
        String[] anchors={"APPEARANCE","Motion","NOTIFICATIONS & SOUND","RECEIVING","THIS DEVICE","TRUSTED DEVICE","SYSTEM INTEGRATION","ABOUT","CONNECTION"};
        new NearPanel().setTitle("Settings sections").setItems(names,(dialog,which)->{
            View target=body.findViewWithTag("settings-section:"+anchors[which]);
            if(target!=null&&pageScroll!=null){pageScroll.post(()->{if(tab.equals("Settings")&&target.isAttachedToWindow()){
                int y=Math.max(0,target.getTop()-dp(12));
                if(animationAllowed())pageScroll.smoothScrollTo(0,y);else pageScroll.scrollTo(0,y);
                target.sendAccessibilityEvent(android.view.accessibility.AccessibilityEvent.TYPE_VIEW_FOCUSED);
            }});}
        }).setNegativeButton("Done",null).show();
    }
    private void saveForm(){if(address!=null){endpoint=address.getText().toString().trim();listener=listen.isChecked();getPreferences(0).edit().putString("endpoint",endpoint).putBoolean("listen",listener).apply();}address=null;listen=null;}
    private JSONObject obj(String op){JSONObject j=new JSONObject();try{j.put("op",op);}catch(Exception e){throw new RuntimeException(e);}return j;}
    private JSONObject request(JSONObject req)throws Exception{return request(req,null);}
    private JSONObject request(JSONObject req,DirectReceive destination)throws Exception{
        android.net.wifi.WifiManager.MulticastLock lock=null;
        try{
            if("discover".equals(req.optString("op"))||"nearby".equals(req.optString("op"))||"presence_start".equals(req.optString("op"))||(req.optString("op").startsWith("offer_")&&!req.optString("op").equals("offer_inbox"))||req.optBoolean("listen")){
                android.net.wifi.WifiManager wifi=(android.net.wifi.WifiManager)getApplicationContext().getSystemService(WIFI_SERVICE);
                if(wifi!=null){lock=wifi.createMulticastLock("SendNear-discovery");lock.setReferenceCounted(false);lock.acquire();}
            }
            String raw=destination==null?Engine.requestNative(appRoot.getAbsolutePath(),req.toString()):Engine.receiveNative(appRoot.getAbsolutePath(),req.toString(),destination);JSONObject result=new JSONObject(raw);
            if(!result.optBoolean("ok"))throw new IOException(result.optString("error","Operation failed"));return result.getJSONObject("data");
        }finally{if(lock!=null&&lock.isHeld())lock.release();}
    }
    @Override public void onCreate(Bundle s){int mode=getPreferences(0).getInt("theme_mode",0);boolean dark=mode==2||(mode==0&&(getResources().getConfiguration().uiMode&Configuration.UI_MODE_NIGHT_MASK)==Configuration.UI_MODE_NIGHT_YES);darkAppearance=dark;setTheme(dark?android.R.style.Theme_Material_NoActionBar:android.R.style.Theme_Material_Light_NoActionBar);super.onCreate(s);uiLanguage=getPreferences(0).getString("language","en");bodyFont=loadFont("IBMPlexSans.ttf");displayFont=loadFont("SpaceGrotesk.ttf");monoFont=loadFont("IBMPlexMono.ttf");appRoot=new File(getFilesDir(),"app");appRoot.mkdirs();sharedInbox=new SharedInbox(this,appRoot);feedback=new Feedback(this);restoreSelection();loadFavorites();
        bg=Color.parseColor(dark?"#131311":"#F2F0EA");fg=Color.parseColor(dark?"#F3F0E9":"#1A1917");muted=Color.parseColor(dark?"#A49D91":"#5B564D");panel=Color.parseColor(dark?"#1B1A17":"#FAF9F5");line=Color.parseColor(dark?"#2E2C27":"#DCD7CC");accent=Color.parseColor(dark?"#FF7A45":"#C0451D");accentInk=Color.parseColor(dark?"#24110A":"#FFF7F3");accentSoft=Color.parseColor(dark?"#2C1D15":"#F2E0D6");sunken=Color.parseColor(dark?"#201F1B":"#E8E5DD");
        if(dark&&getPreferences(0).getBoolean("oled",false)){bg=0xff000000;panel=0xff0b0b0b;sunken=0xff141414;line=0xff303030;}
        String palette=getPreferences(0).getString("accent","Slate");
        if(!palette.equals("Ember")){accentInk=dark?0xff101820:0xffffffff;
            if(palette.equals("Ocean")){accent=dark?0xff7dd3fc:0xff075985;accentSoft=dark?0xff142f40:0xffdceef8;}
            else if(palette.equals("Forest")){accent=dark?0xff86d7a3:0xff27653c;accentSoft=dark?0xff183324:0xffe1eddf;}
            else if(palette.equals("Slate")){accent=dark?0xffc6d2e5:0xff3d485b;accentSoft=dark?0xff282f3a:0xffe3e7ee;}
        }
        if(palette.equals("Custom")){int raw=getPreferences(0).getInt("custom_accent",0xc0451d);int color=CustomPalette.accent(raw,dark);accent=0xff000000|color;accentInk=0xff000000|CustomPalette.ink(color);accentSoft=0xff000000|CustomPalette.mix(dark?0x1b1a17:0xf2f0ea,color,.16);}
        if(s!=null){tab=s.getString("current_tab","Receive");favoritesOnly=s.getBoolean("favorites_only",false);}
        getWindow().setStatusBarColor(bg);getWindow().setNavigationBarColor(bg);getWindow().getDecorView().setSystemUiVisibility(dark?0:View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR|View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR);
        endpoint=getPreferences(0).getString("endpoint","");listener=getPreferences(0).getBoolean("listen",false);visible=getPreferences(0).getBoolean("visible",true);render();handleShare(getIntent());handleFeedbackIntent(getIntent());
    }
    @Override protected void onSaveInstanceState(Bundle state){super.onSaveInstanceState(state);state.putString("current_tab",tab);state.putBoolean("favorites_only",favoritesOnly);}
    @Override protected void onStart(){super.onStart();foreground=true;if(fingerprint.isEmpty()&&!busy&&!pickerOpen)refreshIdentity();discoveryHandler.removeCallbacks(discoverTick);discoveryHandler.post(discoverTick);discoveryHandler.removeCallbacks(inboxTick);discoveryHandler.post(inboxTick);discoveryHandler.removeCallbacks(progressTick);discoveryHandler.post(progressTick);}
    @Override protected void onStop(){cancelNavigationMotion();cachedSettings=null;cachedSettingsState="";cachedSendChoices=null;foreground=false;discoveryHandler.removeCallbacks(discoverTick);discoveryHandler.removeCallbacks(inboxTick);discoveryHandler.removeCallbacks(progressTick);stopVisibility();super.onStop();}
    private void stopVisibility(){if(visibilityWorker.isShutdown())return;visibilityWorker.execute(()->EngineLifecycle.VISIBILITY.stop(visibilityToken,()->(!foreground&&!transferRunning)||!visible,()->Engine.stopPresence(),()->{presenceReady=false;releaseVisibilityMulticast();}));}
    private void releaseVisibilityMulticast(){if(visibilityMulticast!=null&&visibilityMulticast.isHeld())visibilityMulticast.release();visibilityMulticast=null;}
    private void startVisibility()throws Exception{EngineLifecycle.VISIBILITY.start(visibilityToken,()->(foreground||transferRunning)&&visible&&!destroyed,()->{android.net.wifi.WifiManager wifi=(android.net.wifi.WifiManager)getApplicationContext().getSystemService(WIFI_SERVICE);if(visibilityMulticast==null&&wifi!=null){visibilityMulticast=wifi.createMulticastLock("SendNear-visible");visibilityMulticast.setReferenceCounted(false);visibilityMulticast.acquire();}try{JSONObject p=obj("presence_start");p.put("name",deviceName());p.put("port",getPreferences(0).getInt("control_port",45843));request(p);presenceReady=true;}catch(Exception e){presenceReady=false;releaseVisibilityMulticast();throw e;}});}
    private volatile String alias="SendNear phone";
    private String deviceName(){return alias;}
    private void renameDevice(){
        if(busy||pickerOpen||offerDialog)return;offerDialog=true;
        EditText field=new EditText(this);field.setSingleLine(true);field.setText(alias);field.setSelectAllOnFocus(true);
        new NearPanel().setTitle("Device name").setView(field).setNegativeButton("Cancel",null).setPositiveButton("Save",(d,b)->{
            String n=field.getText().toString().trim();if(!validAlias(n)){message="Use 1–48 letters, numbers, spaces or hyphens.";render();return;}
            alias=n;getPreferences(0).edit().putString("device_alias",n).apply();refreshIdentity();
        }).setOnDismissListener(d->finishDialog(null)).show();
    }
    private boolean validAlias(String s){return s.matches("[\\p{L}\\p{N}][\\p{L}\\p{N} -]{0,47}")&&s.getBytes(java.nio.charset.StandardCharsets.UTF_8).length<=64;}
    private LinearLayout deviceCard(String name,String detail,boolean phone,boolean active,Runnable action){
        LinearLayout card=new LinearLayout(this);card.setGravity(android.view.Gravity.CENTER_VERTICAL);card.setPadding(dp(8),dp(10),dp(8),dp(10));
        card.setBackground(new android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(0x22808080),shape(active?accentSoft:panel,9,false),null));
        DeviceGlyph glyph=new DeviceGlyph(this,phone,active?accent:fg);card.addView(glyph,new LinearLayout.LayoutParams(dp(32),dp(32)));
        LinearLayout copy=stack();copy.setMinimumWidth(0);LinearLayout.LayoutParams cp=new LinearLayout.LayoutParams(0,-2,1);cp.leftMargin=dp(10);cp.rightMargin=dp(6);card.addView(copy,cp);
        TextView nameView=text(name,15,fg,true);nameView.setMaxLines(2);nameView.setEllipsize(android.text.TextUtils.TruncateAt.END);nameView.setBreakStrategy(android.text.Layout.BREAK_STRATEGY_SIMPLE);add(copy,nameView,0);
        TextView state=text(detail,12,active?accent:muted,false);state.setMaxLines(2);state.setEllipsize(android.text.TextUtils.TruncateAt.END);add(copy,state,3);
        if(action!=null){if(active)card.addView(new UiGlyph(this,"check",accent),new LinearLayout.LayoutParams(dp(18),dp(18)));card.setSelected(active);card.setClickable(!busy);card.setFocusable(true);card.setContentDescription(name+", "+detail);card.setOnClickListener(v->action.run());}
        return card;
    }
    private void refreshIdentity(){perform(()->{JSONObject r=request(obj("identity"));card=r.getString("card");fingerprint=r.getString("fingerprint");alias=getPreferences(0).getString("device_alias",r.optString("alias","SendNear phone"));peer=r.isNull("peer")?"":r.optString("peer");startVisibility();return visible?"Visible to nearby SendNear devices":"Hidden from nearby devices";},()->refreshNearby(false));}
    private void refreshLegacyOffers(){
        if(legacyOfferChecking||destroyed||!foreground||busy||offerDialog||pickerOpen||!visible||!presenceReady)return;
        legacyOfferChecking=true;
        legacyOfferWorker.execute(()->{
            JSONArray result=null;try{result=request(obj("offer_list")).getJSONArray("offers");}catch(Exception ignored){}
            final JSONArray offers=result;
            runOnUiThread(()->{legacyOfferChecking=false;if(!destroyed&&foreground&&!busy&&!offerDialog&&!pickerOpen&&offers!=null)showOffer(offers);});
        });
    }
    private void refreshNearby(boolean explicit){
        if(busy||!foreground||pickerOpen||offerDialog)return;
        refreshLegacyOffers();
        if(scanning){if(explicit){message="Scanning nearby devices…";updateStatus();}return;}
        scanning=true;
        if(explicit){message="Scanning nearby devices…";updateStatus();}
        updateScanButton();
        discoveryWorker.execute(()->{
            if(destroyed)return;
            JSONArray found=null;
            String warning=null;long started=android.os.SystemClock.elapsedRealtime();
            // Presence initialization/transition stays on the serialized engine queue.
            // A normal discovery scan cannot queue ahead of a transfer.
            if(!presenceReady&&visible&&!busy)worker.execute(()->{try{startVisibility();}catch(Exception e){android.util.Log.w("SendNear","Presence retry",e);}});
            // Discovery is independent of the legacy offer search and peer probes.
            try{found=request(obj("nearby")).getJSONArray("devices");}
            catch(Exception e){warning="Discovery error: "+e.getMessage();}
            final JSONArray result=found;final String issue=warning;
            android.util.Log.i("SendNearPerf","nearby scan "+(android.os.SystemClock.elapsedRealtime()-started)+" ms; "+(found==null?"failed":found.length()+" devices"));
            runOnUiThread(()->{
                scanning=false;
                if(!foreground||isDestroyed())return;
                updateScanButton();
                if(result!=null)nearby=result;
                if(!busy&&deviceRows!=null)populateDevices();
                updateReceiveState();
                if(!busy){
                    if(issue!=null)message=issue;
                    else if(message.equals("Scanning nearby devices…")||message.equals("Error: engine busy")||message.startsWith("Discovery error:")||message.startsWith("Visibility error:")||message.startsWith("Incoming requests unavailable:"))
                        message=nearby.length()==0?"No devices found":"Nearby devices updated";
                    updateStatus();
                }
                probeConnections();
            });
        });
    }
    private boolean isNearby(String id){for(int i=0;i<nearby.length();i++){JSONObject n=nearby.optJSONObject(i);if(n!=null&&id.equals(n.optString("id")))return true;}return false;}
    private JSONObject currentDevice(String id){
        for(int i=0;i<nearby.length();i++){JSONObject n=nearby.optJSONObject(i);if(n!=null&&id.equals(n.optString("id")))return n;}
        return manualDevice!=null&&id.equals(manualDevice.optString("id"))?manualDevice:null;
    }
    private int deviceSection(String id){
        if(isNearby(id))return 0;
        if(manualDevice!=null&&id.equals(manualDevice.optString("id")))return 1;
        return favorites.containsKey(id)||id.equals(peer)?2:3;
    }
    private void populateDevices(){
        if(deviceRows==null)return;
        if(manualDevice!=null)observedDevices.put(manualDevice.optString("id"),manualDevice);
        for(int i=0;i<nearby.length();i++){JSONObject d=nearby.optJSONObject(i);if(d!=null)observedDevices.put(d.optString("id"),d);}
        for(java.util.Map.Entry<String,JSONObject> entry:favorites.entrySet())if(!observedDevices.containsKey(entry.getKey()))observedDevices.put(entry.getKey(),entry.getValue()); while(observedDevices.size()>favorites.size()+32){String stale=null;for(String key:observedDevices.keySet())if(!favorites.containsKey(key)){stale=key;break;}if(stale==null)break;observedDevices.remove(stale);}
        String count=L(favoritesOnly?"Favorites":"Devices");
        if(nearbyCountLabel!=null&&!count.contentEquals(nearbyCountLabel.getText()))nearbyCountLabel.setText(count);
        if(discoveryEmpty!=null){int state=!favoritesOnly&&nearby.length()==0&&observedDevices.isEmpty()?View.VISIBLE:View.GONE;if(discoveryEmpty.getVisibility()!=state)discoveryEmpty.setVisibility(state);}
        // Only visible row metadata affects rendering; route/card changes use currentDevice at tap time.
        JSONArray model=new JSONArray();
        for(JSONObject d:observedDevices.values()){
            String id=d.optString("id");model.put(new JSONArray().put(id).put(d.optString("name")).put(d.optString("platform")).put(currentDevice(id)!=null).put(isNearby(id)));
        }
        String key=model.toString()+"|"+selectedDeviceId+"|"+selected.isEmpty()+"|"+tab+"|"+busy+"|"+favoritesOnly+"|"+favorites.keySet()+"|"+peer+"|"+missedPeers;
        if(!key.equals(renderedDevices)){
            renderedDevices=key;deviceRows.removeAllViews();
            ArrayList<JSONObject> ordered=new ArrayList<>(observedDevices.values());
            ordered.sort(java.util.Comparator.comparingInt((JSONObject d)->deviceSection(d.optString("id")))
                .thenComparing(d->!favorites.containsKey(d.optString("id"))));
            String[] sections={"Nearby devices","Direct connections","Saved devices","Previously seen"};
            int previous=-1;
            for(JSONObject remembered:ordered){
                String id=remembered.optString("id");if(favoritesOnly&&!favorites.containsKey(id))continue;JSONObject dev=currentDevice(id);boolean available=dev!=null;
                int section=deviceSection(id);boolean online=section==0;
                if(section!=previous){
                    TextView label=text(sections[section],13,muted,true);
                    label.setPadding(dp(8),dp(4),0,0);markHeading(label);add(deviceRows,label,6);previous=section;
                }
                String detail=!online?(available?"Manual address":"Offline"):id.equals(selectedDeviceId)?"Selected":"Nearby";
                 if(verifiedPeers.containsKey(id)){int misses=missedPeers.getOrDefault(id,0);detail=misses>=2?"Connection lost":misses==1?"Checking connection":"Connected · verified";}else if(id.equals(peer))detail=online?"Trusted · nearby":"Trusted · not connected";
                JSONObject rowData=available?dev:remembered;
                LinearLayout row=deviceCard(rowData.optString("name"),detail+(favorites.containsKey(id)?" \u00b7 Favorite":""),"phone".equals(rowData.optString("platform")),available&&id.equals(selectedDeviceId),available?()->{
                    if(busy||offerDialog||pickerOpen)return;JSONObject latest=currentDevice(id);if(latest==null)return;
                    selectedDeviceId=id;populateDevices();if(!selected.isEmpty()&&id.equals(peer)&&getPreferences(0).getBoolean("automatic_send",false))chooseDevice(latest);
                }:null);
                LinearLayout item=new LinearLayout(this);item.setGravity(android.view.Gravity.CENTER_VERTICAL);item.addView(row,new LinearLayout.LayoutParams(0,-2,1));item.addView(iconAction("info","Details for "+rowData.optString("name"),()->peerDetails(id)),new LinearLayout.LayoutParams(dp(48),dp(48)));add(deviceRows,item,2);
            }
        }
        if(favoritesOnly&&favorites.isEmpty()&&deviceRows.getChildCount()==0){TextView hint=text("No favorites yet. Open device details to add one.",13,muted,false);hint.setPadding(dp(10),dp(14),dp(10),dp(14));add(deviceRows,hint,0);}
        updateScanButton();updateDestination();
    }
    private final LinkedHashMap<String,JSONObject> favorites=new LinkedHashMap<>();
    private boolean favoritesOnly;
    private void loadFavorites(){
        try{JSONArray data=new JSONArray(getPreferences(0).getString("favorites","[]"));for(int i=0;i<data.length()&&i<32;i++){JSONObject d=data.getJSONObject(i);String id=d.optString("id");if(id.matches("[0-9a-fA-F]{64}"))favorites.put(id,d);}}catch(Exception e){favorites.clear();}
    }
    private void toggleFavorite(String id,JSONObject device){
        try{LinkedHashMap<String,JSONObject> next=new LinkedHashMap<>(favorites);
            if(next.remove(id)==null){if(next.size()>=32)throw new IOException("Maximum 32 favorites");JSONObject d=new JSONObject();d.put("id",id);d.put("name",device.optString("name","Device"));d.put("platform",device.optString("platform","unknown"));next.put(id,d);}
            JSONArray data=new JSONArray();for(JSONObject d:next.values())data.put(d);
            if(!getPreferences(0).edit().putString("favorites",data.toString()).commit())throw new IOException("Cannot save favorites");
            favorites.clear();favorites.putAll(next);if(!favorites.containsKey(id)&&currentDevice(id)==null)observedDevices.remove(id);renderedDevices="";populateDevices();
        }catch(Exception e){message="Favorites: "+e.getMessage();render();}
    }
    // Match the Windows identity mosaic: each of 64 hexadecimal digits encodes four dots.
    private View identityMosaic(String id){
        if(!id.matches("[0-9a-fA-F]{64}"))return text("Fingerprint unavailable",12,muted,false);
        View v=new View(this){
            final android.graphics.Paint paint=new android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG);
            @Override protected void onDraw(android.graphics.Canvas c){
                super.onDraw(c);float scale=Math.min(getWidth(),getHeight())/208f;
                c.save();c.translate((getWidth()-208*scale)/2f,(getHeight()-208*scale)/2f);c.scale(scale,scale);
                for(int i=0;i<64;i++){int value=Character.digit(id.charAt(i),16);
                    for(int bit=0;bit<4;bit++){paint.setColor((value&(8>>bit))!=0?fg:line);
                        float x=14+i%8*23+bit%2*10,y=14+i/8*23+bit/2*10;
                        c.drawRoundRect(x,y,x+8,y+8,2,2,paint);
                    }
                }c.restore();
            }
        };
        v.setContentDescription("Visual fingerprint; compare the full text as well");v.setBackground(shape(sunken,8,false));
        LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(dp(208),dp(208));lp.gravity=android.view.Gravity.CENTER_HORIZONTAL;v.setLayoutParams(lp);
        return v;
    }
    private void peerDetails(String id){
        if(busy||offerDialog||pickerOpen)return;JSONObject live=currentDevice(id);JSONObject device=live!=null?live:observedDevices.get(id);if(device==null)return;
        LinearLayout content=stack();infoRow(content,"STATUS",live==null?"Offline":isNearby(id)?"Detected on local network":"Manual route; verify on send");infoRow(content,"PLATFORM",device.optString("platform","unknown"));
        JSONArray addresses=live==null?null:live.optJSONArray("addresses");StringBuilder routes=new StringBuilder();if(addresses!=null)for(int i=0;i<addresses.length();i++){if(i>0)routes.append(", ");routes.append(addresses.optString(i));}
        infoRow(content,"ADDRESS",routes.length()==0?"Not currently available":routes.toString());
        add(content,text("VISUAL FINGERPRINT",11,muted,true),12);content.addView(identityMosaic(id));infoRow(content,"SECURITY FINGERPRINT",id);
        add(content,text("Compare the entire fingerprint with Security details on the other device. Favorites do not establish trust. Transfers require approval.",12,muted,false),8);
        add(content,button("Copy fingerprint",false,()->{ClipboardManager cm=(ClipboardManager)getSystemService(CLIPBOARD_SERVICE);if(cm!=null){cm.setPrimaryClip(ClipData.newPlainText("SendNear fingerprint",id));Toast.makeText(this,"Fingerprint copied",Toast.LENGTH_SHORT).show();}}),8);
        final boolean[] changed={false};
        new NearPanel().setTitle(device.optString("name","Device")).setView(content).setNegativeButton("Done",null).setPositiveButton(favorites.containsKey(id)?"Remove favorite":"Add favorite",(d,i)->changed[0]=true).setOnDismissListener(d->finishDialog(()->{if(changed[0])toggleFavorite(id,device);})).show();
    }
    private void updateScanButton(){
        if(scanButton!=null){scanButton.setEnabled(!busy&&!scanning);scanButton.setAlpha(scanButton.isEnabled()?1f:.55f);}
        if(discoveryHeading!=null){
            String state=L(scanning?"Looking for devices":"No devices nearby");
            if(!state.contentEquals(discoveryHeading.getText()))discoveryHeading.setText(state);
            discoverySignal.setMotionAllowed(scanning&&!busy&&animationAllowed());
        }
    }
    private LinearLayout createDiscoveryEmpty(){
        LinearLayout empty=stack();empty.setGravity(android.view.Gravity.CENTER_HORIZONTAL);empty.setPadding(dp(16),dp(14),dp(16),dp(14));
        discoverySignal=new DiscoveryOrbit(this,accent,muted,panel,sunken);discoverySignal.setStyle(animationStyle());discoverySignal.setShape(signalShape());
        empty.addView(discoverySignal,new LinearLayout.LayoutParams(dp(80),dp(48)));
        discoveryHeading=text("",15,fg,true);discoveryHeading.setGravity(17);add(empty,discoveryHeading,7);
        TextView hint=text("Open SendNear on another device on the same Wi-Fi.",12,muted,false);hint.setGravity(17);add(empty,hint,5);
        return empty;
    }
    private void receiveOffer(JSONObject offer,boolean quick){receiveOffer(offer,quick,false);}
    private void receiveOffer(JSONObject offer,boolean quick,boolean qrAuto){
        if(!foreground)return;String key=offer.optString("session"),name=offer.optString("name");int count=offer.optInt("count");ArrayList<JSONObject> saved=new ArrayList<>();
        feedback.cancel(key,"incoming");saving=new SavingProgress("",0,0);receivingTransfer=true;transferPeer=name;beginTransfer();
        perform(()->{long bytes=offer.optLong("bytes",-1);if(bytes<0||bytes>Math.max(0,(appRoot.getUsableSpace()-128L*1024*1024)/2))throw new IOException("Not enough free space to receive and safely publish this batch");
            JSONObject q=obj("offer_accept");q.put("offer",offer);q.put("quick",quick);q.put("qr_auto",qrAuto);
            long started=android.os.SystemClock.elapsedRealtime();
            JSONObject received;
            try(DirectReceive direct=count==1?sharedInbox.directReceive(key,bytes,(phase,done,total)->{saving=new SavingProgress(phase,done,total);}):null){
                received=request(q,direct);
            }
            android.util.Log.i("SendNearPerf","native receive "+(android.os.SystemClock.elapsedRealtime()-started)+" ms");
            JSONObject directRow=received.optJSONObject("direct_publication");
            if(directRow!=null){
                saved.add(directRow);
                android.util.Log.i("SendNearPerf","verified direct destination; no staging copy");
                return "Received 1 file(s) · saved to phone";
            }
            long publishing=android.os.SystemClock.elapsedRealtime();saving=new SavingProgress("Preparing to save",0,0);
            String result=sharedInbox.publishBatch(received,saved,(phase,done,total)->{saving=new SavingProgress(phase,done,total);});
            android.util.Log.i("SendNearPerf","receive publication "+(android.os.SystemClock.elapsedRealtime()-publishing)+" ms");
            if(saved.size()!=count)throw new IOException(result);return result;},null,(ok,detail)->{
            saving=new SavingProgress("",0,0);endTransfer();boolean complete=ok&&saved.size()==count;Map<String,Feedback.Action> actions=new LinkedHashMap<>();
            if(complete&&!saved.isEmpty()){JSONObject first=saved.get(0);if(saved.size()==1)actions.put("Open file",new Feedback.Action("file",first.optString("historyKey")));actions.put("Open folder",new Feedback.Action("folder",first.optString("folder")));}
            else actions.put("Open activity",new Feedback.Action("history",""));
            String summary=complete?(count==1?saved.get(0).optString("name"):count+" files")+" from "+name:detail;
            feedbackEvent(complete?"received":"failed",key,complete?"Files received":cancelRequested?"Transfer cancelled":"Receive incomplete",summary,actions);
        });
    }
    private boolean quickEligible(JSONObject offer){return visible&&!peer.isEmpty()&&peer.equals(getPreferences(0).getString("quick_peer",""))&&peer.equals(offer.optString("sender"))&&offer.optLong("bytes",-1)>=0&&offer.optLong("bytes")<=1073741824L;}
    private void trustConnected(){
        if(busy||offerDialog||pickerOpen||verifiedPeers.isEmpty())return;Map.Entry<String,JSONObject> pair=verifiedPeers.entrySet().iterator().next();String id=pair.getKey();JSONObject dev=pair.getValue();
        if(missedPeers.getOrDefault(id,0)>=2){message="Reconnect with a fresh QR code first.";render();return;}
        if(!peer.isEmpty()&&!peer.equals(id)){message="Forget the previous trusted device before replacing it.";render();return;}
        offerDialog=true;final boolean[] confirmed={false};
        new NearPanel().setTitle("Trust "+dev.optString("name")+"?").setMessage("This identity was authenticated by a live QR connection. Save it only if you recognize the other device. Quick receive remains separately opt-in.\n\n"+id).setNegativeButton("Cancel",null).setPositiveButton("Trust device",(d,i)->confirmed[0]=true).setOnDismissListener(d->finishDialog(()->{
            if(confirmed[0])perform(()->{JSONObject q=obj("device_probe");q.put("card",dev.getString("card"));q.put("addresses",dev.getJSONArray("addresses"));if(!request(q).optBoolean("connected"))throw new IOException("Device is no longer authenticated and reachable");
                JSONObject p=obj("pair");p.put("card",dev.getString("card"));peer=request(p).getString("peer");return "Trusted device saved";});
        })).show();
    }
    private void toggleQuickReceive(){
        if(busy||offerDialog||pickerOpen)return;String current=getPreferences(0).getString("quick_peer","");
        if(!current.isEmpty()){getPreferences(0).edit().remove("quick_peer").commit();render();return;}
        if(peer.isEmpty()){message="Verify and trust a device first.";render();return;}
        final String id=peer;new NearPanel().setTitle("Enable trusted quick receive?").setMessage("Only the currently verified certificate can send without a prompt, up to 1 GiB per batch. Encryption and identity verification remain mandatory.\n\n"+id).setNegativeButton("Cancel",null).setPositiveButton("Enable",(d,i)->{if(id.equals(peer)){if(!getPreferences(0).edit().putString("quick_peer",id).commit())message="Could not save receive policy";render();}}).show();
    }
    private void handleShare(Intent intent){
        if(intent==null)return;String action=intent.getAction();if(!Intent.ACTION_SEND.equals(action)&&!Intent.ACTION_SEND_MULTIPLE.equals(action))return;
        setIntent(new Intent(this,MainActivity.class).setAction(Intent.ACTION_MAIN));ArrayList<Uri> uris=new ArrayList<>();
        try{
            if(Intent.ACTION_SEND_MULTIPLE.equals(action)){ArrayList<Uri> supplied=intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM);if(supplied!=null)uris.addAll(supplied);}
            else{Uri uri=intent.getParcelableExtra(Intent.EXTRA_STREAM);if(uri!=null)uris.add(uri);}
            if(uris.isEmpty()&&intent.getClipData()!=null)for(int i=0;i<intent.getClipData().getItemCount();i++){Uri uri=intent.getClipData().getItemAt(i).getUri();if(uri!=null)uris.add(uri);}
            if(uris.size()>32)throw new IOException("Select at most 32 files");for(Uri uri:uris)if(uri==null||!"content".equals(uri.getScheme()))throw new IOException("Only shared content files are supported");
            String text=intent.getStringExtra(Intent.EXTRA_TEXT);tab="Send";selectedDeviceId="";
            if(!uris.isEmpty())queuePicker(()->commitExtras(SelectionImport.stage(this,uris,selected.size(),selectedBytes())));
            else if(text!=null&&!text.isEmpty())queuePicker(()->{byte[] data=text.getBytes(java.nio.charset.StandardCharsets.UTF_8);if(data.length>1048576||selected.size()>=32)throw new IOException("Text or selection limit exceeded");
                File f=File.createTempFile("text-",".txt",getCacheDir());try{try(FileOutputStream out=new FileOutputStream(f)){out.write(data);}ArrayList<JSONObject> add=new ArrayList<>();add.add(new JSONObject().put("path",f.getAbsolutePath()).put("name","Shared text.txt"));return commitExtras(add);}catch(Exception ex){f.delete();throw ex;}});
            else{message="No supported shared content";render();}
        }catch(Exception ex){message="Share: "+ex.getMessage();render();}
    }
    @Override protected void onNewIntent(Intent intent){super.onNewIntent(intent);handleShare(intent);handleFeedbackIntent(intent);}
    private void changePort(){
        if(busy||offerDialog||pickerOpen)return;int old=getPreferences(0).getInt("control_port",45843);
        EditText input=new EditText(this);input.setInputType(android.text.InputType.TYPE_CLASS_NUMBER);input.setText(String.valueOf(old));final boolean[] save={false};
        new NearPanel().setTitle("Network port").setMessage("Local control port (1024-65535)").setView(input).setNegativeButton("Cancel",null).setPositiveButton("Save",(d,i)->save[0]=true).setOnDismissListener(d->finishDialog(()->{
            if(!save[0])return;int port;try{port=Integer.parseInt(input.getText().toString());if(port<1024||port>65535)throw new NumberFormatException();}catch(Exception e){message="Use port 1024-65535";render();return;}
            final int chosen=port;perform(()->{if(!getPreferences(0).edit().putInt("control_port",chosen).commit())throw new IOException("Cannot save network port");
                try{startVisibility();return "Control port updated";}catch(Exception e){getPreferences(0).edit().putInt("control_port",old).commit();try{startVisibility();}catch(Exception ignored){}throw e;}
            });
        })).show();
    }
    private void chooseReceiveFolder(){
        if(busy||offerDialog||pickerOpen)return;pickerOpen=true;Intent i=new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION|Intent.FLAG_GRANT_WRITE_URI_PERMISSION|Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
        try{startActivityForResult(i,5);}catch(Exception ex){pickerOpen=false;message="Cannot open folder picker";render();}
    }
    private AccentEditor activeAccentEditor;
    private void pickAccentImage(){
        if(pickerOpen)return;pickerOpen=true;
        try{startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("image/*").addCategory(Intent.CATEGORY_OPENABLE).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),6);}catch(Exception ex){pickerOpen=false;if(activeAccentEditor!=null)activeAccentEditor.imageError("Image picker unavailable");}
    }
    private void chooseCustomAccent(){
        if(busy||offerDialog||pickerOpen)return;offerDialog=true;AccentEditor editor=new AccentEditor(this,getPreferences(0).getInt("custom_accent",0xc0451d),darkAppearance,fg,bg,gradientAccent(),this::pickAccentImage);activeAccentEditor=editor;
        new NearPanel().setTitle("Custom accent").setView(editor).validatePositive(()->{try{editor.color();return true;}catch(IllegalArgumentException ex){return false;}}).setNegativeButton("Cancel",null).setPositiveButton("Save",(d,i)->{
            try{int color=editor.color();if(!getPreferences(0).edit().putInt("custom_accent",color).putString("accent","Custom").commit())throw new IOException("Could not save accent");recreate();}catch(Exception ex){message=ex.getMessage();}
        }).setOnDismissListener(d->{activeAccentEditor=null;editor.releaseImage();finishDialog(null);}).show();
    }
    private void receiveSettings(){
        section("RECEIVING");LinearLayout c=box();add(c,text(sharedInbox.destinationLabel(),13,fg,false),0);
        add(c,settingRow("Choose receive folder","",this::chooseReceiveFolder),6);
        if(!sharedInbox.destinationLabel().startsWith("Automatic:"))add(c,button("Reset receive folder",false,()->{try{sharedInbox.setDestination(null,0);render();}catch(Exception ex){message=ex.getMessage();render();}}),8);
        String quick=getPreferences(0).getString("quick_peer","");add(c,button(quick.isEmpty()?"Enable trusted quick receive":"Disable trusted quick receive",false,this::toggleQuickReceive),8);
        add(c,text(!quick.isEmpty()&&quick.equals(peer)?"Quick receive enabled for the verified device only.":"Explicit approval is required.",12,muted,false),8);add(body,c,8);
    }
    private View requestMark(int size){
        FrameLayout badge=new FrameLayout(this);
        badge.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        View pulse=new View(this){
            private final android.graphics.Paint paint=new android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG);
            @Override protected void onDraw(android.graphics.Canvas c){
                float radius=Math.min(getWidth(),getHeight())*.5f;
                boolean motion=isShown()&&getWindowVisibility()==View.VISIBLE&&animationAllowed();
                double phase=motion?.5-.5*Math.cos(android.os.SystemClock.uptimeMillis()%2600/2600.0*2*Math.PI):.35;
                float cx=getWidth()*.5f,cy=getHeight()*.5f;
                paint.setStyle(android.graphics.Paint.Style.FILL);paint.setColor(accentSoft);
                c.drawRoundRect(cx-radius*.76f,cy-radius*.66f,cx+radius*.76f,cy+radius*.66f,radius*.42f,radius*.42f,paint);
                paint.setStyle(android.graphics.Paint.Style.STROKE);paint.setStrokeWidth(dp(1.5f));paint.setStrokeCap(android.graphics.Paint.Cap.ROUND);paint.setColor(accent);
                float inset=radius*(.10f+.08f*(float)(1-phase));
                paint.setAlpha((int)(135+95*phase));
                c.drawArc(inset,inset,getWidth()-inset,getHeight()-inset,198,57,false,paint);
                c.drawArc(inset,inset,getWidth()-inset,getHeight()-inset,18,57,false,paint);
                if(motion)postInvalidateDelayed(33);
            }
            @Override protected void onWindowVisibilityChanged(int visibility){super.onWindowVisibilityChanged(visibility);if(visibility==View.VISIBLE)invalidate();}
            @Override protected void onVisibilityChanged(View changed,int visibility){super.onVisibilityChanged(changed,visibility);if(visibility==View.VISIBLE)invalidate();}
        };
        badge.addView(pulse,new FrameLayout.LayoutParams(-1,-1));
        ImageView mark=new ImageView(this);mark.setScaleType(ImageView.ScaleType.FIT_CENTER);
        mark.setImageResource(getResources().getIdentifier("sendnear_request_mark","drawable",getPackageName()));
        mark.setColorFilter(fg);badge.addView(mark,new FrameLayout.LayoutParams(dp(size*.47f),dp(size*.36f),17));
        return badge;
    }
    private View incomingRequestContent(JSONObject offer){
        LinearLayout content=stack();
        LinearLayout.LayoutParams badgeParams=new LinearLayout.LayoutParams(dp(76),dp(76));badgeParams.gravity=17;
        content.addView(requestMark(76),badgeParams);
        int count=offer.optInt("count");
        TextView summary=text(count+(count==1?" file":" files")+" · "+android.text.format.Formatter.formatFileSize(this,offer.optLong("bytes")),19,fg,true);
        summary.setGravity(17);add(content,summary,10);
        View separator=new View(this);separator.setBackgroundColor(line);LinearLayout.LayoutParams rule=new LinearLayout.LayoutParams(-1,dp(1));rule.topMargin=dp(14);content.addView(separator,rule);
        TextView caption=text("Match the security code on both devices.",12,muted,false);caption.setGravity(17);add(content,caption,12);
        TextView code=text(offer.optString("code"),12,fg,false);code.setTypeface(monoFont);code.setGravity(17);
        code.setLetterSpacing(0);code.setBreakStrategy(android.text.Layout.BREAK_STRATEGY_BALANCED);code.setTextIsSelectable(true);code.setPadding(dp(2),dp(3),dp(2),dp(3));
        code.setContentDescription("Security code: "+offer.optString("code"));add(content,code,3);
        return content;
    }
    private void showOffer(JSONArray offers){showOffer(offers,false);}
    private void showOffer(JSONArray offers,boolean local){
        for(int i=0;i<offers.length();i++){
            final JSONObject offer=offers.optJSONObject(i);if(offer==null)continue;
            String id=offer.optString("session");if(seenOffers.contains(id))continue;
            if(seenOffers.size()>=64)seenOffers.remove(seenOffers.iterator().next());seenOffers.add(id);
            if(local&&offer.optBoolean("direct")&&!qrReceivePeer.isEmpty()&&qrReceivePeer.equals(offer.optString("sender"))&&offer.optLong("bytes",-1)>=0&&offer.optLong("bytes")<=1073741824L){qrReceivePeer="";receiveOffer(offer,false,true);return;}
            if(quickEligible(offer)){receiveOffer(offer,true);return;}
            feedbackEvent("incoming",id,"Incoming transfer",offer.optInt("count")+" file(s) from "+offer.optString("name"),Collections.emptyMap());
            offerDialog=true;
            incomingToken=id;incomingLocal=local;incomingDialog=new NearPanel().setTitle("Receive from "+offer.optString("name")+"?")
                .setView(incomingRequestContent(offer))
                .setNegativeButton("Decline",(a,b)->{feedback.cancel(id,"incoming");worker.execute(()->{try{JSONObject q=obj("offer_decline");q.put("offer",offer);request(q);}catch(Exception ignored){}});}).setPositiveButton("Accept",(a,b)->receiveOffer(offer,false))
                .setOnDismissListener(a->{incomingDialog=null;incomingToken="";incomingLocal=false;feedback.cancel(id,"incoming");finishDialog(null);}).show();
            incomingDialog.setCanceledOnTouchOutside(false);
            return;
        }
    }
    private void chooseDevice(JSONObject device){
        if(busy||offerDialog)return;
        if(selected.isEmpty()){message="Choose files first.";render();return;}
        final String name=device.optString("name"),key=java.util.UUID.randomUUID().toString(),summary=selected.size()==1?selected.get(0).optString("name"):selected.size()+" files";
        final long tapped=android.os.SystemClock.elapsedRealtime();
        transferPeer=name;receivingTransfer=false;beginTransfer();perform(()->{ArrayList<File> temporary=new ArrayList<>();ArrayList<android.os.ParcelFileDescriptor> handles=new ArrayList<>();try{long started=android.os.SystemClock.elapsedRealtime();JSONArray preparedFiles=transferSelection(temporary,handles);
            android.util.Log.i("SendNearPerf","send queue "+(started-tapped)+" ms; source preparation "+(android.os.SystemClock.elapsedRealtime()-started)+" ms");JSONObject q=obj("offer_prepare");q.put("card",device.getString("card"));q.put("files",preparedFiles);JSONObject prepared=request(q);
            android.util.Log.i("SendNearPerf","offer prepared "+(android.os.SystemClock.elapsedRealtime()-tapped)+" ms from Send action");
            runOnUiThread(()->{if(!isDestroyed()&&busy){message="Waiting for "+name+" to accept.\nSecurity code: "+prepared.optString("code");updateStatus();}});
            JSONObject send=obj("offer_send");send.put("card",device.getString("card"));send.put("address",device.getJSONArray("addresses").getString(0));send.put("name",deviceName());send.put("session",prepared.getString("session"));send.put("files",preparedFiles);send.put("direct",device.optBoolean("control",false));
            JSONObject r=request(send);clearSentSelection();return "Sent "+r.optInt("count")+" file(s) · verified";}finally{closeTransferSources(temporary,handles);}
        },null,(ok,detail)->{endTransfer();Map<String,Feedback.Action> actions=new LinkedHashMap<>();if(!ok&&!selected.isEmpty())actions.put("Retry",new Feedback.Action("retry",device.optString("id")));feedbackEvent(ok?"sent":"failed",key,ok?"Files sent":cancelRequested?"Transfer cancelled":"Transfer failed",ok?summary+" to "+name:summary+" to "+name+" — "+detail,actions);});
    }
    private void legacyChooseDevice(JSONObject device){if(busy)return;String id=device.optString("id"),name=device.optString("name"),publicCard=device.optString("card");
        if(id.equals(peer)){message="Selected "+name;if(tab.equals("Send")&&!selected.isEmpty())transfer(true);else render();return;}
        if(!peer.isEmpty()){new NearPanel().setTitle("Another device is already trusted").setMessage("Forget your existing device in Settings before pairing a different one.").setPositiveButton("OK",null).show();return;}
        new NearPanel().setTitle("Verify "+name).setMessage("On the other device, open Settings and check that its identity matches exactly:\n\n"+id+"\n\nThen select this phone on that device and verify its identity too. Never trust a name alone.").setNegativeButton("Cancel",null).setPositiveButton("Trust device",(a,b)->perform(()->{JSONObject j=obj("pair");j.put("card",publicCard);peer=request(j).getString("peer");return name+" trusted. Confirm this phone on the other device too.";})).show();
    }
    private interface Work{String run()throws Exception;}
    private String message="";

    private void perform(Work work){perform(work,null);}
    private void perform(Work work,Runnable onSuccess){perform(work,onSuccess,null);}
    private void perform(Work work,Runnable onSuccess,java.util.function.BiConsumer<Boolean,String> completion){
        if(busy||destroyed)return;
        saveForm();resetTransferRate();busy=true;lastTransferPermille=0;measuredSignal=-1;message="Working…";render();
        worker.execute(()->{
            if(destroyed)return;
            String result;boolean ok=false;
            try{result=work.run();ok=true;}
            catch(Exception|LinkageError e){result="Error: "+(e.getMessage()==null?e.getClass().getSimpleName():e.getMessage());}
            final String done=result;final boolean success=ok;
            runOnUiThread(()->{
                if(isDestroyed()||destroyed){if(completion!=null)completion.accept(success,done);return;}
                busy=false;message=done;render();
                if(completion!=null)completion.accept(success,done);
                if(success&&onSuccess!=null)onSuccess.run();
                drainPicker();
                if(!busy&&foreground&&tab.equals("Send"))refreshNearby(false);
            });
        });
    }
    private void drainPicker(){if(!busy&&!offerDialog&&!pickerOpen&&!destroyed&&!pendingPicker.isEmpty())pendingPicker.removeFirst().run();}
    private void queuePicker(Work work){queuePicker(work,null);}
    private void queuePicker(Work work,Runnable onSuccess){pendingPicker.addLast(()->perform(work,onSuccess));drainPicker();}
    private void finishDialog(Runnable next){offerDialog=false;if(!destroyed&&next!=null)next.run();drainPicker();}
    private void persistSelection()throws IOException{if(!getPreferences(0).edit().putString("selection",new JSONArray(selected).toString()).commit())throw new IOException("Cannot preserve selection");}
    private void restoreSelection(){try{JSONArray a=new JSONArray(getPreferences(0).getString("selection","[]"));for(int i=0;i<a.length()&&i<32;i++){JSONObject f=a.getJSONObject(i);if(f.has("uri")){if(SelectionImport.hasGrant(this,Uri.parse(SelectionImport.grant(f)))&&f.optLong("size",-1)>=0)selected.add(f);continue;}File path=new File(f.getString("path")).getCanonicalFile();if(path.isFile()&&getCacheDir().getCanonicalFile().equals(path.getParentFile())&&path.getName().matches("(send-|text-).*"))selected.add(f);}}catch(Exception ignored){}}
    private void render(){++renderGeneration;cancelNavigationMotion();
        if(!navigationRender){cachedSettings=null;cachedSettingsState="";}
        else if(cachedSettings!=null&&renderedTab.equals("Settings")&&!tab.equals("Settings"))detach(cachedSettings);
        if(cachedSendChoices!=null){for(LinearLayout row:cachedSendChoices)detach(row);if(busy)cachedSendChoices=null;}
        long renderStart=android.os.SystemClock.elapsedRealtimeNanos();if(pageScroll!=null&&!renderedTab.isEmpty())scrollPositions.put(renderedTab,pageScroll.getScrollY());renderedTab=tab;address=null;listen=null;deviceRows=null;nearbyCountLabel=null;destinationAction=null;scanButton=null;discoveryEmpty=null;discoverySignal=null;discoveryHeading=null;receiveState=null;receiveHint=null;receiveOrbit=null;renderedDevices="";root=stack();root.setBackgroundColor(bg);root.setPadding(0,0,0,0);
        LinearLayout top=new LinearLayout(this);top.setGravity(android.view.Gravity.CENTER_VERTICAL);top.setPadding(dp(12),0,dp(8),0);
        if(tab.equals("Send")||tab.equals("Receive")){
            ImageView logo=new ImageView(this);logo.setContentDescription("SendNear");logo.setScaleType(ImageView.ScaleType.FIT_CENTER);
            logo.setImageResource(getResources().getIdentifier(darkAppearance?"sendnear_lockup_light":"sendnear_lockup_dark","drawable",getPackageName()));
            top.addView(logo,new LinearLayout.LayoutParams(dp(168),dp(36)));
            if(!brandRevealed&&animationAllowed()){
                logo.setAlpha(.86f);logo.setScaleX(.97f);logo.setScaleY(.97f);
                logo.post(()->{if(!logo.isAttachedToWindow())return;brandRevealed=true;
                    logo.animate().alpha(1).scaleX(1).scaleY(1).setDuration(440)
                        .setInterpolator(new android.view.animation.DecelerateInterpolator()).start();});
            }
        }else{TextView title=text(tab.equals("History")?"Activity":tab,20,fg,true);title.setTypeface(displayFont,Typeface.BOLD);markHeading(title);top.addView(title);}
        top.addView(new View(this),new LinearLayout.LayoutParams(0,1,1));
        if(tab.equals("Send")){top.addView(iconAction("qr","Pair with a QR code",this::pairSheet));}
        if(tab.equals("Receive")){
            top.addView(iconAction("info","Device information",this::showDeviceInfo));
        }
        if(tab.equals("Settings")){
            Button sections=button("Sections",false,this::settingsIndex);
            sections.setContentDescription(L("Settings sections"));top.addView(sections,new LinearLayout.LayoutParams(-2,dp(48)));
        }
        // Settings is already available in the bottom navigation.
        root.addView(top,new LinearLayout.LayoutParams(-1,dp(tab.equals("Send")||tab.equals("Receive")?64:56)));
        ScrollView scroll=new ScrollView(this);pageScroll=scroll;scroll.setFillViewport(true);scroll.setClipToPadding(false);root.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));body=stack();body.setPadding(dp(16),dp(6),dp(16),dp(16));scroll.addView(body);
        if(tab.equals("Send"))sendPage();else if(tab.equals("Receive"))receivePage();else if(tab.equals("History"))activityPage();else{
            String state=settingsState();
            if(cachedSettings!=null&&cachedSettingsState.equals(state)){
                if(cachedSettings.getParent() instanceof android.view.ViewGroup)((android.view.ViewGroup)cachedSettings.getParent()).removeView(cachedSettings);
                scroll.removeView(body);body=cachedSettings;scroll.addView(body);
            }else{settingsPage();cachedSettings=body;cachedSettingsState=state;}
        }
        
        if(tab.equals("Send")&&!selected.isEmpty()){
            LinearLayout action=stack();action.setPadding(dp(16),dp(8),dp(16),dp(10));action.setBackgroundColor(panel);
            destinationAction=button("Select a nearby device",true,()->{JSONObject d=destination();if(d!=null)chooseDevice(d);});add(action,destinationAction,0);add(root,action,0);updateDestination();
        }
        status=text("",12,muted,false);status.setPadding(dp(16),dp(7),dp(16),dp(7));status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);add(root,status,0);updateStatus();
        String previousDetail=navigationRender&&transferRunning&&transferDetail!=null?transferDetail.getText().toString():"";
        transferBar=null;transferDetail=null;cancelTransferButton=null;approvalIndicator=null;transferTitle=null;transferPercent=null;
        if(busy){
            LinearLayout card=stack();card.setPadding(dp(12),dp(10),dp(12),dp(10));card.setBackground(shape(panel,14,true));
            LinearLayout header=new LinearLayout(this);header.setGravity(android.view.Gravity.CENTER_VERTICAL);
            UiGlyph direction=new UiGlyph(this,receivingTransfer?"receive":"send",accent);header.addView(direction,new LinearLayout.LayoutParams(dp(22),dp(22)));
            transferTitle=text(transferRunning?(receivingTransfer?"Receiving from ":"Sending to ")+transferPeer:"Preparing",13,fg,true);
            transferTitle.setMaxLines(1);transferTitle.setEllipsize(android.text.TextUtils.TruncateAt.END);
            LinearLayout.LayoutParams titleParams=new LinearLayout.LayoutParams(0,-2,1);titleParams.leftMargin=dp(8);header.addView(transferTitle,titleParams);
            transferPercent=text(!saving.phase.isEmpty()?"":lastTransferPermille>0?Math.min(99,lastTransferPermille/10)+"%":"",21,fg,true);header.addView(transferPercent);
            if(transferRunning){cancelTransferButton=button("Cancel transfer",false,this::cancelTransfer);cancelTransferButton.setTextSize(13);cancelTransferButton.setMinHeight(dp(48));cancelTransferButton.setPadding(dp(8),0,dp(8),0);cancelTransferButton.setEnabled(!cancelRequested);LinearLayout.LayoutParams cp=new LinearLayout.LayoutParams(-2,-2);cp.leftMargin=dp(10);header.addView(cancelTransferButton,cp);}
            add(card,header,0);
            transferBar=new ProgressBar(this,null,android.R.attr.progressBarStyleHorizontal);transferBar.setMax(1000);transferBar.setProgressTintList(android.content.res.ColorStateList.valueOf(accent));transferBar.setIndeterminateTintList(android.content.res.ColorStateList.valueOf(accent));transferBar.setIndeterminate(lastTransferPermille==0);transferBar.setProgress(lastTransferPermille);card.addView(transferBar,new LinearLayout.LayoutParams(-1,dp(10)));
            LinearLayout progressLine=new LinearLayout(this);progressLine.setGravity(android.view.Gravity.CENTER_VERTICAL);
            if(transferRunning){approvalIndicator=requestMark(32);approvalIndicator.setVisibility(View.GONE);progressLine.addView(approvalIndicator,new LinearLayout.LayoutParams(dp(32),dp(32)));}
            transferDetail=text(!saving.phase.isEmpty()?saving.phase:!previousDetail.isEmpty()?previousDetail:lastTransferPermille>0?"":"Preparing…",12,muted,false);progressLine.addView(transferDetail,new LinearLayout.LayoutParams(0,-2,1));add(card,progressLine,4);
            LinearLayout.LayoutParams cardParams=new LinearLayout.LayoutParams(-1,-2);cardParams.setMargins(dp(12),dp(4),dp(12),dp(8));root.addView(card,cardParams);
        }
        View divider=new View(this);divider.setBackgroundColor(line);root.addView(divider,new LinearLayout.LayoutParams(-1,dp(1)));
        bar=new LinearLayout(this);bar.setBackgroundColor(panel);String[] tabs={"Receive","Send","History","Settings"},labels={"Receive","Send","Activity","Settings"},icons={"receive","send","history","settings"};
        for(int i=0;i<tabs.length;i++){
            final String t=tabs[i];boolean on=tab.equals(t);LinearLayout item=stack();
            item.setGravity(android.view.Gravity.CENTER);item.setPadding(dp(2),dp(5),dp(2),dp(5));item.setMinimumHeight(dp(56));
            item.setBackground(new android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(0x24808080),shape(panel,0,false),null));
            FrameLayout pill=new FrameLayout(this);pill.setBackground(shape(on?accentSoft:panel,13,false));
            pill.addView(new UiGlyph(this,icons[i],on?accent:muted),new FrameLayout.LayoutParams(dp(20),dp(20),17));
            item.addView(pill,new LinearLayout.LayoutParams(dp(48),dp(26)));
            TextView label=text(labels[i],12,on?fg:muted,on);label.setGravity(17);item.addView(label);
            item.setContentDescription(L(labels[i]));item.setSelected(on);item.setFocusable(true);
            item.setOnClickListener(v->navigateTab(t));item.setEnabled(!busy||transferRunning);
            bar.addView(item,new LinearLayout.LayoutParams(0,-1,1));
        }
        root.addView(bar,new LinearLayout.LayoutParams(-1,-2));
        setContentView(root);android.util.Log.d("SendNearPerf","render "+tab+" "+((android.os.SystemClock.elapsedRealtimeNanos()-renderStart)/1000000.0)+" ms");int restore=scrollPositions.getOrDefault(tab,0);scroll.post(()->{if(pageScroll==scroll)scroll.scrollTo(0,restore);});
    }
    private void updateStatus(){
        if(status==null)return;boolean redundant=!busy&&(message.isEmpty()||message.equals("Visible to nearby SendNear devices")||message.equals("Nearby devices updated")||message.equals("Pairing code ready")||message.equals("No devices found")||message.matches("[0-9]+ files? selected")||message.equals("Hidden from nearby devices")&&tab.equals("Receive"));
        status.setVisibility(redundant||(busy&&transferRunning&&receivingTransfer)?View.GONE:View.VISIBLE);status.setText(L(message));
        status.setTextColor(message.startsWith("Error:")||message.startsWith("Connection error:")?fg:muted);
    }
    private void connection(){
        LinearLayout heading=new LinearLayout(this);heading.setGravity(android.view.Gravity.CENTER_VERTICAL);
        nearbyCountLabel=text("Nearby devices",17,fg,true);nearbyCountLabel.setTypeface(displayFont,Typeface.BOLD);nearbyCountLabel.setMaxLines(2);
        heading.addView(nearbyCountLabel,new LinearLayout.LayoutParams(0,-2,1));
        ToggleButton filter=new ToggleButton(this);
        filter.setTextOn("★");filter.setTextOff("☆");filter.setChecked(favoritesOnly);filter.setTextSize(21);
        filter.setPadding(0,0,0,0);filter.setTextColor(new android.content.res.ColorStateList(
            new int[][]{new int[]{android.R.attr.state_checked},new int[]{}},new int[]{accent,muted}));
        filter.setBackground(new android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(0x24808080),shape(bg,8,false),null));
        filter.setEnabled(!busy);filter.setContentDescription(L("Show favorites"));filter.setTooltipText(L("Show favorites"));
        filter.setOnCheckedChangeListener((v,on)->{favoritesOnly=on;populateDevices();});
        heading.addView(filter,new LinearLayout.LayoutParams(dp(48),dp(48)));
        scanButton=iconAction("refresh","Scan again",()->refreshNearby(true));heading.addView(scanButton,new LinearLayout.LayoutParams(dp(48),dp(48)));add(body,heading,12);
        LinearLayout c=stack();c.setBackground(shape(panel,12,true));c.setPadding(dp(8),dp(4),dp(8),dp(4));
        deviceRows=stack();add(c,deviceRows,0);discoveryEmpty=createDiscoveryEmpty();add(c,discoveryEmpty,0);add(body,c,2);
        Button manual=button("Connect by address",false,()->manualAddress(""));manual.setTextColor(fg);manual.setBackground(new android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(0x24808080),shape(bg,8,false),null));add(body,manual,4);
        populateDevices();
    }
    private void findPeer(){perform(()->{JSONObject j=obj("discover");j.put("role",tab.equals("Receive")?"receive":"send");candidates=request(j).getJSONArray("addresses");if(candidates.length()==0)return "No matching listener found. Start the opposite transfer on your paired device, or use a manual address.";endpoint=candidates.getString(0);listener=false;return candidates.length()+" candidate address(es) found. Identity is verified when connecting.";});}
    private void localAddress(){perform(()->{JSONArray a=request(obj("local_addresses")).getJSONArray("addresses");if(a.length()==0)return "No local private IPv4 address found.";endpoint=a.getString(0)+":45842";listener=true;return "Listening address selected. Start the transfer, then find this device on the other app.";});}
    private String selectedDeviceId="";
    private JSONObject manualDevice;
    private Button destinationAction;
    private JSONObject destination(){for(int i=0;i<nearby.length();i++){JSONObject d=nearby.optJSONObject(i);if(d!=null&&d.optString("id").equals(selectedDeviceId))return d;}return manualDevice!=null&&manualDevice.optString("id").equals(selectedDeviceId)?manualDevice:null;}
    private void updateDestination(){if(destinationAction==null)return;JSONObject d=destination();String label=d==null?"Select a nearby device":"Send to "+d.optString("name");if(!label.contentEquals(destinationAction.getText()))destinationAction.setText(label);destinationAction.setVisibility(View.VISIBLE);destinationAction.setSingleLine(false);destinationAction.setMaxLines(2);boolean enabled=!busy&&!selected.isEmpty()&&d!=null;if(destinationAction.isEnabled()!=enabled)destinationAction.setEnabled(enabled);float alpha=1f;if(destinationAction.getAlpha()!=alpha)destinationAction.setAlpha(alpha);}
    private static final String[] SIGNAL_SHAPES=TransferMotion.SHAPES;
    private static final String[] SIGNAL_DESCRIPTIONS={"File packets move directly between devices.","A curved path links both devices.","A sequence of files moves between devices.","Parallel lanes illustrate streaming data.","Two paths illustrate a device connection.","A single packet on a direct path."};
    private String signalShape(){return TransferMotion.shape(getPreferences(0).getString("signal_shape","Flow"));}
    private static final String[] MOTION_STYLES=TransferMotion.STYLES;
    private String motionDescription(String style){
        if(!getPreferences(0).getBoolean("animations",true))return "Interface animations are off.";
        if(!android.animation.ValueAnimator.areAnimatorsEnabled())return "Android animations are disabled.";
        switch(style){case "Snap":return "A quick horizontal transition.";case "Fade":return "A quiet opacity transition.";case "Settle":return "A gentle scale transition.";case "Minimal":return "A brief fade with less signal movement.";case "Disabled":return "No interface or signal animation.";default:return "A soft upward transition and fade.";}
    }
    private void replayPreview(DiscoveryOrbit preview,String style){
        preview.animate().cancel();preview.setAlpha(1);preview.setTranslationX(0);preview.setTranslationY(0);preview.setScaleX(1);preview.setScaleY(1);
        if(style.equals("Disabled")||!getPreferences(0).getBoolean("animations",true)||!android.animation.ValueAnimator.areAnimatorsEnabled())return;
        preview.replay();long duration=240;
        switch(style){
            case "Snap":preview.setTranslationX(dp(8));preview.setAlpha(.84f);duration=180;break;
            case "Fade":preview.setAlpha(.68f);duration=220;break;
            case "Settle":preview.setScaleX(.98f);preview.setScaleY(.98f);preview.setAlpha(.86f);duration=280;break;
            case "Minimal":preview.setAlpha(.9f);duration=110;break;
            default:preview.setTranslationY(dp(12));preview.setAlpha(.74f);break;
        }
        preview.animate().translationX(0).translationY(0).scaleX(1).scaleY(1).alpha(1).setDuration(duration).setInterpolator(new android.view.animation.DecelerateInterpolator(1.5f)).start();
    }
    private void chooseMotion(boolean shape){
        if((busy&&(shape||!transferRunning))||offerDialog||pickerOpen)return;
        offerDialog=true;LinearLayout content=stack();content.setGravity(android.view.Gravity.CENTER_HORIZONTAL);
        String[] options=shape?SIGNAL_SHAPES:MOTION_STYLES;
        int[] chosen={Math.max(0,Arrays.asList(options).indexOf(shape?signalShape():animationStyle()))};
        DiscoveryOrbit preview=new DiscoveryOrbit(this,accent,muted,panel,sunken);preview.setStyle(animationStyle());preview.setShape(signalShape());preview.setMotionAllowed(getPreferences(0).getBoolean("animations",true));
        int width=Math.min(dp(244),getResources().getDisplayMetrics().widthPixels-dp(96));content.addView(preview,new LinearLayout.LayoutParams(width,Math.round(width*.64f)));
        TextView description=text(shape?SIGNAL_DESCRIPTIONS[chosen[0]]:motionDescription(options[chosen[0]]),13,muted,false);
        description.setGravity(android.view.Gravity.CENTER);add(content,description,4);
        Button replay=button("Replay animation",false,()->replayPreview(preview,shape?animationStyle():options[chosen[0]]));
        replay.setEnabled(getPreferences(0).getBoolean("animations",true)&&android.animation.ValueAnimator.areAnimatorsEnabled()&&!(shape?animationStyle():options[chosen[0]]).equals("Disabled"));add(content,replay,6);
        RadioGroup choices=new RadioGroup(this);choices.setOrientation(RadioGroup.VERTICAL);
        for(int i=0;i<options.length;i++){RadioButton radio=new RadioButton(this);radio.setId(View.generateViewId());radio.setText(options[i]);radio.setTypeface(bodyFont);radio.setTextColor(fg);radio.setMinHeight(dp(48));radio.setButtonTintList(android.content.res.ColorStateList.valueOf(accent));radio.setTag(i);choices.addView(radio);}
        choices.check(choices.getChildAt(chosen[0]).getId());
        choices.setOnCheckedChangeListener((group,id)->{
            View radio=group.findViewById(id);if(radio==null)return;
            chosen[0]=(Integer)radio.getTag();
            if(shape){preview.setShape(options[chosen[0]]);description.setText(SIGNAL_DESCRIPTIONS[chosen[0]]);}
            else{preview.setStyle(options[chosen[0]]);description.setText(motionDescription(options[chosen[0]]));}
            String style=shape?animationStyle():options[chosen[0]];
            replay.setEnabled(getPreferences(0).getBoolean("animations",true)&&android.animation.ValueAnimator.areAnimatorsEnabled()&&!style.equals("Disabled"));
            replayPreview(preview,style);
        });
        add(content,choices,8);
        new NearPanel().setTitle(shape?"Signal animation":"Animation style").setView(content)
            .setNegativeButton("Cancel",null).setPositiveButton("Save",(d,i)->{
                if(getPreferences(0).edit().putString(shape?"signal_shape":"animation_style",options[chosen[0]]).commit())render();
                else{message="Could not save motion preference";updateStatus();}
            }).setOnDismissListener(d->finishDialog(null)).show();
    }
    private String animationStyle(){return TransferMotion.style(getPreferences(0).getString("animation_style","Fluid"));}
    private boolean animationAllowed(){return getPreferences(0).getBoolean("animations",true)&&!animationStyle().equals("Disabled")&&android.animation.ValueAnimator.areAnimatorsEnabled();}
    private void enter(View v){
        cancelNavigationMotion();if(!animationAllowed())return;animatedPage=v;
        String style=animationStyle();ArrayList<android.animation.Animator> tracks=new ArrayList<>();long duration;
        switch(style){
            case "Snap":duration=180;tracks.add(android.animation.ObjectAnimator.ofFloat(v,View.TRANSLATION_X,dp(8),0));tracks.add(android.animation.ObjectAnimator.ofFloat(v,View.ALPHA,.84f,1));break;
            case "Fade":duration=220;tracks.add(android.animation.ObjectAnimator.ofFloat(v,View.ALPHA,.68f,1));break;
            case "Settle":duration=280;tracks.add(android.animation.ObjectAnimator.ofFloat(v,View.SCALE_X,.98f,1));tracks.add(android.animation.ObjectAnimator.ofFloat(v,View.SCALE_Y,.98f,1));tracks.add(android.animation.ObjectAnimator.ofFloat(v,View.ALPHA,.86f,1));break;
            case "Minimal":duration=110;tracks.add(android.animation.ObjectAnimator.ofFloat(v,View.ALPHA,.9f,1));break;
            default:duration=240;tracks.add(android.animation.ObjectAnimator.ofFloat(v,View.TRANSLATION_Y,dp(12),0));tracks.add(android.animation.ObjectAnimator.ofFloat(v,View.ALPHA,.74f,1));break;
        }
        android.animation.AnimatorSet set=new android.animation.AnimatorSet();
        navigationAnimation=set;set.playTogether(tracks);set.setDuration(duration);set.setInterpolator(new android.view.animation.DecelerateInterpolator(1.5f));
        set.addListener(new android.animation.AnimatorListenerAdapter(){
            @Override public void onAnimationEnd(android.animation.Animator animation){
                if(navigationAnimation==set){navigationAnimation=null;animatedPage=null;}
            }
        });set.start();
    }
    private View iconAction(String icon,String label,Runnable action){FrameLayout v=new FrameLayout(this);v.setLayoutParams(new LinearLayout.LayoutParams(dp(48),dp(48)));v.setBackground(new android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(0x24808080),shape(Color.TRANSPARENT,8,false),null));UiGlyph glyph=new UiGlyph(this,icon,icon.equals("star-filled")?accent:muted);v.addView(glyph,new FrameLayout.LayoutParams(dp(22),dp(22),17));v.setContentDescription(L(label));v.setTooltipText(L(label));v.setFocusable(true);v.setOnClickListener(w->{if(!busy)action.run();});v.setEnabled(!busy);return v;}

    private boolean cachedSendEmpty=true;
    private View tile(String title,String icon,Runnable action){LinearLayout tile=stack();tile.setGravity(17);boolean primary=title.equals("Files")&&selected.isEmpty()&&!busy;tile.setBackground(new android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(0x24808080),primary?accentFill(10):shape(panel,10,true),null));tile.addView(new UiGlyph(this,icon,primary?accentInk:fg),new LinearLayout.LayoutParams(dp(20),dp(20)));tile.setMinimumHeight(dp(62));tile.setPadding(dp(4),dp(6),dp(4),dp(6));TextView label=text(title,13,primary?accentInk:fg,true);label.setGravity(17);add(tile,label,6);tile.setContentDescription(L(title));tile.setFocusable(true);tile.setOnClickListener(v->{if(!busy)action.run();});tile.setEnabled(!busy);return tile;}
    private void sendPage(){
        LinearLayout[] rows=busy||cachedSendEmpty!=selected.isEmpty()?null:cachedSendChoices;
        if(rows==null){
            rows=new LinearLayout[2];
            String[] names={"Files","Media","Paste","Text","Folder","Apps"},icons={"file","image","paste","text","folder","apps"};
            Runnable[] actions={()->pick("*/*"),this::pickMedia,this::pasteSelection,this::addText,this::pickFolder,this::showApps};
            for(int row=0;row<2;row++){
                LinearLayout choices=new LinearLayout(this);rows[row]=choices;
                for(int j=0;j<3;j++){int i=row*3+j;View t=tile(names[i],icons[i],actions[i]);LinearLayout.LayoutParams q=new LinearLayout.LayoutParams(0,-1,1);if(j<2)q.rightMargin=dp(8);choices.addView(t,q);}
            }
            if(!busy){cachedSendChoices=rows;cachedSendEmpty=selected.isEmpty();}
        }
        for(int row=0;row<rows.length;row++)add(body,rows[row],row==0?1:8);
        if(selected.isEmpty()){
            TextView hint=text("Select what to send, then choose a nearby device.",13,muted,false);
            add(body,hint,10);
        }
        if(!selected.isEmpty()){
            section("SELECTION");LinearLayout selection=box();
            long total=selectedBytes();
            add(selection,text(selected.size()==1?"1 file":selected.size()+" files  \u00b7  "+android.text.format.Formatter.formatFileSize(this,total),13,fg,true),0);
            for(JSONObject f:selected)add(selection,attachmentRow(f),8);
            add(body,selection,8);
        }
        connection();

    }
    private View attachmentRow(JSONObject item){
        String name=item.optString("name");File file=new File(item.optString("path"));
        LinearLayout row=new LinearLayout(this);row.setGravity(android.view.Gravity.CENTER_VERTICAL);
        FrameLayout frame=new FrameLayout(this);frame.setBackground(shape(bg,8,true));
        frame.setClipToOutline(true);row.addView(frame,new LinearLayout.LayoutParams(dp(44),dp(44)));
        String ext=name.lastIndexOf('.')<0?"FILE":name.substring(name.lastIndexOf('.')+1).toUpperCase(java.util.Locale.ROOT);
        TextView type=text(ext.length()>5?"FILE":ext,10,muted,true);type.setGravity(17);frame.addView(type,new FrameLayout.LayoutParams(-1,-1));
        ImageView image=new ImageView(this);image.setScaleType(ImageView.ScaleType.CENTER_CROP);image.setVisibility(View.INVISIBLE);image.setContentDescription("Preview of "+name);frame.addView(image,new FrameLayout.LayoutParams(-1,-1));
        String lower=name.toLowerCase(java.util.Locale.ROOT);
        if(lower.matches(".*\\.(png|jpe?g|webp|gif|bmp|heic|heif|mp4|mov|mkv|webm)$")){
            final int generation=renderGeneration;final String cacheKey="selection:"+item.toString();
            previews.execute(()->{try{
                if(destroyed||generation!=renderGeneration)return;android.graphics.Bitmap bitmap=thumbnailCache.get(cacheKey);
                if(bitmap==null)bitmap=item.has("uri")?(android.os.Build.VERSION.SDK_INT>=29?getContentResolver().loadThumbnail(Uri.parse(item.getString("uri")),new android.util.Size(192,192),null):null):AttachmentPreview.load(file,lower);
                if(bitmap!=null){thumbnailCache.put(cacheKey,bitmap);final android.graphics.Bitmap decoded=bitmap;runOnUiThread(()->{if(!destroyed&&generation==renderGeneration&&image.isAttachedToWindow()){image.setImageBitmap(decoded);image.setVisibility(View.VISIBLE);type.setVisibility(View.GONE);}});}
            }catch(Exception ignored){}});
        }
        LinearLayout labels=stack();LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(0,-2,1);lp.leftMargin=dp(10);lp.rightMargin=dp(10);labels.setMinimumWidth(0);row.addView(labels,lp);
        TextView filename=text(name,14,fg,true);filename.setMaxLines(2);filename.setEllipsize(android.text.TextUtils.TruncateAt.END);filename.setBreakStrategy(android.text.Layout.BREAK_STRATEGY_SIMPLE);filename.setHyphenationFrequency(android.text.Layout.HYPHENATION_FREQUENCY_NONE);filename.setTooltipText(name);filename.setContentDescription(name);add(labels,filename,0);
        add(labels,text(android.text.format.Formatter.formatFileSize(this,SelectionImport.size(item)),11,muted,false),4);
        View remove=iconAction("close","Remove "+name,()->{
            if(busy)return;int index=selected.indexOf(item);if(index<0)return;selected.remove(index);
            try{persistSelection();releaseSelection(item);}catch(IOException e){selected.add(index,item);message="Error: "+e.getMessage();}
            render();
        });row.addView(remove,new LinearLayout.LayoutParams(dp(48),dp(48)));return row;
    }
    private void receivePage(){
        body.setGravity(android.view.Gravity.CENTER_VERTICAL);
        LinearLayout c=stack();c.setGravity(android.view.Gravity.CENTER_HORIZONTAL);c.setPadding(dp(12),dp(12),dp(12),dp(16));
        receiveOrbit=new DiscoveryOrbit(this,accent,muted,panel,sunken);receiveOrbit.setStyle(animationStyle());receiveOrbit.setShape(signalShape());receiveOrbit.setReady(true);int heroWidth=Math.min(dp(244),Math.max(dp(160),getResources().getDisplayMetrics().widthPixels-dp(72)));LinearLayout.LayoutParams heroParams=new LinearLayout.LayoutParams(heroWidth,Math.round(heroWidth*.64f));heroParams.gravity=android.view.Gravity.CENTER_HORIZONTAL;c.addView(receiveOrbit,heroParams);
        TextView who=text(deviceName(),28,fg,true);who.setMaxLines(2);who.setEllipsize(android.text.TextUtils.TruncateAt.END);who.setTypeface(displayFont,Typeface.BOLD);who.setGravity(17);add(c,who,16);
        receiveState=text("",14,fg,true);receiveState.setGravity(17);add(c,receiveState,10);
        receiveHint=text("",13,muted,false);receiveHint.setGravity(17);add(c,receiveHint,10);
        add(c,button("Receive via QR · one batch",false,()->showOwnQr(true)),20);add(body,c,0);updateReceiveState();
    }
    private void updateReceiveState(){
        if(receiveState==null||receiveHint==null)return;
        String state=busy&&transferRunning?(receivingTransfer?"Receiving files":"Sending files"):busy?"Preparing":!visible?"Hidden from nearby devices":presenceReady?"Ready to receive":"Waiting for local network";
        String hint=busy?"See transfer status below.":!visible?"Enable visibility in Settings to receive.":presenceReady?"Choose this device on the sender.":"Check Wi-Fi or use connection diagnostics in Settings.";
        if(!L(state).contentEquals(receiveState.getText()))receiveState.setText(L(state));
        if(!L(hint).contentEquals(receiveHint.getText()))receiveHint.setText(L(hint));
        receiveState.setTextColor(visible&&presenceReady?fg:muted);
        if(receiveOrbit!=null){
            boolean active=busy&&transferRunning;
            receiveOrbit.setMeasured(active,active?receivingTransfer:true,active?measuredSignal:-1);
            receiveOrbit.setMotionAllowed(animationAllowed()&&(active||visible&&presenceReady&&!busy));
        }
    }
    private final ExecutorService previews=Executors.newSingleThreadExecutor();
    private void activityPage(){historyPage();}
    private void openHistoryFolder(String folder){
        try{sharedInbox.openFolder(folder);}catch(Exception e){new NearPanel().setTitle("Saved folder").setMessage(folder+"\nYour device has no compatible file browser for opening this folder directly.").setPositiveButton("Done",null).show();}
    }
    private void historyMenu(JSONObject row){
        if(offerDialog||pickerOpen||(busy&&!transferRunning))return;
        offerDialog=true;final int[] picked={-1};
        String[] historyActions=busy?new String[]{"Open file","Show in folder","Information"}:new String[]{"Open file","Show in folder","Information","Delete from history"};
        new NearPanel().setTitle(row.optString("name")).setItems(historyActions,(d,i)->picked[0]=i).setNegativeButton("Cancel",null)
            .setOnDismissListener(d->finishDialog(()->{
                try{
                    switch(picked[0]){
                    case 0:sharedInbox.open(row);break;
                    case 1:openHistoryFolder(row.optString("folder"));break;
                    case 2:new NearPanel().setTitle("File information").setMessage(row.optString("name")+"\n"+android.text.format.Formatter.formatFileSize(this,row.optLong("bytes"))+"\n"+java.text.DateFormat.getDateTimeInstance().format(new java.util.Date(row.optLong("date")))+"\n"+row.optString("folder")).setPositiveButton("Done",null).show();break;
                    case 3:sharedInbox.hide(row);render();break;
                    }
                }catch(Exception e){new NearPanel().setTitle("File unavailable").setMessage("The file may have moved or no compatible viewer is installed.").setPositiveButton("Done",null).show();}
            })).show();
    }
    private final ExecutorService historyWorker=Executors.newSingleThreadExecutor();
    private ArrayList<JSONObject> historyRows=new ArrayList<>();
    private ArrayList<File> historyPending=new ArrayList<>();
    private int historyLimit=20;
    private boolean historyLoading;
    private void historyPage(){
        LinearLayout target=body;
        if(!historyLoading){historyLoading=true;historyWorker.execute(()->{
            ArrayList<JSONObject> rows=sharedInbox.history();ArrayList<File> pending=sharedInbox.pendingFiles();
            runOnUiThread(()->{historyLoading=false;if(destroyed)return;historyRows=rows;historyPending=pending;
                if(tab.equals("History")&&body!=null){body.removeAllViews();drawHistory(rows,pending);}
            });
        });}
        drawHistory(historyRows,historyPending);
    }
    private void drawHistory(ArrayList<JSONObject> entries,ArrayList<File> pending){
        LinearLayout actions=new LinearLayout(this);actions.setGravity(android.view.Gravity.CENTER_VERTICAL);
        Button folder=button("Open folder",false,()->{
            String[] folders={"Download/SendNear/","Pictures/SendNear/","Movies/SendNear/"};
            final int[] picked={-1};new NearPanel().setTitle("Received folders").setItems(new String[]{"Downloads","Pictures","Videos"},(d,i)->picked[0]=i).setNegativeButton("Cancel",null).setOnDismissListener(d->finishDialog(()->{if(picked[0]>=0)openHistoryFolder(folders[picked[0]]);})).show();
        });
        Button clear=button("Clear history",false,()->new NearPanel().setTitle("Clear received history?").setMessage("This removes history records only. Your saved files will remain.").setNegativeButton("Cancel",null).setPositiveButton("Clear",(d,i)->{try{sharedInbox.clearHistory();historyRows.clear();render();}catch(IOException e){message=e.getMessage();render();}}).show());
        folder.setEnabled(!busy||transferRunning);
        clear.setEnabled(!entries.isEmpty()&&!busy);
        actions.addView(folder,new LinearLayout.LayoutParams(0,-2,1));LinearLayout.LayoutParams gap=new LinearLayout.LayoutParams(0,-2,1);gap.leftMargin=dp(8);actions.addView(clear,gap);add(body,actions,12);
        if(sharedInbox.hasInterruptedDirect()){
            Button recover=button("Recover interrupted files",false,()->perform(()->sharedInbox.recoverInterruptedDirect()));
            recover.setEnabled(!busy);add(body,recover,12);
        }
        int n=0;
        for(JSONObject row:entries){
            if(n>=historyLimit)break;n++;
            LinearLayout item=new LinearLayout(this);item.setGravity(android.view.Gravity.CENTER_VERTICAL);item.setPadding(0,dp(8),0,dp(8));
            String name=row.optString("name"),type=row.optString("mime"),lower=name.toLowerCase(java.util.Locale.ROOT);
            FrameLayout preview=new FrameLayout(this);preview.setBackground(shape(sunken,12,false));preview.setClipToOutline(true);
            UiGlyph glyph=new UiGlyph(this,lower.endsWith(".apk")?"apk":type.startsWith("image/")?"image":"file",muted);preview.addView(glyph,new FrameLayout.LayoutParams(dp(27),dp(27),17));
            LinearLayout.LayoutParams pp=new LinearLayout.LayoutParams(dp(52),dp(52));pp.rightMargin=dp(12);item.addView(preview,pp);
            if((type.startsWith("image/")||type.startsWith("video/"))&&n<=40){
                ImageView image=new ImageView(this);image.setScaleType(ImageView.ScaleType.CENTER_CROP);image.setContentDescription("Preview of "+name);image.setVisibility(View.INVISIBLE);preview.addView(image,new FrameLayout.LayoutParams(-1,-1));
                final int generation=renderGeneration;final String cacheKey="history:"+row.optString("uri")+":"+row.optLong("date")+":"+row.optLong("bytes");
                previews.execute(()->{try{if(destroyed||generation!=renderGeneration)return;android.graphics.Bitmap bitmap=thumbnailCache.get(cacheKey);if(bitmap==null)bitmap=sharedInbox.thumbnail(row);if(bitmap!=null){thumbnailCache.put(cacheKey,bitmap);final android.graphics.Bitmap decoded=bitmap;runOnUiThread(()->{if(!destroyed&&generation==renderGeneration&&image.isAttachedToWindow()){image.setImageBitmap(decoded);image.setVisibility(View.VISIBLE);glyph.setVisibility(View.GONE);}});}}catch(Exception ignored){}});
            }
            LinearLayout labels=stack();item.addView(labels,new LinearLayout.LayoutParams(0,-2,1));
            TextView filename=text(name,15,fg,true);filename.setMaxLines(2);filename.setEllipsize(android.text.TextUtils.TruncateAt.END);add(labels,filename,0);
            TextView meta=text(java.text.DateFormat.getDateTimeInstance(java.text.DateFormat.SHORT,java.text.DateFormat.SHORT).format(new java.util.Date(row.optLong("date")))+"  \u00b7  "+android.text.format.Formatter.formatFileSize(this,row.optLong("bytes")),12,muted,false);meta.setMaxLines(2);add(labels,meta,4);
            item.addView(iconAction("more","Actions for "+name,()->historyMenu(row)));add(body,item,2);
        }
        int old=0;
        for(File f:pending){
            if(!f.isFile()||f.getName().startsWith(".")||old>=40)continue;
            if(old++==0)section("RECOVERY / EARLIER FILES");LinearLayout c=box();add(c,text(f.getName(),16,fg,true),0);add(c,text(android.text.format.Formatter.formatFileSize(this,f.length())+" · pending publication",12,muted,false),4);
            if(android.os.Build.VERSION.SDK_INT>=29)add(c,button("Save to phone",true,()->perform(()->{JSONObject row=sharedInbox.publish(f);return "Saved to "+row.optString("folder");})),8);
            else add(c,button("Save a copy",false,()->{export=f;pickerOpen=true;Intent i=new Intent(Intent.ACTION_CREATE_DOCUMENT);i.setType(SharedInbox.mime(f));i.putExtra(Intent.EXTRA_TITLE,f.getName());startActivityForResult(i,2);}),8);add(body,c,8);
        }
        if(entries.size()>historyLimit)add(body,button("Show more received files",false,()->{historyLimit=Math.min(entries.size(),historyLimit+20);body.removeAllViews();drawHistory(historyRows,historyPending);}),8);
        if(n==0&&old==0)add(body,text(historyLoading?"Loading received files…":"No received files yet.",15,muted,false),20);
    }
    private void settingsPage(){section("APPEARANCE");LinearLayout themeRow=box();add(themeRow,settingRow("Theme",new String[]{"System","Light","Dark"}[Math.max(0,Math.min(2,getPreferences(0).getInt("theme_mode",0)))],()->{new NearPanel().setTitle("Appearance").setSingleChoiceItems(new String[]{"System","Light","Dark"},getPreferences(0).getInt("theme_mode",0),(dialog,which)->{getPreferences(0).edit().putInt("theme_mode",which).apply();dialog.dismiss();recreate();}).setNegativeButton("Cancel",null).show();}),0);add(body,themeRow,8);
        Switch black=new Switch(this);tintSwitch(black);black.setText(L("Pure black in dark mode"));black.setTextColor(fg);black.setChecked(getPreferences(0).getBoolean("oled",false));black.setOnCheckedChangeListener((v,on)->{getPreferences(0).edit().putBoolean("oled",on).commit();recreate();});add(themeRow,black,10);
        String[] palettes={"Ember","Ocean","Forest","Slate","Custom"};add(themeRow,settingRow("Accent",getPreferences(0).getString("accent","Slate"),()->new NearPanel().setTitle("Accent color").setSingleChoiceItems(palettes,java.util.Arrays.asList(palettes).indexOf(getPreferences(0).getString("accent","Slate")),(d,i)->{getPreferences(0).edit().putString("accent",palettes[i]).commit();d.dismiss();recreate();}).setNegativeButton("Cancel",null).show()),8);
        add(themeRow,settingRow("Custom color",String.format(java.util.Locale.ROOT,"#%06X",getPreferences(0).getInt("custom_accent",0xc0451d)),this::chooseCustomAccent),0);
        Switch gradient=new Switch(this);tintSwitch(gradient);gradient.setText("Subtle gradient accents");gradient.setTextColor(fg);gradient.setChecked(gradientAccent());gradient.setOnCheckedChangeListener((v,on)->{getPreferences(0).edit().putBoolean("gradient_accent",on).apply();render();});add(themeRow,gradient,8);
        LinearLayout sample=new LinearLayout(this);sample.setGravity(android.view.Gravity.CENTER_VERTICAL);
        View swatch=new View(this);swatch.setBackground(accentFill(6));sample.addView(swatch,new LinearLayout.LayoutParams(dp(56),dp(24)));
        TextView hex=text(String.format(java.util.Locale.ROOT,"#%06X",accent&0xffffff),13,fg,false);
        hex.setPadding(dp(10),0,0,0);hex.setContentDescription(L("Accent preview")+", "+hex.getText());sample.addView(hex);add(themeRow,sample,8);
        add(themeRow,settingRow("Language",getPreferences(0).getString("language","en").equals("fr")?"Français":"English",()->new NearPanel().setTitle("Language").setSingleChoiceItems(new String[]{"English","Français"},getPreferences(0).getString("language","en").equals("fr")?1:0,(d,i)->{getPreferences(0).edit().putString("language",i==1?"fr":"en").commit();d.dismiss();recreate();}).setNegativeButton("Cancel",null).show()),8);
        section("Motion");LinearLayout motion=box();
        Switch animations=new Switch(this);tintSwitch(animations);animations.setText(L("Interface animations"));animations.setTextColor(fg);
        animations.setChecked(getPreferences(0).getBoolean("animations",true));
        animations.setOnCheckedChangeListener((v,on)->getPreferences(0).edit().putBoolean("animations",on).apply());
        add(motion,animations,0);add(motion,settingRow("Animation style",animationStyle(),()->chooseMotion(false)),0);
        add(motion,settingRow("Signal shape",signalShape(),()->chooseMotion(true)),0);add(body,motion,8);
        feedbackSettings();receiveSettings();section("THIS DEVICE");LinearLayout c=box();Switch visibility=new Switch(this);tintSwitch(visibility);visibility.setText(L("Visible to nearby devices"));visibility.setTextColor(fg);visibility.setChecked(visible);visibility.setEnabled(!busy);visibility.setOnCheckedChangeListener((v,on)->{visible=on;getPreferences(0).edit().putBoolean("visible",on).apply();if(on)refreshIdentity();else{stopVisibility();message="Hidden from nearby devices";render();}});add(c,visibility,0);add(c,deviceCard(deviceName(),"This phone",true,false,null),8);add(c,button("Rename device",false,this::renameDevice),8);add(c,button(showIdentityDetails?"Hide security details":"Security details",false,()->{showIdentityDetails=!showIdentityDetails;render();}),8);if(showIdentityDetails){c.addView(identityMosaic(fingerprint));add(c,text(fingerprint.isEmpty()?"Preparing identity…":fingerprint,12,muted,false),6);}add(body,c,8);section("TRUSTED DEVICE");
        LinearLayout p=box();add(p,text(peer.isEmpty()?"No saved device":showIdentityDetails?peer:"One saved device",14,fg,true),0);add(p,button("Pair with a QR code",false,this::pairSheet),8);if(!verifiedPeers.isEmpty()&&!peer.equals(verifiedPeers.keySet().iterator().next()))add(p,button("Trust QR-connected device",false,this::trustConnected),8);add(p,button("Trust a verified device card",false,this::pairDialog),8);
        Switch auto=new Switch(this);tintSwitch(auto);auto.setText("Send on selecting trusted recipient");auto.setTextColor(fg);auto.setEnabled(!peer.isEmpty());auto.setChecked(getPreferences(0).getBoolean("automatic_send",false));auto.setOnCheckedChangeListener((v,on)->getPreferences(0).edit().putBoolean("automatic_send",on).commit());add(p,auto,8);if(!peer.isEmpty())add(p,button("Forget device",false,()->new NearPanel().setMessage("Remove this trusted device?").setNegativeButton("Cancel",null).setPositiveButton("Forget",(a,b)->perform(()->{request(obj("forget"));peer="";getPreferences(0).edit().remove("quick_peer").remove("automatic_send").commit();return "Device forgotten";})).show()),8);add(body,p,8);
        section("SYSTEM INTEGRATION");add(body,text("SendNear is available in the Android share sheet. Shared files are added to your selection, never sent automatically.",13,muted,false),8);section("ABOUT");add(body,button("Privacy and security",false,()->new NearPanel().setTitle("Privacy and security").setMessage("SendNear discovers devices on the attached local network. Files are encrypted in transit and verified before publication. Favorites do not grant trust. Quick receive is restricted to an explicitly verified certificate. No cloud account is required.").setPositiveButton("Done",null).show()),8);add(body,text("SendNear • Internal beta\nEncrypted transfers with explicit approval.\nUp to 32 files and 64 GiB per batch, subject to free storage. Keep both apps open.",13,muted,false),8);
        section("CONNECTION");LinearLayout network=box();add(network,settingRow("Network port",String.valueOf(getPreferences(0).getInt("control_port",45843)),this::changePort),0);add(network,settingRow("Connection diagnostics","",this::diagnostics),0);if(visible&&!presenceReady)add(network,button("Retry visibility",false,this::refreshIdentity),8);add(body,network,8);
    }
    private void diagnostics(){perform(()->{JSONArray local=request(obj("local_addresses")).getJSONArray("addresses");JSONArray found=request(obj("nearby")).getJSONArray("devices");nearby=found;return "Local IPv4 routes: "+local.length()+"; nearby devices: "+found.length()+". "+(!visible?"Visibility is off. Enable it to receive.":!presenceReady?"Visibility was not confirmed. Retry visibility.":local.length()==0?"Connect both devices to the same local network.":found.length()==0?"Open SendNear on the other device on the same network; check isolation or VPN, then scan or connect manually.":"Discovery is working; identity and transfer connectivity are verified on send.");});}

    private void pairSheet(){showOwnQr(false);}
    private void scanPairingCode(){
        if(busy||pickerOpen||offerDialog||destroyed)return;
        if(!visible){message="Enable nearby visibility in Settings to connect.";render();return;}
        pickerOpen=true;
        try{
            Intent scan=new Intent(this,QrScanActivity.class).putExtra("name",deviceName()).putExtra("port",getPreferences(0).getInt("control_port",45843)).putExtra("animations",animationAllowed()).putExtra("accent",accent).putExtra("signal_shape",signalShape()).putExtra("animation_style",animationStyle());
            startActivityForResult(scan,3);
        }catch(Exception e){pickerOpen=false;message="Cannot open QR scanner";render();}
    }
    private final class NearPanel {
        private CharSequence title="",messageText="";private View content;
        private String[] items;private int checked=-1;private android.content.DialogInterface.OnClickListener itemAction;
        private final ArrayList<String> labels=new ArrayList<>();
        private final ArrayList<Integer> ids=new ArrayList<>();
        private final ArrayList<android.content.DialogInterface.OnClickListener> callbacks=new ArrayList<>();
        private android.content.DialogInterface.OnDismissListener dismiss;private java.util.function.BooleanSupplier positiveValidation;
        NearPanel setTitle(CharSequence v){title=v;return this;}
        NearPanel setMessage(CharSequence v){messageText=v;return this;}
        NearPanel setView(View v){content=v;return this;}
        NearPanel setItems(String[] v,android.content.DialogInterface.OnClickListener c){items=v;itemAction=c;return this;}
        NearPanel setSingleChoiceItems(String[] v,int n,android.content.DialogInterface.OnClickListener c){items=v;checked=n;itemAction=c;return this;}
        private NearPanel action(String v,int id,android.content.DialogInterface.OnClickListener c){labels.add(v);ids.add(id);callbacks.add(c);return this;}
        NearPanel setPositiveButton(String v,android.content.DialogInterface.OnClickListener c){return action(v,-1,c);}
        NearPanel setNegativeButton(String v,android.content.DialogInterface.OnClickListener c){return action(v,-2,c);}
        NearPanel setNeutralButton(String v,android.content.DialogInterface.OnClickListener c){return action(v,-3,c);}
        NearPanel validatePositive(java.util.function.BooleanSupplier validator){positiveValidation=validator;return this;}
        NearPanel setOnDismissListener(android.content.DialogInterface.OnDismissListener c){dismiss=c;return this;}
        android.app.Dialog show(){
            android.app.Dialog d=new android.app.Dialog(MainActivity.this);d.requestWindowFeature(android.view.Window.FEATURE_NO_TITLE);
            LinearLayout card=stack();card.setPadding(dp(20),dp(18),dp(20),dp(16));card.setBackground(shape(panel,20,true));
            if(title.length()>0){TextView h=text(title.toString(),20,fg,true);h.setTypeface(displayFont,Typeface.BOLD);add(card,h,0);}
            ScrollView scroll=new ScrollView(MainActivity.this);scroll.setFillViewport(false);
            LinearLayout inner=stack();if(messageText.length()>0)add(inner,text(messageText.toString(),14,fg,false),8);
            if(content!=null){styleInputs(content);add(inner,content,8);}
            if(items!=null)for(int k=0;k<items.length;k++){final int index=k;Button row=button((checked==k?"\u2713  ":"")+items[k],false,()->{if(itemAction!=null)itemAction.onClick(d,index);d.dismiss();});row.setEnabled(true);add(inner,row,6);}
            scroll.addView(inner);
            LinearLayout.LayoutParams scrollParams=new LinearLayout.LayoutParams(-1,-2,1);
            scrollParams.topMargin=dp(8);card.addView(scroll,scrollParams);
            if(labels.size()>0){LinearLayout actions=new LinearLayout(MainActivity.this);actions.setGravity(android.view.Gravity.END);for(int j=0;j<labels.size();j++){final int index=j;Button b=button(labels.get(j),ids.get(j)==-1,()->{if(ids.get(index)==-1&&positiveValidation!=null&&!positiveValidation.getAsBoolean())return;try{if(callbacks.get(index)!=null)callbacks.get(index).onClick(d,ids.get(index));}finally{d.dismiss();}});b.setEnabled(true);LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(0,-2,1);if(j>0)lp.leftMargin=dp(8);actions.addView(b,lp);}add(card,actions,16);}
            d.setContentView(card);d.setCanceledOnTouchOutside(true);offerDialog=true;d.setOnDismissListener(x->{if(dismiss!=null)dismiss.onDismiss(x);else finishDialog(null);});
            android.view.Window w=d.getWindow();if(w!=null){w.setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(Color.TRANSPARENT));w.addFlags(android.view.WindowManager.LayoutParams.FLAG_DIM_BEHIND);w.setDimAmount(.55f);}
            d.show();if(w!=null){w.setLayout(Math.min(getResources().getDisplayMetrics().widthPixels-dp(32),dp(420)),-2);w.setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);}
            return d;
        }
    }
    private void styleInputs(View view){
        if(view instanceof EditText){EditText e=(EditText)view;e.setTextColor(fg);e.setHintTextColor(muted);e.setBackground(shape(sunken,9,true));e.setPadding(dp(12),dp(10),dp(12),dp(10));if(android.os.Build.VERSION.SDK_INT>=29){GradientDrawable cursor=shape(accent,1,false);cursor.setSize(dp(2),dp(24));e.setTextCursorDrawable(cursor);}}
        if(view instanceof android.view.ViewGroup){android.view.ViewGroup group=(android.view.ViewGroup)view;for(int i=0;i<group.getChildCount();i++)styleInputs(group.getChildAt(i));}
    }
    private void tintSwitch(Switch toggle){
        toggle.setMinHeight(dp(48));toggle.setTypeface(bodyFont);toggle.setTextSize(14);
        toggle.setThumbTintList(new android.content.res.ColorStateList(new int[][]{new int[]{android.R.attr.state_checked},new int[]{}},new int[]{accent,muted}));
        toggle.setTrackTintList(new android.content.res.ColorStateList(new int[][]{new int[]{android.R.attr.state_checked},new int[]{}},new int[]{accentSoft,sunken}));
    }
    private void infoRow(LinearLayout content,String label,String value){
        TextView heading=text(label,11,muted,true);add(content,heading,12);
        TextView data=text(value,15,fg,false);data.setTextIsSelectable(true);add(content,data,4);
    }
    private void showDeviceInfo(){
        if(busy||offerDialog||pickerOpen||destroyed)return;
        offerDialog=true;
        worker.execute(()->{
            String local;
            try{
                JSONArray addresses=request(obj("local_addresses")).getJSONArray("addresses");
                ArrayList<String> values=new ArrayList<>();
                for(int i=0;i<addresses.length();i++)values.add(addresses.getString(i));
                local=values.isEmpty()?"No local IPv4 address":android.text.TextUtils.join("\n",values);
            }catch(Exception e){local="Unavailable - check local network";}
            final String ip=local;
            runOnUiThread(()->{
                if(destroyed||!foreground||isFinishing()){finishDialog(null);return;}
                LinearLayout content=stack();content.setPadding(dp(24),dp(4),dp(24),dp(12));
                infoRow(content,"DEVICE NAME",deviceName());
                infoRow(content,"LOCAL IP",ip);
                infoRow(content,"PORT",presenceReady&&visible?String.valueOf(getPreferences(0).getInt("control_port",45843)):"Not listening");
                infoRow(content,"VISIBILITY",!visible?"Hidden":presenceReady?"Ready to receive":"Not confirmed");
                final boolean[] qr={false};
                new NearPanel().setTitle("Device information").setView(content)
                    .setNeutralButton("Pairing code",(d,w)->qr[0]=true)
                    .setPositiveButton("Done",null)
                    .setOnDismissListener(d->finishDialog(qr[0]?()->showOwnQr(false):null)).show();
            });
        });
    }
    private void acceptQrDevice(JSONObject device){
        if(device==null)return;String id=device.optString("id");if(!id.matches("[0-9a-f]{64}")||id.equals(fingerprint))return;
        manualDevice=device;observedDevices.put(id,device);selectedDeviceId=id;message="Connected to "+device.optString("name");verifiedPeers.clear();missedPeers.clear();verifiedPeers.put(id,device);missedPeers.put(id,0);feedbackEvent("connected",java.util.UUID.randomUUID().toString(),"Device connected",device.optString("name")+" · identity verified",Collections.emptyMap());
    }
    private void showOwnQr(boolean receiveNext){
        if(busy||offerDialog||pickerOpen||destroyed)return;
        if(!visible){message="Enable nearby visibility in Settings before showing a live code.";render();return;}
        final android.graphics.Bitmap[] image={null};final String[] token={""};
        perform(()->{
            startVisibility();
            JSONObject open=obj("qr_open");open.put("name",deviceName());open.put("receive_next",receiveNext);JSONObject qr=request(open);token[0]=qr.getString("token");
            JSONArray rows=qr.getJSONArray("rows");int n=rows.length();
            if(n<21||n>177)throw new IOException("Invalid QR matrix");
            int scale=8,w=(n+8)*scale;android.graphics.Bitmap bitmap=android.graphics.Bitmap.createBitmap(w,w,android.graphics.Bitmap.Config.ARGB_8888);
            bitmap.eraseColor(Color.WHITE);android.graphics.Canvas canvas=new android.graphics.Canvas(bitmap);android.graphics.Paint paint=new android.graphics.Paint();paint.setColor(Color.BLACK);
            for(int y=0;y<n;y++){String row=rows.getString(y);if(row.length()!=n)throw new IOException("Invalid QR matrix");for(int x=0;x<n;x++)if(row.charAt(x)=='1')canvas.drawRect((x+4)*scale,(y+4)*scale,(x+5)*scale,(y+5)*scale,paint);}
            image[0]=bitmap;return "Pairing code ready";
        },()->{
            offerDialog=true;LinearLayout content=stack();content.setGravity(android.view.Gravity.CENTER_HORIZONTAL);
            TextView name=text(deviceName(),20,fg,true);name.setGravity(17);add(content,name,0);
            TextView instructions=text(receiveNext?"Let the sender scan. One incoming batch up to 1 GiB will be accepted for 2 minutes.":"Scan with SendNear on the other device.",13,muted,false);instructions.setGravity(17);add(content,instructions,5);
            FrameLayout qrTile=new FrameLayout(this);qrTile.setBackground(shape(Color.WHITE,14,false));qrTile.setClipToOutline(true);
            ImageView qr=new ImageView(this);qr.setImageBitmap(image[0]);qr.setScaleType(ImageView.ScaleType.FIT_CENTER);qr.setContentDescription("SendNear live connection QR code");
            qrTile.addView(qr,new FrameLayout.LayoutParams(-1,-1));
            LinearLayout.LayoutParams tileSize=new LinearLayout.LayoutParams(-1,dp(276));tileSize.topMargin=dp(14);content.addView(qrTile,tileSize);
            LinearLayout stateRow=new LinearLayout(this);stateRow.setGravity(17);
            DiscoveryOrbit loading=new DiscoveryOrbit(this,accent,muted,panel,sunken);loading.setStyle(animationStyle());loading.setShape(signalShape());loading.setMotionAllowed(animationAllowed());stateRow.addView(loading,new LinearLayout.LayoutParams(dp(42),dp(24)));
            TextView state=text("Waiting for scan",14,fg,true);LinearLayout.LayoutParams sp=new LinearLayout.LayoutParams(-2,-2);sp.leftMargin=dp(8);stateRow.addView(state,sp);add(content,stateRow,12);
            TextView hint=text("Code expires in 2:00. Transfers require approval.",12,muted,false);hint.setGravity(17);add(content,hint,5);
            final boolean[] stopped={false};final long deadline=android.os.SystemClock.elapsedRealtime()+120000L;
            final boolean[] scanNext={false};
            final android.app.Dialog dialog=new NearPanel().setTitle("Connect with QR").setView(content)
                .setNegativeButton("Done",null).setPositiveButton("Scan QR code",(d,b)->scanNext[0]=true)
                .setOnDismissListener(d->{stopped[0]=true;worker.execute(()->{try{JSONObject q=obj("qr_close");q.put("token",token[0]);request(q);}catch(Exception ignored){}});finishDialog(()->{render();if(scanNext[0])scanPairingCode();});}).show();
            if(dialog.getWindow()!=null){android.view.WindowManager.LayoutParams attrs=dialog.getWindow().getAttributes();attrs.screenBrightness=1f;dialog.getWindow().setAttributes(attrs);}
            final Runnable poll=new Runnable(){public void run(){
                if(stopped[0]||destroyed||!dialog.isShowing())return;
                worker.execute(()->{try{
                    JSONObject q=obj("qr_status");q.put("token",token[0]);JSONObject result=request(q);
                    runOnUiThread(()->{
                        if(stopped[0]||destroyed||!dialog.isShowing())return;
                        String phase=result.optString("state");
                        if("connected".equals(phase)){
                            stopped[0]=true;JSONObject device=result.optJSONObject("device");acceptQrDevice(device);
                            qrTile.setBackground(shape(accentSoft,14,false));qrTile.removeAllViews();qrTile.addView(new UiGlyph(MainActivity.this,"check",accent),new FrameLayout.LayoutParams(dp(64),dp(64),17));
                            loading.setVisibility(View.GONE);state.setText("Connected to "+device.optString("name"));state.setTextColor(accent);instructions.setText("Device identity verified");hint.setText(receiveNext?"One incoming batch authorized.":"Ready to transfer. Approval is still required.");if(receiveNext)discoveryHandler.postDelayed(()->{if(dialog.isShowing())dialog.dismiss();},650);state.performHapticFeedback(android.os.Build.VERSION.SDK_INT>=30?android.view.HapticFeedbackConstants.CONFIRM:android.view.HapticFeedbackConstants.VIRTUAL_KEY);
                        }else if("expired".equals(phase)){
                            stopped[0]=true;qrTile.removeAllViews();loading.setVisibility(View.GONE);state.setText("Code expired");hint.setText("Close and open a new connection code.");
                        }else{
                            long left=Math.max(0,(deadline-android.os.SystemClock.elapsedRealtime()+999)/1000);hint.setText(String.format(java.util.Locale.ROOT,receiveNext?"Code expires in %d:%02d. One batch authorized on scan.":"Code expires in %d:%02d. Transfers require approval.",left/60,left%60));discoveryHandler.postDelayed(this,450);
                        }
                    });
                }catch(Exception ex){runOnUiThread(()->{if(!stopped[0]&&dialog.isShowing()){state.setText("Checking connection...");discoveryHandler.postDelayed(this,600);}});}});
            }};
            discoveryHandler.post(poll);
        });
    }
    private void manualAddress(String expected){
        if(busy||offerDialog||pickerOpen||destroyed)return;
        offerDialog=true;EditText input=new EditText(this);input.setSingleLine(true);input.setHint("192.168.1.10:45843");
        final boolean[] find={false};
        new NearPanel().setTitle("Find device by local address")
            .setMessage(expected.isEmpty()?"Enter the other device's local IPv4 address. Verify its identity before sending.":"Enter the address displayed next to the scanned QR code. The identity must match that code.")
            .setView(input).setNegativeButton("Cancel",null).setPositiveButton("Find",(d,i)->find[0]=true)
            .setOnDismissListener(d->finishDialog(()->{
                if(!find[0])return;
                final String[] parts=input.getText().toString().trim().split(":",-1);final String ip=parts[0];
                if(parts.length>2||!ip.matches("[0-9]{1,3}(\\.[0-9]{1,3}){3}")){message="Enter a local IPv4 address";render();return;}
                int port=45843;try{if(parts.length==2)port=Integer.parseInt(parts[1]);if(port<1024||port>65535)throw new NumberFormatException();}catch(NumberFormatException ex){message="Use port 1024-65535";render();return;}final String route=ip+":"+port;
                final String[] cardResult={""},identity={""};
                queuePicker(()->{
                    JSONObject q=obj("fetch_identity");q.put("address",route);if(!expected.isEmpty())q.put("id",expected);
                    cardResult[0]=request(q).getString("card");JSONObject inspect=obj("inspect_card");inspect.put("card",cardResult[0]);identity[0]=request(inspect).getString("id");
                    if(identity[0].equals(fingerprint))throw new IOException("This is your own device");
                    if(!expected.isEmpty()&&!expected.equals(identity[0]))throw new IOException("Scanned device identity mismatch");
                    return "Device identity found";
                },()->{
                    offerDialog=true;
                    new NearPanel().setTitle("Verify device").setMessage("Check the identity on the other device:\n"+identity[0]+"\nTransfers still require approval.")
                        .setNegativeButton("Cancel",null).setPositiveButton("Use device",(dialog,which)->{
                            try{manualDevice=new JSONObject().put("name","Device "+ip).put("id",identity[0]).put("card",cardResult[0]).put("addresses",new JSONArray().put(route)).put("platform","unknown").put("control",true);selectedDeviceId=identity[0];tab="Send";render();}
                            catch(Exception error){message=error.getMessage();render();}
                        }).setOnDismissListener(dialog->finishDialog(null)).show();
                });
            })).show();
    }
    private void copy(String value){if(value.isEmpty())return;((android.content.ClipboardManager)getSystemService(CLIPBOARD_SERVICE)).setPrimaryClip(ClipData.newPlainText("SendNear device card",value));Toast.makeText(this,"Device card copied",Toast.LENGTH_SHORT).show();}
    private void pairDialog(){EditText input=new EditText(this);input.setHint("SN1:…");input.setMaxLines(4);new NearPanel().setTitle("Trust a device").setMessage("Paste a device card obtained directly from the other device. Verify its fingerprint independently before trusting it. Both devices must add each other.").setView(input).setNegativeButton("Cancel",null).setPositiveButton("Trust",(a,b)->{String v=input.getText().toString();perform(()->{JSONObject j=obj("pair");j.put("card",v);peer=request(j).getString("peer");return "Trusted device added";});}).show();}
    private long selectedBytes(){long total=0;for(JSONObject o:selected)total+=SelectionImport.size(o);return total;}
    private void releaseSelection(JSONObject item){if(item.has("uri"))for(JSONObject other:selected)if(other!=item&&SelectionImport.grant(item).equals(SelectionImport.grant(other)))return;SelectionImport.release(this,item);}
    private JSONArray transferSelection(List<File> temporary,List<android.os.ParcelFileDescriptor> handles)throws Exception{return SelectionImport.materialize(this,selected,temporary,handles);}
    private void closeTransferSources(List<File> temporary,List<android.os.ParcelFileDescriptor> handles){for(android.os.ParcelFileDescriptor h:handles)try{h.close();}catch(Exception ignored){}for(File f:temporary)f.delete();}
    private void clearSentSelection()throws IOException{ArrayList<JSONObject> old=new ArrayList<>(selected);selected.clear();try{persistSelection();}catch(IOException e){selected.addAll(old);throw e;}for(JSONObject f:old)SelectionImport.release(this,f);}

    private String commitExtras(ArrayList<JSONObject> added)throws Exception{
        selected.addAll(added);try{persistSelection();}catch(IOException e){selected.removeAll(added);for(JSONObject item:added)releaseSelection(item);throw e;}return selected.size()+" files selected";
    }
    private void pickFolder(){
        if(busy||pickerOpen||offerDialog)return;pickerOpen=true;Intent i=new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION|Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
        try{startActivityForResult(i,4);}catch(Exception e){pickerOpen=false;message="Cannot open folder picker";render();}
    }
    private void pasteSelection(){
        if(busy||pickerOpen||offerDialog)return;
        ClipboardManager cm=(ClipboardManager)getSystemService(CLIPBOARD_SERVICE);ClipData clip=cm==null?null:cm.getPrimaryClip();
        if(clip==null||clip.getItemCount()==0){message="Clipboard is empty";render();return;}
        ArrayList<Uri> uris=new ArrayList<>();StringBuilder value=new StringBuilder();
        for(int i=0;i<clip.getItemCount();i++){ClipData.Item item=clip.getItemAt(i);if(item.getUri()!=null)uris.add(item.getUri());else if(item.getText()!=null){if(value.length()>0)value.append("\n");value.append(item.getText());}}
        if(!uris.isEmpty()&&value.length()>0){message="Clipboard contains mixed items; use Files or Text";render();return;}
        if(!uris.isEmpty()){perform(()->commitExtras(SelectionImport.stage(this,uris,selected.size(),selectedBytes())));return;}
        final String v=value.toString();perform(()->{byte[] data=v.getBytes(java.nio.charset.StandardCharsets.UTF_8);if(data.length==0||data.length>1024*1024||selected.size()>=32)throw new IOException("Paste text up to 1 MiB, maximum 32 files");File f=File.createTempFile("text-",".txt",getCacheDir());try{try(FileOutputStream out=new FileOutputStream(f)){out.write(data);}ArrayList<JSONObject> added=new ArrayList<>();added.add(new JSONObject().put("path",f.getAbsolutePath()).put("name","Text-"+System.currentTimeMillis()+".txt"));return commitExtras(added);}catch(Exception e){f.delete();throw e;}});
    }
    private void showApps(){
        if(busy||pickerOpen||offerDialog)return;offerDialog=true;
        previews.execute(()->{try{List<SelectionExtras.App> apps=SelectionExtras.apps(this);runOnUiThread(()->{if(destroyed||!foreground){finishDialog(null);return;}appPicker(apps);});}catch(Exception e){runOnUiThread(()->{finishDialog(null);message="Cannot list applications";render();});}});
    }
    private void appPicker(List<SelectionExtras.App> apps){
        LinearLayout content=stack();EditText search=new EditText(this);search.setHint("Search apps");search.setSingleLine(true);add(content,search,0);
        TextView count=text("",12,muted,false);add(content,count,8);LinearLayout rows=stack();add(content,rows,4);
        LinkedHashMap<String,SelectionExtras.App> chosen=new LinkedHashMap<>();final boolean[] confirmed={false};
        Runnable update=()->{
            rows.removeAllViews();String q=search.getText().toString().trim().toLowerCase(Locale.ROOT);int matches=0;
            for(SelectionExtras.App app:apps){if(!app.label.toLowerCase(Locale.ROOT).contains(q)&&!app.id.toLowerCase(Locale.ROOT).contains(q))continue;matches++;
                LinearLayout row=new LinearLayout(this);row.setGravity(android.view.Gravity.CENTER_VERTICAL);row.setPadding(0,dp(6),0,dp(6));
                ImageView icon=new ImageView(this);try{icon.setImageDrawable(getPackageManager().getApplicationIcon(app.id));}catch(Exception ignored){}row.addView(icon,new LinearLayout.LayoutParams(dp(42),dp(42)));
                LinearLayout labels=stack();LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(0,-2,1);lp.leftMargin=dp(10);row.addView(labels,lp);add(labels,text(app.label,14,fg,true),0);add(labels,text(android.text.format.Formatter.formatFileSize(this,app.size)+" · "+app.version+(app.split?" · Split bundle":""),11,muted,false),3);TextView id=text(app.id,10,muted,false);id.setMaxLines(1);id.setEllipsize(android.text.TextUtils.TruncateAt.END);add(labels,id,2);
                CheckBox check=new CheckBox(this);check.setButtonTintList(android.content.res.ColorStateList.valueOf(accent));check.setContentDescription("Select "+app.label);check.setChecked(chosen.containsKey(app.id));row.addView(check);check.setOnCheckedChangeListener((v,on)->{if(on&&chosen.size()+selected.size()>=32){check.setChecked(false);return;}if(on)chosen.put(app.id,app);else chosen.remove(app.id);count.setText(chosen.size()+" selected");});row.setOnClickListener(v->check.setChecked(!check.isChecked()));add(rows,row,1);
            }count.setText(matches+" apps · "+chosen.size()+" selected");
        };
        search.addTextChangedListener(new android.text.TextWatcher(){public void beforeTextChanged(CharSequence s,int a,int c,int f){}public void onTextChanged(CharSequence s,int a,int b,int c){update.run();}public void afterTextChanged(android.text.Editable e){}});
        update.run();new NearPanel().setTitle("Apps").setView(content).setNegativeButton("Cancel",null).setPositiveButton("Add selected",(d,w)->confirmed[0]=true).setOnDismissListener(d->finishDialog(()->{if(confirmed[0]&&!chosen.isEmpty())perform(()->commitExtras(SelectionExtras.stageApps(this,new ArrayList<>(chosen.values()),selected.size(),selectedBytes())));})).show();
    }
    private void pickMedia(){
        if(busy||pickerOpen)return;if(selected.size()>=32){message="Maximum 32 files";render();return;}
        if(android.os.Build.VERSION.SDK_INT>=33){
            Intent intent=new Intent(android.provider.MediaStore.ACTION_PICK_IMAGES);
            int count=Math.min(32-selected.size(),android.provider.MediaStore.getPickImagesMaxLimit());
            if(count>1)intent.putExtra(android.provider.MediaStore.EXTRA_PICK_IMAGES_MAX,count);
            intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION|Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
            pickerOpen=true;saveForm();try{startActivityForResult(intent,1);return;}catch(android.content.ActivityNotFoundException|SecurityException e){pickerOpen=false;}
        }
        pick("image/*","video/*");
    }
    private void pick(String... types){if(busy||pickerOpen)return;pickerOpen=true;saveForm();Intent i=new Intent(Intent.ACTION_OPEN_DOCUMENT);i.addCategory(Intent.CATEGORY_OPENABLE);i.setType(types.length==1?types[0]:"*/*");if(types.length>1)i.putExtra(Intent.EXTRA_MIME_TYPES,types);i.putExtra(Intent.EXTRA_ALLOW_MULTIPLE,true);i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION|Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);try{startActivityForResult(i,1);}catch(Exception e){pickerOpen=false;message="Cannot open file picker: "+e.getMessage();render();}}
    private void addText(){if(busy||pickerOpen||offerDialog)return;offerDialog=true;EditText t=new EditText(this);t.setHint("Text or link");t.setInputType(android.text.InputType.TYPE_CLASS_TEXT|android.text.InputType.TYPE_TEXT_FLAG_MULTI_LINE);LinearLayout input=stack();input.setPadding(dp(16),dp(4),dp(16),0);add(input,t,0);add(input,button("Paste clipboard",false,()->{try{ClipboardManager cm=(ClipboardManager)getSystemService(CLIPBOARD_SERVICE);ClipData data=cm==null?null:cm.getPrimaryClip();CharSequence value=data==null||data.getItemCount()==0?null:data.getItemAt(0).getText();if(value==null){t.setError("Clipboard does not contain text");return;}if(value.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8).length>1024*1024){t.setError("Clipboard text exceeds 1 MiB");return;}t.setText(value);}catch(Exception e){t.setError("Clipboard unavailable");}}),4);new NearPanel().setTitle("Add text").setView(input).setNegativeButton("Cancel",null).setPositiveButton("Add",(a,b)->{String s=t.getText().toString();perform(()->{if(selected.size()>=32)throw new IOException("Maximum 32 files");if(s.isEmpty()||s.getBytes(java.nio.charset.StandardCharsets.UTF_8).length>1024*1024)throw new IOException("Enter text up to 1 MiB");File f=File.createTempFile("text-",".txt",getCacheDir());try(FileOutputStream out=new FileOutputStream(f)){out.write(s.getBytes(java.nio.charset.StandardCharsets.UTF_8));}JSONObject j=new JSONObject();j.put("path",f.getAbsolutePath());j.put("name","Text-"+System.currentTimeMillis()+".txt");selected.add(j);persistSelection();return "Text added";});}).setOnDismissListener(d->finishDialog(null)).show();}
    private String name(Uri uri){try(Cursor c=getContentResolver().query(uri,new String[]{OpenableColumns.DISPLAY_NAME},null,null,null)){if(c!=null&&c.moveToFirst()&&!c.isNull(0))return c.getString(0);}catch(Exception ignored){}return "File-"+System.currentTimeMillis();}
    @Override protected void onActivityResult(int code,int result,Intent data){super.onActivityResult(code,result,data);pickerOpen=false;
        if(code==6){AccentEditor editor=activeAccentEditor;if(editor!=null&&result==RESULT_OK&&data!=null&&data.getData()!=null){
            Uri uri=data.getData();previews.execute(()->{android.graphics.Bitmap bmp=null;try{
                android.graphics.BitmapFactory.Options o=new android.graphics.BitmapFactory.Options();o.inJustDecodeBounds=true;
                try(InputStream stream=getContentResolver().openInputStream(uri)){android.graphics.BitmapFactory.decodeStream(stream,null,o);}
                if(o.outWidth<=0||o.outHeight<=0)throw new IOException("Invalid image");o.inSampleSize=1;while((long)o.outWidth/o.inSampleSize*(o.outHeight/o.inSampleSize)>1000000L)o.inSampleSize*=2;o.inJustDecodeBounds=false;
                try(InputStream stream=getContentResolver().openInputStream(uri)){bmp=android.graphics.BitmapFactory.decodeStream(stream,null,o);}
                if(bmp==null)throw new IOException("Could not decode image");final android.graphics.Bitmap image=bmp;runOnUiThread(()->{if(activeAccentEditor==editor&&!destroyed)editor.showImage(image);else image.recycle();});
            }catch(Exception ex){if(bmp!=null)bmp.recycle();runOnUiThread(()->{if(activeAccentEditor==editor)editor.imageError("Could not read this image");});}});
        }return;}
        if(result!=RESULT_OK||data==null){refreshNearby(true);return;}
        if(code==5&&data.getData()!=null){try{sharedInbox.setDestination(data.getData(),data.getFlags());message="Receive folder updated";}catch(Exception ex){message="Receive folder: "+ex.getMessage();}render();return;}
        if(code==4&&data.getData()!=null){Uri tree=data.getData();queuePicker(()->{if(selected.size()>=32)throw new IOException("Maximum 32 files");int[] skipped={0};String selectionResult=commitExtras(SelectionImport.folderReferences(this,tree,selected.size(),selectedBytes(),skipped));return selectionResult+(skipped[0]>0?" · "+skipped[0]+" hidden or temporary entries skipped":"");});return;}
        if(code==3){
              try{JSONObject device=new JSONObject(data.getStringExtra("device"));tab="Send";render();acceptQrDevice(device);updateStatus();populateDevices();refreshNearby(false);}
              catch(Exception ex){message="Invalid connection response";render();}return;
          }
        if(code==1){ArrayList<Uri> uris=new ArrayList<>();if(data.getClipData()!=null){for(int i=0;i<data.getClipData().getItemCount();i++)uris.add(data.getClipData().getItemAt(i).getUri());}else if(data.getData()!=null)uris.add(data.getData());queuePicker(()->{
            long start=android.os.SystemClock.elapsedRealtime();ArrayList<JSONObject> added=SelectionImport.references(this,uris,selected.size(),selectedBytes());String selectionResult=commitExtras(added);
            android.util.Log.i("SendNear","Selection metadata: "+added.size()+" item(s) in "+(android.os.SystemClock.elapsedRealtime()-start)+" ms");return selectionResult;
        });}
        if(code==2&&export!=null&&data.getData()!=null){File source=export;Uri target=data.getData();queuePicker(()->{try(InputStream in=new FileInputStream(source);OutputStream out=getContentResolver().openOutputStream(target,"w")){if(out==null)throw new IOException("Cannot open destination");byte[] b=new byte[65536];int n;while((n=in.read(b))!=-1)out.write(b,0,n);}return "Copy saved";});}
    }
    private void transfer(boolean send){saveForm();boolean manual=advanced;String target=endpoint;boolean isListener=listener;if(manual&&target.isEmpty()){message="Enter an address or choose an automatic connection.";render();return;}Runnable start=()->perform(()->{JSONObject j=obj(send?"send":"receive");String dest=target;boolean host=isListener;if(!manual){host=!send;if(host){JSONArray a=request(obj("local_addresses")).getJSONArray("addresses");if(a.length()!=1)throw new IOException("Choose a local address in Connection options.");dest=a.getString(0)+":45842";}else{JSONObject q=obj("discover");q.put("role","send");JSONArray a=request(q).getJSONArray("addresses");if(a.length()==0)throw new IOException("Start receiving on your trusted device, then try again.");dest=a.getString(0);}}j.put("address",dest);j.put("listen",host);ArrayList<File> temporary=new ArrayList<>();ArrayList<android.os.ParcelFileDescriptor> handles=new ArrayList<>();try{if(send)j.put("files",transferSelection(temporary,handles));JSONObject r=request(j);if(send)clearSentSelection();return r.optString("message")+" · "+r.optInt("count")+" files";}finally{closeTransferSources(temporary,handles);}});if(send)start.run();else new NearPanel().setTitle("Receive from trusted device?").setMessage("Accept one batch of up to 32 files from your paired device. Files remain private until you save a copy.").setNegativeButton("Cancel",null).setPositiveButton("Receive",(a,b)->start.run()).show();}
    @Override protected void onDestroy(){cancelNavigationMotion();cachedSettings=null;cachedSendChoices=null;thumbnailCache.evictAll();destroyed=true;foreground=false;stopVisibility();visibilityWorker.shutdown();inboxWorker.shutdownNow();discoveryWorker.shutdownNow();legacyOfferWorker.shutdownNow();probeWorker.shutdownNow();historyWorker.shutdownNow();previews.shutdownNow();super.onDestroy();}
}
