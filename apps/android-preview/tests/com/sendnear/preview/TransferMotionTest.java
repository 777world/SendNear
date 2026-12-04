package com.sendnear.preview;

final class TransferMotionTest {
    static void check(boolean value,String name){if(!value)throw new AssertionError(name);}
    public static void main(String[] args){
        String[] legacy={"WaveLink","Halo","Prism","Bloom","Flux","Constellation"};
        String[] expected={"Flow","Bridge","Stack","Handshake","Tunnel","Flow"};
        for(int i=0;i<legacy.length;i++)check(TransferMotion.shape(legacy[i]).equals(expected[i]),legacy[i]);
        String[] old={"Smooth","Glitch","Flicker","Pulse","Minimal","Disabled"};
        for(int i=0;i<old.length;i++)check(TransferMotion.style(old[i]).equals(TransferMotion.STYLES[i]),old[i]);
        check(TransferMotion.shape(null).equals("Flow"),"default shape");
        check(TransferMotion.style("unknown").equals("Fluid"),"default style");
        int cases=0;
        for(String shape:TransferMotion.SHAPES){
            check(TransferMotion.shape(shape).equals(shape),shape);
            int lanes=TransferMotion.lanes(shape),count=TransferMotion.packets(shape);
            for(int lane=0;lane<lanes;lane++)for(int step=0;step<=100;step++){
                float y=TransferMotion.y(shape,step/100f,lane);
                check(Float.isFinite(y)&&y>=.17f&&y<=.47f,shape+" path bounds");cases++;
            }
            for(int packet=0;packet<count;packet++){
                float previous=-1;
                for(int step=0;step<=100;step++){
                    float position=TransferMotion.position(step/100f,packet,count,true);
                    check(position>=previous&&position>=0&&position<=1,shape+" monotonic measured");
                    check(position==TransferMotion.position(step/100f,packet,count,true),"deterministic");
                    previous=position;cases++;
                }
            }
        }
        check(TransferMotion.measured(3,50,100,false)==.5f,"actual bytes");
        check(TransferMotion.measured(3,200,100,false)==1f,"clamp");
        check(TransferMotion.measured(3,-20,100,false)==0f,"negative clamp");
        for(int phase:new int[]{0,1,2,4,5})check(TransferMotion.measured(phase,50,100,false)<0,"phase "+phase);
        check(TransferMotion.measured(3,50,100,true)<0,"cancellation and saving");
        check(TransferMotion.measured(3,0,0,false)<0,"unknown total");
        System.out.println("PASS six geometries, six styles, legacy mappings, phase gating, "+cases+" bounded/monotonic samples");
    }
}
