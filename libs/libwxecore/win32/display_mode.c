// SPDX-License-Identifier: MIT
// ChangeDisplaySettings for PE32 and PE32+. A mode belongs to the program that
// selects it. The kernel stretches it over the monitor and takes it back at
// the end of the program.
#include "dispatcher.h"
#ifdef _M_IX86
#define API __stdcall
static u32 display_caps(u32 cap, u32 value) { return wxe_call(0x144, cap, value, 0, 0); }
#else
#define API
DISPATCH_IMPORT int WxeGetDisplayCaps(int, ...);
static u32 display_caps(u32 cap, u32 value) { return (u32)WxeGetDisplayCaps((int)cap, value); }
#endif

enum { CAP_WIDTH = 8, CAP_HEIGHT = 10, CAP_FREQUENCY = 116, CAP_MODE = 0x10000, CAP_SET_MODE = 0x10001 };
enum { CHANGED = 0, FAILED = -1, BAD_MODE = -2, BAD_FLAGS = -4, BAD_DEVICE = -5 };
enum { TEST_ONLY = 2, KNOWN_FLAGS = 0x5000001f };
enum { HAS_BITS = 0x40000, HAS_WIDTH = 0x80000, HAS_HEIGHT = 0x100000, HAS_FREQUENCY = 0x400000 };

// The part of DEVMODE that a display uses, up to the frequency.
typedef struct {
    u16 device[32], version, driver, size, extra;
    u32 fields, unused[23], bits, width, height, flags, frequency;
} ModeW;
typedef struct {
    char device[32];
    u16 version, driver, size, extra;
    u32 fields, unused[15], bits, width, height, flags, frequency;
} ModeA;
_Static_assert(offsetof(ModeW, bits) == 168 && offsetof(ModeW, frequency) == 184, "DEVMODEW");
_Static_assert(offsetof(ModeA, bits) == 104 && offsetof(ModeA, frequency) == 120, "DEVMODEA");

typedef struct { u32 fields, bits, width, height, frequency; } Wanted;

// A field that is not given keeps its value.
static int change(const Wanted *mode, u32 flags) {
    if (flags & ~(u32)KNOWN_FLAGS) return BAD_FLAGS;
    u32 wanted = 0; // the mode of the desktop
    if (mode && mode->fields & (HAS_BITS | HAS_WIDTH | HAS_HEIGHT)) {
        const u32 w = mode->fields & HAS_WIDTH ? mode->width : display_caps(CAP_WIDTH, 0);
        const u32 h = mode->fields & HAS_HEIGHT ? mode->height : display_caps(CAP_HEIGHT, 0);
        u32 hz = display_caps(CAP_FREQUENCY, 0);
        if (hz < 2) hz = 60;
        if (mode->fields & HAS_BITS && mode->bits != 32) return BAD_MODE;
        if (!w || !h || w > 0xffff || h > 0xffff) return BAD_MODE;
        if (mode->fields & HAS_FREQUENCY && mode->frequency > 1 && mode->frequency != hz) return BAD_MODE;
        wanted = w | h << 16;
        u32 offered = 0;
        for (u32 i = 0; offered != wanted; ++i)
            if (!(offered = display_caps(CAP_MODE, i))) return BAD_MODE;
    }
    if (flags & TEST_ONLY) return CHANGED;
    return display_caps(CAP_SET_MODE, wanted) ? CHANGED : FAILED;
}
static int change_wide(const ModeW *m, u32 flags) {
    if (!m) return change(NULL, flags);
    return change(&(Wanted){m->fields, m->bits, m->width, m->height, m->frequency}, flags);
}
static int change_ansi(const ModeA *m, u32 flags) {
    if (!m) return change(NULL, flags);
    return change(&(Wanted){m->fields, m->bits, m->width, m->height, m->frequency}, flags);
}

int WIN(ChangeDisplaySettingsW, 8) API ChangeDisplaySettingsW(const ModeW *mode, u32 flags) { return change_wide(mode, flags); }
int WIN(ChangeDisplaySettingsA, 8) API ChangeDisplaySettingsA(const ModeA *mode, u32 flags) { return change_ansi(mode, flags); }

// There is one monitor, \\.\DISPLAY1. The window that a program names here is
// reserved, and a display driver takes no parameters.
static int first_display(char c, u32 i) {
    static const char name[] = "\\\\.\\DISPLAY1";
    return (c >= 'a' && c <= 'z' ? c - 32 : c) == name[i];
}
int WIN(ChangeDisplaySettingsExW, 20)
API ChangeDisplaySettingsExW(const u16 *device, const ModeW *mode, uintptr_t window, u32 flags, void *data) {
    (void)window, (void)data;
    for (u32 i = 0; device && i < 13; ++i)
        if (device[i] > 127 || !first_display((char)device[i], i)) return BAD_DEVICE;
    return change_wide(mode, flags);
}
int WIN(ChangeDisplaySettingsExA, 20)
API ChangeDisplaySettingsExA(const char *device, const ModeA *mode, uintptr_t window, u32 flags, void *data) {
    (void)window, (void)data;
    for (u32 i = 0; device && i < 13; ++i)
        if (!first_display(device[i], i)) return BAD_DEVICE;
    return change_ansi(mode, flags);
}
