package org.anyos.axe;

public class WebFailureTest {
    private static final StackTraceElement FACTORY =
            new StackTraceElement("android.webkit.WebViewFactory", "getProvider", "WebViewFactory.java", 347);
    private static final StackTraceElement APP =
            new StackTraceElement("demo.View", "getProvider", "View.java", 1);

    private static void expect(boolean expected, Throwable failure, boolean supported) {
        if (expected != WebFailure.unavailable(failure, supported)) throw new AssertionError(failure);
    }

    public static void main(String[] args) {
        UnsupportedOperationException missing = new UnsupportedOperationException();
        missing.setStackTrace(new StackTraceElement[]{FACTORY, APP});
        Throwable wrapped = new RuntimeException(new ReflectiveOperationException(missing));
        expect(true, wrapped, false);
        expect(false, wrapped, true);
        Throwable unrelated = new IllegalStateException();
        unrelated.setStackTrace(missing.getStackTrace());
        expect(false, unrelated, false);
        missing.setStackTrace(new StackTraceElement[]{APP, FACTORY});
        expect(false, wrapped, false);
        missing.setStackTrace(new StackTraceElement[0]);
        expect(false, wrapped, false);
        missing.initCause(wrapped);
        expect(false, wrapped, false);
        System.out.println("PASS WebView failure classification");
    }
}
