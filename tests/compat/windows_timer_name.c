// SPDX-License-Identifier: MIT
// Waitable timers with a name: two handles and two processes share one, and it
// ends with the last handle. A second process sets the time the first waits
// for. Exit 0 or the failing line, 200 more if the second process fails.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
typedef uintptr_t H;
__declspec(noreturn) API(void) ExitProcess(U);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
API(H) CreateWaitableTimerW(void *, int, const uint16_t *);
API(H) CreateWaitableTimerA(void *, int, const char *);
API(H) OpenWaitableTimerW(U, int, const uint16_t *);
API(int) SetWaitableTimer(H, const int64_t *, int, void *, void *, int);
API(int) CancelWaitableTimer(H);
API(H) OpenFileMappingW(U, int, const uint16_t *);
API(void *) MapViewOfFile(H, U, U, U, H);
API(int) UnmapViewOfFile(void *);
API(U) GetCurrentProcessId(void);
API(int) CloseHandle(H);
API(U) WaitForSingleObject(H, U);
API(U) GetLastError(void);
API(U) GetModuleFileNameW(H, uint16_t *, U);
API(const uint16_t *) GetCommandLineW(void);
API(int) CreateProcessW(const uint16_t *, uint16_t *, void *, void *, int, U, void *, const uint16_t *, void *, H *);
API(int) GetExitCodeProcess(H, U *);
API(void) Sleep(U);
API(U) GetTickCount(void);
static const uint16_t name[] = u"Local\\WXE named timer";

static void second(void) {
    H t = OpenWaitableTimerW(0x1f0003, 0, name);
    int64_t due = -100 * 10000;
    CHECK(t && WaitForSingleObject(t, 0) == 258);
    Sleep(300); // the first process waits by now
    CHECK(SetWaitableTimer(t, &due, 0, 0, 0, 0) && CloseHandle(t));
    ExitProcess(0);
}
void mainCRTStartup(void) {
    const uint16_t *line = GetCommandLineW();
    U n = 0;
    while (line[n]) ++n;
    if (n && line[n - 1] == '#') second();
    int64_t now = -1;
    CHECK(!OpenWaitableTimerW(0x1f0003, 0, name) && GetLastError() == 2);
    H a = CreateWaitableTimerW(0, 1, name);
    CHECK(a && GetLastError() != 183);
    H b = CreateWaitableTimerA(0, 0, "Local\\WXE named timer");
    CHECK(b && b != a && GetLastError() == 183);
    // Both handles are the timer that stays signaled until the next time.
    CHECK(WaitForSingleObject(a, 0) == 258 && SetWaitableTimer(b, &now, 0, 0, 0, 0));
    CHECK(!WaitForSingleObject(a, 1000) && !WaitForSingleObject(b, 0) && !WaitForSingleObject(a, 0) && CloseHandle(b));
    int64_t never = -36000000000;
    CHECK(SetWaitableTimer(a, &never, 0, 0, 0, 0) && WaitForSingleObject(a, 0) == 258);
    // A handle for waiting only does not change the time.
    H look = OpenWaitableTimerW(0x100000, 0, name);
    CHECK(look && !SetWaitableTimer(look, &now, 0, 0, 0, 0) && GetLastError() == 5);
    CHECK(!CancelWaitableTimer(look) && GetLastError() == 5 && WaitForSingleObject(look, 0) == 258 && CloseHandle(look));
    // One that only changes it cannot take the signal of the next reader.
    static const uint16_t once[] = u"Local\\WXE timer for one";
    H one = CreateWaitableTimerW(0, 0, once), change = OpenWaitableTimerW(2, 0, once);
    CHECK(one && change && SetWaitableTimer(change, &now, 0, 0, 0, 0));
    CHECK(WaitForSingleObject(change, 0) == ~0u && GetLastError() == 5);
    CHECK(!WaitForSingleObject(one, 1000) && WaitForSingleObject(one, 0) == 258 && CloseHandle(one) && CloseHandle(change));
    // WXE keeps the state in a section, with the process that changes it at 32.
    H section = OpenFileMappingW(2, 0, u"Local\\WXE timer WXE named timer");
    volatile U *state = MapViewOfFile(section, 2, 0, 0, 0);
    CHECK(state && !state[8]);
    state[8] = GetCurrentProcessId();
    CHECK(!SetWaitableTimer(a, &now, 0, 0, 0, 0) && GetLastError() == 170 && state[8] == GetCurrentProcessId());
    U start = GetTickCount();
    CHECK(WaitForSingleObject(a, 0) == 258 && GetTickCount() - start < 100);
    CHECK(WaitForSingleObject(a, 300) == 258 && GetTickCount() - start < 1000);
    state[8] = 0x7ffffff0; // nobody has this number, so the lock passes on
    CHECK(SetWaitableTimer(a, &never, 0, 0, 0, 0) && !state[8] && UnmapViewOfFile((void *)state) && CloseHandle(section));
    uint16_t path[260], command[] = u"second #";
    static H startup[17];
    *(U *)startup = sizeof(H) == 8 ? 104 : 68;
    H process[3];
    CHECK(GetModuleFileNameW(0, path, 260) && CreateProcessW(path, command, 0, 0, 0, 0, 0, 0, startup, process));
    CHECK(!WaitForSingleObject(a, 20000));
    CHECK(!WaitForSingleObject(process[0], 20000) && GetExitCodeProcess(process[0], &n));
    if (n) ExitProcess(200 + n);
    CHECK(CloseHandle(a) && !OpenWaitableTimerW(0x1f0003, 0, name) && GetLastError() == 2);
    // A descriptor on a timer without a name restricts nobody.
    struct { U size; void *descriptor; int inherit; } attributes = {sizeof attributes, &n, 0};
    CHECK((a = CreateWaitableTimerW(&attributes, 0, 0)) && SetWaitableTimer(a, &now, 0, 0, 0, 0));
    CHECK(!WaitForSingleObject(a, 1000) && WaitForSingleObject(a, 0) == 258 && CloseHandle(a));
    ExitProcess(0);
}
