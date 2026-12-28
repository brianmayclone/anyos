// SPDX-License-Identifier: MIT
// MFPlat.dll for PE32 and PE32+. WXE has no Media Foundation. Programs that
// import it start, and learn at the first call that they have to do without
// its cameras and videos.
#include "dispatcher.h"

int WIN(MFStartup, 8) MFStartup(u32 version, u32 flags) {
    (void)version, (void)flags;
    return (int)0x80004001; // E_NOTIMPL
}
int WIN(MFShutdown, 0) MFShutdown(void) { return 0; }
int WIN(MFCreateAttributes, 8) MFCreateAttributes(void **out, u32 slots) {
    (void)slots;
    if (!out) return (int)0x80004003; // E_POINTER
    *out = NULL;
    return (int)0x80004001;
}
