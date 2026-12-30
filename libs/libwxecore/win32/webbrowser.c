// SPDX-License-Identifier: MIT
// The WebBrowser control (Shell.Explorer.2): an OLE control with the
// interfaces, the states and the events programs rely on. It shows blank pages
// and the text of a document that the program writes itself, and pages of the
// web through the WebView2 runtime. Other addresses, and every page without that
// runtime, end in NavigateError and a short notice.
#include "dispatcher.h"
#include "automation.h"
#include "com_stubs.h"
typedef uint8_t u8;
typedef uintptr_t Hwnd;
typedef struct { int left, top, right, bottom; } Rect;
typedef struct { Variant *args; int32_t *ids; u32 count, named; } Params;
#ifdef _M_IX86
#define CDECL __cdecl // the unit is built for methods, which are __stdcall
#else
#define CDECL
#endif
extern void *CDECL malloc(size_t);
extern void CDECL free(void *);
u16 RegisterClassExW(const void *);
Hwnd CreateWindowExW(u32, uintptr_t, const u16 *, u32, int, int, int, int, Hwnd, uintptr_t, uintptr_t, void *);
uintptr_t DefWindowProcW(Hwnd, u32, uintptr_t, uintptr_t);
int DestroyWindow(Hwnd);
int PostMessageW(Hwnd, u32, uintptr_t, uintptr_t);
int SetWindowPos(Hwnd, Hwnd, int, int, int, int, u32);
int ShowWindow(Hwnd, int);
int GetClientRect(Hwnd, Rect *);
int InvalidateRect(Hwnd, const Rect *, int);
#ifdef _M_IX86
#define SetWindowLongPtrW SetWindowLongW
#define GetWindowLongPtrW GetWindowLongW
#endif
uintptr_t SetWindowLongPtrW(Hwnd, int, uintptr_t);
uintptr_t GetWindowLongPtrW(Hwnd, int);
Hwnd SetFocus(Hwnd);
uintptr_t BeginPaint(Hwnd, void *);
int EndPaint(Hwnd, const void *);
int FillRect(uintptr_t, const Rect *, uintptr_t);
int DrawTextW(uintptr_t, const u16 *, int, Rect *, u32);
uintptr_t GetStockObject(int);
uintptr_t GetSysColorBrush(int);
uintptr_t SelectObject(uintptr_t, uintptr_t);
int SetBkMode(uintptr_t, int);
u32 SetTextColor(uintptr_t, u32);
uintptr_t LoadCursorW(uintptr_t, uintptr_t);
DISPATCH_IMPORT void OutputDebugStringA(const char *);

enum { NOT_IMPL = 0x80004001, NO_INTERFACE = 0x80004002, POINTER = 0x80004003, ABORTED = 0x80004004, FAILED = 0x80004005,
       NOMEM = 0x8007000e, BAD_ARG = 0x80070057, NO_AGGREGATION = 0x80040110, NO_CONNECTION = 0x80040200,
       ADVISE_LIMIT = 0x80040201, NO_MEMBER = 0x80020003, NO_NAME = 0x80020006, NOT_SUPPORTED_COMMAND = 0x80040100,
       UNKNOWN_GROUP = 0x80040104, BAD_VERB = 0x80040180, BAD_ASPECT = 0x8004006b,
       UNKNOWN_PROTOCOL = 0x800c000d };
COM_STUBS(refuse, NOT_IMPL)
COM_STUBS(accept, 0)
COM_STUBS(not_mine, 1)
COM_STUBS(no_member, NO_MEMBER)
#define SHARED(first) {first, 0, 0xc0, 0x46000000}
static const u32 id_unknown[4] = SHARED(0), id_factory[4] = SHARED(1), id_ole_object[4] = SHARED(0x112),
                 id_inplace[4] = SHARED(0x113), id_window[4] = SHARED(0x114), id_active[4] = SHARED(0x117),
                 id_inplace_site[4] = SHARED(0x119), id_persist[4] = SHARED(0x10c), id_view[4] = SHARED(0x10d),
                 id_view2[4] = SHARED(0x127), id_dispatch[4] = SHARED(0x20400),
                 id_points[4] = {0xb196b284, 0x101abab4, 0xaa009cb6, 0x071d3400},
                 id_point[4] = {0xb196b286, 0x101abab4, 0xaa009cb6, 0x071d3400},
                 id_control[4] = {0xb196b288, 0x101abab4, 0xaa009cb6, 0x071d3400},
                 id_class_info[4] = {0xb196b283, 0x101abab4, 0xaa009cb6, 0x071d3400},
                 id_class_info2[4] = {0xa6bc3ac0, 0x11cedbaa, 0xaa00e39d, 0x51b84b00},
                 id_command[4] = {0xb722bccb, 0x101b4e68, 0xaa00bca2, 0x70474000},
                 id_stream[4] = {0x7fd52380, 0x101b4e07, 0x00082dae, 0x13c72e2b},
                 id_safety[4] = {0xcb5bdc81, 0x11cf93c1, 0x8000208f, 0x64d02c5f},
                 id_provider[4] = {0x6d5140c1, 0x11ce7436, 0xaa003480, 0xfa096000},
                 id_browser[4] = {0xeab22ac1, 0x11cf30c1, 0x0000eba7, 0x0bae5bc0},
                 id_browser_app[4] = {0x0002df05, 0, 0xc0, 0x46000000},
                 id_browser2[4] = {0xd30c1661, 0x11d0cdaf, 0xc0003e8a, 0x6ee2c94f},
                 id_events[4] = {0xeab22ac2, 0x11cf30c1, 0x0000eba7, 0x0bae5bc0},
                 id_events2[4] = {0x34a715a0, 0x11d06587, 0x20004a92, 0x4dacc7af},
                 id_property[4] = {0x9bfbbc02, 0x101aeff1, 0xaa00ed84, 0x071d3400};
static const u32 class_id[4] = {0x8856f961, 0x11d0340a, 0xc0006ba9, 0xa205d74f};

