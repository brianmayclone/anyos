package org.anyos.axe.web;

import android.graphics.Canvas;
import android.graphics.Rect;
import android.net.Uri;
import android.os.Process;
import android.util.Log;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.webkit.WebViewFactory;
import android.webkit.WebViewFactoryProvider;
import android.webkit.WebViewProvider;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import org.anyos.axe.WebPage;

/** Android 14 adapter for local pages drawn by the anyOS web service. */
public final class Provider {
    private Provider() {}

    static Field field(String name) throws ReflectiveOperationException {
        Field f = WebViewFactory.class.getDeclaredField(name);
        f.setAccessible(true);
        return f;
    }

    /** Called once during app startup, before any application code. */
    public static boolean install() {
        if (!WebPage.available() || !Process.isApplicationUid(Process.myUid())) return false;
        try {
            synchronized (field("sProviderLock").get(null)) {
                Field provider = field("sProviderInstance");
                if (field("sWebViewDisabled").getBoolean(null) || provider.get(null) != null) return false;
                provider.set(null, proxy(Provider::factory, WebViewFactoryProvider.class,
                        WebViewFactoryProvider.Statics.class));
                return true;
            }
        } catch (ReflectiveOperationException | RuntimeException e) {
            Log.w("AXE", "Could not install web view", e);
            return false;
        }
    }

    static Object proxy(InvocationHandler handler, Class<?>... types) {
        return Proxy.newProxyInstance(Provider.class.getClassLoader(), types, handler);
    }

    private static Object factory(Object proxy, Method method, Object[] args) {
        switch (method.getName()) {
            case "getStatics": return proxy;
            case "getDefaultUserAgent": return Options.AGENT;
            case "getWebViewClassLoader": return Provider.class.getClassLoader();
            case "createWebView":
                // This happens in View's constructor. Defer calling into the view until init.
                return proxy(new Page((WebView) args[0], (WebView.PrivateAccess) args[1]),
                        WebViewProvider.class, WebViewProvider.ViewDelegate.class,
                        WebViewProvider.ScrollDelegate.class);
            default: return fallback(proxy, method, args);
        }
    }

    static Object fallback(Object proxy, Method method, Object[] args) {
        if (method.getDeclaringClass() == Object.class) {
            if (method.getName().equals("equals")) return proxy == args[0];
            if (method.getName().equals("hashCode")) return System.identityHashCode(proxy);
            return "AXE " + proxy.getClass().getInterfaces()[0].getName();
        }
        Class<?> type = method.getReturnType();
        if (type == boolean.class) return false;
        if (type == int.class) return 0;
        if (type == float.class) return 0f;
        return null;
    }

    private static final class Page implements InvocationHandler {
        private final WebView view;
        private final WebView.PrivateAccess parent;
        private final Options options = new Options(this::clear);
        private WebViewClient client = new WebViewClient();
        private WebChromeClient chrome;
        private WebPage page;
        private boolean destroyed;
        private int reportedY = -1;

        private void reportScroll(int y) {
            // A listener can queue a page step, changing the estimate while
            // Android still reports this offset. Do not undo that step.
            reportedY = y;
            try {
                parent.super_scrollTo(view.getScrollX(), y);
            } finally {
                reportedY = -1;
            }
        }

        Page(WebView view, WebView.PrivateAccess parent) {
            this.view = view;
            this.parent = parent;
        }

        private void clear() {
            if (page != null) page.close();
            page = null;
            parent.setScrollYRaw(0);
            view.invalidate();
        }

        // Match libwebpage's HTML type. The wire always carries UTF-8 text.
        private static boolean html(String mime) {
            if (mime == null || mime.isEmpty()) return true;
            int separator = mime.indexOf(';');
            String type = (separator < 0 ? mime : mime.substring(0, separator)).trim();
            return "text/html".equalsIgnoreCase(type);
        }

        private void navigation(String address) {
            Uri uri = Uri.parse(address);
            if (!("https".equalsIgnoreCase(uri.getScheme()) || "http".equalsIgnoreCase(uri.getScheme()))
                    || uri.getHost() == null || uri.getHost().isEmpty()) return;
            // A proposal cannot initiate a load, even if the client returns false.
            client.shouldOverrideUrlLoading(view, new WebResourceRequest() {
                public Uri getUrl() { return uri; }
                public boolean isForMainFrame() { return true; }
                public boolean isRedirect() { return false; }
                public boolean hasGesture() { return false; }
                public String getMethod() { return "GET"; }
                public java.util.Map<String, String> getRequestHeaders() { return java.util.Collections.emptyMap(); }
            });
        }

