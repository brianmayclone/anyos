// SPDX-License-Identifier: MIT
// The WebBrowser control in a window with real pages: title and events, a
// redirection to a program's own protocol, an error of the server and a posted
// form. Needs the WebView2 runtime and webpage_server.py on the host.
// With the argument "show" the first page stays on the screen.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct { W type, a, b, c; union { int64_t n; void *p; }; H more; } Variant;
typedef struct { Variant *args; int *ids; U count, named; } Params;
typedef struct { H window; U message; H w, l; U time; int x, y; } Message;
#define API __declspec(dllimport)
API void ExitProcess(U);
API U CoInitialize(void *);
API void CoUninitialize(void);
API U CoCreateInstance(const void *, void *, U, const void *, void **);
API int PeekMessageW(Message *, H, U, U, U);
API H DispatchMessageW(const Message *);
API void Sleep(U);
API int TranslateMessage(const Message *);
API W RegisterClassExW(const void *);
API H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API H DefWindowProcW(H, U, H, H);
API int GetClientRect(H, int *);
API void OutputDebugStringA(const char *);
API const W *GetCommandLineW(void);
API W *SysAllocString(const W *);
API void SysFreeString(W *);
API void *SafeArrayCreateVector(W, int, U);
API U SafeArrayPutElement(void *, const int *, const void *);
API U SafeArrayDestroy(void *);
#define CALL(o, slot, ...) ((U (*)(void *, ##__VA_ARGS__))(*(void ***)(o))[slot])


static H window;
static U nothing(void) { return 0; }
static U refuse(void) { return 0x80004001; }
static U one(void) { return 1; }

// ---- the site ----
static int same(const U *a, const U *b) { return a[0] == b[0] && a[1] == b[1] && a[2] == b[2] && a[3] == b[3]; }
static const U unknown[4] = {0, 0, 0xc0, 0x46000000}, client_site[4] = {0x118, 0, 0xc0, 0x46000000},
               place_site[4] = {0x119, 0, 0xc0, 0x46000000}, ole_window[4] = {0x114, 0, 0xc0, 0x46000000};
static void *const *client, *const *place;
static U site_query(void *o, const U *id, void **out) {
    (void)o;
    *out = same(id, unknown) || same(id, client_site) ? (void *)&client
           : same(id, place_site) || same(id, ole_window) ? (void *)&place : 0;
    return *out ? 0 : 0x80004002;
}
static U site_window(void *o, H *out) { return (void)o, *out = window, 0; }
static U site_context(void *o, void **frame, void **document, int *area, int *clip, void *info) {
    (void)o, (void)info;
    *frame = *document = 0;
    GetClientRect(window, area);
    GetClientRect(window, clip);
    return 0;
}
static void *const client_table[] = {site_query, one, one, refuse, refuse, refuse, nothing, nothing, refuse};
static void *const place_table[] = {site_query, one, one, site_window, refuse, nothing, nothing, nothing, site_context,
                                    nothing, nothing, nothing, nothing, nothing, nothing};

// ---- the events ----
static int complete, titled, error_code, before, left_for_program;
static int equal(const W *a, const W *b) {
    while (a && *a && *a == *b) ++a, ++b;
    return a && *a == *b;
}
static int starts(const W *a, const W *b) {
    while (a && *b && *a == *b) ++a, ++b;
    return a && !*b;
}
static const U events2[4] = {0x34a715a0, 0x11d06587, 0x20004a92, 0x4dacc7af};
static U sink_query(void *o, const U *id, void **out) {
    *out = same(id, unknown) || same(id, events2) ? o : 0;
    return *out ? 0 : 0x80004002;
}
static const W *wanted;
static U sink_invoke(void *o, int id, const void *none, U locale, W flags, Params *p, Variant *result, void *error, U *arg) {
    (void)o, (void)none, (void)locale, (void)flags, (void)result, (void)error, (void)arg;
    if (id == 250) {
        const Variant *url = p->args[5].p;
        ++before;
        if (starts(url->p, L"wxe-done:")) {
            left_for_program = equal(url->p, L"wxe-done:answer?code=7") ? 1 : -1;
            *(short *)p->args[0].p = -1;
        }
    }
    if (id == 259) ++complete;
    if (id == 271) error_code = (int)((const Variant *)p->args[1].p)->n;
    if (id == 113 && wanted && equal(p->args[0].p, wanted)) titled = 1;
    return 0;
}
static void *const sink_table[] = {sink_query, one, one, refuse, refuse, refuse, sink_invoke};
static void *const *sink = sink_table;

