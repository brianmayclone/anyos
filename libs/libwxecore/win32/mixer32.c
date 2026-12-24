// SPDX-License-Identifier: MIT
// WinMM mixer API for PE32. The volume of the computer belongs to the user,
// so programs see no mixer device, as on a computer without one.
#include "runtime.h"
enum { BAD_DEVICE = 2, BAD_HANDLE = 5, NO_DRIVER = 6 };
u32 WIN(mixerGetNumDevs, 0) mixerGetNumDevs(void) { return 0; }
u32 WIN(mixerOpen, 20) mixerOpen(u32 *mixer, u32 id, u32 callback, u32 instance, u32 flags) {
    (void)id, (void)callback, (void)instance, (void)flags;
    if (mixer) *mixer = 0;
    return NO_DRIVER;
}
u32 WIN(mixerClose, 4) mixerClose(u32 mixer) { return (void)mixer, BAD_HANDLE; }
u32 WIN(mixerGetDevCapsA, 12) mixerGetDevCapsA(u32 id, void *caps, u32 bytes) {
    return (void)id, (void)caps, (void)bytes, BAD_DEVICE;
}
u32 WIN(mixerGetDevCapsW, 12) mixerGetDevCapsW(u32 id, void *caps, u32 bytes) { return mixerGetDevCapsA(id, caps, bytes); }
#define NONE(name) \
    u32 WIN(name, 12) name(u32 mixer, void *data, u32 flags) { return (void)mixer, (void)data, (void)flags, BAD_HANDLE; }
NONE(mixerGetID)
NONE(mixerGetLineInfoA)
NONE(mixerGetLineInfoW)
NONE(mixerGetLineControlsA)
NONE(mixerGetLineControlsW)
NONE(mixerGetControlDetailsA)
NONE(mixerGetControlDetailsW)
NONE(mixerSetControlDetails)
