package org.anyos.test.edit;

import android.app.Activity;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.provider.MediaStore;
import android.util.Log;
import android.widget.TextView;
import java.io.*;

/** Adds a line to a text file of the user: the one it was opened with, or one the user picks. */
public class Main extends Activity {
    TextView view;
    @Override public void onCreate(Bundle b) {
        super.onCreate(b);
        view = new TextView(this);
        view.setTextSize(20);
        view.setText("Edit test");
        setContentView(view);
        // No app gets anywhere by the real name of a file.
        for (String s : new String[] {"/Users", "/Users/brian/Documents/letter.txt", "/home/lxe-1000/Documents/letter.txt", "/data/media/0/Documents/letter.txt"})
            Log.i("EDIT", (new File(s).exists() ? "FAILED sees " : "ok hidden ") + s);
        Uri given = getIntent().getData();
        if (given != null && getContentResolver().getType(given).startsWith("audio/")) { song(given); return; }
        make();
        if (given != null) edit(given, "opened with the app");
        else startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("text/plain"), 1);
    }
    @Override public void onActivityResult(int q, int code, Intent data) {
        if (code != RESULT_OK) { Log.i("EDIT", "EDIT_DONE nothing chosen"); return; }
        boolean may = (data.getFlags() & Intent.FLAG_GRANT_WRITE_URI_PERMISSION) != 0;
        Log.i("EDIT", (may ? "ok" : "FAILED") + " told that it may write");
        edit(data.getData(), "picked by the user");
    }
    /** A second of silence that belongs to the app. */
    void make() {
        java.nio.ByteBuffer b = java.nio.ByteBuffer.allocate(44 + 16000).order(java.nio.ByteOrder.LITTLE_ENDIAN);
        b.put("RIFF".getBytes()).putInt(36 + 16000).put("WAVEfmt ".getBytes()).putInt(16).putShort((short) 1).putShort((short) 1)
                .putInt(8000).putInt(16000).putShort((short) 2).putShort((short) 16).put("data".getBytes()).putInt(16000);
        try (OutputStream out = new FileOutputStream(SONG)) { out.write(b.array()); } catch (IOException e) { Log.e("EDIT", "FAILED to make a song", e); }
    }
    static final String SONG = "/data/media/0/Music/of the app.wav";
    /** The user opened it with the app that has made it: still one file. */
    void song(Uri u) {
        String path;
        try (Cursor c = getContentResolver().query(u, new String[] {"_data"}, null, null, null)) { path = c.moveToFirst() ? c.getString(0) : null; }
        int count;
        try (Cursor c = getContentResolver().query(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, null, "_display_name=?", new String[] {new File(SONG).getName()}, null)) { count = c.getCount(); }
        view.setText(path + "\n" + count);
        Log.i("EDIT", "EDIT_DONE " + (SONG.equals(path) && count == 1 ? "good" : "FAILED") + " song " + path + " listed " + count);
    }
    String read(Uri u) throws IOException {
        try (InputStream in = getContentResolver().openInputStream(u)) { return new String(in.readAllBytes(), "UTF-8"); }
    }
    void edit(Uri u, String line) {
        try {
            String text = read(u) + line + "\n";
            // As editors do it: the whole text again.
            try (OutputStream out = getContentResolver().openOutputStream(u, "wt")) { out.write(text.getBytes("UTF-8")); }
            view.setText(read(u));
            Log.i("EDIT", "EDIT_DONE " + (read(u).equals(text) ? "good " : "FAILED ") + line);
        } catch (Exception e) {
            Log.e("EDIT", "EDIT_DONE FAILED " + line, e);
            view.setText("Failed: " + e.getMessage());
        }
    }
}
