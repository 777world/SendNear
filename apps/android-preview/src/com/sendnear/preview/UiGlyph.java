package com.sendnear.preview;
import android.content.Context;
import android.graphics.*;
import android.view.View;

/** Small monochrome line icons, matching the winner's native control proportions. */
final class UiGlyph extends View {
    private final String icon;private final Paint p=new Paint(Paint.ANTI_ALIAS_FLAG);
    UiGlyph(Context context,String icon,int color){super(context);this.icon=icon;p.setColor(color);p.setStrokeWidth(1.7f);p.setStrokeCap(Paint.Cap.ROUND);p.setStrokeJoin(Paint.Join.ROUND);p.setStyle(Paint.Style.STROKE);setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);}
    private void path(Canvas c,float... xy){Path path=new Path();path.moveTo(xy[0],xy[1]);for(int i=2;i<xy.length;i+=2)path.lineTo(xy[i],xy[i+1]);c.drawPath(path,p);}
    @Override protected void onDraw(Canvas c){float z=Math.min(getWidth(),getHeight())/24f;c.save();c.translate((getWidth()-24*z)/2,(getHeight()-24*z)/2);c.scale(z,z);
        switch(icon){
        case "file":path(c,6,3,14,3,19,8,19,21,6,21,6,3);path(c,14,3,14,8,19,8);break;
        case "image":c.drawRoundRect(3,4,21,20,2,2,p);c.drawCircle(9,9,2,p);path(c,4,17,10,12,14,16,18,11,21,14);break;
        case "text":path(c,4,5,20,5);path(c,12,5,12,20);path(c,8,20,16,20);break;
        case "send":path(c,3,10,21,3,14,21,10,14,3,10);path(c,10,14,21,3);break;
        case "receive":path(c,12,3,12,16,7,11);path(c,12,16,17,11);path(c,4,17,4,21,20,21,20,17);break;
        case "history":c.drawArc(4,4,20,20,-135,305,false,p);path(c,4,5,4,11,10,11);path(c,12,7,12,12,15,14);break;
        case "settings":path(c,4,7,20,7);path(c,4,17,20,17);c.drawCircle(9,7,2.6f,p);c.drawCircle(15,17,2.6f,p);break;
        case "qr":for(int[] a:new int[][]{{3,3},{14,3},{3,14}}){c.drawRect(a[0],a[1],a[0]+7,a[1]+7,p);c.drawPoint(a[0]+3.5f,a[1]+3.5f,p);}path(c,14,14,14,17,18,17,18,21,21,21);path(c,21,14,21,17);break;
        case "refresh":c.drawArc(4,4,20,20,-75,300,false,p);path(c,21,3,21,10,14,10);break;
        case "sun":c.drawCircle(12,12,4,p);for(int i=0;i<8;i++){double a=i*Math.PI/4;c.drawLine(12+(float)Math.cos(a)*7,12+(float)Math.sin(a)*7,12+(float)Math.cos(a)*10,12+(float)Math.sin(a)*10,p);}break;
        case "share":path(c,12,16,12,3,8,7);path(c,12,3,16,7);path(c,5,11,5,21,19,21,19,11);break;
        case "plus":path(c,5,12,19,12);path(c,12,5,12,19);break;
        default: c.drawCircle(12,12,8,p);
        }c.restore();
    }
}
