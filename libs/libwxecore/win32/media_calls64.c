// SPDX-License-Identifier: MIT
// PE32+: sound recording and the media control strings of winmm. No device
// for either is offered, see media32.c for PE32.
#include "calls64.h"
enum { BAD_DEVICE = 2, BAD_HANDLE = 5, NOT_INSTALLED = 306, NO_OPEN = 259 };
EXPORT u32 waveInGetNumDevs(void) { return 0; }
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
