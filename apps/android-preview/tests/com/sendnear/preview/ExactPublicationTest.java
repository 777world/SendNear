package com.sendnear.preview;
import java.io.*;
import java.security.MessageDigest;
import java.util.Arrays;
final class ExactPublicationTest{
    static void check(boolean value,String label){if(!value)throw new AssertionError(label);}
    static void reject(InputStream in,long n)throws Exception{
        try{ExactPublication.copy(in,null,n,null);throw new AssertionError("Invalid length accepted");}catch(IOException expected){}
    }
    public static void main(String[] args)throws Exception{
        for(int size:new int[]{0,1,1048576,1048593,3*1048576+7}){
            byte[] input=new byte[size];new java.util.Random(42).nextBytes(input);
            ByteArrayOutputStream out=new ByteArrayOutputStream();
            long[] progress={0};
            byte[] hash=ExactPublication.copy(new ByteArrayInputStream(input),out,size,(done,total)->{
                check(done>=progress[0]&&done<=total&&total==size,"progress");
                progress[0]=done;
            });
            check(Arrays.equals(input,out.toByteArray()),"copied bytes");
            check(MessageDigest.isEqual(hash,MessageDigest.getInstance("SHA-256").digest(input)),"hash");
            check(progress[0]==size,"progress end");
        }
        reject(new ByteArrayInputStream(new byte[3]),4);
        reject(new ByteArrayInputStream(new byte[4]),3);
        reject(new ByteArrayInputStream(new byte[1]),0);
        reject(new ByteArrayInputStream(new byte[0]),-1);
        reject(new ByteArrayInputStream(new byte[0]),64L*1024*1024*1024+1);
        reject(new InputStream(){public int read(){return 0;}public int read(byte[] b,int o,int n){return 0;}},10);
        final long[] calls={0};
        reject(new InputStream(){public int read(){calls[0]++;return 42;}public int read(byte[] b,int o,int n){calls[0]++;Arrays.fill(b,o,o+n,(byte)42);return n;}},3);
        check(calls[0]==2,"unbounded provider consumed beyond one sentinel byte");
        System.out.println("PASS exact publication: empty, tails, SHA-256, progress, truncation, growth, invalid limits and endless provider");
    }
}
