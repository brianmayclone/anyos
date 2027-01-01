package org.anyos.axe.web;

import android.content.Intent;
import android.content.res.Configuration;
import android.content.res.TypedArray;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Picture;
import android.graphics.Rect;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.Message;
import android.os.SystemClock;
import android.text.Layout;
import android.text.SpannableString;
import android.text.StaticLayout;
import android.text.TextPaint;
import android.text.style.StyleSpan;
import android.util.Log;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.ViewGroup;
import android.view.ViewParent;
import android.view.textclassifier.TextClassifier;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.webkit.WebViewFactory;
import android.webkit.WebViewFactoryProvider;
import android.webkit.WebViewProvider;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.util.Collections;
import java.util.Map;
import org.anyos.axe.WebPage;

/**
 * Stands in while anyOS has no full web view for Android apps. Without it, Android ends every app
 * that creates one. Text that the app brings itself is shown, see Text. No other page loads: the
 * app hears of an error, as it does without a connection, and the view says why it is empty. Apps
 * that ask still learn that this device has no web view.
 */
public final class Missing {
    /** An app may answer an error with another page, which fails as well. */
    private static final long PAUSE = 1000;
    /** For links of a text whose address is no place on the web. */
    private static final String NOWHERE = "about:text";
    /** Pixels of one picture, two of which have to fit into 64 MiB with room for full rows. */
    private static final int TALLEST = 7_500_000;

    private static Runnable ask;

    private Missing() {}

    /**
     * Android then asks for a web view although the device does not list one. It still loads it
     * only when the app needs it: some settings are refused once it is there.
     *
     * @param start asks the desktop for the service that draws text
     */
    public static void announce(Runnable start) {
        ask = start;
        try {
            Provider.field("sWebViewSupported").set(null, true);
        } catch (ReflectiveOperationException e) {
            Log.w("AXE", "Could not announce the stand-in for web views", e);
        }
    }

    /** Called by Android while it holds the lock of its factory. */
    public static WebViewFactoryProvider create() {
        try {
            // Android noted its own package as the web view. Apps would read its version.
            Provider.field("sPackageInfo").set(null, null);
        } catch (ReflectiveOperationException e) {
            Log.w("AXE", e);
        }
        Log.i("AXE", "AXE_WEB_MISSING");
        return (WebViewFactoryProvider) Provider.proxy(new Factory(), WebViewFactoryProvider.class,
                WebViewFactoryProvider.Statics.class);
    }

    private static final class Factory implements InvocationHandler {
        private final Empty.Cookies cookies = new Empty.Cookies();
        private final Empty.Storage storage = new Empty.Storage();
        private final Empty.Places places = new Empty.Places();
        private final Empty.Passwords passwords = new Empty.Passwords();
        private final Empty.Workers workers = new Empty.Workers();
        private final Empty.Tracing tracing = new Empty.Tracing();
        private final Empty.Icons icons = new Empty.Icons();

        @SuppressWarnings("unchecked")
        @Override public Object invoke(Object proxy, Method method, Object[] args) {
            switch (method.getName()) {
                case "getStatics": return proxy;
                case "getDefaultUserAgent": return Options.AGENT;
                case "getWebViewClassLoader": return Missing.class.getClassLoader();
                case "createWebView":
                    return Provider.proxy(new Page((WebView) args[0], (WebView.PrivateAccess) args[1]),
                            WebViewProvider.class, WebViewProvider.ViewDelegate.class,
                            WebViewProvider.ScrollDelegate.class);
                case "getCookieManager": return cookies;
                case "getWebStorage": return storage;
                case "getGeolocationPermissions": return places;
                case "getWebViewDatabase": return passwords;
                case "getServiceWorkerController": return workers;
                case "getTracingController": return tracing;
                case "getWebIconDatabase": return icons;
                case "getSafeBrowsingPrivacyPolicyUrl": return Uri.EMPTY;
                case "initSafeBrowsing":
                case "setSafeBrowsingWhitelist": Empty.answer((ValueCallback<Boolean>) args[1], false); return null;
                case "clearClientCertPreferences": if (args[0] != null) ((Runnable) args[0]).run(); return null;
                default: return Provider.fallback(proxy, method, args);
            }
        }
    }

