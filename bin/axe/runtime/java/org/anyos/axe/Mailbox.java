package org.anyos.axe;

import android.content.Intent;
import android.os.SystemClock;
import android.util.Log;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;

/** In the services that all apps share: messages for apps that are closed. They wait until the app runs. */
final class Mailbox {
    private static final int EACH = 32, APPS = 64;
    /** After that the user learns nothing new from it, or the app cannot start. */
    private static final long KEEP_MS = 600_000, AGAIN_MS = 8_000;

    private static final class Letter {
        final Intent what;
        final long since = SystemClock.elapsedRealtime();
        Letter(Intent what) { this.what = what; }
    }
    private static final Map<String, ArrayDeque<Letter>> all = new LinkedHashMap<>();

    static boolean takes(Intent i) { return "com.google.android.c2dm.intent.RECEIVE".equals(i.getAction()); }

    /**
     * After every new connection Google sends again what it does not know to have
     * arrived. microG names two or more messages in a way that Google does not
     * understand, so each would come twice.
     */
    private static final File SEEN = new File("/data/axe-seen");
    private static final int NAMES = 500;
    private static LinkedHashSet<String> seen;

    /** True the first time a message comes. */
    static boolean fresh(Intent i) {
        String name = i.getStringExtra("google.message_id");
        if (name == null || name.isEmpty()) return true;
        synchronized (SEEN) {
            if (seen == null) try {
                seen = new LinkedHashSet<>(Files.readAllLines(SEEN.toPath()));
            } catch (IOException | RuntimeException e) {
                seen = new LinkedHashSet<>();
            }
            if (!seen.add(name)) return false;
            while (seen.size() > NAMES) seen.remove(seen.iterator().next());
            try {
                File next = new File(SEEN.getPath() + ".new");
                Files.write(next.toPath(), seen);
                if (!next.renameTo(SEEN)) throw new IOException("rename");
            } catch (IOException e) {
                Log.w("AXE", "messages", e);
            }
            return true;
        }
    }

    static void put(String app, Intent i) {
        keep(app, i);
        Log.i("AXE", "AXE_MESSAGE waits for " + app);
        Keeper.wake(app);
        again(app, AGAIN_MS);
    }
    /** The app may just have been closing, or its package was being replaced. */
    private static void again(String app, long wait) {
        if (wait > KEEP_MS) return;
        Activities.main.postDelayed(() -> {
            synchronized (all) { if (!all.containsKey(app)) return; }
            Keeper.wake(app);
            again(app, wait * 2);
        }, wait);
    }
    static void keep(String app, Intent i) {
        synchronized (all) {
            long now = SystemClock.elapsedRealtime();
            for (Iterator<ArrayDeque<Letter>> q = all.values().iterator(); q.hasNext(); ) {
                ArrayDeque<Letter> old = q.next();
                old.removeIf(l -> now - l.since > KEEP_MS);
                if (old.isEmpty()) q.remove();
            }
            ArrayDeque<Letter> box = all.get(app);
            if (box == null) {
                if (all.size() >= APPS) all.remove(all.keySet().iterator().next());
                all.put(app, box = new ArrayDeque<>());
            }
            if (box.size() >= EACH) box.removeFirst();
            box.add(new Letter(new Intent(i)));
        }
    }

    /** Everything that waits for this app. */
    static List<Intent> take(String app) {
        List<Intent> out = new ArrayList<>();
        synchronized (all) {
            ArrayDeque<Letter> box = all.remove(app);
            long now = SystemClock.elapsedRealtime();
            if (box != null) for (Letter l : box) if (now - l.since <= KEEP_MS) out.add(l.what);
        }
        return out;
    }
    private Mailbox() {}
}