static int same(const void *a, const u32 *b) { return !__builtin_memcmp(a, b, 16); }
static u32 length(const u16 *s) {
    u32 n = 0;
    while (s && s[n]) ++n;
    return n;
}
static u16 fold(u16 c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
// What follows `name` at the start of `s`, or NULL.
static const u16 *after(const u16 *s, const char *name) {
    while (*name && fold(*s) == (u8)*name) ++s, ++name;
    return *name ? NULL : s;
}
#define METHOD(object, index, ...) ((u32 (*)(void *, ##__VA_ARGS__))(*(void *const *const *)(object))[index])
static void retain(void *o) { if (o) METHOD(o, 1)(o); }
static void drop(void *o) { if (o) METHOD(o, 2)(o); }
static void *query(void *o, const u32 *id) {
    void *out = NULL;
    return o && (int)METHOD(o, 0, const void *, void **)(o, id, &out) >= 0 ? out : NULL;
}

enum { AS_BROWSER, AS_OBJECT, AS_INPLACE, AS_ACTIVE, AS_CONTROL, AS_COMMAND, AS_STREAM, AS_VIEW, AS_POINTS, AS_CLASS,
       AS_SAFETY, AS_PROVIDER, AS_EVENTS, AS_EVENTS2, AS_PROPERTY, INTERFACES };
enum { POINT_COUNT = 3, SINKS = 8, HISTORY = 32 };
enum { LOADING = 1, INTERACTIVE = 3, COMPLETE = 4 };
enum { ARRIVE = 0x400 + 11 };
typedef struct Browser Browser;
static int put(u16 **slot, const u16 *text);
#include "web_document.h"
struct Browser {
    const void *const *table[INTERFACES]; // one identity, one table pointer for each interface
    int references, state, busy, closing;
    void *site, *place, *frame, *document_frame;
    Hwnd helper, window;
    Rect area, viewport;
    int hidden; // OLEIVERB_HIDE, independent of clipping
    int extent[2];
    void *sink[POINT_COUNT][SINKS];
    u16 *url, *title, *status, *history[HISTORY];
    int entries, entry;
    // Keep the displayed location until the runtime accepts a request or
    // the host accepts our local error page.
    u16 *previous_url;
    int previous_web, pending_entry, pending;
    u32 previous_error;
    u32 generation, error;
    int16_t visible, silent, offline, as_browser, drop_target, theater, address_bar, resizable, status_bar, full_screen,
        menu_bar;
    int tool_bar;
    u32 safety;
    Document *document; // of the page shown
    struct WebView *web; // the runtime's view, from the first page of the web on
    int on_web;          // it shows the current page
};
#define OWNER(self, as) ((Browser *)((u8 *)(self) - sizeof(void *) * (as)))
#define FACE(b, as) ((void *)&(b)->table[as])

static void say(const char *text) { OutputDebugStringA(text); }
static int put(u16 **slot, const u16 *text) {
    u16 *copy = SysAllocStringLen(text, length(text));
    if (!copy) return 0;
    SysFreeString(*slot);
    *slot = copy;
    return 1;
}

// ---- events ----
static void release_point(Browser *b, int point) {
    for (int i = 0; i < SINKS; ++i) {
        void *s = b->sink[point][i];
        b->sink[point][i] = NULL;
        drop(s);
    }
}
// Arguments are in reverse order, as IDispatch::Invoke takes them.
static void fire_at(Browser *b, int point, int id, Variant *args, u32 count) {
    static const u32 none[4];
    for (int i = 0; i < SINKS; ++i) {
        void *s = b->sink[point][i];
        if (!s) continue;
        Params p = {args, NULL, count, 0};
        Variant result = {0};
        retain(s);
        METHOD(s, 6, int, const void *, u32, u16, Params *, Variant *, void *, u32 *)
        (s, id, none, 0x400, 1, &p, &result, NULL, NULL);
        VariantClear(&result);
        drop(s);
    }
}
static void fire(Browser *b, int id, Variant *args, u32 count) { fire_at(b, 1, id, args, count); }
static Variant text_value(u16 *s) { return (Variant){.type = VT_BSTR, .string = s}; }
static Variant self_value(Browser *b) { return (Variant){.type = VT_DISPATCH, .object = FACE(b, AS_BROWSER)}; }
static Variant by_reference(Variant *v) { return (Variant){.type = VT_BYREF | VT_VARIANT, .object = v}; }
static void set_state(Browser *b, int state) {
    b->state = state;
    for (int i = 0; i < SINKS; ++i) {
        void *s = b->sink[2][i];
        if (!s) continue;
        retain(s);
        METHOD(s, 3, int)(s, -525);
        drop(s);
    }
}
static void command_state(Browser *b, int command, int enabled) {
    Variant args[2] = {{.type = VT_BOOL, .boolean = enabled ? -1 : 0}, {.type = VT_I4, .number = command}};
    fire(b, 105, args, 2);
}

// ---- the document ----
static void forget_document(Browser *b) {
    Document *d = b->document;
    b->document = NULL;
    if (d) d->owner = NULL, document_release(d);
}
static const u16 *document_address(const Document *d) { return d->owner ? d->owner->url : L"about:blank"; }
static void document_shown(Document *d) {
    Browser *b = d->owner;
    if (!b) return;
    if (d->title && length(d->title) && put(&b->title, d->title)) {
        Variant title = text_value(b->title);
        fire(b, 113, &title, 1); // TitleChange
    }
    if (b->window) InvalidateRect(b->window, NULL, 1);
}

// ---- navigation ----
// Says which kind of address was refused. The rest of it may be private.
static void report_address(const u16 *url) {
    char line[96] = "wxe browser: no page for addresses of the kind ";
    u32 at = 0, i = 0;
    while (line[at]) ++at;
    while (i < 24 && url[i] && url[i] != ':') line[at++] = url[i] < 128 ? (char)url[i] : '?', ++i;
    line[at++] = '\n', line[at] = 0;
    say(line);
}
static void announce(Browser *b, u16 *url, const Variant *flags, const Variant *target, const Variant *post,
                     const Variant *headers, int16_t *cancel) {
    Variant empty = {0}, place = text_value(url);
    Variant args[7] = {{.type = VT_BYREF | VT_BOOL, .object = cancel},
                       by_reference((Variant *)(headers ? headers : &empty)), by_reference((Variant *)(post ? post : &empty)),
                       by_reference((Variant *)(target ? target : &empty)), by_reference((Variant *)(flags ? flags : &empty)),
                       by_reference(&place), self_value(b)};
    fire(b, 250, args, 7); // BeforeNavigate2
}
// A new address replaces everything that was ahead of the old one.
static void remember(Browser *b, const u16 *url) {
    while (b->entries > b->entry + 1) SysFreeString(b->history[--b->entries]), b->history[b->entries] = NULL;
    if (b->entries == HISTORY) {
        SysFreeString(b->history[0]);
        for (int i = 1; i < HISTORY; ++i) b->history[i - 1] = b->history[i];
        b->history[--b->entries] = NULL;
    }
    u16 *copy = SysAllocStringLen(url, length(url));
    if (copy) b->history[b->entries++] = copy;
    b->entry = b->entries - 1;
}
static void accept_location(Browser *b) {
    if (!b->pending) return;
    if (b->pending_entry < 0) remember(b, b->url);
    else b->entry = b->pending_entry;
    SysFreeString(b->previous_url);
    b->previous_url = NULL;
    b->pending = 0;
}
static void restore_location(Browser *b) {
    if (!b->pending) return;
    SysFreeString(b->url);
    b->url = b->previous_url;
    b->previous_url = NULL;
    b->on_web = b->previous_web;
    b->error = b->previous_error;
    b->pending = 0;
}
static u32 stop(Browser *b);
static void arrive(Browser *b, u32 generation);
// The child occupies only the exposed part of the object in host coordinates.
// The document keeps its original size and origin relative to that child.
static void position_browser(Browser *b, const Rect *area, const Rect *clip) {
    b->area = *area;
    Rect r = *area;
    if (clip) {
        if (r.left < clip->left) r.left = clip->left;
        if (r.top < clip->top) r.top = clip->top;
        if (r.right > clip->right) r.right = clip->right;
        if (r.bottom > clip->bottom) r.bottom = clip->bottom;
    }
    b->viewport = r.right > r.left && r.bottom > r.top ? r : (Rect){0};
}
static int exposed(const Browser *b) {
    return b->window && !b->hidden && b->viewport.right > b->viewport.left;
}
static Rect page_bounds(const Browser *b) {
    Rect r = b->area;
    r.left -= b->viewport.left;
    r.right -= b->viewport.left;
    r.top -= b->viewport.top;
    r.bottom -= b->viewport.top;
    return r;
}
#include "web_view.h"
static u32 navigate(Browser *b, const u16 *address, const Variant *flags, const Variant *target, const Variant *post,
                    const Variant *headers, int entry) {
    if (!address || !*address) return BAD_ARG;
    if (b->closing) return FAILED;
    u16 *url = SysAllocStringLen(address, length(address));
    if (!url) return NOMEM;
    int16_t cancel = 0;
    retain(FACE(b, AS_BROWSER));
    announce(b, url, flags, target, post, headers, &cancel);
    u32 hr = 0;
    if (cancel || b->closing) {
        hr = (u32)ABORTED;
        SysFreeString(url);
    } else {
        web_stop(b);
        restore_location(b);
        b->previous_url = b->url;
        b->previous_web = b->on_web;
        b->previous_error = b->error;
        b->pending_entry = entry;
        b->pending = 1;
        b->url = url;
        b->error = 0;
        b->on_web = is_web(url);
        if (after(url, "about:")) { // programs write to a blank page before its events arrive
            accept_location(b);
            forget_document(b);
            b->document = document_create(b);
        } else if (!b->on_web) {
            b->error = UNKNOWN_PROTOCOL;
            report_address(url);
        }
        b->busy = 1;
        u32 generation = ++b->generation;
        set_state(b, LOADING);
        fire(b, 106, NULL, 0); // DownloadBegin
        // An event may have closed the control or started another page.
        if (!b->closing && generation == b->generation) {
            if (b->on_web && (b->error = web_navigate(b, url, post, headers))) {
                report_address(url);
                b->on_web = 0;
            }
            web_layout(b);
            if (!b->on_web && !PostMessageW(b->helper, ARRIVE, generation, 0)) hr = FAILED;
        }
    }
    drop(FACE(b, AS_BROWSER));
    return hr;
}
static void arrive(Browser *b, u32 generation) {
    if (b->closing || generation != b->generation || !b->busy || !b->url) return;
    retain(FACE(b, AS_BROWSER));
    u16 *url = SysAllocStringLen(b->url, length(b->url));
    Variant place = text_value(url), refs[2] = {by_reference(&place), self_value(b)};
    if (b->error) {
        int16_t cancel = 0;
        Variant code = {.type = VT_I4, .number = (int)b->error}, frame = {0};
        Variant args[5] = {{.type = VT_BYREF | VT_BOOL, .object = &cancel}, by_reference(&code), by_reference(&frame),
                           by_reference(&place), self_value(b)};
        fire(b, 271, args, 5); // NavigateError
        // The host can replace the failed navigation inside NavigateError.
        // Its new document and completion events belong to the new request.
        if (b->closing || generation != b->generation) goto done;
        if (cancel) {
            b->error = 0;
            stop(b);
            goto done;
        }
    }
    accept_location(b);
    if (b->error || !b->document || !b->document->title) put(&b->title, b->error ? L"" : b->url);
    if (b->error && !b->on_web) {
        forget_document(b);
        b->document = document_create(b);
    }
    command_state(b, 1, b->entry + 1 < b->entries);
    command_state(b, 2, b->entry > 0);
    fire(b, 252, refs, 2); // NavigateComplete2
    set_state(b, INTERACTIVE);
    Variant title = text_value(b->title);
    fire(b, 113, &title, 1); // TitleChange
    if (generation == b->generation && !b->closing) {
        b->busy = 0;
        if (b->window) InvalidateRect(b->window, NULL, 1);
        fire(b, 104, NULL, 0); // DownloadComplete
        set_state(b, COMPLETE);
        fire(b, 259, refs, 2); // DocumentComplete
    }
done:
    SysFreeString(url);
    drop(FACE(b, AS_BROWSER));
}
static u32 go(Browser *b, int step) {
    int entry = b->entry + step;
    if (entry < 0 || entry >= b->entries) return FAILED;
    return navigate(b, b->history[entry], NULL, NULL, NULL, NULL, entry);
}
static u32 stop(Browser *b) {
    if (!b->busy) return 0;
    u32 generation = ++b->generation;
    web_stop(b);
    restore_location(b);
    web_layout(b);
    b->busy = 0;
    fire(b, 104, NULL, 0);
    if (!b->closing && generation == b->generation) set_state(b, COMPLETE);
    return 0;
}

// ---- windows ----
static void paint(Browser *b, Hwnd h) {
    u8 ps[128];
    Rect r;
    uintptr_t dc = BeginPaint(h, ps);
    if (dc && GetClientRect(h, &r)) {
        FillRect(dc, &r, GetSysColorBrush(5));
        if (b && h == b->window) r = page_bounds(b);
        const Document *d = b ? b->document : NULL;
        if (d && d->touched && d->text) {
            uintptr_t old = SelectObject(dc, GetStockObject(17));
            Rect inner = {r.left + 10, r.top + 10, r.right - 10, r.bottom - 10};
            SetBkMode(dc, 1);
            SetTextColor(dc, 0);
            DrawTextW(dc, d->text, -1, &inner, 0x810); // word breaks, no prefix characters
            SelectObject(dc, old);
        } else if (b && b->error && !b->busy && !b->on_web) {
            uintptr_t old = SelectObject(dc, GetStockObject(17));
            SetBkMode(dc, 1);
            SetTextColor(dc, 0x606060);
            DrawTextW(dc, L"This page cannot be displayed.", -1, &r, 0x25); // centred, one line
            SelectObject(dc, old);
        }
    }
    EndPaint(h, ps);
}
static uintptr_t browser_proc(Hwnd h, u32 message, uintptr_t w, uintptr_t l) {
    Browser *b = (Browser *)GetWindowLongPtrW(h, -21);
    if (message == 0x81) { // WM_NCCREATE
        SetWindowLongPtrW(h, -21, *(const uintptr_t *)l);
        return DefWindowProcW(h, message, w, l);
    }
    if (!b) return DefWindowProcW(h, message, w, l);
    switch (message) {
    case ARRIVE:
        if (h == b->helper) arrive(b, (u32)w);
        return 0;
    case 0x07: // WM_SETFOCUS
        if (h == b->window) web_focus(b);
        return 0;
    case 0x0f: paint(b, h); return 0;
    case 0x14: return 1; // WM_ERASEBKGND
    case 0x21: SetFocus(h); return 1; // WM_MOUSEACTIVATE
    case 0x82: // WM_NCDESTROY
        SetWindowLongPtrW(h, -21, 0);
        if (h == b->window) b->window = 0;
        if (h == b->helper) b->helper = 0;
        break;
    }
    return DefWindowProcW(h, message, w, l);
}
static int register_windows(void) {
    static int ready;
    if (__atomic_load_n(&ready, __ATOMIC_ACQUIRE)) return 1;
    struct {
        u32 size, style;
        uintptr_t (*proc)(Hwnd, u32, uintptr_t, uintptr_t);
        int extra[2];
        uintptr_t instance, icon, cursor, background;
        const u16 *menu, *name;
        uintptr_t small;
    } c = {sizeof c, 8, browser_proc, {0}, 0, 0, LoadCursorW(0, 32512), 0, NULL, L"Shell Embedding", 0};
    // Another thread may have been faster.
    if (!RegisterClassExW(&c)) return __atomic_load_n(&ready, __ATOMIC_ACQUIRE);
    __atomic_store_n(&ready, 1, __ATOMIC_RELEASE);
    return 1;
}
static void deactivate_ui(Browser *b) {
    if (b->frame) METHOD(b->frame, 8, void *, const u16 *)(b->frame, NULL, NULL);
    if (b->place) METHOD(b->place, 10, int)(b->place, 0);
}
static void deactivate(Browser *b) {
    if (!b->place) return;
    deactivate_ui(b);
    void *place = b->place, *frame = b->frame, *document = b->document_frame;
    b->place = b->frame = b->document_frame = NULL;
    web_parent(b, b->helper);
    if (b->window) DestroyWindow(b->window);
    web_layout(b);
    METHOD(place, 11)(place);
    drop(frame), drop(document), drop(place);
}
static u32 activate(Browser *b, void *site, Hwnd parent, const Rect *given, int with_ui) {
    if (!b->place) {
        void *place = query(site ? site : b->site, id_inplace_site);
        if (!place) return FAILED;
        if (METHOD(place, 5)(place)) {
            drop(place);
            return FAILED;
        }
        Hwnd owner = 0;
        if ((int)METHOD(place, 3, Hwnd *)(place, &owner) < 0 || !owner) owner = parent;
        if (!owner) {
            drop(place);
            return FAILED;
        }
        METHOD(place, 6)(place); // OnInPlaceActivate
        Rect area = {0}, clip = {0};
        struct { u32 size; int mdi; Hwnd frame; uintptr_t accelerators; u32 count; } info = {.size = sizeof info};
        void *frame = NULL, *document = NULL;
        if ((int)METHOD(place, 8, void **, void **, Rect *, Rect *, void *)(place, &frame, &document, &area, &clip, &info) < 0) {
            frame = document = NULL;
            area = given ? *given : b->area;
            clip = area;
        }
        b->place = place, b->frame = frame, b->document_frame = document;
        position_browser(b, &area, &clip);
        Rect r = b->viewport;
        b->window = CreateWindowExW(0, (uintptr_t)L"Shell Embedding", L"", 0x46000000, r.left, r.top,
                                    r.right - r.left, r.bottom - r.top, owner, 0, 0, b);
        if (!b->window) {
            deactivate(b);
            return FAILED;
        }
        web_parent(b, b->window);
        if (b->site) METHOD(b->site, 6)(b->site); // ShowObject
    }
    b->hidden = 0;
    if (exposed(b)) ShowWindow(b->window, 8);
    web_layout(b);
    if (with_ui && b->place) {
        METHOD(b->place, 7)(b->place); // OnUIActivate
        if (b->frame) METHOD(b->frame, 8, void *, const u16 *)(b->frame, FACE(b, AS_ACTIVE), NULL);
        if (exposed(b)) SetFocus(b->window);
    }
    return 0;
}
static void close_browser(Browser *b) {
    if (b->closing) return;
    b->closing = 1;
    web_close(b);
    deactivate(b);
    for (int i = 0; i < POINT_COUNT; ++i) release_point(b, i);
    void *site = b->site;
    b->site = NULL;
    drop(site);
}

// ---- IUnknown, shared by every interface ----
static u32 browser_query(Browser *b, const void *id, void **out) {
    static const struct { const u32 *id; int as; } map[] = {
        {id_unknown, AS_BROWSER}, {id_dispatch, AS_BROWSER}, {id_browser, AS_BROWSER}, {id_browser_app, AS_BROWSER},
        {id_browser2, AS_BROWSER}, {id_ole_object, AS_OBJECT}, {id_window, AS_INPLACE}, {id_inplace, AS_INPLACE},
        {id_active, AS_ACTIVE}, {id_control, AS_CONTROL}, {id_command, AS_COMMAND}, {id_persist, AS_STREAM},
        {id_stream, AS_STREAM}, {id_view, AS_VIEW}, {id_view2, AS_VIEW}, {id_points, AS_POINTS},
        {id_class_info, AS_CLASS}, {id_class_info2, AS_CLASS}, {id_safety, AS_SAFETY}, {id_provider, AS_PROVIDER}};
    if (!out) return POINTER;
    *out = NULL;
    if (!id) return BAD_ARG;
    for (u32 i = 0; i < sizeof map / sizeof *map; ++i)
        if (same(id, map[i].id)) {
            __atomic_add_fetch(&b->references, 1, __ATOMIC_RELAXED);
            *out = FACE(b, map[i].as);
            return 0;
        }
    return NO_INTERFACE;
}
static u32 browser_release(Browser *b) {
    int left = __atomic_sub_fetch(&b->references, 1, __ATOMIC_ACQ_REL);
    if (left) return (u32)left;
    b->references = 1; // callbacks during the end may take and return references
    close_browser(b);
    if (b->helper) DestroyWindow(b->helper);
    forget_document(b);
    SysFreeString(b->previous_url);
    SysFreeString(b->url), SysFreeString(b->title), SysFreeString(b->status);
    while (b->entries) SysFreeString(b->history[--b->entries]);
    free(b);
    return 0;
}
#define COUNTED(as)                                                                                  \
    static u32 add_##as(void *s) { return (u32)__atomic_add_fetch(&OWNER(s, as)->references, 1, __ATOMIC_RELAXED); } \
    static u32 release_##as(void *s) { return browser_release(OWNER(s, as)); }
#define UNKNOWN(as)                                                                                             \
    static u32 query_##as(void *s, const void *id, void **out) { return browser_query(OWNER(s, as), id, out); } \
    COUNTED(as)
UNKNOWN(AS_BROWSER)
UNKNOWN(AS_OBJECT)
UNKNOWN(AS_INPLACE)
UNKNOWN(AS_ACTIVE)
UNKNOWN(AS_CONTROL)
UNKNOWN(AS_COMMAND)
UNKNOWN(AS_STREAM)
UNKNOWN(AS_VIEW)
UNKNOWN(AS_POINTS)
UNKNOWN(AS_CLASS)
UNKNOWN(AS_SAFETY)
UNKNOWN(AS_PROVIDER)
COUNTED(AS_EVENTS)
COUNTED(AS_EVENTS2)
COUNTED(AS_PROPERTY)
#define BASE(as) query_##as, add_##as, release_##as

// ---- IWebBrowser2 ----
#define B Browser *b = (Browser *)s
static u32 give_text(u16 **out, const u16 *text) {
    if (!out) return POINTER;
    return (*out = SysAllocStringLen(text ? text : L"", length(text))) ? 0 : (u32)NOMEM;
}
static u32 go_back(void *s) { return go(s, -1); }
static u32 go_forward(void *s) { return go(s, 1); }
static u32 go_home(void *s) { return navigate(s, L"about:blank", NULL, NULL, NULL, NULL, -1); }
static u32 go_to(void *s, const u16 *url, const Variant *flags, const Variant *target, const Variant *post,
                 const Variant *headers) {
    return navigate(s, url, flags, target, post, headers, -1);
}
static u32 refresh(void *s) {
    B;
    return b->entries ? navigate(b, b->history[b->entry], NULL, NULL, NULL, NULL, b->entry) : 0;
}
static u32 refresh2(void *s, const Variant *level) { return (void)level, refresh(s); }
static u32 stop_loading(void *s) { return stop(s); }
static u32 get_self(void *s, void **out) {
    if (!out) return POINTER;
    retain(*out = s);
    return 0;
}
static u32 get_container(void *s, void **out) {
    B;
    if (!out) return POINTER;
    *out = NULL;
    void *container = NULL;
    if (!b->site || (int)METHOD(b->site, 5, void **)(b->site, &container) < 0 || !container) return 1;
    *out = query(container, id_dispatch);
    drop(container);
    return *out ? 0 : 1;
}
static u32 get_parent(void *s, void **out) { return get_container(s, out) ? get_self(s, out) : 0; }
static u32 get_document(void *s, void **out) { // none before the first navigation
    B;
    if (!out) return POINTER;
    *out = NULL;
    return b->document ? document_query(b->document, id_dispatch, out) : 1;
}
static u32 get_true(void *s, int16_t *out) { return (void)s, out ? (*out = -1, 0) : (u32)POINTER; }
static u32 get_type_name(void *s, u16 **out) { return (void)s, give_text(out, L""); }
#define EDGE(name, value, change)                                                                 \
    static u32 get_##name(void *s, int *out) { B; return out ? (*out = (value), 0) : (u32)POINTER; } \
    static u32 put_##name(void *s, int v) { B; change; return 0; }
EDGE(left, b->area.left, (b->area.right += v - b->area.left, b->area.left = v))
EDGE(top, b->area.top, (b->area.bottom += v - b->area.top, b->area.top = v))
EDGE(width, b->area.right - b->area.left, b->area.right = b->area.left + v)
EDGE(height, b->area.bottom - b->area.top, b->area.bottom = b->area.top + v)
EDGE(tool_bar, b->tool_bar, b->tool_bar = v)
static u32 get_title(void *s, u16 **out) { B; return give_text(out, b->title); }
static u32 get_url(void *s, u16 **out) { B; return give_text(out, b->url); }
static u32 get_busy(void *s, int16_t *out) { B; return out ? (*out = b->busy ? -1 : 0, 0) : (u32)POINTER; }
static u32 client_to_window(void *s, int *w, int *h) { return (void)s, (void)w, (void)h, 0; }
static u32 put_property(void *s, const u16 *name, Variant v) { return (void)s, (void)name, (void)v, (u32)NOT_IMPL; }
static u32 get_property(void *s, const u16 *name, Variant *v) {
    (void)s, (void)name;
    if (!v) return POINTER;
    *v = (Variant){0};
    return 0;
}
static u32 get_name(void *s, u16 **out) { return (void)s, give_text(out, L"Microsoft Web Browser Control"); }
// Only a browser with a window of its own has one; the control fails here.
static u32 get_window_handle(void *s, uintptr_t *out) { return (void)s, out ? (*out = 0, (u32)FAILED) : (u32)POINTER; }
static u32 get_status(void *s, u16 **out) { B; return give_text(out, b->status); }
static u32 put_status(void *s, const u16 *text) {
    B;
    if (!put(&b->status, text)) return NOMEM;
    Variant v = text_value(b->status);
    fire(b, 102, &v, 1);
    return 0;
}
#define FLAG(name)                                                                                    \
    static u32 get_##name(void *s, int16_t *out) { B; return out ? (*out = b->name, 0) : (u32)POINTER; } \
    static u32 put_##name(void *s, int16_t v) { B; b->name = v ? -1 : 0; return 0; }
FLAG(visible)
FLAG(status_bar)
FLAG(menu_bar)
FLAG(full_screen)
FLAG(offline)
FLAG(silent)
FLAG(as_browser)
FLAG(drop_target)
FLAG(theater)
FLAG(address_bar)
FLAG(resizable)
static u32 navigate2(void *s, const Variant *url, const Variant *flags, const Variant *target, const Variant *post,
                     const Variant *headers) {
    if (!url) return BAD_ARG;
    Variant plain = {0}, text = {0};
    u32 hr = VariantCopyInd(&plain, url);
    if (!hr) hr = VariantChangeType(&text, &plain, 0, VT_BSTR);
    if (!hr) hr = navigate(s, text.string, flags, target, post, headers, -1);
    VariantClear(&text), VariantClear(&plain);
    return hr;
}
enum { CAN = 1, ENABLED = 2, COMMAND_STOP = 23, COMMAND_REFRESH = 22 };
static u32 command_flags(Browser *b, u32 id) {
    return id == COMMAND_REFRESH ? CAN | (b->entries ? ENABLED : 0) : id == COMMAND_STOP ? CAN | (b->busy ? ENABLED : 0) : 0;
}
static u32 run_command(Browser *b, u32 id) {
    return id == COMMAND_REFRESH ? refresh(b) : id == COMMAND_STOP ? stop(b) : (u32)NOT_SUPPORTED_COMMAND;
}
static u32 query_status(void *s, u32 id, u32 *flags) {
    return flags ? (*flags = command_flags(s, id), 0) : (u32)POINTER;
}
static u32 execute(void *s, u32 id, u32 option, const Variant *in, Variant *out) {
    return (void)option, (void)in, (void)out, run_command(s, id);
}
static u32 get_ready(void *s, int *out) { B; return out ? (*out = b->state, 0) : (u32)POINTER; }

// ---- IDispatch ----
enum { TEXT = 1, FLAG_, NUMBER, OBJECT };
typedef struct { const char *name; int id; u8 get, put, kind; } Member; // get and put: places in the table
static const Member members[] = {
    {"goback", 100, 0, 0, 0}, {"goforward", 101, 0, 0, 0}, {"gohome", 102, 0, 0, 0}, {"gosearch", 103, 0, 0, 0},
    {"navigate", 104, 0, 0, 0}, {"refresh", -550, 0, 0, 0}, {"refresh2", 105, 0, 0, 0}, {"stop", 106, 0, 0, 0},
    {"quit", 300, 0, 0, 0}, {"navigate2", 500, 0, 0, 0}, {"execwb", 502, 0, 0, 0},
    {"application", 200, 15, 0, OBJECT}, {"parent", 201, 16, 0, OBJECT}, {"container", 202, 17, 0, OBJECT},
    {"document", 203, 18, 0, OBJECT}, {"toplevelcontainer", 204, 19, 0, FLAG_}, {"type", 205, 20, 0, TEXT},
    {"left", 206, 21, 22, NUMBER}, {"top", 207, 23, 24, NUMBER}, {"width", 208, 25, 26, NUMBER},
    {"height", 209, 27, 28, NUMBER}, {"locationname", 210, 29, 0, TEXT}, {"locationurl", 211, 30, 0, TEXT},
    {"busy", 212, 31, 0, FLAG_}, {"name", 0, 36, 0, TEXT}, {"visible", 402, 40, 41, FLAG_},
    {"statusbar", 403, 42, 43, FLAG_}, {"statustext", 404, 44, 45, TEXT}, {"toolbar", 405, 46, 47, NUMBER},
    {"menubar", 406, 48, 49, FLAG_}, {"fullscreen", 407, 50, 51, FLAG_}, {"readystate", -525, 56, 0, NUMBER},
    {"offline", 550, 57, 58, FLAG_}, {"silent", 551, 59, 60, FLAG_}, {"registerasbrowser", 552, 61, 62, FLAG_},
    {"registerasdroptarget", 553, 63, 64, FLAG_}, {"theatermode", 554, 65, 66, FLAG_},
    {"addressbar", 555, 67, 68, FLAG_}, {"resizable", 556, 69, 70, FLAG_}};
static u32 type_count(void *s, u32 *n) { return (void)s, n ? (*n = 0, 0) : (u32)POINTER; }
static u32 type_info(void *s, u32 i, u32 locale, void **out) {
    (void)s, (void)i, (void)locale;
    if (out) *out = NULL;
    return NOT_IMPL;
}
static u32 names_to_ids(void *s, const void *id, const u16 *const *names, u32 count, u32 locale, int *out) {
    (void)s, (void)id, (void)locale;
    if (!names || !out || !count) return BAD_ARG;
    u32 hr = NO_NAME;
    for (u32 i = 0; i < count; ++i) out[i] = -1;
    for (u32 i = 0; i < sizeof members / sizeof *members; ++i) {
        const u16 *end = after(names[0], members[i].name);
        if (end && !*end) out[0] = members[i].id, hr = count > 1 ? NO_NAME : 0;
    }
    return hr;
}
static u32 invoke(void *s, int id, const void *none, u32 locale, u16 flags, Params *p, Variant *result, void *exception,
                  u32 *wrong) {
    B;
    (void)none, (void)locale, (void)exception, (void)wrong;
    u32 count = p ? p->count : 0;
#define ARG(n) (count > (n) ? &p->args[count - 1 - (n)] : NULL)
    switch (id) {
    case 100: return go(b, -1);
    case 101: return go(b, 1);
    case 102: case 103: return go_home(b);
    case 104: case 500: return navigate2(s, ARG(0), ARG(1), ARG(2), ARG(3), ARG(4));
    case 105: case -550: return refresh(s);
    case 106: return stop(b);
    case 300: return FAILED; // the container ends the control
    case 502: {
        Variant n = {0};
        u32 hr = ARG(0) ? VariantChangeType(&n, ARG(0), 0, VT_I4) : (u32)BAD_ARG;
        return hr ? hr : run_command(b, (u32)n.number);
    }
    }
    for (u32 i = 0; i < sizeof members / sizeof *members; ++i) {
        const Member *m = members + i;
        if (m->id != id || !m->kind) continue;
        const void *const *table = b->table[AS_BROWSER];
        if (flags & 12) { // DISPATCH_PROPERTYPUT
            if (!m->put || !count) return NO_MEMBER;
            Variant v = {0};
            u32 hr = VariantChangeType(&v, p->args, 0, m->kind == TEXT ? VT_BSTR : m->kind == FLAG_ ? VT_BOOL : VT_I4);
            if (hr) return hr;
            hr = m->kind == TEXT    ? ((u32 (*)(void *, const u16 *))table[m->put])(s, v.string)
                 : m->kind == FLAG_ ? ((u32 (*)(void *, int16_t))table[m->put])(s, v.boolean)
                                    : ((u32 (*)(void *, int))table[m->put])(s, v.number);
            VariantClear(&v);
            return hr;
        }
        Variant v = {.type = m->kind == TEXT ? VT_BSTR : m->kind == FLAG_ ? VT_BOOL : m->kind == NUMBER ? VT_I4 : VT_DISPATCH};
        u32 hr = ((u32 (*)(void *, void *))table[m->get])(s, &v.bits);
        if ((int)hr < 0) return hr;
        if (result) *result = v;
        else VariantClear(&v);
        return 0;
    }
    return NO_MEMBER;
}

// ---- IOleObject ----
#define O Browser *b = OWNER(s, AS_OBJECT)
static u32 set_site(void *s, void *site) {
    O;
    void *old = b->site;
    retain(site);
    b->site = site;
    drop(old);
    if (site) b->closing = 0;
    return 0;
}
static u32 get_site(void *s, void **out) {
    O;
    if (!out) return POINTER;
    retain(*out = b->site);
    return 0;
}
static u32 close_object(void *s, u32 save) {
    O;
    (void)save;
    retain(s);
    close_browser(b);
    drop(s);
    return 0;
}
static u32 do_verb(void *s, int verb, const void *message, void *site, int index, Hwnd parent, const Rect *area) {
    O;
    (void)message, (void)index;
    switch (verb) {
    case 0: case -1: case -4: return activate(b, site, parent, area, 1); // primary, show, UI activate
    case -5: return activate(b, site, parent, area, 0);                 // in-place activate
    case -3:                                                           // hide
        b->hidden = 1;
        if (b->window) ShowWindow(b->window, 0);
        web_layout(b);
        return 0;
    case -6: return 0; // discard the undo state
    }
    return verb > 0 ? (activate(b, site, parent, area, 1), (u32)BAD_VERB) : (u32)NOT_IMPL;
}
static u32 object_class(void *s, void *out) {
    (void)s;
    if (!out) return POINTER;
    __builtin_memcpy(out, class_id, 16);
    return 0;
}
void *CoTaskMemAlloc(uintptr_t);
static u32 user_type(void *s, u32 form, u16 **out) {
    static const u16 name[] = L"Microsoft Web Browser";
    (void)s, (void)form;
    if (!out) return POINTER;
    if (!(*out = CoTaskMemAlloc(sizeof name))) return NOMEM;
    __builtin_memcpy(*out, name, sizeof name);
    return 0;
}
static u32 set_extent(void *s, u32 aspect, const int *size) {
    O;
    if (aspect != 1) return BAD_ASPECT;
    if (!size) return POINTER;
    b->extent[0] = size[0], b->extent[1] = size[1];
    return 0;
}
static u32 give_extent(const Browser *b, u32 aspect, int *size) {
    if (aspect != 1) return BAD_ASPECT;
    if (!size) return POINTER;
    size[0] = b->extent[0], size[1] = b->extent[1];
    return 0;
}
static u32 get_extent(void *s, u32 aspect, int *size) { O; return give_extent(b, aspect, size); }
static u32 no_object(void *s, void **out) { return (void)s, out ? (*out = NULL, (u32)NOT_IMPL) : (u32)POINTER; }
static u32 misc_status(void *s, u32 aspect, u32 *out) {
    (void)s, (void)aspect;
    return out ? (*out = 0x20180, 0) : (u32)POINTER; // activate when visible, inside out, sets the client site first
}

// ---- IOleInPlaceObject, IOleInPlaceActiveObject ----
static u32 give_window(const Browser *b, Hwnd *out) {
    if (!out) return POINTER;
    return (*out = b->window) ? 0 : (u32)FAILED;
}
#define P Browser *b = OWNER(s, AS_INPLACE)
static u32 place_window(void *s, Hwnd *out) { P; return give_window(b, out); }
static u32 place_end(void *s) { P; retain(s); deactivate(b); drop(s); return 0; }
static u32 place_end_ui(void *s) { P; deactivate_ui(b); return 0; }
static u32 place_move(void *s, const Rect *area, const Rect *clip) {
    P;
    if (!area) return BAD_ARG;
    int was_exposed = exposed(b);
    position_browser(b, area, clip);
    Rect r = b->viewport;
    if (b->window && r.right > r.left) {
        SetWindowPos(b->window, 0, r.left, r.top, r.right - r.left, r.bottom - r.top, 0x14);
        InvalidateRect(b->window, NULL, 1);
    }
    if (b->window && exposed(b) != was_exposed) ShowWindow(b->window, exposed(b) ? 8 : 0);
    web_layout(b);
    return 0;
}
static u32 active_window(void *s, Hwnd *out) { return give_window(OWNER(s, AS_ACTIVE), out); }

// ---- IOleCommandTarget ----
#define C Browser *b = OWNER(s, AS_COMMAND)
static u32 command_status(void *s, const void *group, u32 count, u32 *commands, void *text) {
    C;
    (void)text;
    if (group) return UNKNOWN_GROUP;
    if (!commands) return POINTER;
    for (u32 i = 0; i < count; ++i) commands[2 * i + 1] = command_flags(b, commands[2 * i]);
    return 0;
}
static u32 command_run(void *s, const void *group, u32 id, u32 option, const Variant *in, Variant *out) {
    C;
    (void)option, (void)in, (void)out;
    return group ? (u32)UNKNOWN_GROUP : run_command(b, id);
}

// ---- IViewObject2 ----
static u32 draw(void *s, u32 aspect, int index, void *extra, const void *device, uintptr_t target, uintptr_t dc,
                const Rect *bounds, const void *window_bounds, void *going_on, uintptr_t value) {
    (void)s, (void)index, (void)extra, (void)device, (void)target, (void)window_bounds, (void)going_on, (void)value;
    if (aspect != 1) return BAD_ASPECT;
    if (!bounds || !dc) return BAD_ARG;
    FillRect(dc, bounds, GetSysColorBrush(5));
    return 0;
}
static u32 view_extent(void *s, u32 aspect, int index, const void *device, int *size) {
    (void)index, (void)device;
    return give_extent(OWNER(s, AS_VIEW), aspect, size);
}
static u32 get_advise(void *s, u32 *aspects, u32 *flags, void **sink) {
    (void)s;
    if (aspects) *aspects = 0;
    if (flags) *flags = 0;
    if (sink) *sink = NULL;
    return 0;
}

// ---- IConnectionPointContainer, IConnectionPoint ----
static const u32 *const point_ids[POINT_COUNT] = {id_events, id_events2, id_property};
static u32 find_point(void *s, const void *id, void **out) {
    Browser *b = OWNER(s, AS_POINTS);
    if (!out) return POINTER;
    *out = NULL;
    for (int i = 0; id && i < POINT_COUNT; ++i)
        if (same(id, point_ids[i])) {
            retain(*out = FACE(b, AS_EVENTS + i));
            return 0;
        }
    return NO_CONNECTION;
}
static u32 point_advise(Browser *b, int point, void *sink, u32 *cookie) {
    if (!sink || !cookie) return POINTER;
    *cookie = 0;
    void *s = query(sink, point_ids[point]);
    if (!s && point < 2) s = query(sink, id_dispatch);
    if (!s) return 0x80040202u; // CONNECT_E_CANNOTCONNECT
    for (int i = 0; i < SINKS; ++i)
        if (!b->sink[point][i]) {
            b->sink[point][i] = s;
            *cookie = (u32)i + 1;
            return 0;
        }
    drop(s);
    return ADVISE_LIMIT;
}
static u32 point_unadvise(Browser *b, int point, u32 cookie) {
    if (!cookie || cookie > SINKS || !b->sink[point][cookie - 1]) return NO_CONNECTION;
    void *s = b->sink[point][cookie - 1];
    b->sink[point][cookie - 1] = NULL;
    drop(s);
    return 0;
}
#define POINT(as)                                                                                                 \
    static u32 which_##as(void *s, void *id) {                                                                    \
        return (void)s, id ? (__builtin_memcpy(id, point_ids[as - AS_EVENTS], 16), 0) : (u32)POINTER;             \
    }                                                                                                             \
    static u32 owner_##as(void *s, void **out) {                                                                  \
        if (!out) return POINTER;                                                                                 \
        retain(*out = FACE(OWNER(s, as), AS_POINTS));                                                             \
        return 0;                                                                                                 \
    }                                                                                                             \
    static u32 advise_##as(void *s, void *sink, u32 *cookie) { return point_advise(OWNER(s, as), as - AS_EVENTS, sink, cookie); } \
    static u32 unadvise_##as(void *s, u32 cookie) { return point_unadvise(OWNER(s, as), as - AS_EVENTS, cookie); } \
    static const void *const table_##as[] = {point_query, add_##as, release_##as, which_##as, owner_##as, advise_##as, \
                                             unadvise_##as, no_object};
