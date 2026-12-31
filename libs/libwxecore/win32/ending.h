// SPDX-License-Identifier: MIT
// The end of a window and its children, included by messages.c. The native
// surface goes first, in one step for the whole tree. Until WM_NCDESTROY each
// window still exists for its program: it keeps its thread, parent, class and
// last place. WM_DESTROY goes from the parent down, WM_NCDESTROY back up.
//
// A program can call DestroyWindow for a window that is hearing WM_DESTROY.
// Like on Windows it hears WM_DESTROY again and then WM_NCDESTROY, and the
// window is gone when the inner call returns: the program frees its data then.
// Only one such second round takes place. The number of a window can belong to
// a new one right after that, so every window is released together with its
// last message and the outer call leaves the number alone.
enum { ENDING_WAITS = 1, ENDING_TOLD = 2, ENDING_AGAIN = 3, ENDING_LAST = 4 };
void wxe_depart(uintptr_t);
void wxe_departed(uintptr_t);

#ifdef _M_IX86
unsigned __stdcall wxe_release_window_store(struct WindowStore *);
struct WindowStore **wxe_window_store_lock(uintptr_t h) {
    enter();
    Owner *owner = h ? find_window(h) : NULL;
    if (owner) return &owner->shell_store;
    leave();
    return NULL;
}
void wxe_window_store_unlock(void) { leave(); }
#include "carrier32.h"
static void release_owner(Owner *owner) {
    power_release_window(owner->h);
    device_release_window(owner->h);
    raw_destroy(owner->h);
    if (owner->resource_bitmap)
        wxe_delete_bitmap(owner->resource_bitmap);
    if (owner->system_menu)
        DestroyMenu(owner->system_menu);
    free_properties(owner->properties);
    if (owner->shell_store) wxe_release_window_store(owner->shell_store);
    wxe_acc_destroy(owner->annotations);
    wxe_caret_release(queue_slot(owner->tid), owner->h);
    wxe_release_window_dc(owner->h);
    if (owner->extra)
        free(owner->extra);
    *owner = (Owner){0};
}
void unbind_window(u32 h) {
    u32 carriers[WINDOWS], n = 0;
    enter();
    for (unsigned i = 0; i < WINDOWS; i++)
        if (owners[i].tid == me() && (owners[i].root == h || owners[i].h == h ||
                                      ((owners[i].info.style & 0x40000000) && owners[i].info.parent == h))) {
            discard(me(), owners[i].h);
            if (owners[i].carrier) carriers[n++] = owners[i].carrier;
            release_owner(&owners[i]);
        }
    leave();
    while (n) wxe_drop_carrier(carriers[--n]);
}

typedef Owner Ending;
#define ending_at(i) (owners + (i))
#define ending_find(h) find_window(h)
static uintptr_t ending_parent(const Owner *o) { return o->info.style & 0x40000000 ? o->info.parent : 0; }
#else
typedef Window64 Ending;
#define ending_at(i) (bindings + (i))
#define ending_find(h) binding(h)
static uintptr_t ending_parent(const Window64 *b) { return child_parent(b); }
#endif

// Called with the queue lock held. Parents come before their children.
static unsigned ending_collect(uintptr_t h, uintptr_t *list, unsigned n) {
    if (n == WINDOWS) return n;
    list[n++] = h;
    for (unsigned i = 0; i < WINDOWS; ++i) {
        Ending *w = ending_at(i);
        if (!w->h || w->h == h || w->tid != me() || w->ending || ending_parent(w) != h) continue;
        w->ending = ENDING_WAITS;
        n = ending_collect(w->h, list, n);
    }
    return n;
}
// `list` has room for WINDOWS handles.
unsigned wxe_end_tree(uintptr_t h, uintptr_t *list) {
    enter();
    Ending *w = h ? ending_find(h) : NULL;
    unsigned n = 0;
    if (w && w->tid == me() && !w->ending) {
        w->ending = ENDING_WAITS;
        n = ending_collect(h, list, 0);
    }
    leave();
    for (unsigned i = 0; i < n; ++i) wxe_depart(list[i]);
    return n;
}
// After the last message, or when the native window refused to go.
void wxe_end_done(const uintptr_t *list, unsigned n) {
    enter();
    for (unsigned i = 0; i < n; ++i) {
        Ending *w = ending_find(list[i]);
        if (w && w->tid == me()) w->ending = 0;
    }
    leave();
    for (unsigned i = 0; i < n; ++i) wxe_departed(list[i]);
}
// One window moves on to the next stage. Returns whether it was before it.
static int ending_step(uintptr_t h, u32 stage) {
    enter();
    Ending *w = h ? ending_find(h) : NULL;
    int step = w && w->tid == me() && w->ending && w->ending < stage;
    if (step) w->ending = stage;
    leave();
    return step;
}

