package org.anyos.axe.web;

import android.webkit.WebSettings;

/** Settings for the offline provider. The service has no network, plugins or persistent storage. */
@SuppressWarnings("deprecation")
final class Options extends WebSettings {
    static final String AGENT = "anyOS WebView";
    private final Runnable clear;
    private boolean scripts;

    Options(Runnable clear) {
        this.clear = clear;
    }

    @Override public void setJavaScriptEnabled(boolean enabled) {
        if (scripts == enabled) return;
        scripts = enabled;
        if (!enabled) clear.run();
    }
    @Override public boolean getJavaScriptEnabled() { return scripts; }

    @Override public void setAllowFileAccess(boolean allow) {}
    @Override public boolean getAllowFileAccess() { return false; }
    @Override public void setAllowContentAccess(boolean allow) {}
    @Override public boolean getAllowContentAccess() { return false; }
    @Override public void setAllowUniversalAccessFromFileURLs(boolean allow) {}
    @Override public boolean getAllowUniversalAccessFromFileURLs() { return false; }
    @Override public void setAllowFileAccessFromFileURLs(boolean allow) {}
    @Override public boolean getAllowFileAccessFromFileURLs() { return false; }
    @Override public void setJavaScriptCanOpenWindowsAutomatically(boolean flag) {}
    @Override public boolean getJavaScriptCanOpenWindowsAutomatically() { return false; }
    @Override public void setSupportMultipleWindows(boolean support) {}
    @Override public boolean supportMultipleWindows() { return false; }
    @Override public void setMediaPlaybackRequiresUserGesture(boolean require) {}
    @Override public boolean getMediaPlaybackRequiresUserGesture() { return true; }
    @Override public void setVideoOverlayForEmbeddedEncryptedVideoEnabled(boolean flag) {}
    @Override public boolean getVideoOverlayForEmbeddedEncryptedVideoEnabled() { return false; }
    @Override public void setSafeBrowsingEnabled(boolean enabled) {}
    @Override public boolean getSafeBrowsingEnabled() { return false; }
    @Override public void setBlockNetworkImage(boolean flag) {}
    @Override public boolean getBlockNetworkImage() { return true; }
    @Override public void setBlockNetworkLoads(boolean flag) {}
    @Override public boolean getBlockNetworkLoads() { return true; }
    @Override public void setMixedContentMode(int mode) {}
    @Override public int getMixedContentMode() { return MIXED_CONTENT_NEVER_ALLOW; }
    @Override public void setLoadsImagesAutomatically(boolean flag) {}
    @Override public boolean getLoadsImagesAutomatically() { return false; }
    @Override public void setCacheMode(int mode) {}
    @Override public int getCacheMode() { return LOAD_NO_CACHE; }
    @Override public void setDatabasePath(String path) {}
    @Override public String getDatabasePath() { return ""; }
    @Override public void setDatabaseEnabled(boolean flag) {}
    @Override public boolean getDatabaseEnabled() { return false; }
    @Override public void setDomStorageEnabled(boolean flag) {}
    @Override public boolean getDomStorageEnabled() { return false; }
    @Override public void setGeolocationDatabasePath(String path) {}
    @Override public void setGeolocationEnabled(boolean flag) {}
    @Override public void setAcceptThirdPartyCookies(boolean accept) {}
    @Override public boolean getAcceptThirdPartyCookies() { return false; }

    // The local page currently has a fixed layout scale and fonts.
    @Override public void setLayoutAlgorithm(LayoutAlgorithm layout) {}
    @Override public LayoutAlgorithm getLayoutAlgorithm() { return LayoutAlgorithm.NORMAL; }
    @Override public void setSupportZoom(boolean support) {}
    @Override public boolean supportZoom() { return false; }
    @Override public void setBuiltInZoomControls(boolean enabled) {}
    @Override public boolean getBuiltInZoomControls() { return false; }
    @Override public void setDisplayZoomControls(boolean enabled) {}
    @Override public boolean getDisplayZoomControls() { return false; }
    @Override public void setLoadWithOverviewMode(boolean overview) {}
    @Override public boolean getLoadWithOverviewMode() { return false; }
    @Override public void setUseWideViewPort(boolean use) {}
    @Override public boolean getUseWideViewPort() { return false; }
    @Override public void setTextZoom(int percent) {}
    @Override public int getTextZoom() { return 100; }
    @Override public void setStandardFontFamily(String font) {}
    @Override public String getStandardFontFamily() { return "sans-serif"; }
    @Override public void setFixedFontFamily(String font) {}
    @Override public String getFixedFontFamily() { return "monospace"; }
    @Override public void setSansSerifFontFamily(String font) {}
    @Override public String getSansSerifFontFamily() { return "sans-serif"; }
    @Override public void setSerifFontFamily(String font) {}
    @Override public String getSerifFontFamily() { return "serif"; }
    @Override public void setCursiveFontFamily(String font) {}
    @Override public String getCursiveFontFamily() { return "cursive"; }
    @Override public void setFantasyFontFamily(String font) {}
    @Override public String getFantasyFontFamily() { return "fantasy"; }
    @Override public void setMinimumFontSize(int size) {}
    @Override public int getMinimumFontSize() { return 1; }
    @Override public void setMinimumLogicalFontSize(int size) {}
    @Override public int getMinimumLogicalFontSize() { return 1; }
    @Override public void setDefaultFontSize(int size) {}
    @Override public int getDefaultFontSize() { return 16; }
    @Override public void setDefaultFixedFontSize(int size) {}
    @Override public int getDefaultFixedFontSize() { return 13; }
    @Override public void setDefaultTextEncodingName(String encoding) {}
    @Override public String getDefaultTextEncodingName() { return "UTF-8"; }
    @Override public void setUserAgentString(String ua) {}
    @Override public String getUserAgentString() { return AGENT; }
    @Override public void setNeedInitialFocus(boolean flag) {}
    @Override public void setOffscreenPreRaster(boolean enabled) {}
    @Override public boolean getOffscreenPreRaster() { return false; }
    @Override public void setDisabledActionModeMenuItems(int items) {}
    @Override public int getDisabledActionModeMenuItems() { return MENU_ITEM_NONE; }

    // Android 14 also requires the deprecated methods.
    @Override public void setPluginsEnabled(boolean flag) {}
    @Override public boolean getPluginsEnabled() { return false; }
    @Override public void setPluginState(PluginState state) {}
    @Override public PluginState getPluginState() { return PluginState.OFF; }
    @Override public void setSaveFormData(boolean save) {}
    @Override public boolean getSaveFormData() { return false; }
    @Override public void setSavePassword(boolean save) {}
    @Override public boolean getSavePassword() { return false; }
    @Override public void setEnableSmoothTransition(boolean enable) {}
    @Override public boolean enableSmoothTransition() { return false; }
    @Override public void setDefaultZoom(ZoomDensity zoom) {}
    @Override public ZoomDensity getDefaultZoom() { return ZoomDensity.MEDIUM; }
    @Override public void setLightTouchEnabled(boolean enabled) {}
    @Override public boolean getLightTouchEnabled() { return false; }
    @Override public void setUserAgent(int ua) {}
    @Override public int getUserAgent() { return 0; }
    @Override public void setUseWebViewBackgroundForOverscrollBackground(boolean view) {}
    @Override public boolean getUseWebViewBackgroundForOverscrollBackground() { return true; }
    @Override public void setNavDump(boolean enabled) {}
    @Override public boolean getNavDump() { return false; }
    @Override public void setRenderPriority(RenderPriority priority) {}
}
