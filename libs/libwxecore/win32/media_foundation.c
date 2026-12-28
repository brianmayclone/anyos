// SPDX-License-Identifier: MIT
// MFPlat.dll, MFReadWrite.dll and MFPlay.dll for PE32 and PE32+. WXE has no Media Foundation. Programs that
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
int WIN(MFCreateMediaType, 4) MFCreateMediaType(void **out) { return MFCreateAttributes(out, 0); }

// ---- MFReadWrite.dll and MFPlay.dll
int WIN(MFCreateSourceReaderFromURL, 12) MFCreateSourceReaderFromURL(const u16 *url, void *attributes, void **out) {
    (void)url, (void)attributes;
    return MFCreateAttributes(out, 0);
}
int WIN(MFPCreateMediaPlayer, 24)
MFPCreateMediaPlayer(const u16 *url, int start, u32 options, void *callback, uintptr_t window, void **out) {
    (void)url, (void)start, (void)options, (void)callback, (void)window;
    if (out) *out = NULL; // may be left out
    return (int)0x80004001;
}
