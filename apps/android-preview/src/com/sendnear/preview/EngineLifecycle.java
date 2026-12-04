package com.sendnear.preview;

import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.BooleanSupplier;

/** Process-wide coordination for the process-wide JNI engine. */
final class EngineLifecycle {
    private EngineLifecycle() {}

    // Keep the queue alive across Activity recreation. Never shut it down from an Activity.
    static final ExecutorService REQUESTS = Executors.newSingleThreadExecutor(task -> {
        Thread thread = new Thread(task, "SendNear-engine");
        thread.setDaemon(true);
        return thread;
    });

    interface CheckedAction {
        void run() throws Exception;
    }

    static final VisibilityLease VISIBILITY = new VisibilityLease();

    /** Serialize native presence transitions and prevent a retired Activity hiding its successor. */
    static final class VisibilityLease {
        private Object owner;

        synchronized void start(Object token, BooleanSupplier active, CheckedAction action)
                throws Exception {
            if (!active.getAsBoolean()) return;
            action.run();
            owner = token;
        }

        synchronized void stop(Object token, BooleanSupplier inactive,
                               Runnable stopNative, Runnable releaseLocal) {
            if (!inactive.getAsBoolean()) return;
            try {
                if (owner == token) {
                    owner = null;
                    stopNative.run();
                }
            } finally {
                releaseLocal.run();
            }
        }
    }
}
