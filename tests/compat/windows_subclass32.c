// SPDX-License-Identifier: MIT
// A PE32 worker subclasses a window owned by the UI thread, updates it
// synchronously, restores the old proc, then updates the same window again.
#include <stdint.h>
typedef uint32_t U;
enum { GWL_WNDPROC = -4, WM_PAINT = 15 };
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetCurrentThreadId(void);
API U GetTickCount(void);
API U CreateThread(void *, U, U (__stdcall *)(void *), void *, U, U *);
API U WaitForSingleObject(U, U);
API int GetExitCodeThread(U, U *);
API int CloseHandle(U);
API uint16_t RegisterClassExA(const U *);
API U CreateWindowExA(U, const char *, const char *, U, int, int, int, int, U, U, U, U);
API int DestroyWindow(U);
API U DefWindowProcA(U, U, U, U);
API U SetWindowLongA(U, int, U);
API U GetWindowLongA(U, int);
API U CallWindowProcA(U, U, U, U, U);
API int InvalidateRect(U, const int *, int);
API int UpdateWindow(U);
API int PeekMessageW(void *, U, U, U, U);
API U BeginPaint(U, void *);
API int EndPaint(U, const void *);

static U owner, base_done, subclass_done;

static U __stdcall base(U h, U msg, U w, U l) {
    if (msg != WM_PAINT) return DefWindowProcA(h, msg, w, l);
    if (GetCurrentThreadId() != owner) ExitProcess(30);
    U ps[16];
    if (!BeginPaint(h, ps) || !EndPaint(h, ps)) ExitProcess(31);
    __atomic_add_fetch(&base_done, 1, __ATOMIC_RELEASE);
    return 0;
}

static U __stdcall subclass(U h, U msg, U w, U l) {
    if (GetCurrentThreadId() != owner) ExitProcess(32);
    U result = CallWindowProcA((U)base, h, msg, w, l);
    if (msg == WM_PAINT) __atomic_add_fetch(&subclass_done, 1, __ATOMIC_RELEASE);
    return result;
}

static U __stdcall worker(void *arg) {
    U h = (U)arg;
    if (GetCurrentThreadId() == owner) return 20;
    U old = SetWindowLongA(h, GWL_WNDPROC, (U)subclass);
    if (old != (U)base || GetWindowLongA(h, GWL_WNDPROC) != (U)subclass) return 21;
    const int rect[] = {7, 9, 52, 48};
    for (U pass = 0; pass < 2; ++pass) {
        if (pass && (SetWindowLongA(h, GWL_WNDPROC, old) != (U)subclass ||
                     GetWindowLongA(h, GWL_WNDPROC) != old)) return 25;
        for (U i = 0; i < 256; ++i)
            if (!InvalidateRect(h, pass ? 0 : rect, 1)) return 22 + 4 * pass;
        U before = __atomic_load_n(&base_done, __ATOMIC_ACQUIRE);
        if (!UpdateWindow(h)) return 23 + 4 * pass;
        if (__atomic_load_n(&subclass_done, __ATOMIC_ACQUIRE) != 1 ||
            __atomic_load_n(&base_done, __ATOMIC_ACQUIRE) != before + 1) return 24 + 4 * pass;
    }
    return 0;
}

void mainCRTStartup(void) {
    static const char name[] = "Subclass32";
    static const U wc[12] = {sizeof wc, 0, (U)base, [10]=(U)name};
    owner = GetCurrentThreadId();
    if (!RegisterClassExA(wc)) ExitProcess(10);
    U h = CreateWindowExA(0, name, name, 0x10000000, 25, 25, 280, 150, 0, 0, 0, 0);
    if (!h || !UpdateWindow(h)) ExitProcess(11);
    U thread = CreateThread(0, 0, worker, (void *)h, 0, 0);
    if (!thread) ExitProcess(12);
    U start = GetTickCount(), msg[12];
    for (;;) {
        // Service synchronous calls only. Dispatching queued WM_PAINT
        // here could disguise a worker that posts instead of waiting.
        PeekMessageW(msg, 0, 0, 0, 0);
        U wait = WaitForSingleObject(thread, 5);
        if (!wait) break;
        if (wait != 258 || GetTickCount() - start > 10000) ExitProcess(13);
    }
    U status;
    if (!GetExitCodeThread(thread, &status) || !CloseHandle(thread)) ExitProcess(14);
    if (status) ExitProcess(status);
    if (GetWindowLongA(h, GWL_WNDPROC) != (U)base || !DestroyWindow(h)) ExitProcess(15);
    ExitProcess(0);
}
