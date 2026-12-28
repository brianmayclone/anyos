// SPDX-License-Identifier: MIT
// Both CRT exit paths run FLS cleanup, retaining the caller's join handle.
#include <stdint.h>
typedef unsigned U32;
typedef uintptr_t Handle;
#define I __declspec(dllimport)
I Handle _beginthreadex(void *, U32, U32 (*)(void *), void *, U32, U32 *);
I __declspec(noreturn) void _endthreadex(U32);
I int *_errno(void);
I unsigned long *__doserrno(void);
I U32 GetLastError(void);
I U32 GetCurrentThreadId(void);
I U32 WaitForSingleObject(Handle, U32);
I U32 ResumeThread(Handle);
I int GetExitCodeThread(Handle, U32 *);
I int CloseHandle(Handle);
I U32 FlsAlloc(void (*)(void *));
I int FlsSetValue(U32, void *);
I int FlsFree(U32);
I __declspec(noreturn) void ExitProcess(U32);
#define CHECK(code, cond) do { if (!(cond)) ExitProcess(code); } while (0)

typedef struct {
    U32 explicit_exit, tid, cleanup;
} Worker;
static U32 slot;
static void cleanup(void *arg) {
    Worker *w = arg;
    if (GetCurrentThreadId() != w->tid) ExitProcess(10);
    __atomic_add_fetch(&w->cleanup, 1, __ATOMIC_RELEASE);
}

static U32 worker(void *arg) {
    Worker *w = arg;
    if (*_errno() || *__doserrno()) return 11;
    *_errno() = 99;
    *__doserrno() = 100;
    if (!FlsSetValue(slot, w)) return 12;
    __atomic_store_n(&w->tid, GetCurrentThreadId(), __ATOMIC_RELEASE);
    if (w->explicit_exit) _endthreadex(0x81234567u);
    return 123;
}

void mainCRTStartup(void) {
    CHECK(13, !_beginthreadex(0, 0, 0, 0, 0, 0) && GetLastError() == 87 &&
              *_errno() == 22 && *__doserrno() == 87);
    // WXE rejects worker stacks over 32 MiB before mapping any memory.
    CHECK(14, !_beginthreadex(0, 0x4000000, worker, 0, 0, 0) && GetLastError() == 8 &&
              *_errno() == 11 && *__doserrno() == 8);
    slot = FlsAlloc(cleanup);
    CHECK(15, slot != UINT32_MAX);
    for (U32 i = 0; i != 2; ++i) {
        Worker w = {.explicit_exit = i};
        U32 tid = 0, code = 0;
        *_errno() = 77;
        *__doserrno() = 78;
        Handle h = _beginthreadex(0, i ? 262144 : 0, worker, &w, i ? 0x10004 : 0, &tid);
        CHECK(16, h && tid && tid != GetCurrentThreadId());
        if (i) {
            CHECK(17, WaitForSingleObject(h, 0) == 258 && GetExitCodeThread(h, &code) && code == 259);
            CHECK(18, !__atomic_load_n(&w.tid, __ATOMIC_ACQUIRE) && ResumeThread(h) == 1);
        }
        CHECK(19, !WaitForSingleObject(h, 5000) && GetExitCodeThread(h, &code));
        CHECK(20, code == (i ? 0x81234567u : 123));
        CHECK(21, __atomic_load_n(&w.tid, __ATOMIC_ACQUIRE) == tid &&
                  __atomic_load_n(&w.cleanup, __ATOMIC_ACQUIRE) == 1);
        CHECK(22, CloseHandle(h) && *_errno() == 77 && *__doserrno() == 78);
    }
    CHECK(23, FlsFree(slot));
    ExitProcess(42);
}