#ifdef _M_IX86
void unbind_window(u32);
u32 wxe_own_proc(u32);
typedef int (__stdcall *EndingProc)(u32, u32, u32, u32);
// Tell the windows of `list` from `first` on. A window procedure can destroy
// one of the others itself, which then is not told again.
void wxe_end_messages(const uintptr_t *list, unsigned n, unsigned first) {
    for (unsigned i = first; i < n; ++i) {
        u32 proc;
        if (ending_step(list[i], ENDING_TOLD) && (proc = wxe_own_proc(list[i])))
            ((EndingProc)proc)(list[i], 2, 0, 0);
    }
    for (unsigned i = n; i-- > first;) {
        u32 proc;
        if (!ending_step(list[i], ENDING_LAST)) continue;
        if ((proc = wxe_own_proc(list[i]))) ((EndingProc)proc)(list[i], 0x82, 0, 0);
        unbind_window(list[i]);
        wxe_departed(list[i]);
    }
}
// DestroyWindow for a window that is going already, or whose parent is.
int wxe_end_early(uintptr_t h) {
    uintptr_t list[WINDOWS];
    unsigned n = 0;
    int again = 0;
    enter();
    Owner *w = h ? find_window(h) : NULL;
    if (w && w->tid == me() && w->ending && w->ending < ENDING_AGAIN) {
        again = w->ending == ENDING_TOLD;
        if (again) w->ending = ENDING_AGAIN;
        list[n++] = h;
        for (unsigned k = 0; k < n; ++k)
            for (unsigned i = 0; i < WINDOWS && n < WINDOWS; ++i)
                if (owners[i].h && owners[i].ending == ENDING_WAITS && ending_parent(owners + i) == list[k])
                    list[n++] = owners[i].h;
    }
    leave();
    u32 proc = again ? wxe_own_proc(h) : 0;
    if (proc) ((EndingProc)proc)(h, 2, 0, 0);
    wxe_end_messages(list, n, 0);
    return 1;
}
#else
uintptr_t wxe_class_proc(uintptr_t, u32, uintptr_t, uintptr_t);
// Whether the number of an ended window belongs to a new one by now.
static int number_reused(uintptr_t h, u32 serial) {
    enter();
    Window64 *b = serial ? binding(h) : NULL;
    int reused = b && b->serial != serial;
    leave();
    return reused;
}
int wxe_end_early(uintptr_t h) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    int own = b && b->proc && b->tid == me();
    int waits = own && b->ending == ENDING_WAITS && ending_parent(b);
    int again = own && b->ending == ENDING_TOLD;
    u32 serial = own ? b->serial : 0;
    if (again) b->ending = ENDING_AGAIN;
    leave();
    if (again) {
        wxe_class_proc(h, 2, 0, 0);
        if (!number_reused(h, serial)) wxe_gdi_destroy(h);
    }
    if (waits) {
        // A child that moved between windows can have a surface of its own.
        // Its native end calls the class procedure as well.
        if (WxeWindowOwner(h)) WxeDestroyWindow(h);
        else wxe_class_proc(h, 2, 0, 0);
        wxe_gdi_destroy(h);
    }
    return 1;
}
#endif
