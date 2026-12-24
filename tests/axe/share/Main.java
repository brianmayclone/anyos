package org.anyos.test.share;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.util.Log;
import android.widget.Button;
import android.widget.LinearLayout;
import java.io.File;
import java.io.FileOutputStream;
import java.util.ArrayList;

/** Shares one file, two files or a text. Files are removed as soon as the app is back. */
public class Main extends Activity {
    private static final int SIZE = 3 * 1024 * 1024 + 7;

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        LinearLayout all = new LinearLayout(this);
        all.setOrientation(LinearLayout.VERTICAL);
        String[] names = {"One file", "Two files", "Text"};
        for (int i = 0; i < names.length; i++) {
            int which = i;
            Button x = new Button(this);
            x.setText(names[i]);
            x.setOnClickListener(v -> share(which));
            all.addView(x, new LinearLayout.LayoutParams(-1, 0, 1));
        }
        setContentView(all);
    }
    private Uri make(String name) {
        byte[] data = new byte[SIZE];
        for (int i = 0; i < SIZE; i++) data[i] = (byte) ('a' + (i / 7 + name.length()) % 26);
        try (FileOutputStream out = new FileOutputStream(new File(getCacheDir(), name))) {
            out.write(data);
        } catch (java.io.IOException e) {
            throw new RuntimeException(e);
        }
        return Uri.parse("content://org.anyos.test.share.files/" + name);
    }
    private void share(int which) {
        Intent i = new Intent(which == 1 ? Intent.ACTION_SEND_MULTIPLE : Intent.ACTION_SEND).setType("text/plain");
        if (which == 0) i.putExtra(Intent.EXTRA_STREAM, make("letter"));
        if (which == 1) {
            ArrayList<Uri> two = new ArrayList<>();
            two.add(make("first.txt"));
            two.add(make("second.txt"));
            i.putParcelableArrayListExtra(Intent.EXTRA_STREAM, two);
        }
        if (which == 2) i.putExtra(Intent.EXTRA_TEXT, "Shared text");
        i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        startActivityForResult(Intent.createChooser(i, null), which);
    }
    @Override protected void onActivityResult(int request, int result, Intent data) {
        for (File f : getCacheDir().listFiles()) f.delete();
        Log.i("SHARE_TEST", "SHARE_TEST back " + request + " " + result);
    }
}
