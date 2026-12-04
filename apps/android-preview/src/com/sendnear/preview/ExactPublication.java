package com.sendnear.preview;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.security.MessageDigest;

/** Hash and optionally copy exactly the locally established file length. */
final class ExactPublication {
    interface Progress {void update(long done,long total);}
    static byte[] copy(InputStream source,OutputStream destination,long size,Progress progress)throws Exception{
        if(source==null||size<0||size>64L*1024*1024*1024)throw new IOException("Invalid publication source");
        MessageDigest digest=MessageDigest.getInstance("SHA-256");
        byte[] buffer=new byte[1024*1024];long done=0;
        while(done<size){
            int requested=(int)Math.min(buffer.length,size-done);
            int n=source.read(buffer,0,requested);
            if(n<=0||n>requested)throw new IOException("Publication source ended before its verified length");
            if(destination!=null)destination.write(buffer,0,n);
            digest.update(buffer,0,n);done+=n;
            if(progress!=null)progress.update(done,size);
        }
        if(source.read()!=-1)throw new IOException("Publication source grew beyond its verified length");
        return digest.digest();
    }
}
