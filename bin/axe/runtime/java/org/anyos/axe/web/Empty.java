package org.anyos.axe.web;

import android.content.ContentResolver;
import android.os.Handler;
import android.os.Looper;
import android.webkit.CookieManager;
import android.webkit.GeolocationPermissions;
import android.webkit.ServiceWorkerClient;
import android.webkit.ServiceWorkerController;
import android.webkit.ServiceWorkerWebSettings;
import android.webkit.TracingConfig;
import android.webkit.TracingController;
import android.webkit.ValueCallback;
import android.webkit.WebBackForwardList;
import android.webkit.WebHistoryItem;
import android.webkit.WebIconDatabase;
import android.webkit.WebMessage;
import android.webkit.WebMessagePort;
import android.webkit.WebSettings;
import android.webkit.WebStorage;
import android.webkit.WebView;
import android.webkit.WebViewDatabase;
import java.io.OutputStream;
import java.util.Collections;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.Executor;

/** What belongs to a web view, while there are no pages: nothing is kept, every question gets an answer. */
final class Empty {
    private Empty() {}

    /** Later and on the thread that asked, as Android promises. */
    static <T> void answer(ValueCallback<T> callback, T value) {
        if (callback == null) return;
        Looper own = Looper.myLooper();
        new Handler(own == null ? Looper.getMainLooper() : own).post(() -> callback.onReceiveValue(value));
    }

    static final class Cookies extends CookieManager {
        @Override public void setAcceptCookie(boolean accept) {}
        @Override public boolean acceptCookie() { return false; }
        @Override public void setAcceptThirdPartyCookies(WebView v, boolean accept) {}
        @Override public boolean acceptThirdPartyCookies(WebView v) { return false; }
        @Override public void setCookie(String url, String value) {}
        @Override public void setCookie(String url, String value, ValueCallback<Boolean> done) { answer(done, false); }
        @Override public String getCookie(String url) { return null; }
        @Override public String getCookie(String url, boolean privately) { return null; }
        @Override public void removeSessionCookie() {}
        @Override public void removeSessionCookies(ValueCallback<Boolean> done) { answer(done, false); }
        @Override public void removeAllCookie() {}
        @Override public void removeAllCookies(ValueCallback<Boolean> done) { answer(done, false); }
        @Override public boolean hasCookies() { return false; }
        @Override public boolean hasCookies(boolean privately) { return false; }
        @Override public void removeExpiredCookie() {}
        @Override public void flush() {}
        @Override protected boolean allowFileSchemeCookiesImpl() { return false; }
        @Override protected void setAcceptFileSchemeCookiesImpl(boolean accept) {}
    }

    static final class Storage extends WebStorage {
        @SuppressWarnings("rawtypes")
        @Override public void getOrigins(ValueCallback<Map> done) { answer(done, Collections.emptyMap()); }
        @Override public void getUsageForOrigin(String origin, ValueCallback<Long> done) { answer(done, 0L); }
        @Override public void getQuotaForOrigin(String origin, ValueCallback<Long> done) { answer(done, 0L); }
        @Override public void setQuotaForOrigin(String origin, long quota) {}
        @Override public void deleteOrigin(String origin) {}
        @Override public void deleteAllData() {}
    }

    static final class Places extends GeolocationPermissions {
        @Override public void getOrigins(ValueCallback<Set<String>> done) { answer(done, Collections.emptySet()); }
        @Override public void getAllowed(String origin, ValueCallback<Boolean> done) { answer(done, false); }
        @Override public void clear(String origin) {}
        @Override public void allow(String origin) {}
        @Override public void clearAll() {}
    }

    static final class Passwords extends WebViewDatabase {
        @Override public boolean hasUsernamePassword() { return false; }
        @Override public void clearUsernamePassword() {}
        @Override public boolean hasHttpAuthUsernamePassword() { return false; }
        @Override public void clearHttpAuthUsernamePassword() {}
        @Override public void setHttpAuthUsernamePassword(String host, String realm, String user, String password) {}
        @Override public String[] getHttpAuthUsernamePassword(String host, String realm) { return null; }
        @Override public boolean hasFormData() { return false; }
        @Override public void clearFormData() {}
    }

    static final class Workers extends ServiceWorkerController {
        private final ServiceWorkerWebSettings settings = new ServiceWorkerWebSettings() {
            @Override public void setCacheMode(int mode) {}
            @Override public int getCacheMode() { return WebSettings.LOAD_NO_CACHE; }
            @Override public void setAllowContentAccess(boolean allow) {}
            @Override public boolean getAllowContentAccess() { return false; }
            @Override public void setAllowFileAccess(boolean allow) {}
            @Override public boolean getAllowFileAccess() { return false; }
            @Override public void setBlockNetworkLoads(boolean block) {}
            @Override public boolean getBlockNetworkLoads() { return true; }
        };
        @Override public ServiceWorkerWebSettings getServiceWorkerWebSettings() { return settings; }
        @Override public void setServiceWorkerClient(ServiceWorkerClient client) {}
    }

    static final class Tracing extends TracingController {
        @Override public void start(TracingConfig config) {}
        @Override public boolean stop(OutputStream out, Executor executor) { return false; }
        @Override public boolean isTracing() { return false; }
    }

    @SuppressWarnings("deprecation")
    static final class Icons extends WebIconDatabase {
        @Override public void open(String path) {}
        @Override public void close() {}
        @Override public void removeAllIcons() {}
        @Override public void requestIconForPageUrl(String url, IconListener listener) {}
        @Override public void bulkRequestIconForPageUrl(ContentResolver r, String where, IconListener listener) {}
        @Override public void retainIconForPageUrl(String url) {}
        @Override public void releaseIconForPageUrl(String url) {}
    }

    static final class History extends WebBackForwardList {
        @Override public WebHistoryItem getCurrentItem() { return null; }
        @Override public int getCurrentIndex() { return -1; }
        @Override public WebHistoryItem getItemAtIndex(int index) { return null; }
        @Override public int getSize() { return 0; }
        @Override protected WebBackForwardList clone() { return new History(); }
    }

    static WebMessagePort[] channel() { return new WebMessagePort[] {new Port(), new Port()}; }

    private static final class Port extends WebMessagePort {
        @Override public void postMessage(WebMessage message) {}
        @Override public void close() {}
        @Override public void setWebMessageCallback(WebMessageCallback callback) {}
        @Override public void setWebMessageCallback(WebMessageCallback callback, Handler handler) {}
    }
}
