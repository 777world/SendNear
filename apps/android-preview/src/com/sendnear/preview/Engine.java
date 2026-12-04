package com.sendnear.preview;

public final class Engine {
    static { System.loadLibrary("sendnear_engine"); }
    private Engine() {}
    static native String runNative(String privateDirectory, String mode);
    public static native String requestNative(String privateDirectory, String request);
    public static native boolean stopPresence();
    static native long[] progress();
    static native boolean cancel();
}
