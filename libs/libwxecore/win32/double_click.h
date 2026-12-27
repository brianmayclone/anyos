// SPDX-License-Identifier: MIT
// WM_xBUTTONDBLCLK: the second press of a button at the same place of a
// window, if the class of the window has CS_DBLCLKS. Included by messages.c.
// Raw input and DirectInput keep seeing a press.
#pragma once
u32 WIN(GetClassLongW, 8) GetClassLongW(uintptr_t, int);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);

// `point` is on the screen. Not called with the queue lock held.
static int second_click(uintptr_t h, u32 msg, const int *point) {
    enum { CLASS_STYLE = -26, DOUBLE_CLICKS = 8, NEAR = 2, INTERVAL = 400 }; // as GetDoubleClickTime
    static struct { uintptr_t h; u32 msg, ticks; int x, y; } last;
    if (msg != 0x201 && msg != 0x204 && msg != 0x207 && msg != 0x20b) return 0;
    const u32 now = GetTickCount();
    enter();
    int twice = last.h == h && last.msg == msg && now - last.ticks <= INTERVAL &&
                (u32)(point[0] - last.x + NEAR) <= 2 * NEAR && (u32)(point[1] - last.y + NEAR) <= 2 * NEAR;
    leave();
    if (twice) {
        const u32 error = GetLastError();
        twice = (GetClassLongW(h, CLASS_STYLE) & DOUBLE_CLICKS) != 0;
        SetLastError(error);
    }
    // A third press starts over.
    enter();
    last.h = twice ? 0 : h;
    last.msg = msg, last.ticks = now, last.x = point[0], last.y = point[1];
    leave();
    return twice;
}
