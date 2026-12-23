// SPDX-License-Identifier: MIT
// User APCs and extended file transfers for PE32 and PE32+.
// Exit code 0 or the number of the first failed check.
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
typedef uint16_t W;
#define API __declspec(dllimport)
#define CALL __stdcall
#define CHECK(n, e) do { if (!(e)) ExitProcess(n); } while (0)
API void CALL ExitProcess(U);
API U CALL GetLastError(void);
API U CALL GetCurrentThreadId(void);
API H CALL CreateFileW(const W *, U, U, void *, U, U, H);
API int CALL CloseHandle(H);
API int CALL ReadFileEx(H, void *, U, void *, void *);
API int CALL WriteFileEx(H, const void *, U, void *, void *);
API H CALL CreateThread(void *, uintptr_t, U(CALL *)(void *), void *, U, U *);
API int CALL GetExitCodeThread(H, U *);
API H CALL OpenThread(U, int, U);
API H CALL CreateEventW(void *, int, int, const W *);
API int CALL SetEvent(H);
API U CALL SleepEx(U, int);
API U CALL WaitForSingleObject(H, U);
API U CALL WaitForSingleObjectEx(H, U, int);
API U CALL WaitForMultipleObjectsEx(U, const H *, int, U, int);
API U CALL QueueUserAPC(void *, H, uintptr_t);
API U CALL MsgWaitForMultipleObjectsEx(U, const H *, U, U, U);
#define SELF ((H)-2)
#define APC 0xc0u

typedef struct {
    uintptr_t status, bytes;
    U offset, offset_high;
    H event;
} Overlapped;
static volatile U sum, order, calls, bytes, error, where;
static void *volatile record;
static void CALL add(uintptr_t n) {
    sum += (U)n;
    order = order * 10 + (U)n;
    where = GetCurrentThreadId();
}
static void CALL again(uintptr_t n) {
    if (n) QueueUserAPC(again, SELF, n - 1);
    ++calls;
}
static void CALL done(U e, U n, void *ov) {
    error = e;
    bytes = n;
    record = ov;
    ++calls;
}
static void files(void) {
    static char in[16];
    Overlapped ov = {0, 0, 0, 0, 0x1234};
    // FILE_FLAG_OVERLAPPED | FILE_FLAG_DELETE_ON_CLOSE
    H h = CreateFileW(L"C:\\apc.tmp", 0xc0000000u, 0, 0, 2, 0x44000000, 0);
    CHECK(1, h != (H)-1);
    CHECK(2, WriteFileEx(h, "0123456789", 10, &ov, done) && !calls && SleepEx(1, 0) == 0 && !calls);
    CHECK(3, SleepEx(1000, 1) == APC && calls == 1 && bytes == 10 && !error && record == &ov && ov.event == 0x1234);
    ov.offset = 4;
    CHECK(4, ReadFileEx(h, in, 16, &ov, done) && SleepEx(0, 1) == APC && bytes == 6 && in[0] == '4' && in[5] == '9');
    CHECK(5, SleepEx(1, 1) == 0 && calls == 2);
    ov.offset = 10;
    CHECK(6, !ReadFileEx(h, in, 4, &ov, done) && GetLastError() == 38 && SleepEx(0, 1) == 0);
    CHECK(7, !ReadFileEx(h, in, 4, 0, done) && GetLastError() == 87 && CloseHandle(h));
}
static volatile U stage;
static U CALL sleeper(void *arg) {
    H never[2] = {CreateEventW(0, 1, 0, 0), CreateEventW(0, 1, 0, 0)};
    (void)arg;
    U a = SleepEx(~0u, 1);
    stage = 1;
    U b = WaitForSingleObjectEx(never[0], ~0u, 1);
    stage = 2;
    U c = WaitForMultipleObjectsEx(2, never, 0, 5000, 1);
    stage = 3;
    U d = WaitForMultipleObjectsEx(2, never, 1, 5000, 1);
    stage = 4;
    U e = MsgWaitForMultipleObjectsEx(1, never, 5000, 0, 2); // MWMO_ALERTABLE
    return a == APC && b == APC && c == APC && d == APC && e == APC && CloseHandle(never[0]) && CloseHandle(never[1]) ? 5 : 6;
}
// A worker reports finished pages to the thread that waits for them.
static U CALL worker(void *arg) {
    for (U i = 0; i < 200; ++i)
        if (!QueueUserAPC(add, (H)arg, 1)) return 1;
    return 5;
}
void start(void) {
    files();
    CHECK(10, !QueueUserAPC(0, SELF, 0) && GetLastError() == 87);
    CHECK(11, QueueUserAPC(add, SELF, 1) && QueueUserAPC(add, SELF, 2) && QueueUserAPC(add, SELF, 3) && !sum);
    CHECK(12, SleepEx(0, 0) == 0 && !sum && SleepEx(0, 1) == APC && order == 123 && SleepEx(0, 1) == 0);
    calls = 0;
    CHECK(13, QueueUserAPC(again, SELF, 3) && SleepEx(5, 1) == APC && calls == 4);

    U id = 0, code = 0;
    H thread = CreateThread(0, 0, sleeper, 0, 0, &id);
    sum = 0;
    for (U i = 0; i < 5; ++i) {
        for (U k = 0; k < 400 && stage != i; ++k) SleepEx(5, 0);
        SleepEx(20, 0);
        CHECK(14, stage == i && sum == i && QueueUserAPC(add, thread, 1));
    }
    CHECK(15, !WaitForSingleObject(thread, 5000) && GetExitCodeThread(thread, &code) && code == 5 && sum == 5 && where == id);
    CHECK(16, !QueueUserAPC(add, thread, 1) && GetLastError() == 31 && CloseHandle(thread));

    sum = 0;
    H self = OpenThread(0x10, 0, GetCurrentThreadId()); // THREAD_SET_CONTEXT
    H other = OpenThread(0x40, 0, GetCurrentThreadId()); // THREAD_QUERY_INFORMATION
    CHECK(17, self && other && !QueueUserAPC(add, other, 1) && GetLastError() == 5 && CloseHandle(other));
    thread = CreateThread(0, 0, worker, (void *)self, 0, 0);
    while (sum < 200) CHECK(18, SleepEx(5000, 1) == APC);
    CHECK(19, !WaitForSingleObject(thread, 5000) && GetExitCodeThread(thread, &code) && code == 5 && sum == 200);
    // A signalled object ends the wait although nothing is queued.
    H set[2] = {CreateEventW(0, 1, 0, 0), CreateEventW(0, 1, 1, 0)};
    CHECK(20, WaitForSingleObjectEx(set[1], 1000, 1) == 0 && WaitForSingleObjectEx(set[0], 30, 1) == 258);
    CHECK(21, WaitForMultipleObjectsEx(2, set, 0, 1000, 1) == 1 && WaitForMultipleObjectsEx(2, set, 1, 30, 1) == 258);
    CHECK(22, SetEvent(set[0]) && WaitForMultipleObjectsEx(2, set, 1, 1000, 1) == 0);
    CHECK(23, CloseHandle(set[0]) && CloseHandle(set[1]) && CloseHandle(self) && CloseHandle(thread));
    ExitProcess(0);
}
