// SPDX-License-Identifier: MIT
// PE32: the queries of devices WXE does not provide: waveform capture, MCI, ACM
// conversion, power schemes and counters. They report "no such device" so that
// programs use their fallback.
#include "runtime.h"

enum { BAD_DEVICE = 2, BAD_HANDLE = 5, NO_DRIVER = 6 };
u32 WIN(waveInGetNumDevs, 0) waveInGetNumDevs(void) { return 0; }
#define NO_CAPS(name) u32 WIN(name, 12) name(u32 id, void *caps, u32 n) { return (void)id, (void)caps, (void)n, BAD_DEVICE; }
NO_CAPS(waveInGetDevCapsA)
NO_CAPS(waveInGetDevCapsW)
u32 WIN(waveInOpen, 24) waveInOpen(u32 *out, u32 id, const void *f, u32 callback, u32 instance, u32 flags) {
    (void)id; (void)f; (void)callback; (void)instance; (void)flags;
    if (out) *out = 0;
    return BAD_DEVICE;
}
#define NO_WAVE(name) u32 WIN(name, 4) name(u32 h) { return (void)h, BAD_HANDLE; }
NO_WAVE(waveInClose)
NO_WAVE(waveInStart)
NO_WAVE(waveInStop)
NO_WAVE(waveInReset)
#define NO_BUFFER(name) u32 WIN(name, 12) name(u32 h, void *b, u32 n) { return (void)h, (void)b, (void)n, BAD_HANDLE; }
NO_BUFFER(waveInPrepareHeader)
NO_BUFFER(waveInUnprepareHeader)
NO_BUFFER(waveInAddBuffer)
#define NO_MCI(name) u32 WIN(name, 16) name(u32 id, u32 msg, u32 flags, void *p) { return (void)id, (void)msg, (void)flags, (void)p, 266; }
NO_MCI(mciSendCommandA) // MCIERR_CANNOT_LOAD_DRIVER
NO_MCI(mciSendCommandW)

// Audio Compression Manager without an installed codec.
u32 WIN(acmFormatSuggest, 20) acmFormatSuggest(u32 driver, void *in, void *out, u32 n, u32 flags) {
    return (void)driver, (void)in, (void)out, (void)n, (void)flags, NO_DRIVER;
}
u32 WIN(acmStreamOpen, 32) acmStreamOpen(u32 *out, u32 driver, void *from, void *to, void *filter, u32 callback, u32 user, u32 flags) {
    (void)driver; (void)from; (void)to; (void)filter; (void)callback; (void)user; (void)flags;
    if (out) *out = 0;
    return 512; // ACMERR_NOTPOSSIBLE
}
u32 WIN(acmStreamSize, 16) acmStreamSize(u32 h, u32 in, u32 *out, u32 flags) {
    return (void)h, (void)in, (void)out, (void)flags, BAD_HANDLE;
}
NO_BUFFER(acmStreamPrepareHeader)
NO_BUFFER(acmStreamUnprepareHeader)
NO_BUFFER(acmStreamConvert)

static int unsupported(void) {
    SetLastError(50);
    return 0;
}
u32 WIN(CallNtPowerInformation, 20) CallNtPowerInformation(u32 level, void *in, u32 in_size, void *out, u32 out_size) {
    return wxe_call8(0x30f, level, U(in), in_size, U(out), out_size, 0, 0, 0);
}
#include "power_caps.h"
int WIN(GetActivePwrScheme, 4) GetActivePwrScheme(u32 *id) { return (void)id, unsupported(); }
int WIN(SetActivePwrScheme, 12) SetActivePwrScheme(u32 id, void *global, void *policy) {
    return (void)id, (void)global, (void)policy, unsupported();
}
int WIN(ReadProcessorPwrScheme, 8) ReadProcessorPwrScheme(u32 id, void *policy) { return (void)id, (void)policy, unsupported(); }
int WIN(WriteProcessorPwrScheme, 8) WriteProcessorPwrScheme(u32 id, void *policy) { return (void)id, (void)policy, unsupported(); }

enum { NO_COUNTERS = 0xc0000bb8u, BAD_QUERY = 0xc0000bbcu }; // PDH_CSTATUS_NO_OBJECT, PDH_INVALID_HANDLE
u32 WIN(PdhOpenQueryA, 12) PdhOpenQueryA(const char *source, u32 user, u32 *out) {
    (void)source; (void)user;
    if (out) *out = 0;
    return NO_COUNTERS;
}
u32 WIN(PdhAddCounterA, 16) PdhAddCounterA(u32 query, const char *path, u32 user, u32 *out) {
    (void)query; (void)path; (void)user;
    if (out) *out = 0;
    return BAD_QUERY;
}
u32 WIN(PdhCollectQueryData, 4) PdhCollectQueryData(u32 query) { return (void)query, BAD_QUERY; }
u32 WIN(PdhCloseQuery, 4) PdhCloseQuery(u32 query) { return (void)query, BAD_QUERY; }
u32 WIN(PdhGetFormattedCounterValue, 16) PdhGetFormattedCounterValue(u32 counter, u32 format, u32 *type, void *value) {
    return (void)counter, (void)format, (void)type, (void)value, BAD_QUERY;
}
u32 WIN(InternetSetStatusCallback, 8) InternetSetStatusCallback(u32 h, void *routine) {
    (void)h; (void)routine;
    unsupported();
    return UINT32_MAX; // INTERNET_INVALID_STATUS_CALLBACK
}
u32 WIN(GetInterfaceInfo, 8) GetInterfaceInfo(void *out, u32 *bytes) { return (void)out, (void)bytes, 232; } // ERROR_NO_DATA
u32 WIN(GetIfEntry, 4) GetIfEntry(void *row) { return row ? 50 : 87; }
