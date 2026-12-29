// SPDX-License-Identifier: MIT
// A windowed WebBrowser with fixed bounds and changing clip rectangles.
// Build with MinGW -Os -static -lole32 -luuid -lgdi32 -luser32.
#define COBJMACROS
#include <windows.h>
#include <exdisp.h>
#include <stdio.h>

static HWND host;
static RECT bounds = {20, 20, 300, 220};
static RECT initial_clip;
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
    *area = bounds;
    *clip = initial_clip;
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

static int hit(HWND browser, int x, int y) {
    POINT p = {x, y};
    if (!ClientToScreen(host, &p)) return -1;
    HWND h = WindowFromPoint(p);
    if (h == host) return 0;
    return h == browser || IsChild(browser, h) ? 1 : -1;
}

static int deactivate(IOleInPlaceObject *place, HWND browser) {
    if (IOleInPlaceObject_InPlaceDeactivate(place) != S_OK) return 9;
    if (IsWindow(browser)) return 10;
    return 0;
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
    initial_clip = bounds;
    int failures = 0;
    for (int i = 0; i < 7; ++i) {
        if (i == 0 || i == 6) {
            if (i == 6) initial_clip = (RECT){40, 100, 330, 240};
            if (FAILED(IOleObject_DoVerb(obj, OLEIVERB_INPLACEACTIVATE, NULL, &client, 0, host, &bounds))) return 6;
            if (FAILED(IOleInPlaceObject_GetWindow(place, &browser)) || !browser) return 7;
        }
        // The last stage exercises GetWindowContext alone on reactivation.
        if (i != 6) {
            RECT clip = bounds;
            if (i == 1) clip.bottom = 100;
            if (i == 3) clip = (RECT){100, 100, 300, 220};
            if (i == 4) clip = (RECT){310, 20, 330, 220};
            if (FAILED(IOleInPlaceObject_SetObjectRects(place, &bounds, &clip))) return 8;
        }
        RedrawWindow(host, NULL, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW);
        for (int j = 0; j < 80; ++j) {
            MSG m;
            while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
            if (j == 15) {
                static const int expected[][3] = {
                    {1,1,0}, {1,0,0}, {1,1,0}, {0,0,1}, {0,0,0}, {1,1,0}, {0,1,0}
                };
                // Stage 3 tests both clipped edges and a point still inside.
                int a = i == 3 ? hit(browser, 80, 160) : hit(browser, 80, 60);
                int b = i == 3 ? hit(browser, 180, 60) : hit(browser, 80, 160);
                int c = i == 3 ? hit(browser, 180, 160) : hit(browser, 80, i == 6 ? 230 : 240);
                char line[100];
                sprintf(line, "WebClip stage=%d hits=%d,%d,%d\n", i, a, b, c);
                OutputDebugStringA(line);
                if (a != expected[i][0] || b != expected[i][1] || c != expected[i][2])
                    failures |= i < 3 ? 16 << i : 128;
            }
            Sleep(30);
        }
        if (i == 5 || i == 6) {
            int error = deactivate(place, browser);
            if (error) return error;
        }
    }
    IOleInPlaceObject_Release(place);
    IOleObject_Release(obj);
    if (!DestroyWindow(host)) return 11;
    OleUninitialize();
    if (refs != 1) return 12;
    return failures;
}
