package com.sendnear.preview;

import android.Manifest;
import android.app.Activity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.*;
import android.hardware.Camera;
import android.net.Uri;
import android.os.Bundle;
import android.view.*;
import android.widget.*;
import com.google.zxing.*;
import com.google.zxing.common.HybridBinarizer;
import com.google.zxing.qrcode.QRCodeReader;
import java.io.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicBoolean;

/** Offline QR scanner. Camera frames are never stored or transmitted. */
@SuppressWarnings("deprecation")
public final class QrScanActivity extends Activity implements SurfaceHolder.Callback {
    private final ExecutorService decoder=Executors.newSingleThreadExecutor();
    private final AtomicBoolean decoding=new AtomicBoolean(false);
    private SurfaceView surface;
    private TextView status;
    private Camera camera;
    private volatile boolean active,finished;
    private String pendingCard;
    private long lastFrame;
    @Override public void onCreate(Bundle b){
        super.onCreate(b);
        LinearLayout root=new LinearLayout(this);root.setOrientation(LinearLayout.VERTICAL);root.setPadding(16,16,16,16);
        TextView title=new TextView(this);title.setText("Scan a pairing code");title.setTextSize(22);root.addView(title);
        status=new TextView(this);status.setText("Point at the SendNear pairing code on the other device.");root.addView(status);
        surface=new SurfaceView(this);root.addView(surface,new LinearLayout.LayoutParams(-1,0,1));surface.getHolder().addCallback(this);
        Button photo=new Button(this);photo.setAllCaps(false);photo.setText("Scan from image");photo.setOnClickListener(v->{Intent i=new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("image/*").addCategory(Intent.CATEGORY_OPENABLE);startActivityForResult(i,2);});root.addView(photo);
        Button close=new Button(this);close.setText("Cancel");close.setAllCaps(false);close.setOnClickListener(v->finish());root.addView(close);setContentView(root);
        if(checkSelfPermission(Manifest.permission.CAMERA)!=PackageManager.PERMISSION_GRANTED)requestPermissions(new String[]{Manifest.permission.CAMERA},1);
    }
    @Override protected void onResume(){super.onResume();active=true;if(pendingCard!=null){complete(pendingCard);return;}startCamera();}
    @Override protected void onPause(){active=false;stopCamera();super.onPause();}
    @Override public void surfaceCreated(SurfaceHolder holder){startCamera();}
    @Override public void surfaceChanged(SurfaceHolder h,int format,int width,int height){startCamera();}
    @Override public void surfaceDestroyed(SurfaceHolder holder){stopCamera();}
    @Override public void onRequestPermissionsResult(int code,String[] permissions,int[] result){super.onRequestPermissionsResult(code,permissions,result);if(code==1&&result.length>0&&result[0]==PackageManager.PERMISSION_GRANTED)startCamera();else status.setText("Camera not permitted. You can still scan a saved image.");}
    private void startCamera(){
        if(!active||camera!=null||surface==null||!surface.getHolder().getSurface().isValid()||checkSelfPermission(Manifest.permission.CAMERA)!=PackageManager.PERMISSION_GRANTED)return;
        try{
            camera=Camera.open();Camera.Parameters p=camera.getParameters();
            Camera.Size best=null;for(Camera.Size sz:p.getSupportedPreviewSizes()){if(sz.width*sz.height<=1920*1080&&(best==null||sz.width*sz.height>best.width*best.height))best=sz;}
            if(best!=null)p.setPreviewSize(best.width,best.height);
            if(p.getSupportedFocusModes()!=null&&p.getSupportedFocusModes().contains(Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE))p.setFocusMode(Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE);
            p.setPreviewFormat(ImageFormat.NV21);camera.setParameters(p);Camera.Size size=camera.getParameters().getPreviewSize();
            camera.setDisplayOrientation(90);camera.setPreviewDisplay(surface.getHolder());
            camera.setPreviewCallback((bytes,c)->{long now=android.os.SystemClock.elapsedRealtime();if(!active||finished||now-lastFrame<180||!decoding.compareAndSet(false,true))return;lastFrame=now;
                final byte[] copy=Arrays.copyOf(bytes,size.width*size.height);
                decoder.execute(()->{try{decode(new PlanarYUVLuminanceSource(copy,size.width,size.height,0,0,size.width,size.height,false));}catch(Exception ignored){}finally{decoding.set(false);}});
            });camera.startPreview();
        }catch(Exception e){stopCamera();status.setText("Camera unavailable. Scan a saved image instead.");}
    }
    private void stopCamera(){if(camera!=null){try{camera.setPreviewCallback(null);camera.stopPreview();}catch(Exception ignored){}camera.release();camera=null;}}
    private void decode(LuminanceSource source)throws Exception{
        Map<DecodeHintType,Object> hints=new EnumMap<>(DecodeHintType.class);hints.put(DecodeHintType.TRY_HARDER,Boolean.TRUE);
        String value=new QRCodeReader().decode(new BinaryBitmap(new HybridBinarizer(source)),hints).getText();
        if(value.length()>2048||!value.matches("SN1:[a-f0-9]+")){runOnUiThread(()->{if(!finished)status.setText("Not a SendNear identity. Try the pairing code from SendNear.");});return;}
        runOnUiThread(()->{if(finished||isDestroyed())return;if(!active){pendingCard=value;return;}complete(value);});
    }
    private void complete(String value){if(finished||isDestroyed())return;finished=true;pendingCard=null;setResult(RESULT_OK,new Intent().putExtra("card",value));finish();}
    @Override protected void onActivityResult(int request,int result,Intent data){
        super.onActivityResult(request,result,data);if(request!=2||result!=RESULT_OK||data==null||data.getData()==null)return;
        Uri uri=data.getData();decoder.execute(()->{try{
            BitmapFactory.Options opt=new BitmapFactory.Options();opt.inJustDecodeBounds=true;try(InputStream in=getContentResolver().openInputStream(uri)){BitmapFactory.decodeStream(in,null,opt);}
            if(opt.outWidth<=0||opt.outHeight<=0)throw new IOException("Invalid image");opt.inSampleSize=1;while((long)opt.outWidth/opt.inSampleSize* (opt.outHeight/opt.inSampleSize)>4000000L)opt.inSampleSize*=2;opt.inJustDecodeBounds=false;
            Bitmap bitmap;try(InputStream in=getContentResolver().openInputStream(uri)){bitmap=BitmapFactory.decodeStream(in,null,opt);}if(bitmap==null)throw new IOException("Invalid image");
            int w=bitmap.getWidth(),h=bitmap.getHeight();int[] pixels=new int[w*h];bitmap.getPixels(pixels,0,w,0,0,w,h);bitmap.recycle();decode(new RGBLuminanceSource(w,h,pixels));
        }catch(Exception e){runOnUiThread(()->status.setText("No valid SendNear QR code found. Try a sharper image."));}});
    }
    @Override protected void onDestroy(){stopCamera();decoder.shutdownNow();super.onDestroy();}
}
