// SPDX-License-Identifier: MIT
// Audio Compression Manager (msacm32.dll) for PE32 and PE32+, without an
// installed codec. Sound libraries link to it for rare compressed WAVE files
// and decode everything else on their own.
#include "dispatcher.h"
#ifdef _M_IX86
#define API __stdcall
#else
#define API
#endif

enum { NO_ERROR = 0, BAD_HANDLE = 5, NO_DRIVER = 6, BAD_PARAMETER = 11, NOT_POSSIBLE = 512 };

// 4.0.0, as Windows says since XP.
u32 WIN(acmGetVersion, 0) API acmGetVersion(void) { return 0x04000000; }
// The routine is called once for every installed driver.
u32 WIN(acmDriverEnum, 12) API acmDriverEnum(const void *routine, uintptr_t instance, u32 flags) {
    (void)instance, (void)flags;
    return routine ? NO_ERROR : BAD_PARAMETER;
}
u32 WIN(acmFormatSuggest, 20) API acmFormatSuggest(uintptr_t driver, const void *from, void *to, u32 bytes, u32 flags) {
    (void)driver, (void)bytes, (void)flags;
    return from && to ? NO_DRIVER : BAD_PARAMETER;
}
u32 WIN(acmStreamOpen, 32) API acmStreamOpen(uintptr_t *out, uintptr_t driver, const void *from, const void *to, const void *filter,
                                             uintptr_t callback, uintptr_t instance, u32 flags) {
    (void)driver, (void)filter, (void)callback, (void)instance, (void)flags;
    if (out) *out = 0;
    return from && to ? NOT_POSSIBLE : BAD_PARAMETER;
}
// No stream exists, so every handle is a wrong one.
u32 WIN(acmStreamClose, 8) API acmStreamClose(uintptr_t stream, u32 flags) {
    return (void)stream, (void)flags, BAD_HANDLE;
}
u32 WIN(acmStreamReset, 8) API acmStreamReset(uintptr_t stream, u32 flags) {
    return (void)stream, (void)flags, BAD_HANDLE;
}
u32 WIN(acmStreamSize, 16) API acmStreamSize(uintptr_t stream, u32 bytes, u32 *out, u32 flags) {
    (void)stream, (void)bytes, (void)flags;
    if (out) *out = 0;
    return BAD_HANDLE;
}
#define HEADER_CALL(name) \
    u32 WIN(name, 12) API name(uintptr_t stream, void *header, u32 flags) { \
        return (void)stream, (void)header, (void)flags, BAD_HANDLE; \
    }
HEADER_CALL(acmStreamPrepareHeader)
HEADER_CALL(acmStreamUnprepareHeader)
HEADER_CALL(acmStreamConvert)
