package com.sendnear.preview;
import android.content.Context;
import android.graphics.*;
import android.view.View;
/** Original, simple line icons; never uses the device model as its identity. */
final class DeviceGlyph extends View{
    private final boolean phone;private final Paint p=new Paint(Paint.ANTI_ALIAS_FLAG);
    DeviceGlyph(Context c,boolean phone,int color){super(c);this.phone=phone;p.setColor(color);p.setStyle(Paint.Style.STROKE);p.setStrokeWidth(1.6f);p.setStrokeCap(Paint.Cap.ROUND);p.setStrokeJoin(Paint.Join.ROUND);setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);}
    @Override protected void onDraw(Canvas canvas){super.onDraw(canvas);canvas.save();float s=Math.min(getWidth(),getHeight())/44f;canvas.translate((getWidth()-44*s)/2,(getHeight()-44*s)/2);canvas.scale(s,s);
        if(phone){canvas.drawRoundRect(12,5,32,39,5,5,p);canvas.drawLine(19,9,25,9,p);canvas.drawLine(19,35,25,35,p);}
        else{canvas.drawRoundRect(4,7,40,31,4,4,p);canvas.drawLine(22,31,22,37,p);canvas.drawLine(14,37,30,37,p);}canvas.restore();
    }
}
