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
    private final ExecutorService worker=Executors.newSingleThreadExecutor();
    private final ArrayList<JSONObject> selected=new ArrayList<>();
    private LinearLayout body,bar,root;
    private TextView subtitle,status;
    private int bg,fg,muted,panel,line,accent,accentInk,accentSoft,sunken;
    private Typeface bodyFont,displayFont,monoFont;
    private final LinkedHashMap<String,JSONObject> observedDevices=new LinkedHashMap<>();
    private boolean historyTab=true;
    private boolean showIdentityDetails;
    private volatile boolean presenceReady;
    private boolean busy=false;
    private ProgressBar transferBar;
    private TextView transferDetail;
    private final Runnable progressTick=new Runnable(){public void run(){if(!foreground)return;if(busy&&transferBar!=null){try{long[] p=Engine.progress();if(p!=null&&p[0]>0){boolean known=p[0]>=3&&p[2]>0;transferBar.setIndeterminate(!known);if(known)transferBar.setProgress((int)(1000*p[1]/p[2]),android.animation.ValueAnimator.areAnimatorsEnabled());transferDetail.setText(p[0]==1?"Awaiting connection / acceptance":p[0]==2?"Preparing and authenticating":p[0]==4?"Connected · verifying file":"Connected · "+android.text.format.Formatter.formatFileSize(MainActivity.this,p[1])+" / "+android.text.format.Formatter.formatFileSize(MainActivity.this,p[2]));}}catch(LinkageError ignored){}}discoveryHandler.postDelayed(this,250);}};
    private String tab="Send",card="",fingerprint="",peer="";
    private EditText address;
    private Switch listen;
    private String endpoint="";
    private boolean listener=false, advanced=false;
    private JSONArray candidates=new JSONArray(), nearby=new JSONArray();
    private volatile boolean foreground=false, visible=true;
    private boolean scanning=false, offerDialog=false;
    private final LinkedHashSet<String> seenOffers=new LinkedHashSet<>();
    private final Object visibilityGate=new Object();
    private final ExecutorService visibilityWorker=Executors.newSingleThreadExecutor();
    private android.net.wifi.WifiManager.MulticastLock visibilityMulticast;
    private LinearLayout deviceRows;
    private TextView nearbyCountLabel;
    private final android.os.Handler discoveryHandler=new android.os.Handler(android.os.Looper.getMainLooper());
    private final Runnable discoverTick=new Runnable(){public void run(){if(!foreground)return;if(!busy&&!offerDialog&&!pickerOpen){if(fingerprint.isEmpty())refreshIdentity();else refreshNearby(false);}discoveryHandler.postDelayed(this,3000);}};
    private File export;
    private File appRoot;
    private SharedInbox sharedInbox;
    private boolean pickerOpen=false;
    private final ArrayDeque<Work> pendingPicker=new ArrayDeque<>();
    private static final long MAX=64L*1024*1024*1024,TOTAL=MAX;
    private Typeface loadFont(String n){try{return Typeface.createFromAsset(getAssets(),"fonts/"+n);}catch(Exception e){return Typeface.DEFAULT;}}
    private int dp(float n){return Math.round(n*getResources().getDisplayMetrics().density);}
    private TextView text(String s,int size,int color,boolean bold){TextView v=new TextView(this);v.setText(s);v.setTextSize(size);v.setTextColor(color);v.setTypeface(bodyFont==null?Typeface.DEFAULT:bodyFont,bold?Typeface.BOLD:Typeface.NORMAL);return v;}
    private GradientDrawable shape(int c,int radius,boolean outline){GradientDrawable d=new GradientDrawable();d.setColor(c);d.setCornerRadius(dp(radius));if(outline)d.setStroke(dp(1),line);return d;}
    private LinearLayout stack(){LinearLayout l=new LinearLayout(this);l.setOrientation(1);return l;}
    private void add(LinearLayout p,View v,int top){LinearLayout.LayoutParams q=new LinearLayout.LayoutParams(-1,-2);q.topMargin=dp(top);p.addView(v,q);}
    private Button button(String label,boolean primary,Runnable r){Button b=new Button(this);b.setAllCaps(false);b.setText(label);b.setTextSize(13);b.setTypeface(bodyFont,Typeface.NORMAL);b.setMinHeight(dp(46));b.setTextColor(new android.content.res.ColorStateList(new int[][]{new int[]{-android.R.attr.state_enabled},new int[]{}},new int[]{muted,primary?accentInk:fg}));b.setStateListAnimator(null);b.setElevation(0);b.setBackground(new android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(0x24808080),shape(primary?accent:panel,8,!primary),null));b.setOnClickListener(v->r.run());b.setEnabled(!busy);return b;}
    private void title(String a,String b){add(body,text(a,24,fg,true),0);add(body,text(b,13,muted,false),5);}
    private LinearLayout box(){LinearLayout l=stack();l.setPadding(dp(16),dp(14),dp(16),dp(14));l.setBackground(shape(panel,10,true));return l;}
    private void section(String s){TextView label=text(s,10,muted,true);label.setTypeface(displayFont,Typeface.BOLD);label.setLetterSpacing(.16f);add(body,label,18);}
    private void saveForm(){if(address!=null){endpoint=address.getText().toString().trim();listener=listen.isChecked();getPreferences(0).edit().putString("endpoint",endpoint).putBoolean("listen",listener).apply();}address=null;listen=null;}
    private JSONObject obj(String op){JSONObject j=new JSONObject();try{j.put("op",op);}catch(Exception e){throw new RuntimeException(e);}return j;}
    private JSONObject request(JSONObject req)throws Exception{
        android.net.wifi.WifiManager.MulticastLock lock=null;
        try{
            if("discover".equals(req.optString("op"))||"nearby".equals(req.optString("op"))||"presence_start".equals(req.optString("op"))||req.optString("op").startsWith("offer_")||req.optBoolean("listen")){
                android.net.wifi.WifiManager wifi=(android.net.wifi.WifiManager)getApplicationContext().getSystemService(WIFI_SERVICE);
                if(wifi!=null){lock=wifi.createMulticastLock("SendNear-discovery");lock.setReferenceCounted(false);lock.acquire();}
            }
            String raw=Engine.requestNative(appRoot.getAbsolutePath(),req.toString());JSONObject result=new JSONObject(raw);
            if(!result.optBoolean("ok"))throw new IOException(result.optString("error","Operation failed"));return result.getJSONObject("data");
        }finally{if(lock!=null&&lock.isHeld())lock.release();}
    }
    @Override public void onCreate(Bundle s){int mode=getPreferences(0).getInt("theme_mode",0);boolean dark=mode==2||(mode==0&&(getResources().getConfiguration().uiMode&Configuration.UI_MODE_NIGHT_MASK)==Configuration.UI_MODE_NIGHT_YES);setTheme(dark?android.R.style.Theme_Material_NoActionBar:android.R.style.Theme_Material_Light_NoActionBar);super.onCreate(s);bodyFont=loadFont("IBMPlexSans.ttf");displayFont=loadFont("SpaceGrotesk.ttf");monoFont=loadFont("IBMPlexMono.ttf");appRoot=new File(getFilesDir(),"app");appRoot.mkdirs();sharedInbox=new SharedInbox(this,appRoot);restoreSelection();
        bg=Color.parseColor(dark?"#131311":"#F2F0EA");fg=Color.parseColor(dark?"#F3F0E9":"#1A1917");muted=Color.parseColor(dark?"#A49D91":"#5B564D");panel=Color.parseColor(dark?"#1B1A17":"#FAF9F5");line=Color.parseColor(dark?"#2E2C27":"#DCD7CC");accent=Color.parseColor(dark?"#FF7A45":"#C0451D");accentInk=Color.parseColor(dark?"#24110A":"#FFF7F3");accentSoft=Color.parseColor(dark?"#2C1D15":"#F2E0D6");sunken=Color.parseColor(dark?"#201F1B":"#E8E5DD");
        getWindow().setStatusBarColor(bg);getWindow().setNavigationBarColor(bg);getWindow().getDecorView().setSystemUiVisibility(dark?0:View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR|View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR);
        endpoint=getPreferences(0).getString("endpoint","");listener=getPreferences(0).getBoolean("listen",false);visible=getPreferences(0).getBoolean("visible",true);render();
    }
    @Override protected void onStart(){super.onStart();foreground=true;if(fingerprint.isEmpty()&&!busy&&!pickerOpen)refreshIdentity();discoveryHandler.removeCallbacks(discoverTick);discoveryHandler.postDelayed(discoverTick,1500);discoveryHandler.removeCallbacks(progressTick);discoveryHandler.post(progressTick);}
    @Override protected void onStop(){foreground=false;discoveryHandler.removeCallbacks(discoverTick);discoveryHandler.removeCallbacks(progressTick);stopVisibility();super.onStop();}
    private void stopVisibility(){visibilityWorker.execute(()->{synchronized(visibilityGate){if(!foreground||!visible){presenceReady=false;try{Engine.stopPresence();}finally{if(visibilityMulticast!=null&&visibilityMulticast.isHeld())visibilityMulticast.release();visibilityMulticast=null;}}}});}
    private void startVisibility()throws Exception{synchronized(visibilityGate){if(!foreground||!visible)return;android.net.wifi.WifiManager wifi=(android.net.wifi.WifiManager)getApplicationContext().getSystemService(WIFI_SERVICE);if(visibilityMulticast==null&&wifi!=null){visibilityMulticast=wifi.createMulticastLock("SendNear-visible");visibilityMulticast.setReferenceCounted(false);visibilityMulticast.acquire();}try{JSONObject p=obj("presence_start");p.put("name",deviceName());request(p);presenceReady=true;}catch(Exception e){presenceReady=false;if(visibilityMulticast!=null&&visibilityMulticast.isHeld())visibilityMulticast.release();visibilityMulticast=null;throw e;}}}
    private volatile String alias="SendNear phone";
    private String deviceName(){return alias;}
    private void renameDevice(){
        if(busy||pickerOpen||offerDialog)return;offerDialog=true;
        EditText field=new EditText(this);field.setSingleLine(true);field.setText(alias);field.setSelectAllOnFocus(true);
        new AlertDialog.Builder(this).setTitle("Device name").setView(field).setNegativeButton("Cancel",null).setPositiveButton("Save",(d,b)->{
            String n=field.getText().toString().trim();if(!validAlias(n)){message="Use 1–48 letters, numbers, spaces or hyphens.";render();return;}
            alias=n;getPreferences(0).edit().putString("device_alias",n).apply();refreshIdentity();
        }).setOnDismissListener(d->offerDialog=false).show();
    }
    private boolean validAlias(String s){return s.matches("[\\p{L}\\p{N}][\\p{L}\\p{N} -]{0,47}")&&s.getBytes(java.nio.charset.StandardCharsets.UTF_8).length<=64;}
    private LinearLayout deviceCard(String name,String detail,boolean phone,Runnable action){
        LinearLayout card=new LinearLayout(this);card.setGravity(android.view.Gravity.CENTER_VERTICAL);card.setPadding(dp(12),dp(10),dp(12),dp(10));card.setBackground(new android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(0x22808080),shape(detail.startsWith("Selected")?accentSoft:panel,0,false),null));
        DeviceGlyph glyph=new DeviceGlyph(this,phone,fg);card.addView(glyph,new LinearLayout.LayoutParams(dp(44),dp(44)));
        LinearLayout copy=stack();LinearLayout.LayoutParams cp=new LinearLayout.LayoutParams(0,-2,1);cp.leftMargin=dp(12);card.addView(copy,cp);add(copy,text(name,15,fg,true),0);LinearLayout state=new LinearLayout(this);state.setGravity(android.view.Gravity.CENTER_VERTICAL);View dot=new View(this);dot.setBackground(shape(detail.startsWith("Not detected")?muted:detail.contains("nearby")||detail.startsWith("Nearby")?accent:muted,4,false));LinearLayout.LayoutParams dotParams=new LinearLayout.LayoutParams(dp(6),dp(6));dotParams.rightMargin=dp(5);state.addView(dot,dotParams);state.addView(text(detail,11,muted,false));add(copy,state,3);
        if(action!=null){TextView arrow=text("›",24,muted,false);card.addView(arrow);card.setClickable(!busy);card.setFocusable(true);card.setContentDescription(name+", "+detail);card.setOnClickListener(v->action.run());}return card;
    }
    private void refreshIdentity(){perform(()->{JSONObject r=request(obj("identity"));card=r.getString("card");fingerprint=r.getString("fingerprint");alias=getPreferences(0).getString("device_alias",r.optString("alias","SendNear phone"));peer=r.isNull("peer")?"":r.optString("peer");startVisibility();nearby=request(obj("nearby")).getJSONArray("devices");return visible?"Visible to nearby SendNear devices":"Hidden from nearby devices";});}
    private void refreshNearby(boolean explicit){
        if(busy||!foreground||pickerOpen||offerDialog)return;if(scanning){if(explicit){message="Scanning nearby devices…";status.setText(message);}return;}scanning=true;
        if(explicit&&deviceRows!=null)populateDevices();
        worker.execute(()->{JSONArray found=null,offers=null;try{startVisibility();if(visible)offers=request(obj("offer_list")).getJSONArray("offers");found=request(obj("nearby")).getJSONArray("devices");}catch(Exception error){final String detail=error.getMessage();runOnUiThread(()->{if(!busy&&foreground&&!isDestroyed()){message="Discovery error: "+detail;status.setText(message);}});}
            final JSONArray result=found,incoming=offers;runOnUiThread(()->{scanning=false;if(!foreground||isDestroyed())return;boolean changed=result!=null&&!result.toString().equals(nearby.toString());if(result!=null)nearby=result;if(!busy&&deviceRows!=null&&(changed||explicit||nearby.length()==0))populateDevices();if(!busy&&result!=null&&(message.equals("Scanning nearby devices…")||message.equals("Error: engine busy")||message.equals("Discovery error: engine busy"))){message=nearby.length()==0?"No devices found":"Nearby devices updated";status.setText(message);}if(!busy&&!offerDialog&&!pickerOpen&&incoming!=null)showOffer(incoming);});});
    }
    private void populateDevices(){
        if(deviceRows==null)return;
        if(nearbyCountLabel!=null)nearbyCountLabel.setText("SEND TO · "+nearby.length()+" NEARBY");deviceRows.removeAllViews();if(manualDevice!=null)observedDevices.put(manualDevice.optString("id"),manualDevice);for(int i=0;i<nearby.length();i++){JSONObject dev=nearby.optJSONObject(i);if(dev!=null)observedDevices.put(dev.optString("id"),dev);}while(observedDevices.size()>32)observedDevices.remove(observedDevices.keySet().iterator().next());
        for(JSONObject dev:observedDevices.values()){
            boolean online=false;for(int i=0;i<nearby.length();i++){JSONObject n=nearby.optJSONObject(i);if(n!=null&&n.optString("id").equals(dev.optString("id")))online=true;}
            final boolean manual=manualDevice!=null&&manualDevice.optString("id").equals(dev.optString("id"));final boolean available=online||manual;
            String detail=!online?(manual?"Manual route · verify on send":"Not detected"):dev.optString("id").equals(selectedDeviceId)?"Selected · nearby":!selected.isEmpty()&&tab.equals("Send")?"Nearby · tap to send":"Nearby · approval required";
            LinearLayout row=deviceCard(dev.optString("name"),detail,"phone".equals(dev.optString("platform")),available?()->{if(busy||offerDialog||pickerOpen)return;selectedDeviceId=dev.optString("id");if(!selected.isEmpty()&&tab.equals("Send"))chooseDevice(dev);else populateDevices();}:null);
            if(!available)row.setAlpha(.5f);add(deviceRows,row,0);
        }
        if(observedDevices.isEmpty()){LinearLayout empty=stack();empty.setPadding(dp(16),dp(16),dp(16),dp(16));add(empty,text(scanning?"Searching the local network…":"No devices nearby",14,fg,true),0);add(empty,text("Open SendNear on the other device on the same network.",12,muted,false),5);add(deviceRows,empty,0);}
        Button refresh=button("Scan again",false,()->refreshNearby(true));refresh.setEnabled(!busy);add(deviceRows,refresh,6);updateDestination();
    }
    private void showOffer(JSONArray offers){
        for(int i=0;i<offers.length();i++){
            final JSONObject offer=offers.optJSONObject(i);if(offer==null)continue;
            String id=offer.optString("session");if(seenOffers.contains(id))continue;
            if(seenOffers.size()>=64)seenOffers.remove(seenOffers.iterator().next());seenOffers.add(id);
            offerDialog=true;
            new AlertDialog.Builder(this).setTitle("Receive from "+offer.optString("name")+"?")
                .setMessage(offer.optInt("count")+" file(s) · "+android.text.format.Formatter.formatFileSize(this,offer.optLong("bytes"))+"\n\nCheck that the sender displays the same security code:\n"+offer.optString("code"))
                .setNegativeButton("Decline",(a,b)->{}).setPositiveButton("Accept",(a,b)->{if(!foreground)return;perform(()->{long bytes=offer.optLong("bytes",-1);if(bytes<0||bytes>Math.max(0,(appRoot.getUsableSpace()-128L*1024*1024)/2))throw new IOException("Not enough free space to receive and safely publish this batch");JSONObject q=obj("offer_accept");q.put("offer",offer);JSONObject result=request(q);return sharedInbox.publishBatch(result);});})
                .setOnDismissListener(a->offerDialog=false).show();return;
        }
    }
    private void chooseDevice(JSONObject device){
        if(busy||offerDialog)return;
        if(selected.isEmpty()){message="Choose files first.";render();return;}
        final String name=device.optString("name");
        perform(()->{JSONObject q=obj("offer_prepare");q.put("card",device.getString("card"));q.put("files",new JSONArray(selected));JSONObject prepared=request(q);
            runOnUiThread(()->{if(!isDestroyed()&&busy){message="Waiting for "+name+" to accept.\nSecurity code: "+prepared.optString("code");status.setText(message);}});
            JSONObject send=obj("offer_send");send.put("card",device.getString("card"));send.put("address",device.getJSONArray("addresses").getString(0));send.put("name",deviceName());send.put("session",prepared.getString("session"));send.put("files",new JSONArray(selected));send.put("direct",device.optBoolean("control",false));
            JSONObject r=request(send);for(JSONObject f:selected)new File(f.optString("path")).delete();selected.clear();persistSelection();return "Sent "+r.optInt("count")+" file(s) · verified";
        });
    }
    private void legacyChooseDevice(JSONObject device){if(busy)return;String id=device.optString("id"),name=device.optString("name"),publicCard=device.optString("card");
        if(id.equals(peer)){message="Selected "+name;if(tab.equals("Send")&&!selected.isEmpty())transfer(true);else render();return;}
        if(!peer.isEmpty()){new AlertDialog.Builder(this).setTitle("Another device is already trusted").setMessage("Forget your existing device in Settings before pairing a different one.").setPositiveButton("OK",null).show();return;}
        new AlertDialog.Builder(this).setTitle("Verify "+name).setMessage("On the other device, open Settings and check that its identity matches exactly:\n\n"+id+"\n\nThen select this phone on that device and verify its identity too. Never trust a name alone.").setNegativeButton("Cancel",null).setPositiveButton("Trust device",(a,b)->perform(()->{JSONObject j=obj("pair");j.put("card",publicCard);peer=request(j).getString("peer");return name+" trusted. Confirm this phone on the other device too.";})).show();
    }
    private interface Work{String run()throws Exception;}
    private String message="";
    private void perform(Work work){if(busy)return;saveForm();busy=true;message="Working…";render();worker.execute(()->{String result;try{result=work.run();}catch(Exception|LinkageError e){result="Error: "+(e.getMessage()==null?e.getClass().getSimpleName():e.getMessage());}final String done=result;runOnUiThread(()->{if(isDestroyed())return;busy=false;message=done;render();drainPicker();});});}
    private void drainPicker(){if(!busy&&!pendingPicker.isEmpty())perform(pendingPicker.removeFirst());}
    private void queuePicker(Work work){pendingPicker.addLast(work);drainPicker();}
    private void persistSelection()throws IOException{if(!getPreferences(0).edit().putString("selection",new JSONArray(selected).toString()).commit())throw new IOException("Cannot preserve selection");}
    private void restoreSelection(){try{JSONArray a=new JSONArray(getPreferences(0).getString("selection","[]"));for(int i=0;i<a.length()&&i<32;i++){JSONObject f=a.getJSONObject(i);File path=new File(f.getString("path")).getCanonicalFile();if(path.isFile()&&getCacheDir().getCanonicalFile().equals(path.getParentFile())&&path.getName().matches("(send-|text-).*"))selected.add(f);}}catch(Exception ignored){}}
    private void render(){address=null;listen=null;deviceRows=null;nearbyCountLabel=null;destinationAction=null;root=stack();root.setBackgroundColor(bg);root.setPadding(0,0,0,0);setContentView(root);
        LinearLayout top=new LinearLayout(this);top.setGravity(android.view.Gravity.CENTER_VERTICAL);top.setPadding(dp(12),0,dp(8),0);
        if(tab.equals("Send")){
            ImageView logo=new ImageView(this);logo.setContentDescription("SendNear");logo.setScaleType(ImageView.ScaleType.FIT_CENTER);
            logo.setImageResource(getResources().getIdentifier(bg==Color.parseColor("#131311")?"sendnear_lockup_light":"sendnear_lockup_dark","drawable",getPackageName()));
            top.addView(logo,new LinearLayout.LayoutParams(dp(112),dp(28)));
        }else{TextView title=text(tab.equals("History")?"Activity":tab,17,fg,true);title.setTypeface(displayFont,Typeface.BOLD);top.addView(title);}
        top.addView(new View(this),new LinearLayout.LayoutParams(0,1,1));
        if(tab.equals("Send")){top.addView(iconAction("refresh","Scan for devices",()->refreshNearby(true)));top.addView(iconAction("qr","Scan a pairing code",this::pairSheet));}
        top.addView(iconAction("sun","Switch appearance",this::toggleAppearance));
        if(!tab.equals("Settings"))top.addView(iconAction("settings","Settings",()->{if(!busy){tab="Settings";render();enter(body);}}));
        root.addView(top,new LinearLayout.LayoutParams(-1,dp(56)));
        ScrollView scroll=new ScrollView(this);scroll.setFillViewport(true);root.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));body=stack();body.setPadding(dp(16),dp(2),dp(16),dp(16));scroll.addView(body);
        if(tab.equals("Send"))sendPage();else if(tab.equals("Receive"))receivePage();else if(tab.equals("History"))activityPage();else settingsPage();
        
        status=text(message,11,muted,false);status.setPadding(dp(16),dp(5),dp(16),dp(5));status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);add(root,status,0);
        transferBar=null;transferDetail=null;if(busy){transferBar=new ProgressBar(this,null,android.R.attr.progressBarStyleHorizontal);transferBar.setMax(1000);transferBar.setProgressTintList(android.content.res.ColorStateList.valueOf(accent));transferBar.setIndeterminateTintList(android.content.res.ColorStateList.valueOf(accent));transferBar.setIndeterminate(true);add(root,transferBar,3);transferDetail=text("Preparing…",11,muted,false);transferDetail.setTypeface(monoFont);transferDetail.setPadding(dp(16),0,dp(16),0);add(root,transferDetail,3);}
        View divider=new View(this);divider.setBackgroundColor(line);root.addView(divider,new LinearLayout.LayoutParams(-1,dp(1)));
        bar=new LinearLayout(this);bar.setBackgroundColor(panel);String[] tabs={"Send","Receive","History","Settings"},labels={"Send","Receive","Activity","Settings"},icons={"send","receive","history","settings"};
        for(int i=0;i<tabs.length;i++){final String t=tabs[i];boolean on=tab.equals(t);LinearLayout item=stack();item.setGravity(android.view.Gravity.CENTER);item.setBackground(new android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(0x24808080),shape(panel,0,false),null));android.widget.FrameLayout pill=new FrameLayout(this);pill.setBackground(shape(on?accentSoft:panel,13,false));UiGlyph glyph=new UiGlyph(this,icons[i],on?accent:muted);FrameLayout.LayoutParams gp=new FrameLayout.LayoutParams(dp(18),dp(18),17);pill.addView(glyph,gp);item.addView(pill,new LinearLayout.LayoutParams(dp(52),dp(26)));TextView label=text(labels[i],10,on?fg:muted,on);label.setGravity(17);item.addView(label);item.setSelected(on);item.setContentDescription(labels[i]);item.setClickable(!busy);item.setFocusable(true);item.setOnClickListener(v->{if(!busy){saveForm();tab=t;render();enter(body);}});bar.addView(item,new LinearLayout.LayoutParams(0,dp(58),1));}
        root.addView(bar,new LinearLayout.LayoutParams(-1,dp(58)));
    }
    private void connection(){nearbyCountLabel=text("SEND TO · "+nearby.length()+" NEARBY",10,muted,true);nearbyCountLabel.setLetterSpacing(.16f);nearbyCountLabel.setTypeface(displayFont,Typeface.BOLD);add(body,nearbyCountLabel,18);LinearLayout c=stack();c.setBackground(shape(panel,0,true));
        deviceRows=stack();add(c,deviceRows,0);populateDevices();
        if(!tab.equals("Settings")){add(body,c,8);return;}
        add(c,button(advanced?"Hide connection options":"Connection options",false,()->{saveForm();advanced=!advanced;render();}),10);
        if(!advanced){add(body,c,8);return;}
        add(c,button("Find nearby trusted device",false,()->findPeer()),8);
        add(c,button("Use my local address",false,()->localAddress()),8);
        if(candidates.length()>1){for(int i=0;i<candidates.length();i++){final String candidate=candidates.optString(i);add(c,button(candidate,false,()->{saveForm();endpoint=candidate;listener=false;render();}),6);}}
        add(c,text("Manual connection",12,muted,true),14);
        address=new EditText(this);address.setTextColor(fg);address.setHintTextColor(muted);address.setSingleLine(true);address.setText(endpoint);address.setHint("192.168.1.10:45842");address.setTextSize(15);add(c,address,10);
        listen=new Switch(this);listen.setText("Listen on this device");listen.setTextColor(fg);listen.setChecked(listener);listen.setEnabled(!busy);address.setEnabled(!busy);add(c,listen,8);
        add(c,text("Use this device’s IP when listening; use your peer’s IP when connecting. One device listens, the other connects.",12,muted,false),6);
        add(body,c,8);
    }
    private void findPeer(){perform(()->{JSONObject j=obj("discover");j.put("role",tab.equals("Receive")?"receive":"send");candidates=request(j).getJSONArray("addresses");if(candidates.length()==0)return "No matching listener found. Start the opposite transfer on your paired device, or use a manual address.";endpoint=candidates.getString(0);listener=false;return candidates.length()+" candidate address(es) found. Identity is verified when connecting.";});}
    private void localAddress(){perform(()->{JSONArray a=request(obj("local_addresses")).getJSONArray("addresses");if(a.length()==0)return "No local private IPv4 address found.";endpoint=a.getString(0)+":45842";listener=true;return "Listening address selected. Start the transfer, then find this device on the other app.";});}
    private String selectedDeviceId="";
    private JSONObject manualDevice;
    private Button destinationAction;
    private JSONObject destination(){for(int i=0;i<nearby.length();i++){JSONObject d=nearby.optJSONObject(i);if(d!=null&&d.optString("id").equals(selectedDeviceId))return d;}return manualDevice!=null&&manualDevice.optString("id").equals(selectedDeviceId)?manualDevice:null;}
    private void updateDestination(){if(destinationAction==null)return;JSONObject d=destination();destinationAction.setText(d==null?"Select a nearby device":"Send to "+d.optString("name"));destinationAction.setVisibility(d==null?View.GONE:View.VISIBLE);destinationAction.setEnabled(!busy&&!selected.isEmpty()&&d!=null);destinationAction.setAlpha(selected.isEmpty()?.45f:1f);}
    private void enter(View v){if(!android.animation.ValueAnimator.areAnimatorsEnabled())return;v.setAlpha(.55f);v.setTranslationY(dp(4));v.animate().alpha(1).translationY(0).setDuration(180).setInterpolator(new android.view.animation.DecelerateInterpolator()).start();}
    private View iconAction(String icon,String label,Runnable action){FrameLayout v=new FrameLayout(this);v.setLayoutParams(new LinearLayout.LayoutParams(dp(42),dp(48)));v.setBackground(new android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(0x24808080),shape(bg,7,false),null));UiGlyph glyph=new UiGlyph(this,icon,fg);v.addView(glyph,new FrameLayout.LayoutParams(dp(19),dp(19),17));v.setContentDescription(label);v.setFocusable(true);v.setClickable(!busy);v.setOnClickListener(w->{if(!busy)action.run();});return v;}
    private void toggleAppearance(){int mode=bg==Color.parseColor("#131311")?1:2;getPreferences(0).edit().putInt("theme_mode",mode).apply();recreate();}
    private View tile(String title,String icon,Runnable action){LinearLayout tile=stack();tile.setGravity(17);tile.setBackground(new android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(0x24808080),shape(panel,10,true),null));tile.addView(new UiGlyph(this,icon,fg),new LinearLayout.LayoutParams(dp(20),dp(20)));TextView label=text(title,11,fg,true);label.setGravity(17);add(tile,label,6);tile.setContentDescription(title);tile.setClickable(!busy);tile.setFocusable(true);tile.setOnClickListener(v->{if(!busy)action.run();});return tile;}
    private void sendPage(){
        LinearLayout choices=new LinearLayout(this);String[] names={"Files","Media","Text"},icons={"file","image","text"};Runnable[] actions={()->pick("*/*"),()->pick("image/*","video/*"),this::addText};
        for(int i=0;i<3;i++){View t=tile(names[i],icons[i],actions[i]);LinearLayout.LayoutParams q=new LinearLayout.LayoutParams(0,dp(68),1);if(i<2)q.rightMargin=dp(8);choices.addView(t,q);}add(body,choices,1);
        if(selected.isEmpty()){LinearLayout pick=stack();pick.setGravity(17);pick.setPadding(dp(20),dp(20),dp(20),dp(20));GradientDrawable dash=shape(bg,12,false);dash.setStroke(dp(1),line,dp(5),dp(5));pick.setBackground(dash);
            FrameLayout plus=new FrameLayout(this);plus.setBackground(shape(panel,10,true));plus.addView(new UiGlyph(this,"plus",muted),new FrameLayout.LayoutParams(dp(22),dp(22),17));pick.addView(plus,new LinearLayout.LayoutParams(dp(56),dp(56)));
            TextView label=text("Choose files to share",19,fg,true);label.setTypeface(displayFont,Typeface.BOLD);label.setGravity(17);add(pick,label,12);TextView hint=text("Choose files, then tap a nearby device.",12,muted,false);hint.setGravity(17);add(pick,hint,6);Button add=button("Add files",false,()->pick("*/*"));add.setLayoutParams(new LinearLayout.LayoutParams(-2,-2));pick.addView(add);add(body,pick,12);}
        if(!selected.isEmpty()){section("SELECTED");add(body,text("Tap a nearby device to send.",12,muted,false),5);for(JSONObject f:selected){LinearLayout row=box();add(row,text(f.optString("name"),15,fg,true),0);add(row,button("Remove",false,()->{saveForm();selected.remove(f);try{persistSelection();new File(f.optString("path")).delete();}catch(IOException e){message="Error: "+e.getMessage();}render();}),6);add(body,row,6);}}
        connection();
        destinationAction=button("Select a nearby device",true,()->{JSONObject d=destination();if(d!=null)chooseDevice(d);});add(body,destinationAction,12);updateDestination();
    }
    private void receivePage(){LinearLayout c=box();c.setGravity(android.view.Gravity.CENTER_HORIZONTAL);c.setPadding(dp(20),dp(26),dp(20),dp(26));c.addView(new DeviceGlyph(this,true,accent),new LinearLayout.LayoutParams(dp(76),dp(76)));TextView who=text(deviceName(),28,fg,true);who.setTypeface(displayFont,Typeface.BOLD);who.setGravity(17);add(c,who,16);TextView state=text(busy?"Transfer or operation in progress":!visible?"Hidden from nearby devices":presenceReady?"Visible · waiting for requests":"Visibility not confirmed",13,visible?accent:muted,true);state.setGravity(17);add(c,state,8);TextView help=text(!visible?"Enable visibility in Settings to receive.":presenceReady?"Keep SendNear open. Incoming files require your approval.":"Retry visibility or use connection diagnostics in Settings.",12,muted,false);help.setGravity(17);add(c,help,8);add(c,button("Show pairing code",false,this::showOwnQr),16);add(body,c,16);}
    private final ExecutorService previews=Executors.newSingleThreadExecutor();
    private void activityPage(){LinearLayout tabs=new LinearLayout(this);for(String name:new String[]{"Transfers","History"}){Button b=button(name,false,()->{historyTab=name.equals("History");render();enter(body);});b.setBackground(shape(historyTab==name.equals("History")?accentSoft:panel,5,true));b.setTextColor(historyTab==name.equals("History")?accent:fg);tabs.addView(b,new LinearLayout.LayoutParams(0,dp(42),1));}add(body,tabs,8);if(historyTab)historyPage();else receivePage();}
    private void historyPage(){
        section("TRANSFER HISTORY");
        int n=0;
        for(JSONObject row:sharedInbox.history()){
            if(n++>=40)break;
            LinearLayout c=box();LinearLayout heading=new LinearLayout(this);heading.setGravity(android.view.Gravity.CENTER_VERTICAL);
            String type=row.optString("mime");if((type.startsWith("image/")||type.startsWith("video/"))&&n<=12){
                ImageView image=new ImageView(this);image.setScaleType(ImageView.ScaleType.CENTER_CROP);image.setBackground(shape(bg,10,true));image.setClipToOutline(true);
                LinearLayout.LayoutParams ip=new LinearLayout.LayoutParams(dp(60),dp(60));ip.rightMargin=dp(12);heading.addView(image,ip);
                previews.execute(()->{try{android.graphics.Bitmap bitmap=sharedInbox.thumbnail(row);if(bitmap!=null)runOnUiThread(()->{if(!isDestroyed()&&image.isAttachedToWindow())image.setImageBitmap(bitmap);});}catch(Exception ignored){}});
            }
            LinearLayout labels=stack();heading.addView(labels,new LinearLayout.LayoutParams(0,-2,1));add(labels,text(row.optString("name"),16,fg,true),0);add(labels,text(android.text.format.Formatter.formatFileSize(this,row.optLong("bytes"))+" · "+android.text.format.DateFormat.getMediumDateFormat(this).format(new java.util.Date(row.optLong("date"))),12,muted,false),4);
            add(c,heading,0);add(c,text(row.optString("folder"),12,muted,false),8);
            Button open=button("Open",false,()->{try{sharedInbox.open(row);}catch(Exception e){message="File moved, unavailable or no viewer installed.";render();}});add(c,open,8);add(body,c,8);
        }
        File[] batches=new File(appRoot,"received").listFiles();int old=0;
        if(batches!=null)for(File batch:batches){File[] files=batch.listFiles();if(files==null)continue;for(File f:files){
            if(!f.isFile()||f.getName().startsWith(".")||old>=40)continue;
            if(old++==0)section("RECOVERY / EARLIER FILES");LinearLayout c=box();add(c,text(f.getName(),16,fg,true),0);add(c,text(android.text.format.Formatter.formatFileSize(this,f.length())+" · pending publication",12,muted,false),4);
            if(android.os.Build.VERSION.SDK_INT>=29)add(c,button("Save to phone",true,()->perform(()->{JSONObject row=sharedInbox.publish(f);return "Saved to "+row.optString("folder");})),8);
            else add(c,button("Save a copy",false,()->{export=f;pickerOpen=true;Intent i=new Intent(Intent.ACTION_CREATE_DOCUMENT);i.setType(SharedInbox.mime(f));i.putExtra(Intent.EXTRA_TITLE,f.getName());startActivityForResult(i,2);}),8);add(body,c,8);
        }}
        if(n==0&&old==0)add(body,text("No received files yet.",15,muted,false),20);
    }
    private void settingsPage(){title("Settings","Your identity and secure device pairing.");section("APPEARANCE");LinearLayout themeRow=box();add(themeRow,button("Theme · System / Light / Dark",false,()->{new AlertDialog.Builder(this).setTitle("Appearance").setSingleChoiceItems(new String[]{"System","Light","Dark"},getPreferences(0).getInt("theme_mode",0),(dialog,which)->{getPreferences(0).edit().putInt("theme_mode",which).apply();dialog.dismiss();recreate();}).setNegativeButton("Cancel",null).show();}),0);add(body,themeRow,8);section("THIS DEVICE");LinearLayout c=box();Switch visibility=new Switch(this);visibility.setText("Visible to nearby devices");visibility.setTextColor(fg);visibility.setChecked(visible);visibility.setEnabled(!busy);visibility.setOnCheckedChangeListener((v,on)->{visible=on;getPreferences(0).edit().putBoolean("visible",on).apply();if(on)refreshIdentity();else{stopVisibility();message="Hidden from nearby devices";render();}});add(c,visibility,0);add(c,deviceCard(deviceName(),"This phone",true,null),8);add(c,button("Rename device",false,this::renameDevice),8);add(c,button(showIdentityDetails?"Hide security details":"Security details",false,()->{showIdentityDetails=!showIdentityDetails;render();}),8);if(showIdentityDetails)add(c,text(fingerprint.isEmpty()?"Preparing identity…":fingerprint,12,muted,false),6);add(body,c,8);section("TRUSTED DEVICE");
        LinearLayout p=box();add(p,text(peer.isEmpty()?"No saved device":showIdentityDetails?peer:"One saved device",14,fg,true),0);add(p,button("Pair with a QR code",false,this::pairSheet),8);add(p,button("Find nearby devices",false,()->{saveForm();tab="Send";render();refreshNearby(true);}),10);if(!peer.isEmpty())add(p,button("Forget device",false,()->new AlertDialog.Builder(this).setMessage("Remove this trusted device?").setNegativeButton("Cancel",null).setPositiveButton("Forget",(a,b)->perform(()->{request(obj("forget"));peer="";return "Device forgotten";})).show()),8);add(body,p,8);
        section("ABOUT");add(body,text("SendNear • Internal beta\nEncrypted transfers with explicit approval.\nUp to 32 files and 64 GiB per batch, subject to free storage. Keep both apps open.",13,muted,false),8);
        section("CONNECTION");add(body,button("Connection diagnostics",false,this::diagnostics),8);add(body,button("Retry visibility",false,this::refreshIdentity),8);add(body,button("Connect manually",false,()->manualAddress("")),8);
    }
    private void diagnostics(){perform(()->{JSONArray local=request(obj("local_addresses")).getJSONArray("addresses");JSONArray found=request(obj("nearby")).getJSONArray("devices");nearby=found;return "Local IPv4 routes: "+local.length()+"; nearby devices: "+found.length()+". "+(!visible?"Visibility is off. Enable it to receive.":!presenceReady?"Visibility was not confirmed. Retry visibility.":local.length()==0?"Connect both devices to the same local network.":found.length()==0?"Open SendNear on the other device on the same network; check isolation or VPN, then scan or connect manually.":"Discovery is working; identity and transfer connectivity are verified on send.");});}
    private void pairSheet(){
        if(busy||pickerOpen||offerDialog)return;offerDialog=true;
        new AlertDialog.Builder(this).setTitle("Pair a device").setItems(new String[]{"Show my pairing code","Scan a pairing code","Enter local address"},(d,i)->{if(i==0)showOwnQr();else if(i==1){pickerOpen=true;startActivityForResult(new Intent(this,QrScanActivity.class),3);}else manualAddress("");}).setNegativeButton("Cancel",null).setOnDismissListener(d->offerDialog=false).show();
    }
    private void showOwnQr(){
        if(busy)return;perform(()->{
            JSONArray rows=request(obj("identity_qr")).getJSONArray("rows");int n=rows.length();if(n<21||n>177)throw new IOException("Invalid QR matrix");
            String addresses=request(obj("local_addresses")).getJSONArray("addresses").toString();int scale=6,w=(n+8)*scale;android.graphics.Bitmap bitmap=android.graphics.Bitmap.createBitmap(w,w,android.graphics.Bitmap.Config.ARGB_8888);bitmap.eraseColor(Color.WHITE);android.graphics.Canvas c=new android.graphics.Canvas(bitmap);android.graphics.Paint paint=new android.graphics.Paint();paint.setColor(Color.BLACK);
            for(int y=0;y<n;y++){String row=rows.getString(y);if(row.length()!=n)throw new IOException("Invalid QR matrix");for(int x=0;x<n;x++)if(row.charAt(x)=='1')c.drawRect((x+4)*scale,(y+4)*scale,(x+5)*scale,(y+5)*scale,paint);}
            runOnUiThread(()->{if(isDestroyed())return;offerDialog=true;LinearLayout content=stack();content.setPadding(dp(20),dp(12),dp(20),dp(12));ImageView qr=new ImageView(this);qr.setImageBitmap(bitmap);qr.setScaleType(ImageView.ScaleType.FIT_CENTER);content.addView(qr,new LinearLayout.LayoutParams(-1,dp(256)));add(content,text(deviceName(),16,fg,true),8);add(content,text("Scan this public identity directly from the other device. Transfers still require approval.",12,muted,false),6);add(content,text("Local addresses: "+addresses,12,muted,false),6);new AlertDialog.Builder(this).setTitle("Pair a device").setView(content).setPositiveButton("Done",null).setOnDismissListener(d->offerDialog=false).show();});return "Pairing code ready";
        });
    }
    private void verifyScannedCard(String publicCard){
        if(publicCard==null||!publicCard.matches("SN1:[a-f0-9]+")||publicCard.length()>2048){message="Invalid pairing code";render();return;}
        queuePicker(()->{
            JSONObject q=obj("inspect_card");q.put("card",publicCard);JSONObject checked=request(q);String id=checked.getString("id");
            if(id.equals(fingerprint))throw new IOException("This is your own device");
            runOnUiThread(()->{if(isDestroyed())return;offerDialog=true;
                new AlertDialog.Builder(this).setTitle("Verify pairing").setMessage("Only trust a QR code scanned directly from the other device.\n\n"+id+"\n\n"+(!peer.isEmpty()&&!peer.equals(id)?"This replaces your previous trusted identity. ":"")+"All transfers still require approval.").setNegativeButton("Cancel",null).setPositiveButton("Trust",(d,i)->perform(()->{JSONObject pair=obj("pair");pair.put("card",publicCard);peer=request(pair).getString("peer");runOnUiThread(()->{boolean found=false;for(int j=0;j<nearby.length();j++){JSONObject dev=nearby.optJSONObject(j);if(dev!=null&&id.equals(dev.optString("id"))){selectedDeviceId=id;found=true;break;}}if(!found)manualAddress(id);});return "Device identity trusted";})).setOnDismissListener(d->offerDialog=false).show();
            });return "Pairing code verified";
        });
    }
    private void manualAddress(String expected){
        offerDialog=true;EditText input=new EditText(this);input.setSingleLine(true);input.setHint("192.168.1.10");
        new AlertDialog.Builder(this).setTitle("Find device by local address").setMessage(expected.isEmpty()?"Enter the other device's local IPv4 address. Verify its identity before sending.":"Enter the address displayed next to the scanned QR code. The identity must match that code.").setView(input).setNegativeButton("Cancel",null).setPositiveButton("Find",(d,i)->{
            String ip=input.getText().toString().trim();if(!ip.matches("[0-9]{1,3}(\\.[0-9]{1,3}){3}")){message="Enter a local IPv4 address";render();return;}
            queuePicker(()->{JSONObject q=obj("fetch_identity");q.put("address",ip+":45843");if(!expected.isEmpty())q.put("id",expected);String pc=request(q).getString("card");JSONObject inspect=obj("inspect_card");inspect.put("card",pc);String id=request(inspect).getString("id");if(id.equals(fingerprint))throw new IOException("This is your own device");if(!expected.isEmpty()&&!expected.equals(id))throw new IOException("Scanned device identity mismatch");
                runOnUiThread(()->{if(isDestroyed())return;offerDialog=true;new AlertDialog.Builder(this).setTitle("Verify device").setMessage("Check the identity on the other device:\n"+id+"\nTransfers still require approval.").setNegativeButton("Cancel",null).setPositiveButton("Use device",(dialog,which)->{try{manualDevice=new JSONObject().put("name","Device "+ip).put("id",id).put("card",pc).put("addresses",new JSONArray().put(ip+":45843")).put("platform","unknown");selectedDeviceId=id;tab="Send";render();}catch(Exception error){message=error.getMessage();render();}}).setOnDismissListener(dialog->offerDialog=false).show();});return "Device identity found";
            });
        }).setOnDismissListener(d->offerDialog=false).show();
    }
    private void copy(String value){if(value.isEmpty())return;((android.content.ClipboardManager)getSystemService(CLIPBOARD_SERVICE)).setPrimaryClip(ClipData.newPlainText("SendNear device card",value));Toast.makeText(this,"Device card copied",Toast.LENGTH_SHORT).show();}
    private void pairDialog(){EditText input=new EditText(this);input.setHint("SN1:…");input.setMaxLines(4);new AlertDialog.Builder(this).setTitle("Trust a device").setMessage("Paste a device card obtained directly from the other device. Verify its fingerprint independently before trusting it. Both devices must add each other.").setView(input).setNegativeButton("Cancel",null).setPositiveButton("Trust",(a,b)->{String v=input.getText().toString();perform(()->{JSONObject j=obj("pair");j.put("card",v);peer=request(j).getString("peer");return "Trusted device added";});}).show();}
    private void pick(String... types){if(busy||pickerOpen)return;pickerOpen=true;saveForm();Intent i=new Intent(Intent.ACTION_OPEN_DOCUMENT);i.addCategory(Intent.CATEGORY_OPENABLE);i.setType(types.length==1?types[0]:"*/*");if(types.length>1)i.putExtra(Intent.EXTRA_MIME_TYPES,types);i.putExtra(Intent.EXTRA_ALLOW_MULTIPLE,true);i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION|Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);try{startActivityForResult(i,1);}catch(Exception e){pickerOpen=false;message="Cannot open file picker: "+e.getMessage();render();}}
    private void addText(){if(busy||pickerOpen||offerDialog)return;offerDialog=true;EditText t=new EditText(this);t.setHint("Text or link");t.setInputType(android.text.InputType.TYPE_CLASS_TEXT|android.text.InputType.TYPE_TEXT_FLAG_MULTI_LINE);LinearLayout input=stack();input.setPadding(dp(16),dp(4),dp(16),0);add(input,t,0);add(input,button("Paste clipboard",false,()->{try{ClipboardManager cm=(ClipboardManager)getSystemService(CLIPBOARD_SERVICE);ClipData data=cm==null?null:cm.getPrimaryClip();CharSequence value=data==null||data.getItemCount()==0?null:data.getItemAt(0).getText();if(value==null){t.setError("Clipboard does not contain text");return;}if(value.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8).length>1024*1024){t.setError("Clipboard text exceeds 1 MiB");return;}t.setText(value);}catch(Exception e){t.setError("Clipboard unavailable");}}),4);new AlertDialog.Builder(this).setTitle("Add text").setView(input).setNegativeButton("Cancel",null).setPositiveButton("Add",(a,b)->{String s=t.getText().toString();perform(()->{if(selected.size()>=32)throw new IOException("Maximum 32 files");if(s.isEmpty()||s.getBytes(java.nio.charset.StandardCharsets.UTF_8).length>1024*1024)throw new IOException("Enter text up to 1 MiB");File f=File.createTempFile("text-",".txt",getCacheDir());try(FileOutputStream out=new FileOutputStream(f)){out.write(s.getBytes(java.nio.charset.StandardCharsets.UTF_8));}JSONObject j=new JSONObject();j.put("path",f.getAbsolutePath());j.put("name","Text-"+System.currentTimeMillis()+".txt");selected.add(j);persistSelection();return "Text added";});}).setOnDismissListener(d->offerDialog=false).show();}
    private String name(Uri uri){try(Cursor c=getContentResolver().query(uri,new String[]{OpenableColumns.DISPLAY_NAME},null,null,null)){if(c!=null&&c.moveToFirst()&&!c.isNull(0))return c.getString(0);}catch(Exception ignored){}return "File-"+System.currentTimeMillis();}
    @Override protected void onActivityResult(int code,int result,Intent data){super.onActivityResult(code,result,data);pickerOpen=false;if(result!=RESULT_OK||data==null){refreshNearby(true);return;}
        if(code==3){verifyScannedCard(data.getStringExtra("card"));return;}
        if(code==1){ArrayList<Uri> uris=new ArrayList<>();if(data.getClipData()!=null){for(int i=0;i<data.getClipData().getItemCount();i++)uris.add(data.getClipData().getItemAt(i).getUri());}else if(data.getData()!=null)uris.add(data.getData());queuePicker(()->{long total=0;for(JSONObject o:selected)total+=new File(o.getString("path")).length();ArrayList<JSONObject> added=SelectionImport.stage(this,uris,selected.size(),total);selected.addAll(added);try{persistSelection();}catch(IOException e){selected.removeAll(added);for(JSONObject item:added)new File(item.getString("path")).delete();throw e;}return selected.size()+" files selected";});}
        if(code==2&&export!=null&&data.getData()!=null){File source=export;Uri target=data.getData();queuePicker(()->{try(InputStream in=new FileInputStream(source);OutputStream out=getContentResolver().openOutputStream(target,"w")){if(out==null)throw new IOException("Cannot open destination");byte[] b=new byte[65536];int n;while((n=in.read(b))!=-1)out.write(b,0,n);}return "Copy saved";});}
    }
    private void transfer(boolean send){saveForm();boolean manual=advanced;String target=endpoint;boolean isListener=listener;if(manual&&target.isEmpty()){message="Enter an address or choose an automatic connection.";render();return;}Runnable start=()->perform(()->{JSONObject j=obj(send?"send":"receive");String dest=target;boolean host=isListener;if(!manual){host=!send;if(host){JSONArray a=request(obj("local_addresses")).getJSONArray("addresses");if(a.length()!=1)throw new IOException("Choose a local address in Connection options.");dest=a.getString(0)+":45842";}else{JSONObject q=obj("discover");q.put("role","send");JSONArray a=request(q).getJSONArray("addresses");if(a.length()==0)throw new IOException("Start receiving on your trusted device, then try again.");dest=a.getString(0);}}j.put("address",dest);j.put("listen",host);if(send)j.put("files",new JSONArray(selected));JSONObject r=request(j);if(send){for(JSONObject f:selected)new File(f.getString("path")).delete();selected.clear();}return r.optString("message")+" · "+r.optInt("count")+" files";});if(send)start.run();else new AlertDialog.Builder(this).setTitle("Receive from trusted device?").setMessage("Accept one batch of up to 32 files from your paired device. Files remain private until you save a copy.").setNegativeButton("Cancel",null).setPositiveButton("Receive",(a,b)->start.run()).show();}
    @Override protected void onDestroy(){foreground=false;stopVisibility();worker.shutdown();visibilityWorker.shutdown();previews.shutdownNow();super.onDestroy();}
}
