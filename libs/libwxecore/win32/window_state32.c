// SPDX-License-Identifier: MIT
// PE32 window facts, cursors from files, injected input and console text.
#include "runtime.h"
int __stdcall GetWindowRect(u32, int *);
int __stdcall GetClientRect(u32, int *);
int __stdcall ClientToScreen(u32, int *);
u32 __stdcall GetWindowLongW(u32, int);
u32 __stdcall GetClassLongW(u32, int);
uintptr_t __stdcall GetActiveWindow(void);
uintptr_t __stdcall LoadImageA(uintptr_t, const char *, u32, int, int, u32);
uintptr_t __stdcall LoadImageW(uintptr_t, const u16 *, u32, int, int, u32);
static int fail(u32 error) {
    SetLastError(error);
    return 0;
}

typedef struct {
    u32 size;
    int window[4], client[4];
    u32 style, extended, status, border_x, border_y;
    u16 atom, version;
} Info;
_Static_assert(sizeof(Info) == 60, "WINDOWINFO");
int WIN(GetWindowInfo, 8) GetWindowInfo(u32 h, Info *info) {
    int r[4], client[4], origin[2] = {0, 0};
    if (!info) return fail(87);
    if (!GetWindowRect(h, r) || !GetClientRect(h, client) || !ClientToScreen(h, origin)) return fail(1400);
    *info = (Info){.size = sizeof *info, .style = GetWindowLongW(h, -16), .extended = GetWindowLongW(h, -20),
        .status = GetActiveWindow() == h, .border_x = (u32)(origin[0] - r[0]),
        .border_y = (u32)(r[3] - origin[1] - client[3]), .atom = (u16)GetClassLongW(h, -32), .version = 0x0a00};
    __builtin_memcpy(info->window, r, sizeof r);
    for (int i = 0; i < 4; ++i) info->client[i] = client[i] + origin[i & 1];
    return 1;
}

// LR_LOADFROMFILE | LR_DEFAULTSIZE
uintptr_t WIN(LoadCursorFromFileA, 4) LoadCursorFromFileA(const char *path) { return LoadImageA(0, path, 2, 0, 0, 0x50); }
uintptr_t WIN(LoadCursorFromFileW, 4) LoadCursorFromFileW(const u16 *path) { return LoadImageW(0, path, 2, 0, 0, 0x50); }

// Programs do not type into the desktop. Windows also reports blocked input
// by a count of zero.
u32 WIN(SendInput, 12) SendInput(u32 count, const void *events, int size) {
    return (u32)(!count || !events || size != 28 ? fail(87) : fail(5));
}
void WIN(mouse_event, 20) mouse_event(u32 flags, u32 x, u32 y, u32 data, uintptr_t extra) { (void)flags, (void)x, (void)y, (void)data, (void)extra; }

// What a title bar shows. Without a caption its parts are not there.
typedef struct {
    u32 size;
    int bar[4];
    u32 state[6];
} TitleBarInfo;
int WIN(GetTitleBarInfo, 8) GetTitleBarInfo(u32 h, TitleBarInfo *info) {
    enum { INVISIBLE = 0x8000, UNAVAILABLE = 1, FOCUSABLE = 0x100000 };
    Info w;
    if (!info || info->size != sizeof *info) return fail(87);
    if (!GetWindowInfo(h, &w)) return 0;
    *info = (TitleBarInfo){.size = sizeof *info};
    int caption = (w.style & 0xc00000) == 0xc00000;
    __builtin_memcpy(info->bar, w.window, sizeof info->bar);
    info->bar[3] = caption ? w.client[1] : w.window[1];
    int system = caption && (w.style & 0x80000), sizes = system && (w.style & 0x30000);
    info->state[0] = FOCUSABLE | (caption ? 0 : INVISIBLE);
    info->state[2] = !sizes ? INVISIBLE : w.style & 0x20000 ? 0 : UNAVAILABLE;
    info->state[3] = !sizes ? INVISIBLE : w.style & 0x10000 ? 0 : UNAVAILABLE;
    info->state[4] = system && (w.extended & 0x400) ? 0 : INVISIBLE;
    info->state[5] = system ? 0 : INVISIBLE;
    return 1;
}

// The compositor has no attention state for a title bar. The documented
// result is the caption state before the call.
int wxe_own_window(u32);
int __stdcall ShowWindow(u32, int);
typedef struct { u32 size, window, flags, count, timeout; } FlashInfo;
int WIN(FlashWindowEx, 4) FlashWindowEx(const FlashInfo *info) {
    if (!info || info->size != sizeof *info) return fail(87);
    return wxe_own_window(info->window) ? GetActiveWindow() == info->window : fail(1400);
}
int WIN(OpenIcon, 4) OpenIcon(u32 h) { return wxe_own_window(h) ? (ShowWindow(h, 9), 1) : fail(1400); }
int WIN(FlashWindow, 8) FlashWindow(u32 h, int invert) {
    (void)invert;
    const FlashInfo once = {.size = sizeof once, .window = h, .count = 1};
    return FlashWindowEx(&once);
}

// Keys that work in every program belong to the desktop.
int WIN(RegisterHotKey, 16) RegisterHotKey(u32 h, int id, u32 modifiers, u32 key) {
    return (void)h, (void)id, (void)modifiers, (void)key, fail(1409); // taken by another program
}
int WIN(UnregisterHotKey, 8) UnregisterHotKey(u32 h, int id) { return (void)h, (void)id, fail(1419); }
u32 __stdcall GetKeyboardLayout(u32);
// The desktop chooses the layout, a program gets the active one.
u32 WIN(LoadKeyboardLayoutA, 8) LoadKeyboardLayoutA(const char *name, u32 flags) {
    return (void)flags, name ? GetKeyboardLayout(0) : (u32)fail(87);
}
