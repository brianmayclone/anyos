// SPDX-License-Identifier: MIT
// Classes of the native controls for PE32+, and classes a program derives from
// them. Each control has a procedure of its own, so a registered copy of its
// class still says what it is. The native part is in derived64.h.
#pragma once
#define BASE_CLASSES(X) X(0) X(1) X(2) X(3) X(4) X(5) X(6) X(7) X(8) X(9) X(10) X(11) X(12) X(13) X(14) X(15) X(16)
enum { LIST_CLASS = 3, SCROLL_CLASS = 4, BASE_COUNT = 14, CONTROL_EXTRA = 64 };
typedef uintptr_t (*BaseProc)(uintptr_t, u32, uintptr_t, uintptr_t);
extern int wxe_control_index(uintptr_t cls, int wide);
extern void wxe_classic_class(const u16 *name);
extern const void *wxe_control_name(int index, int wide);
extern uintptr_t wxe_control_proc(uintptr_t, u32, uintptr_t, uintptr_t, int wide);
extern uintptr_t wxe_list_proc_w(uintptr_t, u32, uintptr_t, uintptr_t);
extern uintptr_t wxe_list_proc_a(uintptr_t, u32, uintptr_t, uintptr_t);
extern uintptr_t wxe_scroll_control_proc(uintptr_t, u32, uintptr_t, uintptr_t);
extern uintptr_t LoadCursorW(uintptr_t, const u16 *);

// The first window of a derived class tells which control it calls.
static uintptr_t base_message(int base, int wide, uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    if (m == 0x81) {
        u32 index = WxeWindowClassAtom(h, 1) - FIRST_ATOM;
        if (index < COUNT) {
            lock();
            classes[index].control = base + 1;
            unlock();
        }
        return 1;
    }
    return wxe_control_proc(h, m, w, l, wide);
}
#define BASE_PROC(n)                                                                                             \
    static uintptr_t base_w##n(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) { return base_message(n, 1, h, m, w, l); } \
    static uintptr_t base_a##n(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) { return base_message(n, 0, h, m, w, l); }
BASE_CLASSES(BASE_PROC)
#define BASE_W(n) base_w##n,
#define BASE_A(n) base_a##n,
static const BaseProc base_procs[2][BASE_COUNT] = {{BASE_CLASSES(BASE_A)}, {BASE_CLASSES(BASE_W)}};
#undef BASE_PROC
#undef BASE_W
#undef BASE_A

// Which control a window procedure belongs to, or -1.
int wxe_base_class(uintptr_t proc) {
    for (int i = 0; i < BASE_COUNT; ++i)
        if (i != LIST_CLASS && i != SCROLL_CLASS && (proc == (uintptr_t)base_procs[0][i] || proc == (uintptr_t)base_procs[1][i])) return i;
    return -1;
}

// Some frameworks take the first message of a window only once. The extra
// bytes of a changed copy name the control before the first window exists.
static int queried_control;
static int queried_base(int window_extra) {
    int control = __atomic_load_n(&queried_control, __ATOMIC_RELAXED);
    return window_extra >= CONTROL_EXTRA && window_extra < CONTROL_EXTRA + 64 ? control : 0;
}
static int query_control(Handle instance, uintptr_t key, int wide, Extended *info) {
    int base = wxe_control_index(key, 1);
    if (base < 0) return 0;
    // The arrow cursor, no icon, no background: controls paint themselves.
    // CS_GLOBALCLASS | CS_DBLCLKS, and redraw on resize for those of USER32.
    int list = base == LIST_CLASS, bar = base == SCROLL_CLASS;
    *info = (Extended){.size = sizeof *info, .style = base == 0 || base == 4 || base == 5 ? 0x408b : 0x4088,
                       .proc = bar ? (Handle)wxe_scroll_control_proc : list ? (Handle)(wide ? wxe_list_proc_w : wxe_list_proc_a)
                                                        : (Handle)base_procs[!!wide][base],
                       .window_extra = list || bar ? 8 : CONTROL_EXTRA, .instance = instance,
                       .cursor = LoadCursorW(0, (const u16 *)32512), .name = (Handle)wxe_control_name(base, wide)};
    if (!list && !bar) __atomic_store_n(&queried_control, base + 1, __ATOMIC_RELAXED);
    return 1;
}

// The control behind a class of the program, or -1. The name stays valid
// while a window of the class exists.
int wxe_derived_class(uintptr_t cls, int wide, uintptr_t module, const u16 **name, uintptr_t *proc, u32 *extra) {
    u16 key[256];
    if (cls >= 65536 && !copy_name(key, cls, wide)) return -1;
    u32 index = WxeLookupClassW(cls >= 65536 ? key : (const u16 *)cls, module) - FIRST_ATOM;
    if (index >= COUNT) return -1;
    lock();
    const Class *c = classes + index;
    int base = wxe_base_class(c->wc.proc);
    *proc = base < 0 ? c->wc.proc : 0;
    if (base < 0) base = c->control - 1;
    *name = c->name;
    *extra = (u32)c->wc.window_extra;
    unlock();
    return base;
}
