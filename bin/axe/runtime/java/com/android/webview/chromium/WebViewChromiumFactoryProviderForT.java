package com.android.webview.chromium;

/** Android looks for its web view under this name. See {@link org.anyos.axe.web.Missing}. */
public final class WebViewChromiumFactoryProviderForT {
    private WebViewChromiumFactoryProviderForT() {}

    public static android.webkit.WebViewFactoryProvider create(android.webkit.WebViewDelegate delegate) {
        return org.anyos.axe.web.Missing.create();
    }
}
