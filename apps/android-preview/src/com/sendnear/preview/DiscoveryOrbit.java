package com.sendnear.preview;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.*;
import android.os.SystemClock;
import android.view.View;

/** Native vector transfer illustration. Idle/preview loops are illustrative;
 * active mode renders only reported progress and never schedules a timer. */
final class DiscoveryOrbit extends View {
    private final Paint paint=new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Path[] paths={new Path(),new Path(),new Path()};
    private final Rect visibleBounds=new Rect();
    private final int accent,line,surface,inside;
    private boolean motionAllowed=true,inViewport,measured,incoming=true,ready;
    private float progress=-1;
    private String style="Fluid",shape="Flow",cachedShape="";
    private boolean cachedIncoming;
    private long epoch=SystemClock.uptimeMillis();
    private final android.view.ViewTreeObserver.OnScrollChangedListener viewportChanged=()->{
        boolean visible=getLocalVisibleRect(visibleBounds);
        if(visible!=inViewport){inViewport=visible;invalidate();}
    };
    DiscoveryOrbit(Context c,int accent,int line){this(c,accent,line,Color.TRANSPARENT,Color.TRANSPARENT);}
    DiscoveryOrbit(Context c,int accent,int line,int surface,int inside){super(c);this.accent=accent;this.line=line;this.surface=surface;this.inside=inside;setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);}
    void setShape(String value){shape=TransferMotion.shape(value);invalidate();}
    void setStyle(String value){style=TransferMotion.style(value);epoch=SystemClock.uptimeMillis();invalidate();}
    void setMotionAllowed(boolean value){if(motionAllowed!=value){motionAllowed=value;invalidate();}}
    void setReady(boolean value){ready=value;invalidate();}
    void setMeasured(boolean value,boolean receive,float fraction){
        if(measured==value&&incoming==receive&&progress==fraction)return;
        measured=value;incoming=receive;progress=fraction;invalidate();
    }
    void replay(){epoch=SystemClock.uptimeMillis();invalidate();}
    @Override protected void onAttachedToWindow(){super.onAttachedToWindow();getViewTreeObserver().addOnScrollChangedListener(viewportChanged);invalidate();}
    @Override protected void onDetachedFromWindow(){if(getViewTreeObserver().isAlive())getViewTreeObserver().removeOnScrollChangedListener(viewportChanged);super.onDetachedFromWindow();}
    @Override public void onWindowFocusChanged(boolean focus){super.onWindowFocusChanged(focus);invalidate();}
    @Override protected void onVisibilityChanged(View v,int state){super.onVisibilityChanged(v,state);if(state==VISIBLE)invalidate();}
    private void color(int c,int alpha,boolean stroke){paint.setColor(c);paint.setAlpha(alpha);paint.setStyle(stroke?Paint.Style.STROKE:Paint.Style.FILL);}
    private void block(Canvas c,float x,float y,float w,float h,float radius,int fill,int stroke,int alpha){
        if(Color.alpha(fill)>0){color(fill,alpha,false);c.drawRoundRect(x,y,x+w,y+h,radius,radius,paint);}
        if(Color.alpha(stroke)>0){color(stroke,alpha,true);c.drawRoundRect(x,y,x+w,y+h,radius,radius,paint);}
    }
    private void segment(Canvas c,float x,float y,float x2,float y2,int alpha){color(line,alpha,true);c.drawLine(x,y,x2,y2,paint);}
    private void geometry(float left,float right){
        if(cachedShape.equals(shape)&&cachedIncoming==incoming)return;
        cachedShape=shape;cachedIncoming=incoming;
        for(int lane=0;lane<TransferMotion.lanes(shape);lane++){
            Path path=paths[lane];path.reset();
            for(int i=0;i<=48;i++){float u=i/48f,x=left+(right-left)*u,y=TransferMotion.y(shape,u,lane);if(i==0)path.moveTo(x,y);else path.lineTo(x,y);}
        }
    }
    @Override protected void onDraw(Canvas c){
        super.onDraw(c);float s=Math.min(getWidth(),getHeight()/.64f);if(s<=0)return;
        inViewport=getLocalVisibleRect(visibleBounds);
        boolean motion=inViewport&&motionAllowed&&!style.equals("Disabled")&&ValueAnimator.areAnimatorsEnabled()&&isShown()&&hasWindowFocus();
        long period=(long)(TransferMotion.period(style)*(ready?1.35:1));
        float t=measured?(motion?progress:-1):motion?((SystemClock.uptimeMillis()-epoch)%period)/(float)period:-1;
        c.save();c.translate((getWidth()-s)/2,(getHeight()-s*.64f)/2);c.scale(s,s);
        paint.setStrokeCap(Paint.Cap.ROUND);paint.setStrokeJoin(Paint.Join.ROUND);paint.setStrokeWidth(Math.max(1/s,.008f));
        // On Android the local phone is the destination when receiving.
        float phone=incoming?.775f:.055f,pc=incoming?.035f:.73f;
        block(c,phone,.175f,.17f,.29f,.032f,surface,line,235);
        block(c,phone+.026f,.207f,.118f,.213f,.014f,inside,Color.TRANSPARENT,255);
        segment(c,phone+.061f,.437f,phone+.109f,.437f,210);
        block(c,pc,.209f,.235f,.183f,.023f,surface,line,235);
        block(c,pc+.023f,.232f,.189f,.131f,.01f,inside,Color.TRANSPARENT,255);
        segment(c,pc+.1175f,.393f,pc+.1175f,.431f,210);
        segment(c,pc+.053f,.433f,pc+.182f,.433f,210);
        float left=incoming?.29f:.25f,right=incoming?.75f:.70f;
        geometry(left,right);color(accent,shape.equals("Minimal")?64:85,true);
        for(int lane=0;lane<TransferMotion.lanes(shape);lane++)c.drawPath(paths[lane],paint);
        if(shape.equals("Stack"))for(int i=0;i<3;i++)block(c,.445f+i*.027f,.19f+i*.024f,.09f,.12f,.014f,surface,line,72+i*38);
        else if(shape.equals("Bridge")){segment(c,.37f,.25f,.37f,.385f,72);segment(c,.61f,.25f,.61f,.385f,72);}
        else if(shape.equals("Tunnel"))for(int i=0;i<3;i++)segment(c,.35f+i*.14f,.215f,.35f+i*.14f,.425f,46);
        else if(shape.equals("Handshake"))block(c,.47f,.29f,.06f,.06f,.018f,surface,accent,190);
        int count=TransferMotion.packets(shape),lanes=TransferMotion.lanes(shape);
        for(int i=0;i<count;i++){
            float u=TransferMotion.position(t,i,count,measured);
            float x=left+(right-left)*u,y=TransferMotion.y(shape,u,i%lanes);
            float w=shape.equals("Tunnel")?.049f:shape.equals("Minimal")?.05f:.065f,h=shape.equals("Tunnel")?.021f:.046f;
            float envelope=(float)Math.sin(Math.PI*u);
            int alpha=(int)(255*(t<0?.36f:measured?.55f+.45f*envelope:Math.min(1,.22f+4*envelope)*(ready?.68f:1)));
            block(c,x-w/2,y-h/2,w,h,.009f,accent,Color.TRANSPARENT,alpha);
        }
        c.restore();
        if(motion&&!measured){if(style.equals("Minimal"))postInvalidateDelayed(66);else postInvalidateOnAnimation();}
    }
}