    /** Title and reason, in the languages that anyOS hands on to Android. */
    private static String[] words(WebView view) {
        switch (view.getResources().getConfiguration().getLocales().get(0).getLanguage()) {
            case "de": return new String[] {"Diese Seite kann nicht angezeigt werden",
                    "anyOS kann Webseiten in Android-Apps noch nicht anzeigen."};
            case "fr": return new String[] {"Impossible d'afficher cette page",
                    "anyOS ne peut pas encore afficher de pages web dans les apps Android."};
            case "it": return new String[] {"Impossibile mostrare questa pagina",
                    "anyOS non pu\u00f2 ancora mostrare pagine web nelle app Android."};
            default: return new String[] {"This page cannot be shown",
                    "anyOS cannot show web pages in Android apps yet."};
        }
    }

    private static final class Failure extends WebResourceError {
        private final String reason;
        Failure(String reason) { this.reason = reason; }
        @Override public int getErrorCode() { return WebViewClient.ERROR_UNKNOWN; }
        @Override public CharSequence getDescription() { return reason; }
    }

    private static final class Page implements InvocationHandler {
        private final WebView view;
        private final WebView.PrivateAccess parent;
        private final Options options = new Options(() -> {});
        /** Not that of the view: it would keep everything until the view is in a window. */
        private final Handler main = new Handler(Looper.getMainLooper());
        private final Runnable report = this::report;
        private WebViewClient client = new WebViewClient();
        private WebChromeClient chrome;
        private String url, method = "GET";
        /** The app wanted a page with something in it. */
        private boolean wanted;
        private boolean destroyed;
        private long next;

        private StaticLayout notice;
        private boolean dark;

        /** The text of the app that is shown, and the page it is on. */
        private String text;
        private WebPage page;
        private int background = Color.WHITE, height;
        private float downX, downY, lastY;
        private boolean dragging;

        Page(WebView view, WebView.PrivateAccess parent) {
            this.view = view;
            this.parent = parent;
        }

        private void load(String address, String how, boolean content) {
            // A script for the page there is not.
            if (destroyed || address == null || address.regionMatches(true, 0, "javascript:", 0, 11)) return;
            leave();
            url = address;
            method = how;
            wanted = content;
            view.requestLayout();
            view.invalidate();
            main.removeCallbacks(report);
            main.postDelayed(report, Math.max(0, next - SystemClock.uptimeMillis()));
        }

        private void leave() {
            if (page != null) page.close();
            page = null;
            text = null;
            parent.setScrollYRaw(0);
        }

        // Match libwebpage's HTML type. The wire always carries UTF-8 text.
        private static boolean html(String mime) {
            return mime == null || mime.isEmpty() || "text/html".equalsIgnoreCase(mime.split(";", 2)[0].trim());
        }

        /** Text of the app. What needs more than drawing is a page that does not load. */
        private void show(String content, String address, String mime) {
            if (destroyed) return;
            boolean something = content != null && !content.isEmpty();
            if (!something || !WebPage.showsText() || !html(mime) || !Text.enough(content, options.getJavaScriptEnabled())) {
                load(address, "GET", something);
                return;
            }
            main.removeCallbacks(report);
            wanted = false;
            url = address;
            text = content;
            method = "GET";
            // Android tells this after the call has returned.
            main.post(() -> { if (text == content && !destroyed) client.onPageStarted(view, address, (Bitmap) null); });
            if (page == null || page.isClosed()) open();
            page.load(content, web(address) ? address : NOWHERE, "text/html", false);
        }

        private static boolean web(String address) {
            return address.startsWith("https://") || address.startsWith("http://");
        }

        private void open() {
            height = 0;
            page = new WebPage(view, this::follow, title -> {
                if (chrome != null) chrome.onReceivedTitle(view, title);
            }, progress -> {
                if (chrome != null) chrome.onProgressChanged(view, progress);
            }, y -> {
                parent.super_scrollTo(0, y);
                // As tall as the text, if the app wants that.
                if (page != null && height != page.height()) {
                    height = page.height();
                    view.requestLayout();
                }
            }, address -> client.onPageFinished(view, url), new WebPage.Owner() {
                @Override public void post(Runnable work) { main.post(work); }
                @Override public void waiting() { ask.run(); }
                @Override public void lost() {
                    if (text != null && page != null && page.isClosed()) load(url, "GET", true);
                }
            }, "AXE_WEB_TEXT", view.getResources().getDisplayMetrics().density, behind());
            size(view.getWidth(), view.getHeight());
        }

