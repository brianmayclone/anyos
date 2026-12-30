package org.anyos.axe;

/** Android can reject a WebView before asking the update service for a provider. */
final class WebFailure {
    private WebFailure() {}

    static boolean unavailable(Throwable failure, boolean supported) {
        if (supported) return false;
        // Layout inflation and activity startup both wrap the original exception.
        // Keep the walk bounded even for cyclic causes from application code.
        for (int i = 0; failure != null && i < 32; ++i, failure = failure.getCause()) {
            if (!(failure instanceof UnsupportedOperationException)) continue;
            StackTraceElement[] frames = failure.getStackTrace();
            if (frames.length != 0 && "android.webkit.WebViewFactory".equals(frames[0].getClassName())
                    && "getProvider".equals(frames[0].getMethodName())) return true;
        }
        return false;
    }
}
