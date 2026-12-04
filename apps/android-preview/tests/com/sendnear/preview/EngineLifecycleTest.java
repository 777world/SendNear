package com.sendnear.preview;

import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicInteger;

/** Plain Java regression test; no Android runtime or signing credentials needed. */
public final class EngineLifecycleTest {
    private static void check(boolean ok, String message) {
        if (!ok) throw new AssertionError(message);
    }

    public static void main(String[] args) throws Exception {
        CountDownLatch entered = new CountDownLatch(1);
        CountDownLatch release = new CountDownLatch(1);
        AtomicInteger active = new AtomicInteger();
        AtomicInteger peak = new AtomicInteger();
        Future<?> retiring = EngineLifecycle.REQUESTS.submit(() -> {
            peak.accumulateAndGet(active.incrementAndGet(), Math::max);
            entered.countDown();
            try {
                check(release.await(5, TimeUnit.SECONDS), "release timeout");
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                throw new AssertionError(e);
            } finally {
                active.decrementAndGet();
            }
        });
        check(entered.await(5, TimeUnit.SECONDS), "retiring request not started");
        Future<?> replacement = EngineLifecycle.REQUESTS.submit(() -> {
            peak.accumulateAndGet(active.incrementAndGet(), Math::max);
            active.decrementAndGet();
        });
        try {
            try {
                replacement.get(100, TimeUnit.MILLISECONDS);
                throw new AssertionError("replacement ran while retiring request was active");
            } catch (TimeoutException expected) {
                // The replacement must wait for the shared process queue.
            }
        } finally {
            release.countDown();
        }
        retiring.get(5, TimeUnit.SECONDS);
        replacement.get(5, TimeUnit.SECONDS);
        check(peak.get() == 1, "JNI requests overlapped");

        EngineLifecycle.VisibilityLease lease = new EngineLifecycle.VisibilityLease();
        Object oldActivity = new Object(), newActivity = new Object(), failed = new Object();
        AtomicInteger nativeStops = new AtomicInteger(), localReleases = new AtomicInteger();
        lease.start(oldActivity, () -> true, () -> {});
        lease.start(newActivity, () -> true, () -> {});
        lease.stop(oldActivity, () -> true, nativeStops::incrementAndGet, localReleases::incrementAndGet);
        check(nativeStops.get() == 0 && localReleases.get() == 1, "stale stop hid replacement");
        try {
            lease.start(failed, () -> true, () -> { throw new Exception("simulated failure"); });
            throw new AssertionError("failed start returned success");
        } catch (Exception expected) {
            check("simulated failure".equals(expected.getMessage()), "wrong failure");
        }
        lease.stop(failed, () -> true, nativeStops::incrementAndGet, localReleases::incrementAndGet);
        check(nativeStops.get() == 0, "failed start acquired ownership");
        lease.stop(newActivity, () -> false, nativeStops::incrementAndGet, localReleases::incrementAndGet);
        check(nativeStops.get() == 0, "resumed owner was stopped");
        lease.stop(newActivity, () -> true, nativeStops::incrementAndGet, localReleases::incrementAndGet);
        lease.stop(newActivity, () -> true, nativeStops::incrementAndGet, localReleases::incrementAndGet);
        check(nativeStops.get() == 1, "native stop was not owner-only and idempotent");
        System.out.println("PASS serialized process requests; owner-only presence shutdown; failed start and resumed owner");
    }
}
