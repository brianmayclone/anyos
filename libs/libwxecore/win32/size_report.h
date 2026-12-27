// SPDX-License-Identifier: MIT
// WM_SIZE of top-level windows, included by messages.c. DefWindowProc sends
// it for WM_WINDOWPOSCHANGED before SetWindowPos returns, also to a hidden
// window. The desktop reports the same change later. size_reported drops that
// report when the program has heard of the present size already.
#pragma once
#ifdef _M_X64
typedef Window64 SizedWindow;
#define SIZED(h) binding(h)
#else
typedef Owner SizedWindow;
#define SIZED(h) find_window(h)
#endif
// Returns 0 when this is no news. State: 0 restored, 1 minimized, 2 maximized.
static int note_size(uintptr_t h, u32 state, u32 size) {
    enter();
    SizedWindow *b = h ? SIZED(h) : NULL;
    int news = b && (!b->size_known || b->size_state != state || b->size_sent != size);
    if (news) b->size_known = 1, b->size_state = state, b->size_sent = size;
    leave();
    return news;
}
static int present_size(uintptr_t h, u32 *size) {
    int bounds[4];
    if (!GetClientRect(h, bounds)) return 0;
    *size = (u16)bounds[2] | (u32)(u16)bounds[3] << 16;
    return 1;
}
// Whether to send WM_SIZE with *state and *size.
static int size_changed(uintptr_t h, u32 *state, u32 *size) {
    if (IsIconic(h) || !present_size(h, size)) return 0;
    *state = IsZoomed(h) ? 2 : 0;
    return note_size(h, *state, *size);
}
static int size_reported(uintptr_t h, u32 state, u32 size) {
    u32 now;
    if (state != 1 && present_size(h, &now)) {
        enter();
        SizedWindow *b = h ? SIZED(h) : NULL;
        int heard = b && b->size_known && b->size_state == state && b->size_sent == now;
        leave();
        if (heard) return 1;
    }
    note_size(h, state, size);
    return 0;
}
#undef SIZED
