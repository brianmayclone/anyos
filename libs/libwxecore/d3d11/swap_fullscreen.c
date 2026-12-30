// SPDX-License-Identifier: MIT
// Full screen is a window without a frame that covers the monitor, in the
// display mode of the program. The kernel stretches that mode, and a frame of
// another size is stretched over the window, so no mode of the monitor changes.
#include "swap_fullscreen.h"
#include "output.h"

typedef struct { int left, top, right, bottom; } Area;
typedef struct { unsigned size; Area monitor, work; unsigned flags; } Monitor;
// DEVMODEW up to the frequency.
typedef struct {
    uint16_t device[32], version, driver, size, extra;
    unsigned fields, unused[23], bits, width, height, flags, frequency;
} Mode;
_Static_assert(offsetof(Mode,width) == 172, "DEVMODEW");

int ChangeDisplaySettingsW(const Mode *, unsigned);
uintptr_t MonitorFromWindow(uintptr_t, unsigned);
int GetMonitorInfoW(uintptr_t, Monitor *);
int WxeWindowRect(uintptr_t, Area *);
int IsWindow(uintptr_t);
int SetWindowPos(uintptr_t, uintptr_t, int, int, int, int, unsigned);
intptr_t GetWindowLongPtrW(uintptr_t, int);
intptr_t SetWindowLongPtrW(uintptr_t, int, intptr_t);
int AdjustWindowRectEx(int *, unsigned, int, unsigned);

enum { STYLE = -16, EX_STYLE = -20, FRAME = 0xcf0000, EX_FRAME = 0x300, CHILD = 0x40000000 };
enum { NO_MOVE = 2, KEEP_ORDER = 4, NO_ACTIVATE = 0x10, FRAME_CHANGED = 0x20, SHOW = 0x40 };
enum { NOT_AVAILABLE = 0x887a0022, CHANGE_IN_PROGRESS = 0x087a0008 };

// A size that is not offered keeps the mode, and the frame is stretched.
static void select_mode(unsigned w, unsigned h) {
    const Mode mode = {.size = 220, .fields = 0x180000, .width = w, .height = h};
    if (w && h) ChangeDisplaySettingsW(&mode,0);
}
static int cover(uintptr_t window) {
    Monitor m = {.size = sizeof m};
    if (!GetMonitorInfoW(MonitorFromWindow(window,2),&m)) return 0;
    return SetWindowPos(window,0,m.monitor.left,m.monitor.top,m.monitor.right - m.monitor.left,
                        m.monitor.bottom - m.monitor.top,FRAME_CHANGED | SHOW);
}
static int enter(Swap *s) {
    const uintptr_t window = s->desc.window;
    Area at;
    if (!WxeWindowRect(window,&at)) return 0;
    s->placed[0] = at.left;
    s->placed[1] = at.top;
    s->placed[2] = at.right - at.left;
    s->placed[3] = at.bottom - at.top;
    s->style = (unsigned)GetWindowLongPtrW(window,STYLE);
    s->ex_style = (unsigned)GetWindowLongPtrW(window,EX_STYLE);
    select_mode(s->desc.width,s->desc.height);
    s->full = 1;
    SetWindowLongPtrW(window,STYLE,s->style & ~FRAME);
    SetWindowLongPtrW(window,EX_STYLE,s->ex_style & ~EX_FRAME);
    return cover(window);
}
static void leave(Swap *s) {
    const uintptr_t window = s->desc.window;
    ChangeDisplaySettingsW(NULL,0);
    s->full = 0;
    if (!IsWindow(window)) return;
    // A style that the program has set in the meantime stays.
    if ((unsigned)GetWindowLongPtrW(window,STYLE) % 0x10000000 == (s->style & ~FRAME) % 0x10000000)
        SetWindowLongPtrW(window,STYLE,(GetWindowLongPtrW(window,STYLE) & 0xf0000000) | (s->style & 0x0fffffff));
    if ((unsigned)GetWindowLongPtrW(window,EX_STYLE) == (s->ex_style & ~EX_FRAME))
        SetWindowLongPtrW(window,EX_STYLE,s->ex_style);
    SetWindowPos(window,0,s->placed[0],s->placed[1],s->placed[2],s->placed[3],KEEP_ORDER | NO_ACTIVATE | FRAME_CHANGED);
}
// The window procedure runs in here and may resize the buffers, so the chain
// itself is not busy. A second change from in there has to wait.
Hr swap_set_fullscreen(Swap *s, int on, void *output) {
    if (!on && output) return INVALID_CALL;
    if (!s->desc.window) return on ? NOT_AVAILABLE : 0;
    if (__atomic_test_and_set(&s->switching,__ATOMIC_ACQUIRE)) return CHANGE_IN_PROGRESS;
    Hr hr = 0;
    if (on && !s->full) {
        if (!IsWindow(s->desc.window) || GetWindowLongPtrW(s->desc.window,STYLE) & CHILD) hr = NOT_AVAILABLE;
        else if (!enter(s)) {
            if (s->full) leave(s);
            hr = NOT_AVAILABLE;
        }
    } else if (!on && s->full) leave(s);
    s->desc.windowed = !s->full;
    __atomic_clear(&s->switching,__ATOMIC_RELEASE);
    return hr;
}
Hr swap_fullscreen(Swap *s, int *out, void **output) {
    if (out) *out = s->full;
    if (output) *output = NULL;
    return output && s->full ? dx_output(output) : 0;
}
Hr swap_fullscreen_desc(Swap *s, FullscreenDesc *out) {
    if (!out || !s->desc.window) return INVALID_CALL;
    *out = (FullscreenDesc){s->desc.numerator,s->desc.denominator,s->desc.scan,s->desc.scaling,!s->full};
    return 0;
}
// In a window the client area gets the size, in full screen the display mode.
Hr swap_resize_target(Swap *s, const ModeDesc *mode) {
    const uintptr_t window = s->desc.window;
    if (!mode || !window) return INVALID_CALL;
    if (!mode->width || !mode->height) return 0;
    if (mode->width > 0x7fff || mode->height > 0x7fff) return INVALID_CALL;
    if (__atomic_test_and_set(&s->switching,__ATOMIC_ACQUIRE)) return CHANGE_IN_PROGRESS;
    int ok;
    if (s->full) {
        select_mode(mode->width,mode->height);
        ok = cover(window);
    } else {
        int r[4] = {0,0,(int)mode->width,(int)mode->height};
        ok = AdjustWindowRectEx(r,(unsigned)GetWindowLongPtrW(window,STYLE),0,(unsigned)GetWindowLongPtrW(window,EX_STYLE)) &&
             SetWindowPos(window,0,0,0,r[2] - r[0],r[3] - r[1],NO_MOVE | KEEP_ORDER | NO_ACTIVATE);
    }
    __atomic_clear(&s->switching,__ATOMIC_RELEASE);
    return ok ? 0 : INVALID_CALL;
}
void swap_leave_screen(Swap *s) {
    if (s->full) leave(s);
}
