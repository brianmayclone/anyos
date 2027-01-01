package org.anyos.test.clipboard;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.view.KeyEvent;
import android.os.Bundle;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Visible clipboard events on a disposable desktop with synthetic input only. */
public class Main extends Activity {
    private int changes;
    private TextView result;
    private String expected;
    private int phase;

    /** Ctrl+C, Ctrl+V twice. Always discard the local copy before importing. */
    @Override public boolean dispatchKeyEvent(KeyEvent event) {
        if (event.isCtrlPressed() && event.getAction() == KeyEvent.ACTION_DOWN) {
            ClipboardManager clipboard = getSystemService(ClipboardManager.class);
            if (event.getKeyCode() == KeyEvent.KEYCODE_C && (phase == 0 || phase == 2)) {
                if (expected == null) {
                    char[] fill = new char[(1 << 20) - 6];
                    java.util.Arrays.fill(fill, 'x');
                    expected = "ñ" + new String(fill) + "🚀";
                }
                // The second sample still fits by UTF-16 length but exceeds the
                // UTF-8 limit by one byte and has a different first character.
                String sample = phase == 0 ? expected : "€" + expected.substring(1);
                clipboard.setPrimaryClip(ClipData.newPlainText("sample", sample));
                clipboard.clearPrimaryClip();
                report(clipboard.getPrimaryClip() == null, "cleared");
                return true;
            }
            if (event.getKeyCode() == KeyEvent.KEYCODE_V && (phase == 1 || phase == 3)) {
                ClipData clip = clipboard.getPrimaryClip();
                report(clip != null && clip.getItemCount() == 1 &&
                        expected.contentEquals(clip.getItemAt(0).getText()), "restored");
                return true;
            }
        }
        return super.dispatchKeyEvent(event);
    }

    private void report(boolean ok, String action) {
        phase = ok ? phase + 1 : -1;
        String status = "AXE_CLIP " + phase + " " + action;
        result.setText(status);
        android.util.Log.i("Clipboard", status);
    }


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
        result = new TextView(this);
        layout.addView(result);
        setContentView(layout);
        text.requestFocus();
        clipboard.addPrimaryClipChangedListener(() -> count.setText("Changes: " + ++changes));
    }
}
