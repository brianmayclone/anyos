// SPDX-License-Identifier: MIT
// PE32+ window functions around touch input, injected input and the input
// method. There is no touch digitizer and no composition window.
#include "dispatcher.h"
#define EXPORT __declspec(dllexport)
DISPATCH_IMPORT int IsWindow(uintptr_t);
int EnumDisplaySettingsW(const u16 *, u32, void *);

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

EXPORT int ImmAssociateContextEx(uintptr_t window, uintptr_t context, u32 flags) {
    return (void)context, IsWindow(window) && !(flags & ~0x31u);
}
EXPORT int ImmGetCompositionStringW(uintptr_t context, u32 kind, void *out, u32 bytes) {
    return (void)context, (void)kind, (void)out, (void)bytes, 0;
}

typedef struct { u32 flags; int enable; uintptr_t region; int maximized; } BlurBehind;
EXPORT u32 DwmEnableBlurBehindWindow(uintptr_t window, const BlurBehind *blur) {
    return !blur ? 0x80070057u : !IsWindow(window) ? 0x80070006u : 0;
}

// Programs share the desktop, so its mode stays as it is. Asking for the
// current mode or for the default one succeeds.
typedef struct { u16 name[32], version, driver, size, extra; u32 fields, rest[24], width, height, more[10]; } Mode;
_Static_assert(sizeof(Mode) == 220 && offsetof(Mode, width) == 172, "DEVMODEW");
EXPORT int ChangeDisplaySettingsExW(const u16 *device, const Mode *mode, uintptr_t window, u32 flags, void *data) {
    (void)window, (void)flags, (void)data;
    Mode now = {.size = sizeof now};
    if (!mode) return 0;
    if (!EnumDisplaySettingsW(device, UINT32_MAX, &now)) return -5; // DISP_CHANGE_BADPARAM
    int same = (!(mode->fields & 0x80000) || mode->width == now.width) &&
               (!(mode->fields & 0x100000) || mode->height == now.height);
    return same ? 0 : -2; // DISP_CHANGE_BADMODE
}
EXPORT int ChangeDisplaySettingsW(const Mode *mode, u32 flags) {
    return ChangeDisplaySettingsExW(NULL, mode, 0, flags, NULL);
}