        private void load(String text, String base, String mime, String encoding) {
            if (destroyed) return;
            if (!html(mime) || "base64".equalsIgnoreCase(encoding)) {
                Log.w("AXE", "Web view requires local HTML text");
                return;
            }
            if (page == null || page.isClosed()) {
                page = new WebPage(view, this::navigation, title -> {
                    if (chrome != null) chrome.onReceivedTitle(view, title);
                }, progress -> {
                    if (chrome != null) chrome.onProgressChanged(view, progress);
                }, this::reportScroll);
                if (view.getWidth() > 0 && view.getHeight() > 0)
                    page.resize(view.getWidth(), view.getHeight());
            }
            String url = base == null || base.isEmpty() ? "about:blank" : base;
            page.load(text == null ? "" : text, url, "text/html", options.getJavaScriptEnabled());
        }

        @SuppressWarnings("unchecked")
        @Override public Object invoke(Object proxy, Method method, Object[] args) {
            switch (method.getName()) {
                case "getViewDelegate":
                case "getScrollDelegate": return proxy;
                case "init":
                    view.setWillNotDraw(false);
                    view.setLayerType(View.LAYER_TYPE_SOFTWARE, null);
                    break;
                case "getSettings": return options;
                case "setWebViewClient": client = args[0] == null ? new WebViewClient() : (WebViewClient) args[0]; break;
                case "getWebViewClient": return client;
                case "setWebChromeClient": chrome = (WebChromeClient) args[0]; break;
                case "getWebChromeClient": return chrome;
                case "loadDataWithBaseURL":
                    load((String) args[1], (String) args[0], (String) args[2], (String) args[3]);
                    break;
                case "loadData": {
                    String text = (String) args[0], mime = (String) args[1], encoding = (String) args[2];
                    if ("base64".equalsIgnoreCase(encoding)) {
                        if (!html(mime)) break;
                        text = WebPage.decodeHtml(text);
                        if (text == null) break;
                        encoding = "utf-8";
                    }
                    load(text, null, mime, encoding);
                    break;
                }
                case "evaluateJavaScript":
                    ValueCallback<String> callback = (ValueCallback<String>) args[1];
                    if (page != null && options.getJavaScriptEnabled()) page.evaluate((String) args[0], callback);
                    else if (callback != null) view.post(() -> callback.onReceiveValue("null"));
                    break;
                case "getUrl":
                case "getOriginalUrl": return page == null ? null : page.url();
                case "getTitle": return page == null ? null : page.title();
                case "getProgress": return page == null ? 0 : page.progress();
                case "getContentHeight": return page == null ? 0 : page.contentHeight();
                case "computeVerticalScrollExtent": return view.getHeight();
                case "computeVerticalScrollRange":
                    return page == null || page.isClosed() ? view.getHeight()
                            : Math.max(view.getHeight(), page.contentHeight());
                case "computeVerticalScrollOffset":
                    return page == null ? 0 : page.verticalOffset(view.getHeight());
                case "pageUp":
                case "pageDown":
                    return page != null && page.pageScroll("pageDown".equals(method.getName()),
                            (boolean) args[0], view.getHeight());
                case "getScale": return 1f;
                case "destroy": destroyed = true; clear(); break;
                case "clearView": clear(); break;
                case "getHandler":
                case "findFocus": return args[0];
                case "setLayoutParams": parent.super_setLayoutParams((ViewGroup.LayoutParams) args[0]); break;
                case "setFrame":
                    return parent.super_setFrame((int) args[0], (int) args[1], (int) args[2], (int) args[3]);
                case "onMeasure":
                    parent.setMeasuredDimension(View.getDefaultSize(view.getMinimumWidth(), (int) args[0]),
                            View.getDefaultSize(view.getMinimumHeight(), (int) args[1]));
                    break;
                case "onSizeChanged":
                    int width = (int) args[0], height = (int) args[1];
                    if (page != null && width > 0 && height > 0) page.resize(width, height);
                    break;
                case "onDraw":
                    if (page != null) page.draw((Canvas) args[0]);
                    break;
                case "onScrollChanged":
                    // A listener can issue another scroll before this delegate runs.
                    int y = (int) args[1];
                    if (y != (int) args[3] && y == view.getScrollY() && (reportedY < 0 || y != reportedY)) {
                        int target = page == null ? 0 : page.scrollTo(y, view.getHeight());
                        if (target != y) parent.setScrollYRaw(target);
                    }
                    break;
                case "onGenericMotionEvent": return page != null && page.scroll((MotionEvent) args[0]);
                case "onTouchEvent": return page != null && page.touch((MotionEvent) args[0]);
                case "requestFocus": return parent.super_requestFocus((int) args[0], (Rect) args[1]);
                case "dispatchKeyEvent": return parent.super_dispatchKeyEvent((KeyEvent) args[0]);
                default: return fallback(proxy, method, args);
            }
            return null;
        }
    }
}