// A connection point is an object of its own; its interfaces are its own too.
static u32 point_query(void *s, const void *id, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!id || (!same(id, id_unknown) && !same(id, id_point))) return NO_INTERFACE;
    retain(*out = s);
    return 0;
}
POINT(AS_EVENTS)
POINT(AS_EVENTS2)
POINT(AS_PROPERTY)

// ---- the small ones ----
static u32 class_guid(void *s, u32 kind, void *out) {
    (void)s;
    if (!out) return POINTER;
    if (kind != 1) return BAD_ARG;
    __builtin_memcpy(out, id_events2, 16);
    return 0;
}
static u32 get_safety(void *s, const void *id, u32 *supported, u32 *enabled) {
    (void)id;
    if (!supported || !enabled) return POINTER;
    *supported = 3, *enabled = OWNER(s, AS_SAFETY)->safety;
    return 0;
}
static u32 set_safety(void *s, const void *id, u32 mask, u32 enabled) {
    Browser *b = OWNER(s, AS_SAFETY);
    (void)id;
    if (mask & ~3u) return FAILED;
    b->safety = (b->safety & ~mask) | (enabled & mask);
    return 0;
}
static u32 query_service(void *s, const void *service, const void *id, void **out) {
    // SID_SWebBrowserApp and SID_STopLevelBrowser style requests for the browser itself.
    if (service && (same(service, id_browser_app) || same(service, id_browser2) || same(service, id_browser)))
        return browser_query(OWNER(s, AS_PROVIDER), id, out);
    if (out) *out = NULL;
    return NO_INTERFACE;
}
static u32 max_size(void *s, uint64_t *out) { return (void)s, out ? (*out = 0, 0) : (u32)POINTER; }
static u32 control_info(void *s, void *out) { return (void)s, (void)out, (u32)NOT_IMPL; }