static int wait_until(const int *flag, U seconds) {
    Message m;
    for (U k = 0; k < seconds * 100; ++k) {
        while (PeekMessageW(&m, 0, 0, 0, 1)) TranslateMessage(&m), DispatchMessageW(&m);
        if (*flag) return 1;
        Sleep(10);
    }
    return 0;
}
static void *browser;
static U go(const W *url, const W *title, Variant *post, Variant *headers) {
    W *text = SysAllocString(url);
    complete = titled = error_code = before = 0;
    wanted = title;
    U hr = CALL(browser, 11, W *, void *, void *, void *, void *)(browser, text, 0, 0, post, headers);
    SysFreeString(text);
    return hr;
}
#ifdef LOCAL_FORWARD
#define HOST L"http://10.0.2.100:8795"
#else
#define HOST L"http://10.0.2.2:8795"
#endif

void mainCRTStartup(void) {
    static const U class[4] = {0x8856f961, 0x11d0340a, 0xc0006ba9, 0xa205d74f},
                   browser2[4] = {0xd30c1661, 0x11d0cdaf, 0xc0003e8a, 0x6ee2c94f},
                   object_id[4] = {0x112, 0, 0xc0, 0x46000000},
                   points[4] = {0xb196b284, 0x101abab4, 0xaa009cb6, 0x071d3400};
    client = client_table, place = place_table;
    struct { U size, style; void *proc; int extra[2]; H instance, icon, cursor, background; const W *menu, *name; H small; }
        c = {.size = 80, .proc = (void *)DefWindowProcW, .name = L"WebPage"};
    void *object = 0, *list = 0, *point = 0;
    U cookie;
    int area[4];
    if (CoInitialize(0) || !RegisterClassExW(&c)) ExitProcess(1);
    window = CreateWindowExW(0, L"WebPage", L"Web page", 0x10cf0000, 60, 60, 760, 520, 0, 0, 0, 0);
    if (!window || CoCreateInstance(class, 0, 1, browser2, &browser)) ExitProcess(2);
    if (CALL(browser, 0, const void *, void **)(browser, object_id, &object) || CALL(object, 3, void *)(object, &client)) ExitProcess(3);
    GetClientRect(window, area);
    if (CALL(object, 11, int, void *, void *, int, H, int *)(object, -1, 0, &client, 0, window, area)) ExitProcess(4);
    if (CALL(browser, 0, const void *, void **)(browser, points, &list) ||
        CALL(list, 4, const void *, void **)(list, events2, &point) || CALL(point, 5, void *, U *)(point, &sink, &cookie)) ExitProcess(5);

    if (go(HOST L"/start", L"Start page", 0, 0)) ExitProcess(6);
    if (!wait_until(&complete, 60)) ExitProcess(8);
    const W *line = GetCommandLineW();
    while (*line && !starts(line, L" show")) ++line;
    if (*line) for (int never = 0;;) wait_until(&never, 60);
    if (error_code) { // no runtime, or no server
        char text[] = "webpage: error 00000000\n";
        for (int i = 0; i < 8; ++i) text[22 - i] = "0123456789abcdef"[(U)error_code >> (4 * i) & 15];
        OutputDebugStringA(text);
        ExitProcess(7);
    }
    OutputDebugStringA("webpage: first page complete\n");
    if (!titled) ExitProcess(9);
    if (before != 1) ExitProcess(18);

    if (go(HOST L"/leave", 0, 0, 0) || !wait_until(&left_for_program, 15)) ExitProcess(10);
    if (left_for_program != 1) ExitProcess(11);
    if (go(HOST L"/nowhere", 0, 0, 0) || !wait_until(&complete, 15)) ExitProcess(12);
    if (error_code != 404) ExitProcess(13);

    void *bytes = SafeArrayCreateVector(17, 0, 7);
    for (int i = 0; i < 7; ++i) SafeArrayPutElement(bytes, &i, &"a=1&b=2"[i]);
    Variant post = {.type = 0x2011}, headers = {.type = 8};
    post.p = bytes;
    headers.p = SysAllocString(L"Content-Type: application/x-www-form-urlencoded\r\nX-Wxe: yes\r\n");
    if (go(HOST L"/form", L"a=1&b=2 yes", &post, &headers) || !wait_until(&complete, 15)) ExitProcess(14);
    if (!titled || error_code) ExitProcess(15);
    SysFreeString(headers.p);
    SafeArrayDestroy(bytes);

    // The control ends while a page is on the way.
    if (go(HOST L"/start", 0, 0, 0)) ExitProcess(16);
    CALL(object, 6, U)(object, 1);
    CALL(object, 3, void *)(object, 0);
    CALL(point, 2)(point), CALL(list, 2)(list), CALL(object, 2)(object);
    if (CALL(browser, 2)(browser)) ExitProcess(17);
    int never = 0;
    wait_until(&never, 1);
    CoUninitialize();
    ExitProcess(0);
}
