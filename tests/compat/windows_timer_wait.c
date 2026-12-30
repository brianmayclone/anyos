// SPDX-License-Identifier: MIT
// Waitable timers while a thread waits for them: they are neither early nor
// much too late, repeat, and a new time or the end of the timer reaches a
// thread that already waits. With -DMINUTES=5 it also looks for that long
// whether a periodic timer drifts.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
#define I __declspec(dllimport)
#define API __stdcall
I __declspec(noreturn) void API ExitProcess(U);
I H API CreateWaitableTimerW(void *, int, const uint16_t *);
I H API OpenWaitableTimerW(U, int, const uint16_t *);
I H API OpenWaitableTimerA(U, int, const char *);
I U API GetLastError(void);
I int API SetWaitableTimer(H, const int64_t *, int, void *, void *, int);
I int API CancelWaitableTimer(H);
I int API CloseHandle(H);
I U API WaitForSingleObject(H, U);
I H API CreateThread(void *, uintptr_t, U(API *)(void *), void *, U, U *);
I void API Sleep(U);
I U API GetTickCount(void);
I void API GetSystemTimeAsFileTime(int64_t *);
#define CHECK(step, x) do { if (!(x)) ExitProcess(step); } while (0)
enum { LATE = 500 }; // A busy computer may run this program late.
static H timer;
static int64_t due;
static U API later(void *arg) {
    Sleep(50);
    if (arg) CloseHandle(timer);
    else SetWaitableTimer(timer, &due, 0, 0, 0, 0);
    return 0;
}
static H helper(void *arg) { return CreateThread(0, 0, later, arg, 0, 0); }
#ifdef MINUTES
// Every signal comes at a multiple of the period, also after minutes.
static void steady(void) {
    enum { PERIOD = 25, COUNT = MINUTES * 60000 / PERIOD };
    due = -PERIOD * 10000;
    U start = GetTickCount();
    CHECK(20, SetWaitableTimer(timer, &due, PERIOD, 0, 0, 0));
    for (U i = 1; i <= COUNT; ++i) {
        CHECK(21, !WaitForSingleObject(timer, 5000));
        U spent = GetTickCount() - start;
        CHECK(22, spent + 1 >= i * PERIOD && spent < i * PERIOD + LATE);
    }
}
#endif
__declspec(noreturn) void entry(void) {
    timer = CreateWaitableTimerW(0, 0, 0);
    CHECK(1, timer);
#ifdef MINUTES
    steady();
    CHECK(23, CancelWaitableTimer(timer));
    WaitForSingleObject(timer, 0);
#endif
    // A time from now. The clock counts whole milliseconds.
    due = -50 * 10000;
    U start = GetTickCount();
    CHECK(2, SetWaitableTimer(timer, &due, 0, 0, 0, 0) && !WaitForSingleObject(timer, 5000));
    U spent = GetTickCount() - start;
    CHECK(3, spent >= 49 && spent < 50 + LATE);
    CHECK(4, WaitForSingleObject(timer, 20) == 258);
    // A limit that ends before the timer.
    due = -5000 * 10000;
    start = GetTickCount();
    CHECK(5, SetWaitableTimer(timer, &due, 0, 0, 0, 0) && WaitForSingleObject(timer, 30) == 258);
    spent = GetTickCount() - start;
    CHECK(6, spent >= 30 && spent < 30 + LATE);
    // Every 5 ms, forty times: no period is lost while the thread waits.
    due = -5 * 10000;
    start = GetTickCount();
    CHECK(7, SetWaitableTimer(timer, &due, 5, 0, 0, 0));
    for (int i = 0; i < 40; ++i) CHECK(8, !WaitForSingleObject(timer, 5000));
    spent = GetTickCount() - start;
    CHECK(9, spent >= 199 && spent < 200 + LATE);
    CHECK(10, CancelWaitableTimer(timer));
    WaitForSingleObject(timer, 0); // A signal that came before the end.
    CHECK(11, WaitForSingleObject(timer, 20) == 258);
    // Another thread starts the timer that this one already waits for.
    due = -20 * 10000;
    H thread = helper(0);
    start = GetTickCount();
    CHECK(12, thread && !WaitForSingleObject(timer, 10000));
    spent = GetTickCount() - start;
    CHECK(13, spent >= 69 && spent < 70 + LATE);
    CHECK(14, !WaitForSingleObject(thread, 5000) && CloseHandle(thread));
    // A time of day.
    GetSystemTimeAsFileTime(&due);
    due += 60 * 10000;
    start = GetTickCount();
    CHECK(15, SetWaitableTimer(timer, &due, 0, 0, 0, 0) && !WaitForSingleObject(timer, 5000));
    spent = GetTickCount() - start;
    CHECK(16, spent >= 55 && spent < 60 + LATE);
    // The end of the timer does not leave the thread waiting for good.
    thread = helper(&due);
    start = GetTickCount();
    CHECK(17, thread && WaitForSingleObject(timer, 10000) && GetTickCount() - start < 50 + LATE);
    // No program made a timer with this name.
    CHECK(18, !OpenWaitableTimerW(0x100000, 0, (const uint16_t *)L"anyOS no such timer") && GetLastError() == 2);
    CHECK(19, !OpenWaitableTimerA(0x100000, 0, "anyOS no such timer") && GetLastError() == 2);
    ExitProcess(0);
}
