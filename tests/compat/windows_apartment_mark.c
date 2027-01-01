// SPDX-License-Identifier: MIT
// The mark of a COM apartment in the TEB, which browser components read
// instead of asking COM: a flag for an STA or MTA while the thread is in one.
// Exit 0 or the failing line, 100 more for the second thread.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
__declspec(noreturn) API(void) ExitProcess(U);
API(U) GetCurrentThreadId(void);
API(uintptr_t) CreateThread(void *, uintptr_t, U(__stdcall *)(void *), void *, U, U *);
API(U) WaitForSingleObject(uintptr_t, U);
API(int) GetExitCodeThread(uintptr_t, U *);
API(U) CoInitializeEx(void *, U);
API(void) CoUninitialize(void);
typedef struct { void *base, *allocator; U apartment, flags; } Mark;

static Mark *mark(void) {
    Mark *m;
#ifdef _WIN64
    __asm__ volatile("movq %%gs:0x1758, %0" : "=r"(m));
#else
    __asm__ volatile("movl %%fs:0xf80, %0" : "=r"(m));
#endif
    return m;
}
static U __stdcall free_threaded(void *unused) {
    (void)unused;
    if (mark()) return __LINE__;
    if (CoInitializeEx(0, 0)) return __LINE__;
    if (!mark() || !(mark()->flags & 0x140) || mark()->flags & 0x80) return __LINE__;
    CoUninitialize();
    return mark() ? __LINE__ : 0;
}
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
void mainCRTStartup(void) {
    CHECK(!mark());
    CHECK(!CoInitializeEx(0, 2));
    CHECK(mark() && mark()->flags & 0x80 && !(mark()->flags & 0x140) && mark()->apartment == GetCurrentThreadId());
    CHECK(CoInitializeEx(0, 2) == 1);
    CoUninitialize();
    CHECK(mark() && mark()->flags & 0x80);
    U code = 1;
    uintptr_t thread = CreateThread(0, 0, free_threaded, 0, 0, 0);
    CHECK(thread && !WaitForSingleObject(thread, 20000) && GetExitCodeThread(thread, &code));
    if (code) ExitProcess(100 + code);
    CHECK(mark() && mark()->flags & 0x80);
    CoUninitialize();
    CHECK(!mark());
    ExitProcess(0);
}
