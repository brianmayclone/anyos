package org.anyos.test.drag;

import android.app.Activity;
import android.content.ClipData;
import android.graphics.Color;
import android.os.Bundle;
import android.util.Log;
import android.view.DragEvent;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.widget.FrameLayout;
import android.widget.TextView;

/** Drag the red field onto the green one, then beside it. Prints DRAG_TEST and what happened. */
public class Main extends Activity {
    private final StringBuilder seen = new StringBuilder();
    private int round;
    private boolean cancelled;
    private TextView green;

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        FrameLayout f = new FrameLayout(this);
        TextView red = field(f, "Drag me", Color.RED, Gravity.TOP | Gravity.CENTER_HORIZONTAL);
        green = field(f, "Here", 0xff008000, Gravity.CENTER);
        setContentView(f);
        Object mine = new Object();
        red.setOnTouchListener((v, e) -> {
            if (e.getActionMasked() == MotionEvent.ACTION_CANCEL) cancelled = true;
            if (e.getActionMasked() != MotionEvent.ACTION_DOWN) return true;
            cancelled = false;
            seen.setLength(0);
            if (!v.startDragAndDrop(ClipData.newPlainText("label", "word"), new View.DragShadowBuilder(v), mine, 0)) seen.append("refused ");
            return true;
        });
        green.setOnDragListener((v, e) -> {
            boolean inside = e.getX() >= 0 && e.getY() >= 0 && e.getX() < v.getWidth() && e.getY() < v.getHeight();
            switch (e.getAction()) {
                case DragEvent.ACTION_DRAG_STARTED: seen.append(e.getClipDescription().hasMimeType("text/plain") && e.getClipData() == null ? "started " : "BAD "); break;
                case DragEvent.ACTION_DRAG_ENTERED: seen.append("entered "); break;
                case DragEvent.ACTION_DRAG_LOCATION: if (!inside) seen.append("BAD "); break;
                case DragEvent.ACTION_DRAG_EXITED: seen.append("exited "); break;
                case DragEvent.ACTION_DROP: seen.append(inside && "word".contentEquals(e.getClipData().getItemAt(0).getText()) && e.getLocalState() == mine ? "dropped " : "BAD "); break;
                case DragEvent.ACTION_DRAG_ENDED: seen.append(e.getResult() ? "taken" : "not taken"); check(); break;
            }
            return true;
        });
    }
    private void check() {
        String wanted = round++ == 0 ? "started entered dropped taken" : "started entered exited not taken";
        boolean ok = seen.toString().equals(wanted) && cancelled;
        green.setText(ok ? "Passed " + round : "Failed");
        Log.i("DRAG_TEST", "DRAG_TEST " + round + (ok ? " OK" : " FAILED") + " " + seen + " cancelled=" + cancelled);
    }
    private TextView field(FrameLayout f, String text, int color, int where) {
        TextView t = new TextView(this);
        t.setText(text);
        t.setGravity(Gravity.CENTER);
        t.setBackgroundColor(color);
        t.setTextColor(Color.WHITE);
        f.addView(t, new FrameLayout.LayoutParams(120, 80, where));
        return t;
    }
}
