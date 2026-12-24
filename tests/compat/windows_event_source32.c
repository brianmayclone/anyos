// SPDX-License-Identifier: MIT
// Classic Event Log sources share their lifetime across A and W entrypoints.
// A real Event Log endpoint is not yet provided by WXE.
#include <stdint.h>
#include <stddef.h>

typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API U RegisterEventSourceA(const char *, const char *);
API U RegisterEventSourceW(const W *, const W *);
API int ReportEventA(U, W, W, U, const void *, W, U, const char *const *, const void *);
API int ReportEventW(U, W, W, U, const void *, W, U, const W *const *, const void *);
API int DeregisterEventSource(U);
API void SetLastError(U);
API U GetLastError(void);
API __declspec(noreturn) void ExitProcess(U);

#define FAILS(call, expected, code) do { \
    SetLastError(UINT32_MAX); \
    if ((call) || GetLastError() != (expected)) ExitProcess(code); \
} while (0)

void mainCRTStartup(void) {
    FAILS(RegisterEventSourceA("remote", "Test"), 50, 10);
    FAILS(RegisterEventSourceW(L"remote", L"Test"), 50, 11);
    FAILS(RegisterEventSourceA(NULL, NULL), 87, 12);
    FAILS(RegisterEventSourceW(NULL, L""), 87, 13);
    FAILS(RegisterEventSourceA(NULL, ""), 87, 14);
    FAILS(RegisterEventSourceW(NULL, NULL), 87, 15);

    U a = RegisterEventSourceA(NULL, "WXE source \xce\xa9");
    U w = RegisterEventSourceW(L"", L"WXE source \u03a9");
    if (!a || !w || a == w) ExitProcess(16);
    const char *ascii[] = {"first", ""};
    const W *wide[] = {L"first", L""};
    const U data = 123;
    if (!ReportEventA(w, 4, 0, 1, NULL, 2, sizeof data, ascii, &data)) ExitProcess(20);
    if (!ReportEventW(a, 4, 0, 1, NULL, 2, sizeof data, wide, &data)) ExitProcess(21);
    if (!ReportEventA(a, 4, 0, 1, NULL, 0, 0, NULL, NULL)) ExitProcess(22);
    if (!ReportEventW(w, 4, 0, 1, NULL, 0, 0, NULL, NULL)) ExitProcess(23);
    FAILS(ReportEventA(w, 4, 0, 1, NULL, 1, 0, NULL, NULL), 87, 24);
    FAILS(ReportEventW(a, 4, 0, 1, NULL, 0, 1, NULL, NULL), 87, 25);
    FAILS(ReportEventA(a, 4, 0, 1, NULL, 0, 1, NULL, NULL), 87, 26);
    FAILS(ReportEventW(w, 4, 0, 1, NULL, 1, 0, NULL, NULL), 87, 27);

    if (!DeregisterEventSource(a)) ExitProcess(30);
    U next = RegisterEventSourceW(NULL, L"replacement");
    if (!next || next == a || next == w) ExitProcess(31);
    FAILS(DeregisterEventSource(a), 6, 32);
    FAILS(ReportEventW(a, 4, 0, 1, NULL, 0, 0, NULL, NULL), 6, 33);
    FAILS(ReportEventA(a, 4, 0, 1, NULL, 0, 0, NULL, NULL), 6, 34);
    if (!ReportEventA(next, 4, 0, 1, NULL, 0, 0, NULL, NULL)) ExitProcess(35);
    if (!ReportEventW(w, 4, 0, 1, NULL, 0, 0, NULL, NULL)) ExitProcess(36);
    if (!DeregisterEventSource(w) || !DeregisterEventSource(next)) ExitProcess(37);
    FAILS(ReportEventA(0, 4, 0, 1, NULL, 0, 0, NULL, NULL), 6, 38);
    FAILS(DeregisterEventSource(0), 6, 39);
    ExitProcess(0);
}
