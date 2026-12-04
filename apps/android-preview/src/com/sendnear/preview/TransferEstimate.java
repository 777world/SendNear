package com.sendnear.preview;

/** Deterministic phase-local ETA from actual byte observations and a monotonic clock.
 * No UI dependencies, no guessed future phases, no stale estimate after a stall. */
final class TransferEstimate {
    enum State { CALCULATING, RUNNING, STALLED, FINALIZING }
    static final class Sample {
        final State state;
        final long remaining, seconds;
        final double bytesPerSecond;
        Sample(State state,long remaining,long seconds,double rate){
            this.state=state;this.remaining=remaining;this.seconds=seconds;this.bytesPerSecond=rate;
        }
    }
    private String phase;
    private long total, sampleBytes, sampleMs, observedBytes, observedMs, motionMs;
    private double rate;
    private boolean ready, stalled;
    void reset(){ready=false;stalled=false;rate=0;phase=null;}
    private void begin(String p,long done,long size,long now){
        ready=true;stalled=false;phase=p;total=size;sampleBytes=observedBytes=done;
        sampleMs=observedMs=motionMs=now;rate=0;
    }
    Sample update(String p,long done,long size,long now){
        if(size<0||done<0||done>size||p==null) { reset();return new Sample(State.CALCULATING,0,0,0); }
        long left=size-done;
        if(!ready||!p.equals(phase)||size!=total||done<observedBytes||now<observedMs||now-observedMs>=3000){
            begin(p,done,size,now);
        }else{
            boolean moved=done>observedBytes;
            if(moved){
                if(stalled||now-motionMs>=3000){begin(p,done,size,now);}
                else motionMs=now;
            }
            if(!moved&&now-motionMs>=3000){
                stalled=true;rate=0;sampleMs=now;sampleBytes=done;
            }else if(!stalled&&now-sampleMs>=500){
                double instant=(done-sampleBytes)*1000.0/(now-sampleMs);
                if(instant>0)rate=rate==0?instant:rate*.65+instant*.35;
                sampleMs=now;sampleBytes=done;
            }
            observedBytes=done;observedMs=now;
        }
        if(left==0)return new Sample(State.FINALIZING,0,0,0);
        if(stalled)return new Sample(State.STALLED,left,0,0);
        if(rate<=1)return new Sample(State.CALCULATING,left,0,0);
        return new Sample(State.RUNNING,left,Math.max(1,(long)Math.ceil(left/rate)),rate);
    }
    static String duration(long seconds){
        return seconds>=3600?String.format(java.util.Locale.ROOT,"%d:%02d:%02d",seconds/3600,(seconds/60)%60,seconds%60):
            String.format(java.util.Locale.ROOT,"%d:%02d",seconds/60,seconds%60);
    }
}
