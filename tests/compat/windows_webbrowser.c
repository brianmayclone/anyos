// SPDX-License-Identifier: MIT
// The WebBrowser control without a window: creation, events in order, the
// states of a navigation, addresses it cannot show and names for scripts.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#ifdef _M_IX86
#define CDECL __cdecl // the test is built with -mrtd, as COM methods are __stdcall
typedef struct { W type, a, b, c; union { int64_t n; void *p; }; } Variant;
_Static_assert(sizeof(Variant) == 16, "VARIANT");
#else
#define CDECL
typedef struct { W type, a, b, c; union { int64_t n; void *p; }; H more; } Variant;
#endif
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
API W *SysAllocString(const W *);
API void SysFreeString(W *);
API U SysStringLen(const W *);
API void *SafeArrayCreateVector(W, int, U);
API U SafeArrayPutElement(void *, const int *, const void *);
API U SafeArrayDestroy(void *);
#define CALL(o, slot, ...) ((U (*)(void *, ##__VA_ARGS__))(*(void ***)(o))[slot])

static int seen[64], count, references = 1;
static enum { REPORT, CANCEL, REPLACE } on_error;
static int equal_url(const W *url, const W *expected) {
    U n = SysStringLen(url);
    for (U i = 0; i < n; ++i)
        if (!expected[i] || url[i] != expected[i]) return 0;
    return !expected[n];
}
static int event_url(const Variant *ref, const W *expected) {
    if (ref->type != 0x400c || !ref->p) return 0; // VT_BYREF | VT_VARIANT
    const Variant *value = ref->p;
    if (value->type != 8 || !value->p) return 0;
    return equal_url(value->p, expected);
}
static const U events2[4] = {0x34a715a0, 0x11d06587, 0x20004a92, 0x4dacc7af};
static U sink_query(void *o, const U *id, void **out) {
    static const U unknown[4] = {0, 0, 0xc0, 0x46000000}, dispatch[4] = {0x20400, 0, 0xc0, 0x46000000};
    const U *known[] = {unknown, dispatch, events2};
    *out = 0;
    for (int k = 0; k < 3; ++k)
        if (id[0] == known[k][0] && id[1] == known[k][1] && id[2] == known[k][2] && id[3] == known[k][3]) {
            ++references;
            *out = o;
            return 0;
        }
    return 0x80004002;
}
static U sink_retain(void *o) { return (void)o, ++references; }
static U sink_release(void *o) { return (void)o, --references; }
static U sink_count(void *o, U *n) { return (void)o, (void)n, 0x80004001; }
static U sink_type(void *o, U n, U locale, void **out) { return (void)o, (void)n, (void)locale, (void)out, 0x80004001; }
static U sink_names(void *o, const void *id, W **names, U n, U locale, int *ids) {
    return (void)o, (void)id, (void)names, (void)n, (void)locale, (void)ids, 0x80004001;
}
static U sink_invoke(void *o, int id, const void *none, U locale, W flags, Params *p, Variant *result, void *error, U *arg) {
    (void)o, (void)none, (void)locale, (void)flags, (void)result, (void)error, (void)arg;
    // The main events of a navigation, not status texts and button states.
    if ((id == 250 || id == 252 || id == 259 || id == 271) && count < 64) seen[count++] = id;
    if (id == 271 && on_error != REPORT) {
        if (!p || p->count != 5 || !p->args || p->args[0].type != 0x400b || !p->args[0].p ||
            !event_url(&p->args[3], L"wxe-unknown:page") || p->args[4].type != 9 || !p->args[4].p) ExitProcess(27);
        *(int16_t *)p->args[0].p = -1; // Cancel is VT_BYREF | VT_BOOL.
        if (on_error == REPLACE) {
            void *browser = p->args[4].p;
            W *blank = SysAllocString(L"about:blank");
            if (!blank || CALL(browser, 11, W *, void *, void *, void *, void *)(browser, blank, 0, 0, 0, 0))
                ExitProcess(28);
            SysFreeString(blank);
        }
    }
    if (on_error == REPLACE && (id == 252 || id == 259) &&
        (!p || p->count != 2 || !p->args || !event_url(&p->args[0], L"about:blank"))) ExitProcess(29);
    return 0;
}
static void *const table[] = {sink_query, sink_retain, sink_release, sink_count, sink_type, sink_names, sink_invoke};
static void *const *sink = table;

static int wait_for(int id) {
    Message m;
    for (int k = 0; k < 300; ++k) {
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
        if (count && seen[count - 1] == id) return 1;
        Sleep(10);
    }
    return 0;
}