        private void size(int width, int height) {
            // A view without a height still has to learn how tall its text is.
            if (page != null && width > 0) page.resize(width, Math.max(1, height));
        }

        /** The service draws on one color. Apps make the view clear to show what is behind it. */
        private int behind() {
            int color = background;
            for (ViewParent at = view.getParent(); Color.alpha(color) != 255 && at instanceof View; at = at.getParent()) {
                if (((View) at).getBackground() instanceof ColorDrawable)
                    color = over(color, ((ColorDrawable) ((View) at).getBackground()).getColor());
            }
            if (Color.alpha(color) == 255) return color;
            TypedArray theme = view.getContext().obtainStyledAttributes(new int[] {android.R.attr.colorBackground});
            int window = theme.getColor(0, Color.WHITE);
            theme.recycle();
            return over(over(color, window), Color.WHITE);
        }

        private static int over(int top, int below) {
            int a = Color.alpha(top), b = Color.alpha(below) * (255 - a) / 255, all = a + b;
            if (all == 0) return 0;
            return Color.argb(all, (Color.red(top) * a + Color.red(below) * b) / all,
                    (Color.green(top) * a + Color.green(below) * b) / all, (Color.blue(top) * a + Color.blue(below) * b) / all);
        }

        /** The user followed a link. No other page can be shown here, so the browser gets those. */
        private void follow(String address) {
            Uri uri = Uri.parse(address);
            boolean taken = client.shouldOverrideUrlLoading(view, new WebResourceRequest() {
                @Override public Uri getUrl() { return uri; }
                @Override public boolean isForMainFrame() { return true; }
                @Override public boolean isRedirect() { return false; }
                @Override public boolean hasGesture() { return true; }
                @Override public String getMethod() { return "GET"; }
                @Override public Map<String, String> getRequestHeaders() { return Collections.emptyMap(); }
            });
            if (taken || destroyed || !web(address)) return;
            try {
                view.getContext().startActivity(new Intent(Intent.ACTION_VIEW, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            } catch (RuntimeException e) {
                Log.w("AXE", "Nothing opens this link", e);
            }
        }

        /** A finger moves the text. What is around it moves if the text cannot. */
        private boolean touch(MotionEvent event) {
            if (page == null) return false;
            switch (event.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    downX = event.getX();
                    downY = lastY = event.getY();
                    dragging = false;
                    if (page.height() > view.getHeight() && view.getParent() != null)
                        view.getParent().requestDisallowInterceptTouchEvent(true);
                    break;
                case MotionEvent.ACTION_MOVE:
                    int slop = ViewConfiguration.get(view.getContext()).getScaledTouchSlop();
                    if (!dragging && Math.hypot(event.getX() - downX, event.getY() - downY) > slop) {
                        dragging = true;
                        MotionEvent end = MotionEvent.obtain(event);
                        end.setAction(MotionEvent.ACTION_CANCEL);
                        page.touch(end);
                        end.recycle();
                    }
                    if (!dragging) return true;
                    int y = view.getScrollY(), to = Math.max(0, Math.min(y + Math.round(lastY - event.getY()), page.height() - view.getHeight()));
                    if (to == y && Math.abs(event.getY() - lastY) >= 1 && view.getParent() != null)
                        view.getParent().requestDisallowInterceptTouchEvent(false);
                    lastY = event.getY();
                    if (to != y) view.scrollTo(0, to);
                    return true;
                default:
                    if (dragging) return true;
            }
            return page.touch(event);
        }

        /** The service has already moved the text. */
        private void scrolled(int y, int from) {
            if (page == null) return;
            if (view.getScrollX() != 0) parent.setScrollXRaw(0);
            if (y == from || y != view.getScrollY()) return;
            int target = page.scrollTo(y, view.getHeight());
            if (target != y) parent.setScrollYRaw(target);
        }

        private void report() {
            if (destroyed) return;
            next = SystemClock.uptimeMillis() + PAUSE;
            String address = url;
            boolean failed = wanted;
            Uri uri = Uri.parse(address);
            String how = method;
            client.onPageStarted(view, address, (Bitmap) null);
            if (failed && !destroyed) client.onReceivedError(view, new WebResourceRequest() {
                @Override public Uri getUrl() { return uri; }
                @Override public boolean isForMainFrame() { return true; }
                @Override public boolean isRedirect() { return false; }
                @Override public boolean hasGesture() { return false; }
                @Override public String getMethod() { return how; }
                @Override public Map<String, String> getRequestHeaders() { return Collections.emptyMap(); }
            }, new Failure(words(view)[1]));
            // Apps hide what turns while a page loads.
            if (chrome != null && !destroyed) chrome.onProgressChanged(view, 100);
            if (!destroyed) client.onPageFinished(view, address);
        }

        /** What stands in the view, for this width. */
        private StaticLayout notice(int width) {
            boolean night = (view.getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
                    == Configuration.UI_MODE_NIGHT_YES;
            width = Math.max(1, width - 2 * margin());
            String[] words = words(view);
            String title = words[0], all = title + "\n" + words[1];
            if (notice == null || notice.getWidth() != width || dark != night || !all.contentEquals(notice.getText())) {
                dark = night;
                TextPaint paint = new TextPaint(TextPaint.ANTI_ALIAS_FLAG);
                paint.setTextSize(14 * view.getResources().getDisplayMetrics().scaledDensity);
                paint.setColor(night ? 0xFFE3E3E3 : 0xFF303030);
                SpannableString text = new SpannableString(all);
                text.setSpan(new StyleSpan(Typeface.BOLD), 0, title.length(), 0);
                notice = StaticLayout.Builder.obtain(text, 0, text.length(), paint, width)
                        .setAlignment(Layout.Alignment.ALIGN_CENTER).setLineSpacing(0, 1.2f).build();
            }
            return notice;
        }

        private int margin() { return Math.round(16 * view.getResources().getDisplayMetrics().density); }

        private void draw(Canvas canvas) {
            if (page != null) {
                page.draw(canvas);
                return;
            }
            int width = view.getWidth(), height = view.getHeight();
            if (!wanted || width <= 0 || height <= 0) return;
            StaticLayout text = notice(width);
            canvas.save();
            canvas.translate(view.getScrollX(), view.getScrollY());
            canvas.clipRect(0, 0, width, height);
            canvas.drawColor(dark ? 0xFF202020 : 0xFFF5F5F5);
            // Half a sentence helps nobody. Such views are for counting visits or for banners.
            if (text.getHeight() <= height && text.getWidth() >= 6 * margin()) {
                canvas.translate(margin(), (height - text.getHeight()) / 2f);
                text.draw(canvas);
            }
            canvas.restore();
        }

        private void measure(int width, int height) {
            int w = View.getDefaultSize(view.getMinimumWidth(), width);
            int h = View.getDefaultSize(view.getMinimumHeight(), height);
            if (View.MeasureSpec.getMode(height) != View.MeasureSpec.EXACTLY) {
                // As tall as what it shows, like a page.
                h = view.getMinimumHeight();
                // The service has no memory for more. A longer text scrolls.
                if (page != null) h = Math.max(h, Math.min(page.height(), TALLEST / Math.max(1, w)));
                if (wanted && w > 0) h = Math.max(h, notice(w).getHeight() + 2 * margin());
                h = View.resolveSize(h, height);
            }
            parent.setMeasuredDimension(w, h);
        }

        @SuppressWarnings("unchecked")
        @Override public Object invoke(Object proxy, Method method, Object[] args) {
            switch (method.getName()) {
                case "getViewDelegate":
                case "getScrollDelegate": return proxy;
                case "init": view.setWillNotDraw(false); break;
                case "getSettings": return options;
                case "setWebViewClient": client = args[0] == null ? new WebViewClient() : (WebViewClient) args[0]; break;
                case "getWebViewClient": return client;
                case "setWebChromeClient": chrome = (WebChromeClient) args[0]; break;
                case "getWebChromeClient": return chrome;

                case "loadUrl": {
                    String address = (String) args[0];
                    String data = Text.dataUrl(address);
                    if (data == null) load(address, "GET", !"about:blank".equals(address));
                    else show(data, address, "text/html");
                    break;
                }
                case "postUrl": load((String) args[0], "POST", true); break;
                case "loadData": {
                    String data = (String) args[0], address = "data:" + (args[1] == null ? "text/html" : args[1]);
                    if (data != null) data = "base64".equalsIgnoreCase((String) args[2]) ? WebPage.decodeHtml(data) : Text.decode(data);
                    if (data == null) load(address, "GET", args[0] != null);
                    else show(data, address, (String) args[1]);
                    break;
                }
                case "loadDataWithBaseURL":
                    show((String) args[1], args[0] == null || ((String) args[0]).isEmpty() ? "about:blank" : (String) args[0],
                            (String) args[2]);
                    break;
                case "reload":
                    if (text != null) show(text, url, null);
                    else load(url, this.method, wanted);
                    break;
                case "stopLoading": main.removeCallbacks(report); break;
                case "clearView": wanted = false; leave(); view.invalidate(); break;
                case "destroy": destroyed = true; main.removeCallbacks(report); leave(); break;
                case "setBackgroundColor":
                    if (background == (int) args[0]) break;
                    background = (int) args[0];
                    if (text == null || page == null) break;
                    page.close();
                    show(text, url, null);
                    break;

                case "evaluateJavaScript": Empty.answer((ValueCallback<String>) args[1], "null"); break;
                case "saveWebArchive": if (args.length == 3) Empty.answer((ValueCallback<String>) args[2], null); break;
                case "insertVisualStateCallback":
                    main.post(() -> ((WebView.VisualStateCallback) args[1]).onComplete((long) args[0]));
                    break;
                case "documentHasImages":
                case "requestFocusNodeHref":
                case "requestImageRef": if (args[0] != null) ((Message) args[0]).sendToTarget(); break;

                case "getUrl":
                case "getOriginalUrl": return url;
                case "getTitle": return page == null ? null : page.title();
                case "getContentHeight": return page == null ? 0 : page.contentHeight();
                case "getProgress": return page == null ? 100 : page.progress();
                case "getScale": return 1f;
                case "copyBackForwardList": return new Empty.History();
                case "getHitTestResult": return new WebView.HitTestResult();
                case "capturePicture": return new Picture();
                case "createWebMessageChannel": return Empty.channel();
                case "getTextClassifier": return TextClassifier.NO_OP;

                case "computeHorizontalScrollRange": return view.getWidth();
                case "computeVerticalScrollRange": return page == null ? view.getHeight() : Math.max(view.getHeight(), page.height());
                case "computeVerticalScrollOffset": return page == null ? 0 : page.verticalOffset(view.getHeight());
                case "computeVerticalScrollExtent": return view.getHeight();
                case "pageUp":
                case "pageDown":
                    return page != null && page.pageScroll("pageDown".equals(method.getName()), (boolean) args[0], view.getHeight());
                case "onSizeChanged": size((int) args[0], (int) args[1]); break;
                case "onScrollChanged": scrolled((int) args[1], (int) args[3]); break;
                case "onTouchEvent": return touch((MotionEvent) args[0]);
                case "getHandler":
                case "findFocus": return args[0];
                case "setLayoutParams": parent.super_setLayoutParams((ViewGroup.LayoutParams) args[0]); break;
                case "setFrame":
                    return parent.super_setFrame((int) args[0], (int) args[1], (int) args[2], (int) args[3]);
                case "onMeasure": measure((int) args[0], (int) args[1]); break;
                case "onDraw": draw((Canvas) args[0]); break;
                case "onHoverEvent": return parent.super_onHoverEvent((MotionEvent) args[0]);
                case "onGenericMotionEvent": return page != null && page.scroll((MotionEvent) args[0]) || parent.super_onGenericMotionEvent((MotionEvent) args[0]);
                case "performLongClick": return parent.super_performLongClick();
                case "performAccessibilityAction":
                    return parent.super_performAccessibilityAction((int) args[0], (Bundle) args[1]);
                case "requestFocus": return parent.super_requestFocus((int) args[0], (Rect) args[1]);
                case "dispatchKeyEvent": return parent.super_dispatchKeyEvent((KeyEvent) args[0]);
                default: return Provider.fallback(proxy, method, args);
            }
            return null;
        }
    }
}
