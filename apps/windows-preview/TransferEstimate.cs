using System;
using System.Globalization;

namespace SendNear.Preview;

// Deterministic phase-local ETA. Same sampling and stall policy as Android.
internal sealed class TransferEstimate {
    internal enum State { Calculating, Running, Stalled, Finalizing }
    internal readonly record struct Sample(State Status, ulong Remaining, ulong Seconds, double BytesPerSecond);
    private ulong phase,total,sampleBytes,observedBytes;
    private long sampleMs,observedMs,motionMs;
    private double rate;
    private bool ready,stalled;
    internal void Reset(){ready=false;stalled=false;rate=0;}
    private void Begin(ulong p,ulong done,ulong size,long now){
        ready=true;stalled=false;phase=p;total=size;sampleBytes=observedBytes=done;
        sampleMs=observedMs=motionMs=now;rate=0;
    }
    internal Sample Update(ulong p,ulong done,ulong size,long now){
        if(done>size){Reset();return new(State.Calculating,0,0,0);}
        ulong left=size-done;
        if(!ready||p!=phase||size!=total||done<observedBytes||now<observedMs||now-observedMs>=3000){
            Begin(p,done,size,now);
        }else{
            bool moved=done>observedBytes;
            if(moved){
                if(stalled||now-motionMs>=3000)Begin(p,done,size,now);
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
        if(left==0)return new(State.Finalizing,0,0,0);
        if(stalled)return new(State.Stalled,left,0,0);
        if(rate<=1)return new(State.Calculating,left,0,0);
        return new(State.Running,left,(ulong)Math.Max(1,Math.Ceiling(left/rate)),rate);
    }
    internal static string Duration(ulong seconds)=>seconds>=3600
        ? FormattableString.Invariant($"{seconds/3600}:{seconds/60%60:00}:{seconds%60:00}")
        : FormattableString.Invariant($"{seconds/60}:{seconds%60:00}");
}
