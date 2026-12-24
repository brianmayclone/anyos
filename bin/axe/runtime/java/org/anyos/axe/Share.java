package org.anyos.axe;

import android.app.Activity;
import android.content.ContentResolver;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.util.Log;
import java.io.InputStream;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** What an app shares goes to anyOS: files where the user saves them, text to the clipboard. */
final class Share {
    private static final int MOST = 32;
    private static final ExecutorService worker = Executors.newSingleThreadExecutor(r -> new Thread(r, "axe-share"));

    private static final class Item {
        final InputStream data;
        final String name;
        Item(InputStream d, String n) { data = d; name = n; }
    }

    /** False if the request shares nothing that can be passed on. */
    static boolean start(Activities.Record source, String who, int request, Intent i, String type) {
        String action = i.getAction();
        if (!Intent.ACTION_SEND.equals(action) && !Intent.ACTION_SEND_MULTIPLE.equals(action)) return false;
        List<Uri> files = files(i);
        CharSequence text = i.getCharSequenceExtra(Intent.EXTRA_TEXT);
        if (files.isEmpty()) {
            if (text == null) return false;
            Host.send(Host.CLIPBOARD, text.toString());
            Host.send(Host.SHARED, "text");
            Activities.deliver(source, who, request, Activity.RESULT_OK, null);
            return true;
        }
        Handler main = new Handler(Looper.getMainLooper());
        worker.execute(() -> {
            // Many apps remove the file as soon as they are back.
            ArrayDeque<Item> open = new ArrayDeque<>();
            ContentResolver resolver = android.app.ActivityThread.currentApplication().getContentResolver();
            for (Uri u : files) {
                try {
                    InputStream in = resolver.openInputStream(u);
                    if (in != null) open.add(new Item(in, name(resolver, u, type)));
                } catch (Exception e) {
                    Log.w("AXE", "AXE_NOT_SHARED " + e);
                }
            }
            if (open.size() < files.size()) Host.send(Host.SHARED, "failed");
            main.post(() -> {
                Activities.deliver(source, who, request, open.isEmpty() ? Activity.RESULT_CANCELED : Activity.RESULT_OK, null);
                next(open);
            });
        });
        return true;
    }

    /** One dialog after the other. The first refusal ends them all. */
    private static void next(ArrayDeque<Item> open) {
        Item item = open.poll();
        if (item == null) return;
        Documents.save(item.name, target -> {
            if (target == null) {
                android.os.FileUtils.closeQuietly(item.data);
                for (Item rest : open) android.os.FileUtils.closeQuietly(rest.data);
                return;
            }
            worker.execute(() -> copy(item, target));
            next(open);
        });
    }

    private static void copy(Item item, Documents.Entry target) {
        try (InputStream in = item.data;
                ParcelFileDescriptor.AutoCloseOutputStream out =
                        new ParcelFileDescriptor.AutoCloseOutputStream(Documents.open(target, "wt"))) {
            long size = android.os.FileUtils.copy(in, out);
            Log.i("AXE", "AXE_SHARED " + size);
        } catch (Exception e) {
            Log.w("AXE", "AXE_NOT_SHARED " + e);
            Host.send(Host.SHARED, "failed");
        }
    }

    private static List<Uri> files(Intent i) {
        List<Uri> found = new ArrayList<>();
        Object stream = i.getExtras() == null ? null : i.getExtras().get(Intent.EXTRA_STREAM);
        if (stream instanceof Uri) found.add((Uri) stream);
        else if (stream instanceof List) for (Object o : (List<?>) stream) if (o instanceof Uri && found.size() < MOST) found.add((Uri) o);
        return found;
    }

    private static String name(ContentResolver resolver, Uri uri, String type) {
        String name = null;
        try (Cursor c = resolver.query(uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            int column = c == null ? -1 : c.getColumnIndex(OpenableColumns.DISPLAY_NAME);
            if (column >= 0 && c.moveToFirst()) name = c.getString(column);
        } catch (RuntimeException e) {
            Log.i("AXE", "AXE_NO_NAME " + e);
        }
        if (name == null || name.isEmpty()) name = uri.getLastPathSegment();
        name = name == null ? "" : name.substring(name.lastIndexOf('/') + 1);
        if (name.isEmpty()) name = "file";
        if (name.lastIndexOf('.') <= 0) {
            String real = resolver.getType(uri);
            String end = android.webkit.MimeTypeMap.getSingleton().getExtensionFromMimeType(real != null ? real : type);
            if (end != null) name += "." + end;
        }
        return name;
    }
    private Share() {}
}
