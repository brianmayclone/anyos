// SPDX-License-Identifier: MIT
// Fixed-version WebView2 test. No account or public site required.
// For 32 bits compile with -mrtd. LOADER and RUNTIME replace the paths; an
// empty RUNTIME takes the installed one.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct { int left, top, right, bottom; } Rect;
#define API __declspec(dllimport)
API void ExitProcess(U);
API void Sleep(U);
API H LoadLibraryW(const W *);
API void *GetProcAddress(H, const char *);
API void OutputDebugStringA(const char *);
API U CoInitialize(void *);
API void CoTaskMemFree(void *);
API void CoUninitialize(void);
API W RegisterClassExW(const void *);
API H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API H DefWindowProcW(H, U, H, H);
API int GetClientRect(H, Rect *);
API int PeekMessageW(void *, H, U, U, U);
API int TranslateMessage(const void *);
API H DispatchMessageW(const void *);

#ifndef LOADER
#define LOADER L"C:\\WebView2Loader.dll"
#endif
#ifndef RUNTIME
#define RUNTIME L"C:\\WebView2"
#endif
#define METHOD(o, n, ...) ((U (*)(void *, ##__VA_ARGS__))(*(void ***)(o))[n])
#define HOST L"http://10.0.2.100:8795"
#define START HOST L"/bridge-start"
#define TARGET HOST L"/bridge-target"
#define MISSING HOST L"/bridge-missing"
static H window;
static void *controller, *view;
static int failure, completed, redirected, messages;
static void fail(int stage, U hr) {
    if (failure) return;
    failure = stage;
    char line[] = "WV2 error 00 hr=00000000\n";
    line[10] += stage / 10;
    line[11] += stage % 10;
    for (int i = 0; i < 8; ++i) line[23-i] = "0123456789abcdef"[(hr >> (4*i)) & 15];
    OutputDebugStringA(line);
}
static int matches(void *object, int slot, const W *expected) {
    W *text = 0;
    if (METHOD(object, slot, W **)(object, &text) || !text) return 0;
    W *s = text;
    while (*s && *s == *expected) ++s, ++expected;
    int equal = *s == *expected;
    CoTaskMemFree(text);
    return equal;
}

// Static event handlers live until process exit.
typedef struct { void **methods; U iid[4]; } Handler;
static U query(Handler *h, const U *iid, void **out) {
    static const U unknown[] = {0, 0, 0xc0, 0x46000000};
    int a = 1, b = 1;
    for (int i = 0; i < 4; ++i) a &= iid[i] == unknown[i], b &= iid[i] == h->iid[i];
    *out = a || b ? h : 0;
    return *out ? 0 : 0x80004002;
}
static U lifetime(void *self) { (void)self; return 1; }
#define HANDLER(name, ...) static Handler name = {(void *[]){query, lifetime, lifetime, name##_invoke}, {__VA_ARGS__}}

static U message_invoke(void *self, void *sender, void *args) {
    (void)self;
    if (messages >= 2 || !matches(args, 3, START) || !matches(args, 5, messages ? L"pong" : L"ready")) {
        fail(18, 0);
    } else if (++messages == 1) {
        U hr = METHOD(sender, 33, const W *)(sender, L"ping");
        if (hr) fail(19, hr);
    } else OutputDebugStringA("WV2 pong\n");
    return 0;
}
HANDLER(message, 0x57213f19, 0x49fa00e6, 0x8e89078e, 0xd2cb1ea0);

static U starting_invoke(void *self, void *sender, void *args) {
    (void)self; (void)sender;
    int redirected_now = 0;
    U hr = METHOD(args, 5, int *)(args, &redirected_now);
    if (hr) fail(20, hr);
    if (redirected_now && (completed != 1 || !matches(args, 3, TARGET) || ++redirected != 1)) fail(21, 0);
    return 0;
}
HANDLER(starting, 0x9adbe429, 0x432bf36d, 0x88f8dc9d, 0xe376bd1f);

static U finished_invoke(void *self, void *sender, void *args) {
    (void)self;
    static const U args2[] = {0xfdf8b738, 0x4db2ee1e, 0x7d8d29a3, 0x92d7747b};
    static const W *const urls[] = {START, TARGET, MISSING};
    void *more = 0;
    int status = 0, success = 0;
    U hr = METHOD(args, 0, const U *, void **)(args, args2, &more);
    if (!hr && more) {
        hr = METHOD(more, 6, int *)(more, &status);
        METHOD(more, 2)(more);
    }
    if (!hr) hr = METHOD(args, 3, int *)(args, &success);
    if (hr || completed >= 3 || status != (completed == 2 ? 404 : 200) ||
        (completed < 2 && !success) || !matches(sender, 4, urls[completed])) fail(22, hr ? hr : (U)status);
    else ++completed;
    return 0;
}
HANDLER(finished, 0xd33a35bf, 0x4f981c49, 0x6e00ab93, 0x1cfe3305);

