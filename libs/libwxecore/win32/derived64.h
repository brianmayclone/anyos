// SPDX-License-Identifier: MIT
// Native controls with a window procedure of the program in front, either of a
// derived class or set with SetWindowLongPtr. Included by messages.c.
// Messages that the program sends pass the procedure first. The desktop
// handles pointer and keyboard of the control itself.
extern int wxe_derived_class(uintptr_t, int, uintptr_t, const u16 **, uintptr_t *, u32 *);
extern int wxe_base_class(uintptr_t);
static void window_placed(uintptr_t h, uintptr_t data);
static uintptr_t native_message(uintptr_t h, u32 m, uintptr_t w, uintptr_t l, int wide);

typedef struct {
    int base; // -1 for a class that is no control
    const u16 *name;
    uintptr_t proc;
    u32 extra;
} Derived;
static Derived derived_class(uintptr_t cls, int wide, uintptr_t module, u32 style) {
    enum { LABEL = 2, TOOLTIPS = CONTROL_NAMES - 1 }; // the only control that is no child
    Derived d = {.base = -1};
    if (control_index(cls, wide) < 0)
        d.base = wxe_derived_class(cls, wide, module, &d.name, &d.proc, &d.extra);
    if (!(style & 0x40000000) && d.base != TOOLTIPS) d.base = -1;
    // A label that the program draws is a window of the program.
    if (d.base == LABEL && (style & 31) == 13) d.base = -1; // SS_OWNERDRAW
    return d;
}

// What the procedure of a control's own class does.
uintptr_t wxe_control_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l, int wide) {
    switch (m) {
    case 0x81: return 1; // The native control exists by now.
    case 1: case 2: case 0x82: case 0x46: return 0;
    case 0x47: window_placed(h, l); return 0;
    }
    enter();
    Window64 *b = h ? binding(h) : NULL;
    const int own = b && b->proc; // no native control is behind it
    const int asked = b && !own && m == 15 && b->drawing;
    if (asked) b->base_painted = 1;
    leave();
    if (asked) return 0;
    if (own) return wide ? DefWindowProcW(h, m, w, l) : DefWindowProcA(h, m, w, l);
    return native_message(h, m, w, l, wide);
}
static uintptr_t control_w(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) { return wxe_control_proc(h, m, w, l, 1); }
static uintptr_t control_a(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) { return wxe_control_proc(h, m, w, l, 0); }

// GWLP_WNDPROC of a native control. The caller holds the queue lock.
static uintptr_t exchange_front(Window64 *b, int write, uintptr_t value, int wide) {
    uintptr_t old = b->front ? b->front : (uintptr_t)(wide ? control_w : control_a);
    if (write)
        b->front = value == (uintptr_t)control_w || value == (uintptr_t)control_a || wxe_base_class(value) >= 0 ? 0 : value;
    return old;
}

static u32 front_serial(uintptr_t h) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    u32 serial = b && b->front && b->tid == me() ? b->serial : 0;
    leave();
    return serial;
}

// WM_DESTROY and WM_NCDESTROY for the procedure in front, once.
static void end_front(uintptr_t h) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    u32 serial = b && b->front && b->tid == me() && !b->front_ended ? b->serial : 0;
    if (serial) b->front_ended = 1;
    leave();
    if (!serial) return;
    call_bound(h, serial, 2, 0, 0);
    call_bound(h, serial, 0x82, 0, 0);
}
int WIN(DestroyWindow, 4) DestroyWindow(uintptr_t);
static void end_fronts_of(uintptr_t parent) {
    for (unsigned i = 0; i < WINDOWS; ++i) {
        enter();
        const Window64 *b = &bindings[i];
        // The native host of a control in a carrier does not end with the parent.
        uintptr_t carried = b->h && !b->proc && b->carrier && b->tid == me() && child_parent(b) == parent ? b->h : 0;
        leave();
        if (carried) {
            DestroyWindow(carried);
            continue;
        }
        enter();
        uintptr_t h = b->h && !b->proc && b->front && b->tid == me() && child_parent(b) == parent ? b->h : 0;
        leave();
        if (h) end_front(h);
    }
}

// Windows Forms draws its buttons and check boxes in WM_PAINT, although they
// have BS_OWNERDRAW. Returns 0 if the procedure leaves that to the control.
DISPATCH_IMPORT u32 GetSysColor(int);
static int paint_front(uintptr_t h, uintptr_t dc) {
    enum { UNTOUCHED = 0x01fe02fd };
    int w, rows, pitch;
    u32 *pixels = wxe_dc_pixels(dc, &w, &rows, &pitch);
    enter();
    Window64 *b = binding(h);
    const u32 serial = pixels && b && !b->proc && b->front ? b->serial : 0;
    if (serial) b->base_painted = 0;
    leave();
    if (!serial) return 0;
    const int count = pitch * rows;
    for (int i = 0; i < count; ++i) pixels[i] = UNTOUCHED;
    call_bound(h, serial, 15, dc, 0);
    enter();
    b = binding(h);
    int painted = b && b->serial == serial && !b->base_painted;
    leave();
    // A procedure may also have painted past the DC that it was given.
    pixels = painted ? wxe_dc_pixels(dc, &w, &rows, &pitch) : NULL;
    if (!pixels || pitch * rows != count) return 0;
    int left = 0;
    for (int i = 0; i < count; ++i) left += pixels[i] == UNTOUCHED;
    if (left == count) return 0;
    // What the program leaves out, such as round corners, has the color of a button.
    const u32 face = GetSysColor(15); // COLOR_BTNFACE, 0x00bbggrr
    const u32 color = 0xff000000u | (face & 0xff) << 16 | (face & 0xff00) | (face >> 16 & 0xff);
    for (int i = 0; left && i < count; ++i)
        if (pixels[i] == UNTOUCHED) pixels[i] = color, --left;
    return 1;
}

// The control exists. Now the class of the program hears of its creation.
static uintptr_t start_derived(uintptr_t h, const Derived *d, const void *create) {
    unsigned char *extra = d->extra ? malloc(d->extra) : NULL;
    if (extra) __builtin_memset(extra, 0, d->extra);
    enter();
    Window64 *b = binding(h);
    int ok = b && (extra || !d->extra);
    u32 serial = ok ? b->serial : 0;
    if (ok) {
        b->class_name = d->name;
        b->front = d->proc;
        b->extra = extra;
        b->size = d->extra;
    }
    leave();
    if (!ok) {
        if (extra) free(extra);
        DestroyWindow(h);
        return fail(8);
    }
    if (!d->proc) return h;
    // WM_NCCREATE may install another procedure for this window.
    if (!call_bound(h, serial, 0x81, 0, (uintptr_t)create) ||
        (front_serial(h) == serial && (int)call_bound(h, serial, 1, 0, (uintptr_t)create) == -1)) {
        DestroyWindow(h);
        return 0;
    }
    const struct { uintptr_t unused[4]; int height, width, y, x; } *c = create;
    int r[4];
    if (front_serial(h) == serial && GetClientRect(h, r))
        call_bound(h, serial, 5, 0, (u16)r[2] | (u32)(u16)r[3] << 16);
    if (front_serial(h) == serial) call_bound(h, serial, 3, 0, (u16)c->x | (u32)(u16)c->y << 16);
    return IsWindow(h) ? h : 0;
}
