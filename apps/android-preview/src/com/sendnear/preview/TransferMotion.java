package com.sendnear.preview;

/** Shared visual semantics with the desktop client; no transport decisions. */
final class TransferMotion {
    static final String[] SHAPES={"Flow","Bridge","Stack","Tunnel","Handshake","Minimal"};
    static final String[] STYLES={"Fluid","Snap","Fade","Settle","Minimal","Disabled"};
    static String shape(String value){
        if(value==null)return "Flow";
        for(String s:SHAPES)if(s.equals(value))return s;
        switch(value){case "Halo":return "Bridge";case "Prism":return "Stack";case "Bloom":return "Handshake";case "Flux":return "Tunnel";default:return "Flow";}
    }
    static String style(String value){
        if(value==null)return "Fluid";
        for(String s:STYLES)if(s.equals(value))return s;
        switch(value){case "Glitch":return "Snap";case "Flicker":return "Fade";case "Pulse":return "Settle";default:return "Fluid";}
    }
    static int lanes(String shape){return shape.equals("Tunnel")?3:shape.equals("Handshake")?2:1;}
    static int packets(String shape){return shape.equals("Minimal")?1:shape.equals("Tunnel")?6:shape.equals("Stack")?3:shape.equals("Handshake")?2:4;}
    static float y(String shape,float u,int lane){
        switch(shape){
            case "Bridge":return .32f-.115f*(float)Math.sin(Math.PI*u);
            case "Stack":return .32f+.065f*(float)Math.sin(2*Math.PI*u);
            case "Tunnel":return .32f+(lane-1)*.072f;
            case "Handshake":return .32f+(lane==0?-1:1)*.066f*(float)Math.sin(Math.PI*u);
            default:return .32f;
        }
    }
    static float clamp(float v){return Math.max(0,Math.min(1,v));}
    static float position(float value,int index,int count,boolean measured){
        float offset=index/(float)count;
        if(value<0)return .2f+offset*.62f;
        if(measured)return clamp(value-offset*.33f);
        return (value+offset)%1f;
    }
    static float measured(long phase,long done,long total,boolean blocked){
        return phase==3&&total>0&&!blocked?clamp((float)((double)Math.max(0,done)/total)):-1f;
    }
    static long period(String style){return style.equals("Minimal")?4000:style.equals("Settle")?2600:style.equals("Snap")?1650:2200;}
}
