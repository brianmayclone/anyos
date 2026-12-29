// SPDX-License-Identifier: MIT
// A windowed WebBrowser with fixed bounds and a changing bottom clip.
// Build with MinGW -Os -static -lole32 -luuid -lgdi32 -luser32.
#define COBJMACROS
#include <windows.h>
#include <exdisp.h>
#include <stdio.h>

static HWND host;
static RECT bounds = {20, 20, 300, 220};
static IOleInPlaceSite site;
static IOleClientSite client;
static ULONG refs = 1;

static HRESULT query(REFIID id, void **out) {
    if (IsEqualIID(id, &IID_IOleInPlaceSite) || IsEqualIID(id, &IID_IOleWindow)) *out = &site;
    else if (IsEqualIID(id, &IID_IUnknown) || IsEqualIID(id, &IID_IOleClientSite)) *out = &client;
    else { *out = NULL; return E_NOINTERFACE; }
    ++refs;
    return S_OK;
}
#define UNKNOWN(name, type) \
    static HRESULT WINAPI name##_query(type *self, REFIID id, void **out) { (void)self; return query(id, out); } \
    static ULONG WINAPI name##_add(type *self) { (void)self; return ++refs; } \
    static ULONG WINAPI name##_drop(type *self) { (void)self; return --refs; }
UNKNOWN(c, IOleClientSite)
UNKNOWN(s, IOleInPlaceSite)

static HRESULT WINAPI owner(IOleInPlaceSite *self, HWND *out) {
    (void)self;
    *out = host;
    return S_OK;
}
static HRESULT WINAPI ok(IOleInPlaceSite *self) { (void)self; return S_OK; }
static HRESULT WINAPI ui_end(IOleInPlaceSite *self, BOOL undo) {
    (void)self;
    (void)undo;
    return S_OK;
}
static HRESULT WINAPI context(IOleInPlaceSite *self, IOleInPlaceFrame **frame,
        IOleInPlaceUIWindow **doc, RECT *area, RECT *clip, OLEINPLACEFRAMEINFO *info) {
    (void)self;
    *frame = NULL;
    *doc = NULL;
    *area = *clip = bounds;
    info->hwndFrame = host;
    return S_OK;
}
static IOleClientSiteVtbl client_methods = {
    .QueryInterface = c_query, .AddRef = c_add, .Release = c_drop
};
static IOleInPlaceSiteVtbl site_methods = {
    .QueryInterface = s_query, .AddRef = s_add, .Release = s_drop, .GetWindow = owner,
    .CanInPlaceActivate = ok, .OnInPlaceActivate = ok, .GetWindowContext = context,
    .OnUIDeactivate = ui_end, .OnInPlaceDeactivate = ok
};

static int hit(HWND browser, int y) {
    POINT p = {80, y};
    if (!ClientToScreen(host, &p)) return -1;
    HWND h = WindowFromPoint(p);
    if (h == host) return 0;
    return h == browser || IsChild(browser, h) ? 1 : -1;
}

int main(void) {
    client.lpVtbl = &client_methods;
    site.lpVtbl = &site_methods;
    if (FAILED(OleInitialize(NULL))) return 1;
    WNDCLASSW wc = {.hInstance = GetModuleHandleW(NULL), .lpfnWndProc = DefWindowProcW,
                    .lpszClassName = L"ClipHost", .hbrBackground = GetStockObject(BLACK_BRUSH)};
    if (!RegisterClassW(&wc)) return 2;
    host = CreateWindowW(wc.lpszClassName, L"Clip", WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN,
                         100, 100, 340, 260, NULL, NULL, wc.hInstance, NULL);
    if (!host) return 3;
    IOleObject *obj;
    IOleInPlaceObject *place;
    HWND browser;
    if (FAILED(CoCreateInstance(&CLSID_WebBrowser, NULL, CLSCTX_INPROC_SERVER,
                                &IID_IOleObject, (void **)&obj))) return 4;
    if (FAILED(IOleObject_QueryInterface(obj, &IID_IOleInPlaceObject, (void **)&place))) return 5;
    if (FAILED(IOleObject_DoVerb(obj, OLEIVERB_INPLACEACTIVATE, NULL, &client, 0, host, &bounds))) return 6;
    if (FAILED(IOleInPlaceObject_GetWindow(place, &browser)) || !browser) return 7;
    int failures = 0;
    for (int i = 0; i < 3; ++i) {
        RECT clip = bounds;
        if (i == 1) clip.bottom = 100;
        if (FAILED(IOleInPlaceObject_SetObjectRects(place, &bounds, &clip))) return 8;
        RedrawWindow(host, NULL, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW);
        for (int j = 0; j < 80; ++j) {
            MSG m;
            while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
            if (j == 15) {
                int top = hit(browser, 60), bottom = hit(browser, 160), outside = hit(browser, 240);
                char line[100];
                sprintf(line, "WebClip stage=%d hits=%d,%d,%d\n", i, top, bottom, outside);
                OutputDebugStringA(line);
                if (top != 1 || bottom != (i != 1) || outside != 0) failures |= 16 << i;
            }
            Sleep(30);
        }
    }
    IOleInPlaceObject_InPlaceDeactivate(place);
    IOleInPlaceObject_Release(place);
    IOleObject_Release(obj);
    DestroyWindow(host);
    OleUninitialize();
    return failures;
}
