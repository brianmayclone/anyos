// SPDX-License-Identifier: MIT
// Window backgrounds of 32-bit programs, included by gdi.c. BeginPaint sends
// WM_ERASEBKGND for the part of a window that has none yet: all of it at the
// start and after a new size, later what InvalidateRect names with erase.
int __stdcall SendMessageW(u32, u32, u32, u32);
int __stdcall IntersectClipRect(u32, int, int, int, int);
int __stdcall FillRect(u32, const Rect *, u32);

typedef struct Erased {
    struct Erased *next;
    u32 window;
    Rect owed; // empty most of the time
} Erased;
static Erased *erased_windows; // a window that is missing owes everything
static const Rect everything = {0, 0, INT32_MAX, INT32_MAX}, nothing;

static Erased *find_erased(u32 window) {
    Erased *e = erased_windows;
    while (e && e->window != window) e = e->next;
    return e;
}
static int is_empty(Rect r) { return r.left >= r.right || r.top >= r.bottom; }
// InvalidateRect with erase
void wxe_owe_erase(u32 window, const int *rect) {
    Rect r = rect ? *(const Rect *)rect : everything;
    if (is_empty(r)) return;
    enter_dc();
    Erased *e = find_erased(window);
    if (e) {
        Rect o = e->owed;
        e->owed = is_empty(o) ? r : (Rect){min_i(o.left, r.left), min_i(o.top, r.top), max_i(o.right, r.right), max_i(o.bottom, r.bottom)};
    }
    leave_dc();
}
static Rect take_erase(u32 window) {
    enter_dc();
    Erased *e = find_erased(window);
    Rect owed = e ? e->owed : everything;
    if (e) {
        e->owed = nothing;
    } else if ((e = malloc(sizeof *e))) {
        *e = (Erased){erased_windows, window, nothing};
        erased_windows = e;
    }
    leave_dc();
    return owed;
}
// A picture past GDI is the content now.
void wxe_window_drawn(u32 window) { take_erase(window); }
static void forget_erased(u32 window) {
    enter_dc();
    Erased **at = &erased_windows, *e;
    while (*at && (*at)->window != window) at = &(*at)->next;
    e = *at;
    if (e) *at = e->next;
    leave_dc();
    free(e);
}
// Returns fErase of the PAINTSTRUCT: the program did not do it.
static int send_erase(u32 window, u32 dc, Rect client) {
    const Canvas *c = find_canvas(window);
    if (c && (c->width != (u32)client.right || c->height != (u32)client.bottom)) wxe_owe_erase(window, NULL);
    Rect area = overlap(take_erase(window), client);
    if (is_empty(area)) return 0;
    int saved = SaveDC(dc), done;
    IntersectClipRect(dc, area.left, area.top, area.right, area.bottom);
    done = SendMessageW(window, 0x14, dc, 0);
    RestoreDC(dc, saved);
    return !done;
}
// What DefWindowProc does for WM_ERASEBKGND and WM_PAINT
int wxe_default_erase(u32 window, u32 dc) {
    Rect client;
    u32 brush = wxe_class_background(window);
    return brush && dc && wxe_call(0x11d, window, U(&client), 0, 0) && FillRect(dc, &client, brush);
}