static const void *const browser_table[] = {
    BASE(AS_BROWSER), type_count, type_info, names_to_ids, invoke, go_back, go_forward, go_home, go_home, go_to,
    refresh, refresh2, stop_loading, get_self, get_parent, get_container, get_document, get_true, get_type_name,
    get_left, put_left, get_top, put_top, get_width, put_width, get_height, put_height, get_title, get_url, get_busy,
    refuse1, client_to_window, put_property, get_property, get_name, get_window_handle, no_object, no_object,
    get_visible, put_visible, get_status_bar, put_status_bar, get_status, put_status, get_tool_bar, put_tool_bar,
    get_menu_bar, put_menu_bar, get_full_screen, put_full_screen, navigate2, query_status, execute, refuse4,
    get_ready, get_offline, put_offline, get_silent, put_silent, get_as_browser, put_as_browser, get_drop_target,
    put_drop_target, get_theater, put_theater, get_address_bar, put_address_bar, get_resizable, put_resizable};
_Static_assert(sizeof browser_table == 71 * sizeof(void *), "IWebBrowser2");
static const void *const object_table[] = {
    BASE(AS_OBJECT), set_site, get_site, accept3, close_object, accept3, refuse4, refuse4, refuse3, do_verb, refuse2,
    accept1, accept1, object_class, user_type, set_extent, get_extent, refuse3, accept2, refuse2, misc_status,
    refuse2};
