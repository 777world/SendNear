package com.sendnear.preview;

import android.content.Context;
import android.net.wifi.WifiManager;
import org.json.JSONObject;
import java.io.File;
import java.io.IOException;

/** Native request adapter and scoped multicast resource ownership. */
final class EngineClient {
    private final Context context;
    private final File root;

    EngineClient(Context context, File root) {
        this.context = context.getApplicationContext();
        if (!root.isAbsolute()) throw new IllegalArgumentException("App root must be absolute");
        this.root = root;
    }

    String activeTransferId() throws Exception {
        JSONObject transfer = request(new JSONObject().put("op", "transfer_active"), null).optJSONObject("transfer");
        return transfer != null && transfer.optBoolean("can_cancel") ? transfer.getString("id") : null;
    }

    boolean cancel(String id) throws Exception {
        return request(new JSONObject().put("op", "transfer_cancel").put("id", id), null).optBoolean("cancel_requested");
    }

    JSONObject request(JSONObject request, ReceiveDestination destination) throws Exception {
        WifiManager.MulticastLock lock = null;
        try {
            String operation = request.optString("op");
            if (operation.equals("discover") || operation.equals("nearby") ||
                operation.equals("presence_start") || (operation.startsWith("offer_") &&
                !operation.equals("offer_inbox")) || request.optBoolean("listen")) {
                WifiManager wifi = (WifiManager) context.getSystemService(Context.WIFI_SERVICE);
                if (wifi != null) {
                    lock = wifi.createMulticastLock("SendNear-discovery");
                    lock.setReferenceCounted(false);
                    lock.acquire();
                }
            }
            String raw = destination == null
                ? Engine.requestNative(root.getAbsolutePath(), request.toString())
                : Engine.receiveNative(root.getAbsolutePath(), request.toString(), destination);
            if (raw == null) throw new IOException("Native engine failed");
            return decode(raw);
        } finally {
            if (lock != null && lock.isHeld()) lock.release();
        }
    }

    static JSONObject decode(String raw) throws Exception {
        JSONObject response = new JSONObject(raw);
        String warning = response.optString("warning", "");
        String suffix = warning.isEmpty() ? "" : " · " + warning;
        if (!response.optBoolean("ok"))
            throw new IOException(response.optString("error", "Operation failed") + suffix);
        JSONObject data = response.getJSONObject("data");
        if (!warning.isEmpty()) data.put("message", data.optString("message", "Transfer completed") + suffix);
        return data;
    }
}
