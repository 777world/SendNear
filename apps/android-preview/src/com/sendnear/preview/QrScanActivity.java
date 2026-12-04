package com.sendnear.preview;

import android.Manifest;
import android.app.Activity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.*;
import android.graphics.drawable.*;
import android.hardware.Camera;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.*;
import android.widget.*;
import com.google.zxing.*;
import com.google.zxing.common.HybridBinarizer;
import com.google.zxing.qrcode.QRCodeReader;
import java.io.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicBoolean;
import org.json.*;

/** A bounded offline camera decoder and certificate-authenticated live QR rendezvous. */
@SuppressWarnings("deprecation")
public final class QrScanActivity extends Activity implements SurfaceHolder.Callback {
    private final ExecutorService decoder=Executors.newSingleThreadExecutor();
    private final AtomicBoolean decoding=new AtomicBoolean(false);
    private final Handler main=new Handler(Looper.getMainLooper());
    private SurfaceView surface;
    private FrameLayout viewport;
    private ScanOverlay overlay;
    private DiscoveryOrbit authSignal;
    private TextView status,detail;
    private Button gallery,torch;
    private Camera camera;
    private volatile boolean active,finished,connecting;
    private String pendingCode;
    private boolean torchOn,allowMotion=true;
    private long lastFrame,lastNotice;
    private int ink=0xfff3f0e9,muted=0xffa49d91,accent=0xffff7a45,green=0xff85d5a4;
    private Typeface font,display;
    private int dp(float n){return Math.round(n*getResources().getDisplayMetrics().density);}
    private Typeface font(String name){try{return Typeface.createFromAsset(getAssets(),"fonts/"+name);}catch(Exception e){return Typeface.DEFAULT;}}
    private GradientDrawable shape(int color,int radius,boolean border){GradientDrawable d=new GradientDrawable();d.setColor(color);d.setCornerRadius(dp(radius));if(border)d.setStroke(dp(1),0xff34332f);return d;}
    private TextView text(String value,int sp,int color,boolean bold){TextView t=new TextView(this);t.setText(value);t.setTextColor(color);t.setTextSize(sp);t.setTypeface(font,bold?Typeface.BOLD:Typeface.NORMAL);return t;}
    private Button action(String value,Runnable work){Button b=new Button(this);b.setText(value);b.setAllCaps(false);b.setTextColor(ink);b.setTextSize(14);b.setTypeface(font);b.setMinHeight(dp(48));b.setPadding(dp(12),dp(10),dp(12),dp(10));b.setStateListAnimator(null);b.setBackground(new RippleDrawable(android.content.res.ColorStateList.valueOf(0x24ffffff),shape(0xff1a1917,12,true),null));b.setOnClickListener(v->work.run());return b;}
    @Override public void onCreate(Bundle b){
        setTheme(android.R.style.Theme_Material_NoActionBar);super.onCreate(b);
        font=font("IBMPlexSans.ttf");display=font("SpaceGrotesk.ttf");
        allowMotion=getIntent().getBooleanExtra("animations",true)&&android.animation.ValueAnimator.areAnimatorsEnabled();
        accent=getIntent().getIntExtra("accent",accent);
        getWindow().setStatusBarColor(Color.BLACK);getWindow().setNavigationBarColor(Color.BLACK);getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        LinearLayout root=new LinearLayout(this);root.setOrientation(1);root.setBackgroundColor(Color.BLACK);
        LinearLayout head=new LinearLayout(this);head.setGravity(Gravity.CENTER_VERTICAL);head.setPadding(dp(20),dp(6),dp(12),dp(6));
        LinearLayout labels=new LinearLayout(this);labels.setOrientation(1);
        TextView title=text("Connect a device",22,ink,true);title.setTypeface(display,Typeface.BOLD);labels.addView(title);
        TextView sub=text("Scan to receive one batch",12,muted,false);labels.addView(sub);
        head.addView(labels,new LinearLayout.LayoutParams(0,-2,1));
        FrameLayout close=new FrameLayout(this);close.setBackground(new RippleDrawable(android.content.res.ColorStateList.valueOf(0x25ffffff),shape(0xff1a1917,24,false),null));close.addView(new UiGlyph(this,"close",ink),new FrameLayout.LayoutParams(dp(22),dp(22),Gravity.CENTER));close.setContentDescription("Close scanner");close.setFocusable(true);close.setOnClickListener(v->finish());
        head.addView(close,new LinearLayout.LayoutParams(dp(48),dp(48)));root.addView(head,new LinearLayout.LayoutParams(-1,-2));
        viewport=new FrameLayout(this);viewport.setBackgroundColor(0xff141311);viewport.setClipChildren(true);viewport.setClipToPadding(true);
        surface=new SurfaceView(this);viewport.addView(surface,new FrameLayout.LayoutParams(-1,-1,Gravity.CENTER));surface.getHolder().addCallback(this);
        overlay=new ScanOverlay();viewport.addView(overlay,new FrameLayout.LayoutParams(-1,-1));
        authSignal=new DiscoveryOrbit(this,accent,0xff77716a);authSignal.setShape(getIntent().getStringExtra("signal_shape")==null?"Constellation":getIntent().getStringExtra("signal_shape"));authSignal.setStyle(getIntent().getStringExtra("animation_style")==null?"Smooth":getIntent().getStringExtra("animation_style"));authSignal.setMotionAllowed(allowMotion);authSignal.setVisibility(View.GONE);viewport.addView(authSignal,new FrameLayout.LayoutParams(dp(184),dp(118),Gravity.CENTER));root.addView(viewport,new LinearLayout.LayoutParams(-1,0,1));
        LinearLayout foot=new LinearLayout(this);foot.setOrientation(1);foot.setPadding(dp(20),dp(16),dp(20),dp(20));
        status=text("Align the QR code",20,ink,true);status.setTypeface(display,Typeface.BOLD);status.setGravity(Gravity.CENTER);status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);foot.addView(status);
        detail=text("Scan to allow one incoming batch (up to 1 GiB) from this device for 2 minutes.",13,muted,false);detail.setGravity(Gravity.CENTER);LinearLayout.LayoutParams dd=new LinearLayout.LayoutParams(-1,-2);dd.topMargin=dp(5);foot.addView(detail,dd);
        LinearLayout actions=new LinearLayout(this);gallery=action("From image",this::openPhoto);torch=action("Flashlight",this::toggleTorch);torch.setEnabled(false);torch.setAlpha(.5f);
        LinearLayout.LayoutParams first=new LinearLayout.LayoutParams(0,-2,1);first.rightMargin=dp(8);actions.addView(gallery,first);actions.addView(torch,new LinearLayout.LayoutParams(0,-2,1));
        LinearLayout.LayoutParams aa=new LinearLayout.LayoutParams(-1,-2);aa.topMargin=dp(16);foot.addView(actions,aa);
        root.addView(foot,new LinearLayout.LayoutParams(-1,-2));setContentView(root);
        if(checkSelfPermission(Manifest.permission.CAMERA)!=PackageManager.PERMISSION_GRANTED)requestPermissions(new String[]{Manifest.permission.CAMERA},1);
    }
    private void state(String title,String body,int mode){status.setText(title);status.setTextColor(mode==2?green:ink);detail.setText(body);overlay.mode=mode;authSignal.setVisibility(mode==1?View.VISIBLE:View.GONE);overlay.invalidate();}
    @Override protected void onResume(){super.onResume();active=true;if(pendingCode!=null){String code=pendingCode;pendingCode=null;found(code);return;}startCamera();}
    @Override protected void onPause(){active=false;stopCamera();super.onPause();}
    @Override public void surfaceCreated(SurfaceHolder holder){startCamera();}
    @Override public void surfaceChanged(SurfaceHolder h,int format,int width,int height){startCamera();}
    @Override public void surfaceDestroyed(SurfaceHolder holder){stopCamera();}
    @Override public void onRequestPermissionsResult(int code,String[] permissions,int[] result){super.onRequestPermissionsResult(code,permissions,result);if(code==1&&result.length>0&&result[0]==PackageManager.PERMISSION_GRANTED)startCamera();else state("Camera access required","Allow camera access in system settings, or use From image.",3);}
    private void startCamera(){
        if(!active||finished||connecting||camera!=null||surface==null||!surface.getHolder().getSurface().isValid()||checkSelfPermission(Manifest.permission.CAMERA)!=PackageManager.PERMISSION_GRANTED)return;
        try{
            int rear=-1;Camera.CameraInfo info=new Camera.CameraInfo();for(int i=0;i<Camera.getNumberOfCameras();i++){Camera.getCameraInfo(i,info);if(info.facing==Camera.CameraInfo.CAMERA_FACING_BACK){rear=i;break;}}
            if(rear<0)throw new IOException("No rear camera");
            camera=Camera.open(rear);Camera.getCameraInfo(rear,info);Camera.Parameters p=camera.getParameters();
            Camera.Size best=null;for(Camera.Size sz:p.getSupportedPreviewSizes()){if(sz.width*sz.height<=1920*1080&&(best==null||sz.width*sz.height>best.width*best.height))best=sz;}
            if(best!=null)p.setPreviewSize(best.width,best.height);
            List<String> focus=p.getSupportedFocusModes();if(focus!=null&&focus.contains(Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE))p.setFocusMode(Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE);else if(focus!=null&&focus.contains(Camera.Parameters.FOCUS_MODE_CONTINUOUS_VIDEO))p.setFocusMode(Camera.Parameters.FOCUS_MODE_CONTINUOUS_VIDEO);
            p.setPreviewFormat(ImageFormat.NV21);camera.setParameters(p);Camera.Size size=camera.getParameters().getPreviewSize();
            int rotation=getWindowManager().getDefaultDisplay().getRotation();int degrees=rotation==Surface.ROTATION_90?90:rotation==Surface.ROTATION_180?180:rotation==Surface.ROTATION_270?270:0;
            int orientation=(info.orientation-degrees+360)%360;camera.setDisplayOrientation(orientation);
            boolean turn=orientation==90||orientation==270;int sourceW=turn?size.height:size.width,sourceH=turn?size.width:size.height;
            viewport.post(()->{if(camera==null)return;float scale=Math.max(viewport.getWidth()/(float)sourceW,viewport.getHeight()/(float)sourceH);if(scale>0)surface.setLayoutParams(new FrameLayout.LayoutParams(Math.round(sourceW*scale),Math.round(sourceH*scale),Gravity.CENTER));});
            camera.setPreviewDisplay(surface.getHolder());List<String> flashes=p.getSupportedFlashModes();boolean has=flashes!=null&&flashes.contains(Camera.Parameters.FLASH_MODE_TORCH);torch.setEnabled(has);torch.setAlpha(has?1f:.5f);
            camera.setPreviewCallbackWithBuffer((bytes,c)->{try{
                long now=android.os.SystemClock.elapsedRealtime();if(bytes==null||!active||finished||connecting||now-lastFrame<140||!decoding.compareAndSet(false,true))return;
                lastFrame=now;final byte[] copy=Arrays.copyOf(bytes,size.width*size.height);
                try{decoder.execute(()->{try{int side=Math.min(size.width,size.height);PlanarYUVLuminanceSource crop=new PlanarYUVLuminanceSource(copy,size.width,size.height,(size.width-side)/2,(size.height-side)/2,side,side,false);if(!decode(crop))decode(new PlanarYUVLuminanceSource(copy,size.width,size.height,0,0,size.width,size.height,false));}finally{decoding.set(false);}});}catch(RejectedExecutionException ignored){decoding.set(false);}
            }finally{if(c==camera&&bytes!=null)try{c.addCallbackBuffer(bytes);}catch(RuntimeException ignored){}}});
            int capacity=size.width*size.height*ImageFormat.getBitsPerPixel(ImageFormat.NV21)/8;for(int i=0;i<3;i++)camera.addCallbackBuffer(new byte[capacity]);
            camera.startPreview();overlay.cameraReady=true;state("Align the QR code","Scan to allow one incoming batch (up to 1 GiB) from this device for 2 minutes.",0);
        }catch(Exception e){stopCamera();state("Camera unavailable","Use From image or allow camera access and retry.",3);}
    }
    private void stopCamera(){if(camera!=null){Camera old=camera;camera=null;try{old.setPreviewCallbackWithBuffer(null);old.stopPreview();}catch(Exception ignored){}try{old.release();}catch(Exception ignored){}}torchOn=false;if(torch!=null){torch.setEnabled(false);torch.setAlpha(.5f);torch.setText("Flashlight");}if(overlay!=null){overlay.cameraReady=false;overlay.invalidate();}}
    private void toggleTorch(){if(camera==null)return;try{Camera.Parameters p=camera.getParameters();p.setFlashMode(torchOn?Camera.Parameters.FLASH_MODE_OFF:Camera.Parameters.FLASH_MODE_TORCH);camera.setParameters(p);torchOn=!torchOn;torch.setText(torchOn?"Flashlight on":"Flashlight");}catch(Exception e){torch.setEnabled(false);}}
    private void openPhoto(){if(connecting||finished)return;try{startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("image/*").addCategory(Intent.CATEGORY_OPENABLE),2);}catch(Exception e){state("Image picker unavailable","Use the live camera instead.",3);}}
    private boolean decode(LuminanceSource source){
        Map<DecodeHintType,Object> hints=new EnumMap<>(DecodeHintType.class);hints.put(DecodeHintType.TRY_HARDER,Boolean.TRUE);
        String value;try{value=new QRCodeReader().decode(new BinaryBitmap(new HybridBinarizer(source)),hints).getText();}catch(ReaderException e){return false;}catch(RuntimeException e){return false;}
        if(value.length()>2300||!value.matches("SN2:[0-9a-f]{32}:[0-9]{4,5}:[0-9.,]+:[A-Za-z0-9_-]+")){
            main.post(()->{long now=android.os.SystemClock.elapsedRealtime();if(!connecting&&!finished&&now-lastNotice>1200){lastNotice=now;state(value.startsWith("SN1:")?"Open a new QR code":"Not a SendNear code",value.startsWith("SN1:")?"This older code cannot confirm a live connection.":"Point at a live QR code in SendNear.",0);}});return true;
        }
        main.post(()->{if(finished||isDestroyed()||connecting)return;if(!active){pendingCode=value;return;}found(value);});return true;
    }
    private void found(String code){
        if(connecting||finished||isDestroyed())return;
        connecting=true;stopCamera();gallery.setEnabled(false);gallery.setAlpha(.5f);state("QR code detected","Validating the live pairing code.",1);
        EngineLifecycle.REQUESTS.execute(()->{try{
            main.post(()->{if(connecting&&!finished&&!isDestroyed())state("Establishing secure connection","Authenticating the device certificate on your local network.",1);});
            JSONObject q=new JSONObject().put("op","qr_connect").put("receive_next",true).put("code",code).put("name",getIntent().getStringExtra("name")).put("port",getIntent().getIntExtra("port",45843));
            JSONObject raw=new JSONObject(Engine.requestNative(new File(getFilesDir(),"app").getAbsolutePath(),q.toString()));
            if(!raw.optBoolean("ok"))throw new IOException(raw.optString("error","Connection failed"));
            String device=raw.getJSONObject("data").getJSONObject("device").toString();
            main.post(()->{if(isDestroyed()||isFinishing())return;try{
                String name=new JSONObject(device).getString("name");finished=true;state("Connected to "+name,"Identity verified. One incoming batch authorized for 2 minutes.",2);overlay.performHapticFeedback(android.os.Build.VERSION.SDK_INT>=30?HapticFeedbackConstants.CONFIRM:HapticFeedbackConstants.VIRTUAL_KEY);
                setResult(RESULT_OK,new Intent().putExtra("device",device));main.postDelayed(()->{if(!isFinishing())finish();},allowMotion?850:250);
            }catch(Exception e){failed("Invalid device response");}});
        }catch(Exception|LinkageError e){main.post(()->failed(e.getMessage()==null?"Connection failed":e.getMessage()));}});
    }
    private void failed(String reason){if(isFinishing()||isDestroyed())return;connecting=false;gallery.setEnabled(true);gallery.setAlpha(1f);state("Could not connect",reason+". Open a fresh code or try again.",3);status.performHapticFeedback(android.os.Build.VERSION.SDK_INT>=30?HapticFeedbackConstants.REJECT:HapticFeedbackConstants.VIRTUAL_KEY);main.postDelayed(()->{if(active&&!finished&&!connecting)startCamera();},2200);}
    @Override protected void onActivityResult(int request,int result,Intent data){
        super.onActivityResult(request,result,data);if(request!=2||result!=RESULT_OK||data==null||data.getData()==null)return;
        Uri uri=data.getData();decoder.execute(()->{try{
            BitmapFactory.Options opt=new BitmapFactory.Options();opt.inJustDecodeBounds=true;try(InputStream in=getContentResolver().openInputStream(uri)){BitmapFactory.decodeStream(in,null,opt);}
            if(opt.outWidth<=0||opt.outHeight<=0)throw new IOException("Invalid image");opt.inSampleSize=1;while((long)opt.outWidth/opt.inSampleSize*(opt.outHeight/opt.inSampleSize)>4000000L)opt.inSampleSize*=2;opt.inJustDecodeBounds=false;
            Bitmap bitmap;try(InputStream in=getContentResolver().openInputStream(uri)){bitmap=BitmapFactory.decodeStream(in,null,opt);}if(bitmap==null)throw new IOException("Invalid image");
            int w=bitmap.getWidth(),h=bitmap.getHeight();int[] pixels=new int[w*h];bitmap.getPixels(pixels,0,w,0,0,w,h);bitmap.recycle();if(!decode(new RGBLuminanceSource(w,h,pixels)))throw new IOException("No readable QR code");
        }catch(Exception e){main.post(()->{if(!finished&&!connecting)state("No readable QR code","Try a sharp image showing the entire live QR code.",3);});}});
    }
    @Override protected void onDestroy(){stopCamera();main.removeCallbacksAndMessages(null);decoder.shutdownNow();super.onDestroy();}
    private final class ScanOverlay extends View{
        final Paint p=new Paint(Paint.ANTI_ALIAS_FLAG);final RectF box=new RectF();int mode;boolean cameraReady;
        ScanOverlay(){super(QrScanActivity.this);setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);}
        @Override protected void onDraw(Canvas c){
            float w=getWidth(),h=getHeight(),size=Math.min(w*.82f,h*.83f);float left=(w-size)/2,top=(h-size)/2;box.set(left,top,left+size,top+size);
            p.setStyle(Paint.Style.FILL);p.setColor(0xbb000000);Path shade=new Path();shade.setFillType(Path.FillType.EVEN_ODD);shade.addRect(0,0,w,h,Path.Direction.CW);shade.addRoundRect(box,dp(22),dp(22),Path.Direction.CW);c.drawPath(shade,p);
            int color=mode==2?green:mode==1?accent:mode==3?muted:ink;p.setColor(color);p.setStyle(Paint.Style.STROKE);p.setStrokeCap(Paint.Cap.ROUND);p.setStrokeJoin(Paint.Join.ROUND);p.setStrokeWidth(dp(3));
            float a=dp(25),r=dp(11);for(int i=0;i<4;i++){c.save();c.translate(box.centerX(),box.centerY());c.rotate(i*90);Path corner=new Path();float k=size/2;corner.moveTo(-k,-k+a);corner.lineTo(-k,-k+r);corner.quadTo(-k,-k,-k+r,-k);corner.lineTo(-k+a,-k);c.drawPath(corner,p);c.restore();}
            if(mode==0&&cameraReady){float t=allowMotion?(android.os.SystemClock.elapsedRealtime()%2200L)/2200f:.5f;float y=box.top+dp(22)+(size-dp(44))*t;p.setStrokeWidth(dp(1.7f));p.setColor(accent);c.drawLine(box.left+dp(18),y,box.right-dp(18),y,p);if(allowMotion&&active)postInvalidateOnAnimation();}
            else if(mode==1||mode==2){p.setColor(0xff141311);p.setStyle(Paint.Style.FILL);c.drawRoundRect(box,dp(20),dp(20),p);p.setStyle(Paint.Style.STROKE);p.setStrokeWidth(dp(3));p.setColor(mode==2?green:accent);float x=box.centerX(),y=box.centerY(),rr=dp(28);if(mode==2){c.drawRoundRect(x-rr,y-rr,x+rr,y+rr,dp(12),dp(12),p);Path tick=new Path();tick.moveTo(x-dp(12),y);tick.lineTo(x-dp(3),y+dp(9));tick.lineTo(x+dp(14),y-dp(10));c.drawPath(tick,p);}}
        }
    }
}