void CDECL mainCRTStartup(void) {
    static const U class[4] = {0x8856f961, 0x11d0340a, 0xc0006ba9, 0xa205d74f}, none[4],
                   browser2[4] = {0xd30c1661, 0x11d0cdaf, 0xc0003e8a, 0x6ee2c94f},
                   points[4] = {0xb196b284, 0x101abab4, 0xaa009cb6, 0x071d3400};
    void *b = 0, *list = 0, *point = 0, *other = 0;
    U cookie = 0;
    if (CoInitialize(0) || CoCreateInstance(class, 0, 1, browser2, &b) || !b) ExitProcess(1);
    if (CALL(b, 0, const void *, void **)(b, points, &list) || !list ||
        CALL(list, 4, const void *, void **)(list, events2, &point) || !point) ExitProcess(2);
    if (CALL(point, 5, void *, U *)(point, &sink, &cookie) || !cookie || references != 2) ExitProcess(3);

    W *address = SysAllocString(L"about:blank"), *text = 0;
    int state = 0;
    if (CALL(b, 11, W *, void *, void *, void *, void *)(b, address, 0, 0, 0, 0)) ExitProcess(4);
    void *early = 0; // a blank page has its document at once
    if (CALL(b, 18, void **)(b, &early) || !early) ExitProcess(19);
    if (!wait_for(259)) ExitProcess(5);
    if (count != 3 || seen[0] != 250 || seen[1] != 252) ExitProcess(6);
    if (CALL(b, 56, int *)(b, &state) || state != 4) ExitProcess(7);
    if (CALL(b, 30, W **)(b, &text) || !equal_url(text, L"about:blank")) ExitProcess(8);
    SysFreeString(text);
    SysFreeString(address);

    // The page's document takes markup and gives back its title.
    static const U document2[4] = {0x332c4425, 0x11d026cb, 0xc00083b4, 0x1901d94f};
    void *page = 0, *document = 0, *values = SafeArrayCreateVector(12, 0, 1);
    const int first = 0;
    Variant markup = {.type = 8};
    markup.p = SysAllocString(L"<html><title>Wait</title><body><p>Please &amp; wait</p></body></html>");
    if (CALL(b, 18, void **)(b, &page) || page != early || CALL(page, 0, const void *, void **)(page, document2, &document)) ExitProcess(20);
    if (!values || SafeArrayPutElement(values, &first, &markup)) ExitProcess(21);
    if (CALL(document, 59, void *)(document, values) || CALL(document, 62)(document)) ExitProcess(22);
    if (CALL(document, 17, W **)(document, &text) || SysStringLen(text) != 4 || text[0] != 'W') ExitProcess(23);
    SysFreeString(text);
    if (CALL(document, 22, W **)(document, &text) || SysStringLen(text) != 8) ExitProcess(24);
    SysFreeString(text);
    if (CALL(b, 29, W **)(b, &text) || SysStringLen(text) != 4) ExitProcess(25);
    SysFreeString(text);
    SysFreeString(markup.p);
    SafeArrayDestroy(values);
    CALL(document, 2)(document);

    // Cancelling the error keeps the existing blank document and its markup.
    address = SysAllocString(L"wxe-unknown:page");
    int16_t busy = -1;
    void *kept = 0;
    count = 0;
    on_error = CANCEL;
    if (CALL(b, 11, W *, void *, void *, void *, void *)(b, address, 0, 0, 0, 0) ||
        !wait_for(271) || count != 2 || seen[0] != 250) ExitProcess(30);
    if (CALL(b, 31, int16_t *)(b, &busy) || busy || CALL(b, 18, void **)(b, &kept) || kept != page) ExitProcess(31);
    CALL(kept, 2)(kept);
    if (CALL(b, 29, W **)(b, &text) || SysStringLen(text) != 4 || text[0] != 'W') ExitProcess(32);
    SysFreeString(text);

    if (CALL(b, 30, W **)(b, &text) || !equal_url(text, L"about:blank")) ExitProcess(35);
    SysFreeString(text);
    if (!CALL(b, 7)(b)) ExitProcess(36); // no failed entry behind the current page

    // Re-enter Navigate from NavigateError. Only the replacement can complete.
    count = 0;
    on_error = REPLACE;
    if (CALL(b, 11, W *, void *, void *, void *, void *)(b, address, 0, 0, 0, 0) ||
        !wait_for(259) || count != 5 || seen[0] != 250 || seen[1] != 271 ||
        seen[2] != 250 || seen[3] != 252 || seen[4] != 259) ExitProcess(33);
    busy = -1;
    if (CALL(b, 31, int16_t *)(b, &busy) || busy) ExitProcess(34);

    count = 0;
    if (CALL(b, 7)(b) || !wait_for(259) || count != 3 || seen[1] != 252) ExitProcess(37);
    if (!CALL(b, 7)(b)) ExitProcess(38);

    // An address without a handler is reported, it does not fail the caller.
    count = 0;
    on_error = REPORT;
    if (CALL(b, 11, W *, void *, void *, void *, void *)(b, address, 0, 0, 0, 0)) ExitProcess(9);
    int failed = 0;
    if (!wait_for(259) && !wait_for(271)) ExitProcess(10);
    for (int k = 0; k < count; ++k) failed |= seen[k] == 271;
    if (!failed) ExitProcess(11);
    SysFreeString(address);

    const W *names[] = {L"navigate", L"noSuchMember"};
    int ids[2] = {0, 0};
    if (CALL(b, 5, const void *, const W **, U, U, int *)(b, none, names, 1, 0x400, ids) || ids[0] != 104) ExitProcess(12);
    if (CALL(b, 5, const void *, const W **, U, U, int *)(b, none, names + 1, 1, 0x400, ids) != 0x80020006) ExitProcess(13);
    Variant result = {0};
    Params no = {0};
    if (CALL(b, 6, int, const void *, U, W, Params *, Variant *, void *, U *)(b, -525, none, 0x400, 2, &no, &result, 0, 0) ||
        result.type != 3) ExitProcess(14);

    if (CALL(point, 6, U)(point, cookie) || references != 1 || !CALL(point, 6, U)(point, cookie)) ExitProcess(15);
    if (!CALL(b, 0, const void *, void **)(b, class, &other) || other) ExitProcess(16);
    CALL(point, 2)(point);
    CALL(list, 2)(list);
    if (CALL(b, 2)(b)) ExitProcess(17);
    // The old document outlives its page and the control.
    if (CALL(page, 2)(page) != 1 || CALL(early, 2)(early)) ExitProcess(26);
    CoUninitialize();
    ExitProcess(0);
}
