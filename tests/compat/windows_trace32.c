// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t u32;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(u32);
API int SetEnvironmentVariableW(const uint16_t *, const uint16_t *);
API int CompareStringA(u32, u32, const char *, int, const char *, int);
API int lstrcmpiW(const uint16_t *, const uint16_t *);
API int lstrcmpiA(const char *, const char *);
API int lstrcmpA(const char *, const char *);
#include "windows_events.h"

typedef u32 (__stdcall *Control)(u32, void *, u32 *, void *);
typedef struct { const u32 *id; uintptr_t handle; } Class;
API u32 RegisterTraceGuidsW(Control, void *, const u32 *, u32, Class *, const uint16_t *, const uint16_t *, uint64_t *);
API u32 RegisterTraceGuidsA(Control, void *, const u32 *, u32, Class *, const char *, const char *, uint64_t *);
API u32 UnregisterTraceGuids(uint64_t);
static u32 __stdcall control(u32 request, void *ctx, u32 *bytes, void *data) {
    (void)request;
    (void)bytes;
    (void)data;
    ++*(u32 *)ctx;
    return 0;
}
void mainCRTStartup(void) {
    static const u32 provider[] = {1, 2, 3, 4}, first[] = {5, 6, 7, 8}, second[] = {9, 10, 11, 12};
    Class classes[] = {{first, 0}, {second, 0}};
    uint64_t h, other;
    u32 calls = 0;
    if (CompareStringA(0x400, 1, "read", 3, "REA", -1) != 2 ||
        lstrcmpiW(L"ÄBC", L"äbc") || lstrcmpiA("item", "ITEM") ||
        lstrcmpA("ITEM", "item") == 0 || lstrcmpA("x", "z") >= 0 ||
        lstrcmpiA("beta", "alpha") <= 0)
        ExitProcess(5);
    if (!event_test())
        ExitProcess(1);
    if (RegisterTraceGuidsA(0, &calls, provider, 0, 0, 0, 0, &h) != 87 ||
        RegisterTraceGuidsW(control, &calls, provider, 2, 0, 0, 0, &h) != 87)
        ExitProcess(2);
    if (RegisterTraceGuidsW(control, &calls, provider, 2, classes, 0, 0, &h) || !h ||
        !classes[0].handle || !classes[1].handle || classes[0].handle == classes[1].handle ||
        EventUnregister(h) != 87 || UnregisterTraceGuids(h))
        ExitProcess(3);
    if (RegisterTraceGuidsA(control, &calls, provider, 0, 0, 0, 0, &other) || other == h ||
        UnregisterTraceGuids(h) != 87 || UnregisterTraceGuids(other) || calls)
        ExitProcess(4);
    ExitProcess(0);
}
