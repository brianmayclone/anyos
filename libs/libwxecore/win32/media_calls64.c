// SPDX-License-Identifier: MIT
// PE32+: WinMM queries for absent recording, joystick and media devices.
// See media32.c for the corresponding PE32 entry points.
#include "calls64.h"
enum { BAD_DEVICE = 2, BAD_HANDLE = 5, NOT_INSTALLED = 306, NO_OPEN = 259 };
EXPORT u32 waveInGetNumDevs(void) { return 0; }
#define NO_CAPS(name, error) \
    EXPORT u32 name(uintptr_t id, void *caps, u32 bytes) { return (void)id, (void)caps, (void)bytes, error; }
NO_CAPS(waveInGetDevCapsA, BAD_DEVICE)
NO_CAPS(waveInGetDevCapsW, BAD_DEVICE)
EXPORT u32 waveInOpen(Handle *out, u32 id, const void *form, uintptr_t callback, uintptr_t own, u32 flags) {
    (void)id, (void)form, (void)callback, (void)own, (void)flags;
    if (out) *out = 0;
    return BAD_DEVICE;
}
#define NO_WAVE(name) \
    EXPORT u32 name(Handle wave) { return (void)wave, BAD_HANDLE; }
NO_WAVE(waveInClose)
NO_WAVE(waveInStart)
NO_WAVE(waveInStop)
NO_WAVE(waveInReset)
#define NO_BUFFER(name) \
    EXPORT u32 name(Handle wave, void *buffer, u32 bytes) { return (void)wave, (void)buffer, (void)bytes, BAD_HANDLE; }
NO_BUFFER(waveInPrepareHeader)
NO_BUFFER(waveInUnprepareHeader)
NO_BUFFER(waveInAddBuffer)
NO_BUFFER(waveInGetPosition)
EXPORT u32 waveInMessage(Handle wave, u32 message, uintptr_t a, uintptr_t b) {
    return (void)wave, (void)message, (void)a, (void)b, BAD_HANDLE;
}

// WinMM counts addressable slots. A valid slot can still be unplugged.
enum { JOYSTICKS = 16, JOY_PARAMETER = 165, UNPLUGGED = 167 };
EXPORT u32 joyGetNumDevs(void) { return JOYSTICKS; }
NO_CAPS(joyGetDevCapsA, JOY_PARAMETER)
NO_CAPS(joyGetDevCapsW, JOY_PARAMETER)
EXPORT u32 joyGetPos(u32 id, void *state) {
    return id < JOYSTICKS && state ? UNPLUGGED : JOY_PARAMETER;
}
EXPORT u32 joyGetPosEx(u32 id, const u32 *state) {
    // JOYINFOEX has thirteen DWORDs on both architectures. Read only dwSize.
    enum { INVALID_PARAM = 11, JOYINFOEX_BYTES = 13 * sizeof(u32) };
    if (id >= JOYSTICKS || !state) return JOY_PARAMETER;
    if (*state != JOYINFOEX_BYTES) return INVALID_PARAM;
    return UNPLUGGED;
}

EXPORT u32 mciSendStringW(const u16 *command, u16 *answer, u32 units, Handle window) {
    (void)command, (void)window;
    if (answer && units) *answer = 0;
    return NOT_INSTALLED;
}
EXPORT int mciGetErrorStringW(u32 error, u16 *out, u32 units) {
    static const u16 text[] = L"The device is not installed.";
    if (!out || !units || (error & 0xffff) != NOT_INSTALLED) return 0;
    u32 n = 0;
    while (text[n] && n + 1 < units) out[n] = text[n], ++n;
    out[n] = 0;
    return 1;
}
typedef struct { u32 flags, id; void *proc; u32 result; } MediaInfo; // the head of MMIOINFO
EXPORT Handle mmioOpenW(const u16 *name, MediaInfo *info, u32 flags) {
    (void)name, (void)flags;
    if (info) info->result = NO_OPEN;
    return 0;
}
EXPORT u32 mmioClose(Handle file, u32 flags) { return (void)file, (void)flags, BAD_HANDLE; }
EXPORT u32 mmioDescend(Handle file, void *chunk, const void *parent, u32 flags) {
    return (void)file, (void)chunk, (void)parent, (void)flags, BAD_HANDLE;
}
