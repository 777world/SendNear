package com.sendnear.preview;

/** Locally authorized destination callbacks. JNI never accepts a remote descriptor. */
interface ReceiveDestination extends AutoCloseable {
    default void preallocate(String group)throws Exception{}
    int prepare(String name,long size,String hash)throws Exception;
    String complete()throws Exception;
    default String completeWithMode(String mode)throws Exception{
        if(!"secure_storage".equals(mode))throw new java.io.IOException("Unsupported destination completion mode");
        return complete();
    }
    @Override void close();
}
