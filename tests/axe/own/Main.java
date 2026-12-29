package org.anyos.test.own;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Color;
import android.os.Bundle;
import android.os.Environment;
import android.util.Log;
import android.view.View;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.Arrays;

/**
 * An app keeps files in the folders of the user. The runner looks for the real
 * ones in anyOS, and puts Downloads/taken.txt there before. Each start is one
 * step: the app finds out from its own storage which one it is.
 */
public class Main extends Activity {
    static final File PICTURES = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_PICTURES),
            DOWNLOAD = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS),
            CAMERA = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DCIM);
    static int bad;

    static void check(String what, boolean good) {
        if (!good) bad++;
        Log.i("OWN_TEST", (good ? "ok " : "FAILED ") + what);
    }
    static void done(String step) { Log.i("OWN_TEST", "OWN_DONE " + step + " " + (bad == 0 ? "good" : bad + " bad")); }
    static String read(File f) throws IOException { return new String(Files.readAllBytes(f.toPath()), StandardCharsets.UTF_8); }
    static void write(File f, String text, boolean more) throws IOException {
        try (FileOutputStream out = new FileOutputStream(f, more)) { out.write(text.getBytes(StandardCharsets.UTF_8)); }
    }
    static boolean has(File folder, String name) {
        String[] all = folder.list();
        return all != null && Arrays.asList(all).contains(name);
    }
    interface Step { void run() throws Exception; }
    static boolean refused(Step s) {
        try { s.run(); return false; } catch (Exception e) { return true; }
    }

    @Override public void onCreate(Bundle b) {
        super.onCreate(b);
        View v = new View(this);
        v.setBackgroundColor(Color.WHITE);
        setContentView(v);
        new Thread(() -> {
            File state = new File(getFilesDir(), "second");
            String step = state.exists() ? "SECOND" : "FIRST";
            try { if (state.exists()) second(); else { first(); state.createNewFile(); } } catch (Throwable e) { Log.e("OWN_TEST", "stopped", e); bad++; }
            done(step);
            if (step.equals("FIRST")) startService(new Intent(this, Other.class));
        }).start();
    }

    private void first() throws Exception {
        File folder = new File(PICTURES, "Own"), f = new File(folder, "first.txt");
        check("no folder, no file", refused(() -> write(f, "x", false)) && !f.exists());
        check("folder", folder.mkdirs() && folder.isDirectory());
        write(f, "one", false);
        write(f, " two", true);
        check("written and added to", read(f).equals("one two") && f.length() == 7 && has(folder, "first.txt"));
        check("just now", Math.abs(System.currentTimeMillis() - f.lastModified()) < 120000);
        check("not made twice", !f.createNewFile() && refused(() -> Files.createFile(f.toPath())) && read(f).equals("one two"));
        try (RandomAccessFile r = new RandomAccessFile(new File(folder, "random.bin"), "rw")) {
            r.write(new byte[100000]);
            r.seek(50000);
            r.write(7);
            r.seek(49999);
            check("read and written at once", r.read() == 0 && r.read() == 7 && r.length() == 100000);
            r.setLength(1000);
        }
        check("shorter", new File(folder, "random.bin").length() == 1000);
        File old = new File(folder, "old.txt");
        write(old, "old", false);
        check("time", old.setLastModified(1600000000000L) && old.lastModified() == 1600000000000L);

        File part = new File(DOWNLOAD, "a.part"), whole = new File(DOWNLOAD, "a.pdf");
        write(whole, "before", false);
        write(part, "document", false);
        check("another name", part.renameTo(whole) && !part.exists() && read(whole).equals("document") && !has(DOWNLOAD, "a.part"));

        // Somebody else has a file of this name.
        File taken = new File(DOWNLOAD, "taken.txt");
        check("not shown", !taken.exists() && refused(() -> read(taken)) && !taken.delete());
        write(taken, "of the app", false);
        check("own one of the same name", read(taken).equals("of the app"));

        File inside = new File(getFilesDir(), "inside.txt"), outside = new File(DOWNLOAD, "moved.txt");
        write(inside, "from inside", false);
        inside.setLastModified(1600000000000L);
        check("moved to the user", inside.renameTo(outside) && !inside.exists() && read(outside).equals("from inside")
                && outside.lastModified() == 1600000000000L);
        File back = new File(getFilesDir(), "back.txt"), hidden = new File(DOWNLOAD, "hidden.txt");
        write(hidden, "back again", false);
        check("moved back", hidden.renameTo(back) && !hidden.exists() && read(back).equals("back again") && !has(DOWNLOAD, "hidden.txt"));

        File gone = new File(folder, "gone.txt");
        write(gone, "x", false);
        check("deleted", gone.delete() && !gone.exists() && !has(folder, "gone.txt") && !gone.delete());
        File tree = new File(PICTURES, "Tree/below"), other = new File(PICTURES, "Other");
        tree.mkdirs();
        write(new File(tree, "leaf.txt"), "leaf", false);
        check("whole folder", new File(PICTURES, "Tree").renameTo(other) && read(new File(other, "below/leaf.txt")).equals("leaf"));
        CAMERA.mkdirs();
        write(new File(CAMERA, "photo.txt"), "photo", false);
        write(new File(folder, "user deletes this.txt"), "x", false);
        write(new File(folder, "Ä 100%\u00a0\uD83D\uDE00.txt"), "name", false);
        check("any name", has(folder, "Ä 100%\u00a0\uD83D\uDE00.txt"));
        check("empty file", new File(folder, "empty.txt").createNewFile() && new File(folder, "empty.txt").length() == 0);
        check("not out of the folder", refused(() -> write(new File("/data/media/0/Pictures/../../../../Users/root/x"), "x", false)));
        for (int round = 0; round < 3; round++) speed();
        System.loadLibrary("own");
        int n = calls(folder.getPath());
        check("native code " + n, n == 127);
    }

    private void speed() throws Exception {
        File folder = new File(PICTURES, "Many");
        folder.mkdirs();
        String[] what = {"create", "open", "stat", "delete"};
        for (int k = 0; k < what.length; k++) {
            long[] t = new long[500];
            for (int i = 0; i < t.length; i++) {
                File f = new File(folder, "f" + i);
                long a = System.nanoTime();
                if (k == 0) try (FileOutputStream o = new FileOutputStream(f)) { o.write(new byte[4096]); }
                if (k == 1) try (FileInputStream in = new FileInputStream(f)) { in.read(); }
                if (k == 2 && f.length() != 4096) throw new IOException("length");
                if (k == 3 && !f.delete()) throw new IOException("delete");
                t[i] = System.nanoTime() - a;
            }
            long all = 0;
            for (long x : t) all += x;
            Arrays.sort(t);
            Log.i("OWN_TEST", "speed " + what[k] + " all_ms=" + all / 1000000 + " median_us=" + t[250] / 1000 + " p95_us=" + t[475] / 1000);
        }
    }

    private void second() throws Exception {
        File folder = new File(PICTURES, "Own");
        check("still there", read(new File(folder, "first.txt")).equals("one two") && read(new File(DOWNLOAD, "taken.txt")).equals("of the app"));
        check("the other one, too", read(new File(folder, "other.txt")).equals("other"));
        check("deleted by the user", !new File(folder, "user deletes this.txt").exists() && !has(folder, "user deletes this.txt"));
        check("changed by the user", read(new File(folder, "old.txt")).startsWith("new"));
    }
    static native int calls(String folder);
}
