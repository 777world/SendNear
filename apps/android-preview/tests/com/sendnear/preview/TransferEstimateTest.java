package com.sendnear.preview;
import java.nio.file.*;
import java.util.Locale;
public class TransferEstimateTest {
    public static void main(String[] args)throws Exception{
        TransferEstimate e=new TransferEstimate();String previous="";int count=0;
        for(String line:Files.readAllLines(Paths.get(args[0])).subList(1,Files.readAllLines(Paths.get(args[0])).size())){
            if(line.trim().isEmpty())continue;
            String[] r=line.split(",");
            if(!previous.equals(r[0])){e.reset();previous=r[0];}
            TransferEstimate.Sample s=e.update(r[1],Long.parseLong(r[2]),Long.parseLong(r[3]),Long.parseLong(r[4]));
            if(!s.state.name().equals(r[5])||s.seconds!=Long.parseLong(r[6]))
                throw new AssertionError(line+" actual "+s.state+" "+s.seconds);
            count++;
        }
        if(!TransferEstimate.duration(3661).equals("1:01:01")||!TransferEstimate.duration(61).equals("1:01"))throw new AssertionError("Duration");
        System.out.println("PASS Android estimator "+count+" common vectors + duration formatting");
    }
}
