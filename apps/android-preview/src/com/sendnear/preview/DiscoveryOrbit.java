package com.sendnear.preview;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.*;
import android.os.SystemClock;
import android.view.View;

/** SendNear WaveLink: mirrored signal paths, traveling packets and a breathing relay.
 * No bitmaps, shaders or paths allocated per frame. Animation stops offscreen. */
final class DiscoveryOrbit extends View {
    private final Paint p=new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Path upper=new Path(),lower=new Path();
    private final int accent,line;
    private boolean motionAllowed=true;
    private String style="Smooth",shape="Constellation";
    private final Path[] variantPaths={new Path(),new Path(),new Path()};private final float[] point=new float[2];
    private float cachedSize=-1,cachedX,cachedY;private String cachedShape="";
    private void ensureGeometry(float size,float x,float y){
        if(cachedSize==size&&cachedX==x&&cachedY==y&&cachedShape.equals(shape))return;
        cachedSize=size;cachedX=x;cachedY=y;cachedShape=shape;
        if(shape.equals("WaveLink")){
            for(int i=0;i<2;i++){Path path=i==0?upper:lower;int sign=i==0?1:-1;path.reset();for(int k=0;k<=40;k++){float t=k/40f,px=x-size*.37f+size*.74f*t,py=y+sign*size*.22f*curve(t);if(k==0)path.moveTo(px,py);else path.lineTo(px,py);}}
        }else{
            int lanes=shape.equals("Bloom")?3:shape.equals("Constellation")?1:2;
            for(int lane=0;lane<lanes;lane++){Path path=variantPaths[lane];path.reset();for(int k=0;k<=120;k++){signalPoint(lane,k/120d,point);float px=x+size*point[0],py=y+size*point[1];if(k==0)path.moveTo(px,py);else path.lineTo(px,py);}}
        }
    }
    void setShape(String value){shape=value;invalidate();}
    private long epoch=SystemClock.uptimeMillis();
    void setMotionAllowed(boolean allowed){if(motionAllowed!=allowed){motionAllowed=allowed;invalidate();}}
    void setStyle(String value){style=value;invalidate();}
    DiscoveryOrbit(Context c,int accent,int line){super(c);this.accent=accent;this.line=line;setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);}
    private static float curve(float t){return (float)(Math.sin(t*Math.PI)*Math.sin(t*Math.PI*2));}
    private void lane(Canvas c,Path path,float x,float y,float w,float h,int sign){
        path.reset();for(int i=0;i<=40;i++){float t=i/40f,px=x+w*t,py=y+sign*h*curve(t);if(i==0)path.moveTo(px,py);else path.lineTo(px,py);}c.drawPath(path,p);
    }
    private void signalPoint(int lane,double t,float[] out){
        t-=Math.floor(t);double a=t*2*Math.PI,angle,r,x,y;
        switch(shape){
            case "Halo":x=.36*Math.cos(a);y=.105*Math.sin(a);angle=lane==0?.43:-.43;out[0]=(float)(x*Math.cos(angle)-y*Math.sin(angle));out[1]=(float)(x*Math.sin(angle)+y*Math.cos(angle));break;
            case "Prism":double f=t*3;int k=(int)f;double u=f-k;angle=-Math.PI/2+lane*Math.PI/3;double a0=angle+k*2*Math.PI/3,a1=a0+2*Math.PI/3;out[0]=(float)(.32*((1-u)*Math.cos(a0)+u*Math.cos(a1)));out[1]=(float)(.25*((1-u)*Math.sin(a0)+u*Math.sin(a1)));break;
            case "Bloom":angle=lane*2*Math.PI/3-Math.PI/2;r=.18*(1-Math.cos(a));out[0]=(float)(r*Math.cos(a*.5+angle-Math.PI/2)*.92);out[1]=(float)(r*Math.sin(a*.5+angle-Math.PI/2)*.72);break;
            case "Flux":double scale=lane==0?1:.68;out[0]=(float)(.36*scale*Math.signum(Math.cos(a))*Math.pow(Math.abs(Math.cos(a)),.48));out[1]=(float)(.22*scale*Math.signum(Math.sin(a))*Math.pow(Math.abs(Math.sin(a)),.48));break;
            default:double q=t*5;int z=(int)q;double v=q-z;angle=-Math.PI/2+z*4*Math.PI/5;double next=angle+4*Math.PI/5;out[0]=(float)(.35*((1-v)*Math.cos(angle)+v*Math.cos(next)));out[1]=(float)(.25*((1-v)*Math.sin(angle)+v*Math.sin(next)));break;
        }
    }
    private void drawVariant(Canvas c,float s,float x,float y,float t,boolean motion){
        int lanes=shape.equals("Bloom")?3:shape.equals("Constellation")?1:2;
        p.setStrokeCap(Paint.Cap.ROUND);p.setStrokeJoin(Paint.Join.ROUND);p.setStyle(Paint.Style.STROKE);p.setStrokeWidth(Math.max(1,s*.012f));p.setColor(accent);
        for(int lane=0;lane<lanes;lane++){p.setAlpha(lane==0?82:54);c.drawPath(variantPaths[lane],p);}
        p.setStyle(Paint.Style.FILL);p.setAlpha(217);float core=s*.0425f*(1+.12f*(float)Math.sin(t*2*Math.PI));c.save();if(shape.equals("Prism")||shape.equals("Constellation"))c.rotate(45,x,y);c.drawRoundRect(x-core,y-core,x+core,y+core,s*.025f,s*.025f,p);c.restore();
        for(int i=0;i<6;i++){int lane=i%lanes;signalPoint(lane,(lane%2==0?t:-t)+i*.163,point);float py=y+s*point[1]+(style.equals("Glitch")?s*.006f*(float)Math.sin(t*16*Math.PI):0);
            float alpha=style.equals("Minimal")?.8f:style.equals("Flicker")?.74f+.18f*(float)Math.sin(t*2*Math.PI+i):.68f+.28f*(float)Math.sin(t*2*Math.PI+i);
            float radius=s*(i<lanes?.024f:.012f)*(style.equals("Pulse")?.85f+.15f*(float)Math.sin(t*2*Math.PI+i):1);p.setAlpha((int)(255*alpha));c.drawCircle(x+s*point[0],py,radius,p);}
        p.setAlpha(255);if(motion){if(style.equals("Minimal"))postInvalidateDelayed(66);else postInvalidateOnAnimation();}
    }
    @Override protected void onDraw(Canvas c){
        super.onDraw(c);float s=Math.min(getWidth(),getHeight()/.64f);if(s<=0)return;
        float x=getWidth()/2f,y=getHeight()/2f,left=x-s*.37f,w=s*.74f,h=s*.22f;
        boolean motion=motionAllowed&&!style.equals("Disabled")&&ValueAnimator.areAnimatorsEnabled()&&isShown()&&hasWindowFocus();
        float period=style.equals("Minimal")?4200:style.equals("Pulse")?3000:2400;
        float t=motion?((SystemClock.uptimeMillis()-epoch)%((long)period))/period:.24f;
        ensureGeometry(s,x,y);if(!shape.equals("WaveLink")){drawVariant(c,s,x,y,t,motion);return;}
        p.setStrokeCap(Paint.Cap.ROUND);p.setStrokeJoin(Paint.Join.ROUND);p.setStyle(Paint.Style.STROKE);p.setColor(accent);p.setAlpha(57);p.setStrokeWidth(Math.max(1,s*.012f));
        c.drawPath(upper,p);c.drawPath(lower,p);
        // A soft central relay, with a signal-dependent breathing halo.
        float breath=motion?(float)(.5-.5*Math.cos(2*Math.PI*t)):.5f;
        p.setStyle(Paint.Style.FILL);p.setAlpha(14+(int)(15*breath));float halo=s*(.095f+.018f*breath);c.drawRoundRect(x-halo,y-halo,x+halo,y+halo,s*.034f,s*.034f,p);
        p.setAlpha(210);float core=s*.038f;c.save();c.rotate(45,x,y);c.drawRoundRect(x-core,y-core,x+core,y+core,s*.014f,s*.014f,p);c.restore();
        for(int i=0;i<2;i++){
            float cx=left+i*w;float radius=s*.061f;p.setColor(line);p.setAlpha(255);p.setStyle(Paint.Style.STROKE);p.setStrokeWidth(Math.max(1,s*.012f));
            c.drawRoundRect(cx-radius,y-radius,cx+radius,y+radius,s*.021f,s*.021f,p);
            p.setColor(accent);p.setStyle(Paint.Style.FILL);p.setAlpha(170);c.drawCircle(cx,y,s*.016f,p);
        }
        for(int i=0;i<6;i++){
            int sign=i<3?1:-1;float phase=(t+(i%3)*.13f+(sign<0?.42f:0))%1;
            float u=sign>0?phase:1-phase;float px=left+w*u,py=y+sign*h*curve(u);
            float envelope=(float)Math.sin(Math.PI*phase);float scale=1;
            if(style.equals("Pulse"))scale=.75f+.4f*envelope;
            if(style.equals("Glitch")&&motion)py+=s*.008f*(float)Math.sin(phase*Math.PI*8);
            float a=style.equals("Minimal")?.75f:style.equals("Flicker")?.68f+.3f*envelope:.18f+.82f*envelope;
            p.setColor(accent);p.setStyle(Paint.Style.FILL);p.setAlpha((int)(255*a));float rr=s*(i%3==0?.024f:.012f)*scale;c.drawCircle(px,py,rr,p);
        }
        p.setAlpha(255);
        if(motion){if(style.equals("Minimal"))postInvalidateDelayed(66);else postInvalidateOnAnimation();}
    }
    @Override public void onWindowFocusChanged(boolean f){super.onWindowFocusChanged(f);invalidate();}
    @Override protected void onVisibilityChanged(View v,int state){super.onVisibilityChanged(v,state);if(state==VISIBLE)invalidate();}
}
