// SPDX-License-Identifier: MIT
// WM_DESTROY and WM_NCDESTROY arrive while a window still exists for its
// program. The native surface is already gone then, so the last geometry is
// kept until DestroyWindow returns.
#include "dispatcher.h"
#include "desktop_window.h"
typedef uintptr_t Window;
typedef struct {
    Window h;
    int client[4], frame[4], origin[2];
    u32 atom;
} Departing;
enum { DEPARTING = 256 };
static Departing departing[DEPARTING];
static volatile int guard;
static void lock(void) {
    while (__atomic_exchange_n(&guard, 1, __ATOMIC_ACQUIRE)) __builtin_ia32_pause();
}
static void unlock(void) { __atomic_store_n(&guard, 0, __ATOMIC_RELEASE); }

#ifdef _M_IX86
#define API(name, bytes) WIN(name, bytes) name
static int client_rect(Window h, void *r) { return wxe_call(0x11d, h, U(r), 0, 0); }
static int window_rect(Window h, void *r) { return wxe_call(0x11e, h, U(r), 0, 0); }
static int to_screen(Window h, void *p) { return wxe_call(0x165, h, U(p), 0, 0); }
static int to_client(Window h, void *p) { return wxe_call(0x13d, h, U(p), 0, 0); }
static u32 WxeWindowClassAtom(Window h, int kind) { return wxe_call(0x14f, h, kind, 0, 0); }
#else
#define API(name, bytes) __declspec(dllexport) name
DISPATCH_IMPORT u32 WxeWindowClassAtom(Window, int);
DISPATCH_IMPORT int WxeNativeClientRect(Window, void *);
DISPATCH_IMPORT int WxeNativeWindowRect(Window, void *);
DISPATCH_IMPORT int WxeNativeClientToScreen(Window, void *);
DISPATCH_IMPORT int WxeNativeScreenToClient(Window, void *);
#define client_rect WxeNativeClientRect
#define window_rect WxeNativeWindowRect
#define to_screen WxeNativeClientToScreen
#define to_client WxeNativeScreenToClient
#endif

void wxe_depart(Window h) {
    Departing d = {h, {0}, {0}, {0}, 0};
    if (!h || !window_rect(h, d.frame) || !client_rect(h, d.client) || !to_screen(h, d.origin)) return;
    d.atom = WxeWindowClassAtom(h, 1);
    lock();
    Departing *slot = NULL;
    for (unsigned i = 0; i < DEPARTING; ++i) {
        if (departing[i].h == h) { slot = &departing[i]; break; }
        if (!departing[i].h && !slot) slot = &departing[i];
    }
    if (slot) *slot = d;
    unlock();
}
void wxe_departed(Window h) {
    lock();
    for (unsigned i = 0; h && i < DEPARTING; ++i)
        if (departing[i].h == h) departing[i].h = 0;
    unlock();
}
static int find(Window h, Departing *d) {
    int found = 0;
    lock();
    for (unsigned i = 0; h && i < DEPARTING && !found; ++i)
        if (departing[i].h == h) { *d = departing[i]; found = 1; }
    unlock();
    return found;
}

// Whether the window is between the start and the end of its destruction.
int wxe_departing(Window h) {
    Departing d;
    return find(h, &d);
}

// The class of such a window, for GetClassName.
u32 wxe_departing_atom(Window h) {
    Departing d;
    return find(h, &d) ? d.atom : 0;
}

#ifdef _M_IX86
int __stdcall GetSystemMetrics(int);
#else
DISPATCH_IMPORT int GetSystemMetrics(int);
#endif
static int screen_rect(int *r) {
    if (!r) return 0;
    r[0] = r[1] = 0;
    r[2] = GetSystemMetrics(0);
    r[3] = GetSystemMetrics(1);
    return 1;
}
static int no_window(void) {
    SetLastError(1400); // ERROR_INVALID_WINDOW_HANDLE
    return 0;
}
int API(WxeClientRect, 8)(Window h, int *r) {
    Departing d;
    if (h == DESKTOP_WINDOW) return screen_rect(r);
    if (client_rect(h, r)) return 1;
    if (!r) return 0;
    if (!find(h, &d)) return no_window();
    __builtin_memcpy(r, d.client, 16);
    return 1;
}
int API(WxeWindowRect, 8)(Window h, int *r) {
    Departing d;
    if (h == DESKTOP_WINDOW) return screen_rect(r);
    if (window_rect(h, r)) return 1;
    if (!r) return 0;
    if (!find(h, &d)) return no_window();
    __builtin_memcpy(r, d.frame, 16);
    return 1;
}
int API(WxeClientToScreen, 8)(Window h, int *p) {
    Departing d;
    if (to_screen(h, p)) return 1;
    if (!p) return 0;
    if (!find(h, &d)) return no_window();
    p[0] += d.origin[0];
    p[1] += d.origin[1];
    return 1;
}
int API(WxeScreenToClient, 8)(Window h, int *p) {
    Departing d;
    if (to_client(h, p)) return 1;
    if (!p) return 0;
    if (!find(h, &d)) return no_window();
    p[0] -= d.origin[0];
    p[1] -= d.origin[1];
    return 1;
}
