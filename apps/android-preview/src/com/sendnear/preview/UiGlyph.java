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
        case "paste":c.drawRoundRect(5,5,19,21,2,2,p);c.drawRoundRect(9,3,15,7,1,1,p);path(c,8,12,16,12);path(c,8,16,14,16);break;
        case "apps":for(int y=0;y<3;y++)for(int x=0;x<3;x++)c.drawRoundRect(3+x*7,3+y*7,7+x*7,7+y*7,1,1,p);break;
        case "apk":c.drawArc(5,5,19,19,180,180,false,p);path(c,5,12,19,12,19,18,5,18,5,12);path(c,7,6,5,3);path(c,17,6,19,3);c.drawPoint(9,10,p);c.drawPoint(15,10,p);break;
        case "chevron":path(c,9,5,16,12,9,19);break;
        case "close":path(c,7,7,17,17);path(c,17,7,7,17);break;
        case "check":path(c,5,12,10,17,19,7);break;
        case "star":case "star-filled":{Path star=new Path();for(int i=0;i<10;i++){double a=-Math.PI/2+i*Math.PI/5;float radius=i%2==0?9:4;float x=12+radius*(float)Math.cos(a),y=12+radius*(float)Math.sin(a);if(i==0)star.moveTo(x,y);else star.lineTo(x,y);}star.close();if(icon.equals("star-filled"))p.setStyle(Paint.Style.FILL);c.drawPath(star,p);p.setStyle(Paint.Style.STROKE);break;}
        case "more":c.drawPoint(12,5,p);c.drawPoint(12,12,p);c.drawPoint(12,19,p);break;
        case "folder":path(c,3,6,10,6,12,8,21,8,21,20,3,20,3,6);break;
        case "file":path(c,6,3,14,3,19,8,19,21,6,21,6,3);path(c,14,3,14,8,19,8);break;
        case "image":c.drawRoundRect(3,4,21,20,2,2,p);c.drawCircle(9,9,2,p);path(c,4,17,10,12,14,16,18,11,21,14);break;
        case "text":path(c,4,5,20,5);path(c,12,5,12,20);path(c,8,20,16,20);break;
        case "send":path(c,3,10,21,3,14,21,10,14,3,10);path(c,10,14,21,3);break;
        case "receive":path(c,12,3,12,16,7,11);path(c,12,16,17,11);path(c,4,17,4,21,20,21,20,17);break;
        case "history":c.drawArc(4,4,21,21,-145,300,false,p);path(c,3,4,3,10,9,10);path(c,12.5f,7,12.5f,12.5f,16,15);break;
        case "info":c.drawCircle(12,12,9,p);c.drawPoint(12,7.5f,p);path(c,12,11,12,17);break;
        case "back":path(c,12,5,5,12,12,19);path(c,5,12,21,12);break;
        case "settings":path(c,4,7,20,7);path(c,4,17,20,17);c.drawCircle(9,7,2.6f,p);c.drawCircle(15,17,2.6f,p);break;
        case "qr":for(int[] a:new int[][]{{3,3},{14,3},{3,14}}){c.drawRect(a[0],a[1],a[0]+7,a[1]+7,p);c.drawPoint(a[0]+3.5f,a[1]+3.5f,p);}path(c,14,14,14,17,18,17,18,21,21,21);path(c,21,14,21,17);break;
        case "refresh":c.drawArc(4,4,20,20,-75,300,false,p);path(c,21,3,21,10,14,10);break;
        case "sun":c.drawCircle(12,12,4,p);for(int i=0;i<8;i++){double a=i*Math.PI/4;c.drawLine(12+(float)Math.cos(a)*7,12+(float)Math.sin(a)*7,12+(float)Math.cos(a)*10,12+(float)Math.sin(a)*10,p);}break;
        case "paypal":{path(c,6,20,9,4,15,4);c.drawArc(10,4,20,12,-90,180,false,p);path(c,15,12,8,12);break;}
        case "shield":path(c,12,3,20,6,19,14,16,18,12,21,8,18,5,14,4,6,12,3);path(c,8,12,11,15,16,9);break;
        case "external":path(c,14,4,20,4,20,10);path(c,20,4,10,14);path(c,10,5,4,5,4,20,19,20,19,14);break;
        case "share":path(c,12,16,12,3,8,7);path(c,12,3,16,7);path(c,5,11,5,21,19,21,19,11);break;
        case "plus":path(c,5,12,19,12);path(c,12,5,12,19);break;
        default: c.drawCircle(12,12,8,p);
        }c.restore();
    }
}
