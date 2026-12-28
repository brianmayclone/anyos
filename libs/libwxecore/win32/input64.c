// SPDX-License-Identifier: MIT
// PE32+ window functions around touch input, injected input and the input
// method. There is no touch digitizer and no composition window.
#include "dispatcher.h"
#define EXPORT __declspec(dllexport)
DISPATCH_IMPORT int IsWindow(uintptr_t);

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
EXPORT int RegisterTouchWindow(uintptr_t window, u32 flags) {
    return !IsWindow(window) ? fail(1400) : flags & ~3u ? fail(87) : 1;
}
EXPORT int UnregisterTouchWindow(uintptr_t window) { return IsWindow(window) ? 1 : fail(1400); }
EXPORT int GetTouchInputInfo(uintptr_t input, u32 count, void *out, int size) {
    return (void)input, (void)count, (void)out, (void)size, fail(6);
}
EXPORT int CloseTouchInputHandle(uintptr_t input) { return (void)input, fail(6); }

// Programs do not type into the desktop. Windows also reports blocked input
// by a count of zero.
EXPORT u32 SendInput(u32 count, const void *events, int size) {
    return !count || !events || size != 40 ? fail(87) : fail(5);
}

EXPORT void mouse_event(u32 flags, u32 x, u32 y, u32 data, uintptr_t extra) { (void)flags, (void)x, (void)y, (void)data, (void)extra; }

typedef struct { u32 flags; int enable; uintptr_t region; int maximized; } BlurBehind;
EXPORT u32 DwmEnableBlurBehindWindow(uintptr_t window, const BlurBehind *blur) {
    return !blur ? 0x80070057u : !IsWindow(window) ? 0x80070006u : 0;
}