_Static_assert(sizeof object_table == 24 * sizeof(void *), "IOleObject");
static const void *const inplace_table[] = {
    BASE(AS_INPLACE), place_window, refuse2, place_end, place_end_ui, place_move, refuse1};
static const void *const active_table[] = {
    BASE(AS_ACTIVE), active_window, refuse2, not_mine2, accept2, accept2, accept4, accept2};
static const void *const control_table[] = {
    BASE(AS_CONTROL), control_info, accept2, accept2, accept2};
static const void *const command_table[] = {
    BASE(AS_COMMAND), command_status, command_run};
static const void *const stream_table[] = {
    BASE(AS_STREAM), object_class, not_mine1, accept2, accept3, max_size, accept1};
static const void *const view_table[] = {
    BASE(AS_VIEW), draw, refuse7, refuse5, refuse2, accept4, get_advise, view_extent};
static const void *const points_table[] = {BASE(AS_POINTS), no_object, find_point};
static const void *const class_table[] = {BASE(AS_CLASS), no_object, class_guid};
static const void *const safety_table[] = {BASE(AS_SAFETY), get_safety, set_safety};
static const void *const provider_table[] = {BASE(AS_PROVIDER), query_service};

static u32 create(void *factory, void *outer, const void *id, void **out) {
    static const void *const *const tables[INTERFACES] = {
        browser_table, object_table, inplace_table, active_table, control_table, command_table, stream_table, view_table,
        points_table, class_table, safety_table, provider_table, table_AS_EVENTS, table_AS_EVENTS2, table_AS_PROPERTY};
    (void)factory;
    if (!out) return POINTER;
    *out = NULL;
    if (outer) return NO_AGGREGATION;
    if (!register_windows()) return FAILED;
    Browser *b = malloc(sizeof *b);
    if (!b) return NOMEM;
    __builtin_memset(b, 0, sizeof *b);
    for (int i = 0; i < INTERFACES; ++i) b->table[i] = tables[i];
    b->references = 1, b->entry = -1;
    b->visible = b->status_bar = b->menu_bar = b->address_bar = b->resizable = -1;
    b->tool_bar = 1;
    b->extent[0] = b->extent[1] = 1323; // 50 pixels
    // Pages arrive through this window, also before the control is visible.
    b->helper = CreateWindowExW(0, (uintptr_t)L"Shell Embedding", L"", 0, 0, 0, 0, 0, (Hwnd)-3, 0, 0, b);
    u32 hr = b->helper ? browser_query(b, id, out) : (u32)FAILED;
    browser_release(b);
    return hr;
}
static u32 factory_query(void *s, const void *id, void **out) {
    if (!out) return POINTER;
    int known = id && (same(id, id_unknown) || same(id, id_factory));
    *out = known ? s : NULL;
    return known ? 0 : (u32)NO_INTERFACE;
}
int CDECL wxe_browser_class(const void *id) { return same(id, class_id); }
u32 CDECL wxe_browser_factory(const void *id, void **out) {
    static const void *const table[] = {factory_query, not_mine1, not_mine1, create, accept2};
    static const void *const *const object = table;
    return factory_query((void *)&object, id, out);
}
