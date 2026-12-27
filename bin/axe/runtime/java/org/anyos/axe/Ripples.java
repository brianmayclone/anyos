package org.anyos.axe;

import android.graphics.drawable.Drawable;
import android.graphics.drawable.DrawableWrapper;
import android.graphics.drawable.LayerDrawable;
import android.graphics.drawable.RippleDrawable;
import android.view.View;
import android.view.ViewGroup;

/**
 * The answer of a button to a press. Android draws its waves with the graphics
 * driver and nothing at all in windows drawn in software, except for a line in
 * the log with every picture. Its plain circles work everywhere.
 */
final class Ripples {
    private static final int SOLID = 0;
    private static java.lang.reflect.Field style;

    /** A view is about to be pressed. Compose makes its ripple only once it is sure that this is no scrolling. */
    static void pressed(Windows.Win w) {
        android.view.ViewRootImpl root = w == null ? null : Windows.view(w);
        if (root == null) return;
        plain(root.getView());
        int sure = android.view.ViewConfiguration.getTapTimeout();
        for (int wait : new int[] {sure, sure + 40, sure + 120}) Activities.main.postDelayed(() -> plain(root.getView()), wait);
    }

    private static void plain(View v) {
        if (v == null) return;
        plain(v.getBackground());
        plain(v.getForeground());
        if (v instanceof ViewGroup)
            for (int i = ((ViewGroup) v).getChildCount() - 1; i >= 0; i--) plain(((ViewGroup) v).getChildAt(i));
    }

    private static void plain(Drawable d) {
        if (d instanceof RippleDrawable) try {
            ((RippleDrawable) d).setForceSoftware(true);  // Also in layers, where animations of the driver need a view.
            Drawable.ConstantState kind = d.getConstantState();
            if (style == null) {
                style = kind.getClass().getDeclaredField("mRippleStyle");
                style.setAccessible(true);
            }
            if (style.getInt(kind) != SOLID) {
                int[] state = d.getState();
                d.setState(new int[0]);  // One that has begun starts again.
                style.setInt(kind, SOLID);
                d.setState(state);
            }
        } catch (ReflectiveOperationException e) {
            android.util.Log.w("AXE", e);
        }
        if (d instanceof DrawableWrapper) plain(((DrawableWrapper) d).getDrawable());
        else if (d instanceof LayerDrawable)
            for (int i = ((LayerDrawable) d).getNumberOfLayers() - 1; i >= 0; i--) plain(((LayerDrawable) d).getDrawable(i));
    }
}
