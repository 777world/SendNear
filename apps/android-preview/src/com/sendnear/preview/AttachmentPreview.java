package com.sendnear.preview;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.media.MediaMetadataRetriever;
import android.os.Build;
import java.io.File;

/** Bounded previews of selected, app-staged files only. */
final class AttachmentPreview {
    private static final int SIZE=192;
    private AttachmentPreview(){}
    static Bitmap load(File file,String name)throws Exception{
        if(!file.isFile())return null;
        if(name.matches(".*\\.(mp4|mov|mkv|webm)$")){
            if(Build.VERSION.SDK_INT<27)return null;
            MediaMetadataRetriever r=new MediaMetadataRetriever();
            try{r.setDataSource(file.getAbsolutePath());return r.getScaledFrameAtTime(-1,MediaMetadataRetriever.OPTION_CLOSEST_SYNC,SIZE,SIZE);}
            finally{r.release();}
        }
        BitmapFactory.Options bounds=new BitmapFactory.Options();bounds.inJustDecodeBounds=true;
        BitmapFactory.decodeFile(file.getAbsolutePath(),bounds);
        if(bounds.outWidth<=0||bounds.outHeight<=0)return null;
        int sample=1;while(Math.max(bounds.outWidth,bounds.outHeight)/(long)sample>SIZE*2L)sample*=2;
        BitmapFactory.Options options=new BitmapFactory.Options();options.inSampleSize=sample;
        return BitmapFactory.decodeFile(file.getAbsolutePath(),options);
    }
}
