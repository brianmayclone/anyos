package org.anyos.test.clipboard;

import android.app.Activity;
import android.content.ClipboardManager;
import android.os.Bundle;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Visible clipboard events on a disposable desktop with synthetic input only. */
public class Main extends Activity {
    private int changes;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        ClipboardManager clipboard = getSystemService(ClipboardManager.class);
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        TextView count = new TextView(this);
        count.setText("Changes: 0");
        layout.addView(count);
        EditText text = new EditText(this);
        text.setHint("Paste sample here");
        layout.addView(text);
        Button reset = new Button(this);
        reset.setText("Clear app clipboard and field");
        reset.setOnClickListener(v -> {
            clipboard.clearPrimaryClip();
            text.setText("");
            text.requestFocus();
        });
        layout.addView(reset);
        setContentView(layout);
        text.requestFocus();
        clipboard.addPrimaryClipChangedListener(() -> count.setText("Changes: " + ++changes));
    }
}