static U control_invoke(void *self, U hr, void *object) {
    (void)self;
    if ((int)hr < 0 || !object) { fail(8, hr); return 0; }
    METHOD(object, 1)(object);
    controller = object;
    hr = METHOD(controller, 25, void **)(controller, &view);
    if (hr || !view) { fail(9, hr); return 0; }
    OutputDebugStringA("WV2 controller\n");
    return 0;
}
HANDLER(control, 0x6c4819f3, 0x4260c9b7, 0xf5c92781, 0x8cf6e7bd);

static U environment_invoke(void *self, U hr, void *object) {
    (void)self;
    if ((int)hr < 0 || !object) { fail(5, hr); return 0; }
    OutputDebugStringA("WV2 environment\n");
    hr = METHOD(object, 3, H, Handler *)(object, window, &control);
    if (hr) fail(6, hr);
    else OutputDebugStringA("WV2 controller requested\n");
    return 0;
}
HANDLER(environment, 0x4e8a3389, 0x4bd2c9d8, 0x4f12b5b6, 0x4dc16cee);

static int wait_for(int stage) {
    for (int n = 0; n < 6000 && !failure; ++n) {
        H msg[8];
        for (int i = 0; i < 64 && PeekMessageW(msg, 0, 0, 0, 1); ++i) {
            TranslateMessage(msg);
            DispatchMessageW(msg);
        }
        if (stage == 0 ? view != 0 : completed == stage && messages == 2) return !failure;
        Sleep(10);
    }
    fail(stage ? 23 + stage : 7, 0);
    return 0;
}
static void run(void) {
    typedef U (*Create)(const W *, const W *, void *, Handler *);
    H dll = LoadLibraryW(LOADER);
    Create create = dll ? (Create)GetProcAddress(dll, "CreateCoreWebView2EnvironmentWithOptions") : 0;
    if (!create) { fail(3, 0); return; }
    U hr = create(*RUNTIME ? RUNTIME : 0, L"C:\\WV2Probe", 0, &environment);
    if (hr) { fail(4, hr); return; }
    OutputDebugStringA("WV2 environment requested\n");
    if (!wait_for(0)) return;
    Rect bounds;
    uint64_t token;
    if (!GetClientRect(window, &bounds) || METHOD(controller, 6, Rect)(controller, bounds) ||
        METHOD(controller, 4, int)(controller, 1)) { fail(10, 0); return; }
    if (METHOD(view, 7, Handler *, uint64_t *)(view, &starting, &token) ||
        METHOD(view, 15, Handler *, uint64_t *)(view, &finished, &token) ||
        METHOD(view, 34, Handler *, uint64_t *)(view, &message, &token)) { fail(11, 0); return; }
    static const W *const urls[] = {START, HOST L"/bridge-hop", MISSING};
    static const W *const titles[] = {L"Local start", L"Local target", L"Missing"};
    for (int i = 0; i < 3; ++i) {
        hr = METHOD(view, 5, const W *)(view, urls[i]);
        if (hr) { fail(12+i, hr); return; }
        if (!wait_for(i+1)) return;
        if (!matches(view, 48, titles[i]) || (i && redirected != 1)) { fail(15+i, 0); return; }
        OutputDebugStringA(i == 0 ? "WV2 start 200\n" : i == 1 ? "WV2 redirected 200\n" : "WV2 missing 404\n");
    }
}
void mainCRTStartup(void) {
    struct { U size, style; void *proc; int extra[2]; H instance, icon, cursor, bg; const W *menu, *name; H small; }
        wc = {.size = sizeof wc, .proc = (void *)DefWindowProcW, .name = L"LocalWebView"};
    if ((int)CoInitialize(0) < 0 || !RegisterClassExW(&wc)) ExitProcess(1);
    window = CreateWindowExW(0, wc.name, L"Local WebView2", 0x10cf0000, 60, 60, 760, 520, 0, 0, 0, 0);
    if (!window) ExitProcess(2);
    run();
    if (view) METHOD(view, 2)(view);
    if (controller) {
        METHOD(controller, 24)(controller);
        METHOD(controller, 2)(controller);
    }
    CoUninitialize();
    ExitProcess(failure);
}
