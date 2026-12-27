// SPDX-License-Identifier: MIT
// The coordinates of WINDOWPLACEMENT. A window with a place of its own counts
// from the corner of the work area, below the menu bar of the desktop, unless
// it is a tool window. A child counts from the client area of its parent.
#ifndef WXE_PLACEMENT_H
#define WXE_PLACEMENT_H
#ifdef _M_IX86
#define PLACEMENT_CALL __stdcall
typedef u32 PlacedWindow;
extern u32 __stdcall GetWindowLongW(u32, int);
#define placement_long GetWindowLongW
#else
#define PLACEMENT_CALL
typedef uintptr_t PlacedWindow;
extern uintptr_t GetWindowLongPtrW(uintptr_t, int);
#define placement_long GetWindowLongPtrW
#endif
extern int PLACEMENT_CALL SystemParametersInfoW(u32, u32, u32 *, u32);
extern PlacedWindow PLACEMENT_CALL GetParent(PlacedWindow);
extern int PLACEMENT_CALL ScreenToClient(PlacedWindow, void *);

// Where the coordinates of `h` start on the screen. SetWindowPos takes those
// of a child as they are.
static void placement_origin(PlacedWindow h, int *at, int child_too) {
    u32 work[4];
    at[0] = at[1] = 0;
    if (placement_long(h, -16) & 0x40000000) {
        if (!child_too || !ScreenToClient(GetParent(h), at)) return;
        at[0] = -at[0];
        at[1] = -at[1];
    } else if (!(placement_long(h, -20) & 0x80) && SystemParametersInfoW(0x30, 0, work, 0)) {
        at[0] = (int)work[0];
        at[1] = (int)work[1];
    }
}
static void placement_from_screen(PlacedWindow h, int *r) {
    int at[2];
    placement_origin(h, at, 1);
    for (int i = 0; i < 4; ++i) r[i] -= at[i & 1];
}
static void placement_to_screen(PlacedWindow h, int *point) {
    int at[2];
    placement_origin(h, at, 0);
    point[0] += at[0];
    point[1] += at[1];
}
#endif
