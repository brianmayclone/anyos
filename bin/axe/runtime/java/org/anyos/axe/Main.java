package org.anyos.axe;

import android.app.ActivityThread;
import android.content.pm.PackageParser;
import android.util.Log;
import java.io.File;

/** Entry point of an app process. Arguments are the APK and its data root. */
public final class Main {
    static int width = 420, height = 800, density = 160;

    public static void main(String[] args) throws Throwable {
        long start = System.nanoTime();
        try {
            android.os.Process.setArgV0(args[0]);
            for (int i = 1; i < args.length; i++) {
                int eq = args[i].indexOf('=');
                int n = Integer.parseInt(args[i].substring(eq + 1));
                switch (args[i].substring(0, eq)) {
                    case "width": width = n; break;
                    case "height": height = n; break;
                    case "density": density = n; break;
                }
            }
            // As on Android: also for apps that handle their own errors.
            Thread.setUncaughtExceptionPreHandler((thread, e) -> Log.e("AndroidRuntime", "FATAL EXCEPTION: " + thread.getName(), e));
            Host.install();
            Processes.install();
            Services.install();
            Display.install();
            Cameras.install(); // Decides what an app may ask for.
            Packages.install(new File(args[0]));
            if ("arm64-v8a".equals(Packages.info.applicationInfo.primaryCpuAbi)) describeArm64();
            Settings.install();
            Activities.install();
            Windows.install();
            Misc.install();
            Traffic.install();
            Media.install();
            Keystore.install();
            if (Processes.first()) Saved.take(Packages.info.applicationInfo);
            // Normally the zygote does this: all known file types.
            libcore.content.type.MimeMap.setDefaultSupplier(android.content.type.DefaultMimeMapFactory::create);
            if (System.getenv("AXE_DESCRIBE") != null) {
                // The installer asks for name and icon. No code of the app runs.
                Host.connect();
                android.os.Looper.prepareMainLooper();
                android.content.Context system = ActivityThread.systemMain().getSystemContext();
                Host.introduce(system.createApplicationContext(Packages.info.applicationInfo,
                        android.content.Context.CONTEXT_IGNORE_SECURITY));
                Runtime.getRuntime().halt(0);
            }
            // An app made for landscape starts that way.
            android.content.pm.ActivityInfo first = Processes.first() ? Packages.launcher() : null;
            String wide = System.getenv("AXE_WIDE");
            boolean turned = first != null && wide != null && Activities.shape(first.screenOrientation) > 0 && width < height;
            if (turned) {
                String[] edges = wide.split("x");
                width = Integer.parseInt(edges[0]);
                height = Integer.parseInt(edges[1]);
            }
            Host.size(width, height);
            boolean shown = !Gate.here() && Host.connect();
            if (turned) Activities.shape(first);
            if (shown) Input.start(Activities::close);
            if (System.getenv("AXE_WATCH") != null) watch(Thread.currentThread());
            if (Processes.first()) Log.i("AXE", Host.prepared() ? "AXE_PREPARED" : "AXE_NOT_PREPARED");
            Log.i("AXE", "AXE_BIND " + Processes.name() + " " + (System.nanoTime() - start) / 1000000 + " ms");
            ActivityThread.main(new String[] {"seq=1"});
        } catch (Throwable t) {
            Log.e("AXE", "AXE_START_FAILED", t);
            Activities.failed(WebFailure.unavailable(t, Packages.hasFeature("android.software.webview"))
                    ? Host.NO_WEB_VIEW : String.valueOf(t));
            Runtime.getRuntime().halt(70);
        }
    }

    /** An app with translated libraries sees a device made for them. */
    private static void describeArm64() throws ReflectiveOperationException {
        String[] abis = {"arm64-v8a"};
        Object[][] values = {{"SUPPORTED_ABIS", abis}, {"SUPPORTED_64_BIT_ABIS", abis}, {"CPU_ABI", abis[0]}, {"CPU_ABI2", ""}};
        for (Object[] v : values) {
            java.lang.reflect.Field f = android.os.Build.class.getDeclaredField((String) v[0]);
            f.setAccessible(true);
            f.set(null, v[1]);
        }
        java.lang.reflect.Method m = System.class.getDeclaredMethod("setUnchangeableSystemProperty", String.class, String.class);
        m.setAccessible(true);
        m.invoke(null, "os.arch", "aarch64");
    }

    /** Report a main thread that stops handling messages. */
    private static void watch(Thread main) {
        Thread t = new Thread(() -> {
            while (Activities.main == null) android.os.SystemClock.sleep(50);
            boolean[] alive = {true};
            while (true) {
                if (!alive[0]) {
                    Throwable stack = new Throwable("main thread is busy");
                    stack.setStackTrace(main.getStackTrace());
                    Log.e("AXE", "AXE_BUSY", stack);
                }
                alive[0] = false;
                Activities.main.post(() -> alive[0] = true);
                android.os.SystemClock.sleep(1500);
            }
        }, "axe-watch");
        t.setDaemon(true);
        t.start();
    }
}
