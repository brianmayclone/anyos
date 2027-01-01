package org.anyos.test.viewbounds;

import android.app.Activity;
import android.graphics.Canvas;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import android.widget.FrameLayout;

/** Check the app-visible canvas inside two levels of clipped children. */
public class Main extends Activity {
    private int draws;
    private void check(Canvas c, View v) {
        if (c.getWidth() != v.getWidth() || c.getHeight() != v.getHeight()) {
            throw new AssertionError("canvas " + c.getWidth() + "x" + c.getHeight()
                    + " view " + v.getWidth() + "x" + v.getHeight());
        }
    }

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        FrameLayout root = new FrameLayout(this);
        FrameLayout group = new FrameLayout(this) {
            @Override protected void dispatchDraw(Canvas c) {
                check(c, this);
                super.dispatchDraw(c);
                check(c, this);
                if (draws == 3) {
                    draws++;
                    Log.i("AXE", "VIEW_BOUNDS_OK");
                }
            }
        };
        View child = new View(this) {
            @Override protected void onDraw(Canvas c) {
                check(c, this);
                int depth = c.save();
                c.translate(5, 6);
                c.clipRect(0, 0, 27, 35);
                check(c, this);
                c.drawColor(0xff32ad55);
                c.restoreToCount(depth);
                check(c, this);
                if (getWidth() == 121 && draws == 0) {
                    draws = 1;
                    post(() -> setLayoutParams(new FrameLayout.LayoutParams(135, 123)));
                } else if (getWidth() == 135 && draws == 1) {
                    draws = 2;
                    post(() -> invalidate(1, 2, 20, 15));
                } else if (getWidth() == 135 && draws == 2) {
                    draws = 3;
                }
            }
        };
        group.addView(child, 121, 102);
        root.addView(group, 255, 208);
        setContentView(root);
    }
}
