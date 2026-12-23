package org.anyos.axe;

import android.content.res.Configuration;
import android.graphics.Rect;
import android.hardware.display.IDisplayManagerCallback;
import android.os.LocaleList;
import android.util.DisplayMetrics;
import android.view.DisplayInfo;

/** One resizable display matching the desktop window. */
final class Display {
    private static final java.util.List<IDisplayManagerCallback> callbacks = new java.util.concurrent.CopyOnWriteArrayList<>();

    static void install() {
        Services.add("android.hardware.display.IDisplayManager", new Manager());
    }

    static DisplayMetrics metrics() {
        DisplayMetrics m = new DisplayMetrics();
        info().getAppMetrics(m);
        return m;
    }

    static DisplayInfo info() {
        DisplayInfo i = new DisplayInfo();
        i.name = "Desktop";
        i.uniqueId = "local:0";
        i.type = android.view.Display.TYPE_INTERNAL;
        i.flags = android.view.Display.FLAG_SECURE | android.view.Display.FLAG_SUPPORTS_PROTECTED_BUFFERS;
        i.appWidth = i.logicalWidth = Main.width;
        i.appHeight = i.logicalHeight = Main.height;
        i.smallestNominalAppWidth = i.smallestNominalAppHeight = Math.min(Main.width, Main.height);
        i.largestNominalAppWidth = i.largestNominalAppHeight = Math.max(Main.width, Main.height);
        i.logicalDensityDpi = Main.density;
        i.physicalXDpi = i.physicalYDpi = Main.density;
        i.state = i.committedState = android.view.Display.STATE_ON;
        i.modeId = i.defaultModeId = 1;
        i.renderFrameRate = 60f;
        i.presentationDeadlineNanos = 16666666;
        i.supportedModes = new android.view.Display.Mode[] {
                new android.view.Display.Mode(1, Main.width, Main.height, 60f)};
        i.rotation = android.view.Surface.ROTATION_0;
        return i;
    }

    static Configuration configuration() {
        Configuration c = new Configuration();
        c.setToDefaults();
        c.fontScale = 1f;
        c.densityDpi = Main.density;
        c.setLocales(LocaleList.forLanguageTags(android.os.SystemProperties.get("persist.sys.locale", "en-US")));
        int w = Main.width * 160 / Main.density, h = Main.height * 160 / Main.density;
        c.screenWidthDp = c.compatScreenWidthDp = w;
        c.screenHeightDp = c.compatScreenHeightDp = h;
        c.smallestScreenWidthDp = c.compatSmallestScreenWidthDp = Math.min(w, h);
        c.orientation = w > h ? Configuration.ORIENTATION_LANDSCAPE : Configuration.ORIENTATION_PORTRAIT;
        int size = Math.max(w, h) >= 960 && Math.min(w, h) >= 720 ? Configuration.SCREENLAYOUT_SIZE_XLARGE
                : Math.max(w, h) >= 640 && Math.min(w, h) >= 480 ? Configuration.SCREENLAYOUT_SIZE_LARGE
                : Configuration.SCREENLAYOUT_SIZE_NORMAL;
        c.screenLayout = size | (Math.max(w, h) * 3 / 5 >= Math.min(w, h) - 1 ? Configuration.SCREENLAYOUT_LONG_YES
                : Configuration.SCREENLAYOUT_LONG_NO) | Configuration.SCREENLAYOUT_LAYOUTDIR_LTR
                | Configuration.SCREENLAYOUT_ROUND_NO;
        c.colorMode = Configuration.COLOR_MODE_HDR_NO | Configuration.COLOR_MODE_WIDE_COLOR_GAMUT_NO;
        c.touchscreen = Configuration.TOUCHSCREEN_FINGER;
        c.keyboard = Configuration.KEYBOARD_QWERTY;
        c.keyboardHidden = c.hardKeyboardHidden = Configuration.KEYBOARDHIDDEN_NO;
        c.navigation = Configuration.NAVIGATION_NONAV;
        c.navigationHidden = Configuration.NAVIGATIONHIDDEN_YES;
        c.uiMode = Configuration.UI_MODE_TYPE_NORMAL
                | ("yes".equals(android.os.SystemProperties.get("persist.axe.night")) ? Configuration.UI_MODE_NIGHT_YES
                        : Configuration.UI_MODE_NIGHT_NO);
        c.seq = 1;
        Rect r = new Rect(0, 0, Main.width, Main.height);
        c.windowConfiguration.setBounds(r);
        c.windowConfiguration.setAppBounds(r);
        c.windowConfiguration.setMaxBounds(r);
        c.windowConfiguration.setWindowingMode(android.app.WindowConfiguration.WINDOWING_MODE_FULLSCREEN);
        c.windowConfiguration.setDisplayWindowingMode(android.app.WindowConfiguration.WINDOWING_MODE_FULLSCREEN);
        c.windowConfiguration.setActivityType(android.app.WindowConfiguration.ACTIVITY_TYPE_STANDARD);
        c.windowConfiguration.setRotation(0);
        return c;
    }

    static void changed() {
        for (IDisplayManagerCallback c : callbacks) try {
            c.onDisplayEvent(0, android.hardware.display.DisplayManagerGlobal.EVENT_DISPLAY_CHANGED);
        } catch (android.os.RemoteException e) {
            callbacks.remove(c);
        }
    }

    static final class Manager {
        android.hardware.display.WifiDisplayStatus getWifiDisplayStatus() { return new android.hardware.display.WifiDisplayStatus(); }
        DisplayInfo getDisplayInfo(int id) { return id == 0 ? info() : null; }
        int[] getDisplayIds(boolean disabled) { return new int[] {0}; }
        void registerCallback(IDisplayManagerCallback c) { callbacks.add(c); }
        void registerCallbackWithEventMask(IDisplayManagerCallback c, long mask) { callbacks.add(c); }
        int getPreferredWideGamutColorSpaceId() { return android.graphics.ColorSpace.Named.SRGB.ordinal(); }
        android.graphics.Point getStableDisplaySize() { return new android.graphics.Point(Main.width, Main.height); }
        boolean isUidPresentOnDisplay(int uid, int display) { return display == 0; }
        android.view.Display.Mode getSystemPreferredDisplayMode(int display) { return info().getMode(); }
        float getBrightness(int display) { return 1f; }
    }
    private Display() {}
}
