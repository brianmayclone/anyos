package org.anyos.test.loads;

import android.app.Activity;
import android.app.DownloadManager;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.os.Environment;
import android.os.ParcelFileDescriptor;
import android.security.KeyChain;
import android.util.Log;
import java.io.*;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.SynchronousQueue;
import java.util.concurrent.TimeUnit;

/** Loads files from a small server of its own through the DownloadManager. */
public class Main extends Activity {
    private static final int SIZE = 300_000;
    private final LinkedBlockingQueue<Long> ended = new LinkedBlockingQueue<>();
    private DownloadManager loads;
    private String server;
    private int wrong;

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        loads = getSystemService(DownloadManager.class);
        registerReceiver(new BroadcastReceiver() {
            @Override public void onReceive(Context c, Intent i) { ended.add(i.getLongExtra(DownloadManager.EXTRA_DOWNLOAD_ID, -1)); }
        }, new IntentFilter(DownloadManager.ACTION_DOWNLOAD_COMPLETE), Context.RECEIVER_EXPORTED);
        new Thread(() -> {
            try { test(); } catch (Throwable e) { Log.e("LOADS_TEST", "failed", e); wrong++; }
            Log.i("LOADS_TEST", wrong == 0 ? "LOADS_TEST_OK" : "LOADS_TEST_FAILED " + wrong);
        }).start();
    }

    private void check(boolean good, String what) {
        Log.i("LOADS_TEST", (good ? "ok   " : "WRONG ") + what);
        if (!good) wrong++;
    }
    private static byte at(int i) { return (byte) (i * 31 + (i >> 8)); }

    private void test() throws Exception {
        ServerSocket socket = new ServerSocket(0, 9, InetAddress.getByName("127.0.0.1"));
        server = "http://127.0.0.1:" + socket.getLocalPort();
        new Thread(() -> { while (true) try (Socket s = socket.accept()) { answer(s); } catch (IOException e) { Log.i("LOADS_TEST", "server " + e); } }).start();

        long plain = loads.enqueue(new DownloadManager.Request(Uri.parse(server + "/plain")).setTitle("Plain"));
        check(state(plain) == DownloadManager.STATUS_SUCCESSFUL && whole(plain), "a file");
        check("text/x-test".equals(loads.getMimeTypeForDownloadedFile(plain)) && loads.getUriForDownloadedFile(plain) != null, "its type");

        for (int i = 0; i < 2; i++) {
            long there = loads.enqueue(new DownloadManager.Request(Uri.parse(server + "/moved")).addRequestHeader("X-Test", "yes")
                    .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
                    .setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, "test.bin"));
            check(state(there) == DownloadManager.STATUS_SUCCESSFUL && whole(there), "moved, to a chosen place");
            String at = text(there, DownloadManager.COLUMN_LOCAL_URI);
            check(at != null && at.startsWith("file:") && new File(Uri.parse(at).getPath()).length() == SIZE, "there is " + at);
        }

        long half = loads.enqueue(new DownloadManager.Request(Uri.parse(server + "/broken")));
        check(state(half) == DownloadManager.STATUS_SUCCESSFUL && whole(half), "interrupted once");

        long missing = loads.enqueue(new DownloadManager.Request(Uri.parse(server + "/missing")));
        check(state(missing) == DownloadManager.STATUS_FAILED && number(missing, DownloadManager.COLUMN_REASON) == 404, "missing");

        long slow = loads.enqueue(new DownloadManager.Request(Uri.parse(server + "/slow")));
        Thread.sleep(700);
        check(number(slow, DownloadManager.COLUMN_STATUS) == DownloadManager.STATUS_RUNNING, "is loading");
        check(loads.remove(plain, slow) == 2 && text(plain, DownloadManager.COLUMN_STATUS) == null, "removed");

        SynchronousQueue<String> chosen = new SynchronousQueue<>();
        runOnUiThread(() -> KeyChain.choosePrivateKeyAlias(this, alias -> {
            try { chosen.put("" + alias); } catch (InterruptedException e) { /* over */ }
        }, null, null, null, -1, null));
        check("null".equals(chosen.poll(5, TimeUnit.SECONDS)), "no certificate");
    }

    /** Wait for the message that it ended, then ask. */
    private int state(long id) throws InterruptedException {
        Long done = ended.poll(20, TimeUnit.SECONDS);
        if (done == null || done != id) check(false, "message for " + id + ": " + done);
        return (int) number(id, DownloadManager.COLUMN_STATUS);
    }
    /** `DownloadManager` translates these two only when asked for a number. */
    private long number(long id, String column) {
        try (Cursor c = loads.query(new DownloadManager.Query().setFilterById(id))) {
            return c.moveToFirst() ? c.getLong(c.getColumnIndexOrThrow(column)) : -1;
        }
    }
    private String text(long id, String column) {
        try (Cursor c = loads.query(new DownloadManager.Query().setFilterById(id))) {
            return c.moveToFirst() ? c.getString(c.getColumnIndexOrThrow(column)) : null;
        }
    }
    private boolean whole(long id) throws IOException {
        try (InputStream in = new BufferedInputStream(new ParcelFileDescriptor.AutoCloseInputStream(loads.openDownloadedFile(id)))) {
            for (int i = 0; i < SIZE; i++) if ((byte) in.read() != at(i)) return false;
            return in.read() < 0;
        }
    }

    private boolean interrupted;
    private void answer(Socket s) throws IOException {
        BufferedReader in = new BufferedReader(new InputStreamReader(s.getInputStream()));
        String what = in.readLine(), line;
        boolean marked = false;
        int from = 0;
        while ((line = in.readLine()) != null && !line.isEmpty()) {
            marked |= line.equalsIgnoreCase("X-Test: yes");
            if (line.toLowerCase().startsWith("range: bytes=")) from = Integer.parseInt(line.substring(13, line.length() - 1));
        }
        what = what.split(" ")[1];
        OutputStream out = new BufferedOutputStream(s.getOutputStream());
        if (what.equals("/moved")) {
            out.write(("HTTP/1.1 302 Found\r\nLocation: " + (marked ? "/plain" : "/missing") + "\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").getBytes());
        } else if (what.equals("/missing")) {
            out.write("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".getBytes());
        } else {
            out.write(((from > 0 ? "HTTP/1.1 206 Partial Content" : "HTTP/1.1 200 OK") + "\r\nETag: \"one\"\r\nContent-Type: text/x-test; charset=x\r\nContent-Length: "
                    + (SIZE - from) + "\r\nConnection: close\r\n\r\n").getBytes());
            int end = what.equals("/broken") && !interrupted ? SIZE / 2 : SIZE;
            if (what.equals("/broken")) { check(interrupted == from > 0, "goes on at " + from); interrupted = true; }
            for (int i = from; i < end; i++) {
                out.write(at(i));
                if (what.equals("/slow") && i % 10_000 == 0) { out.flush(); android.os.SystemClock.sleep(200); }
            }
        }
        out.flush();
    }
}
