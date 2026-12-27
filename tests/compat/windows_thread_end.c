// SPDX-License-Identifier: MIT
// Every loaded library learns once about the end of a thread: after a return,
// ExitThread and FreeLibraryAndExitThread, and also if it was loaded after the
// thread began. Exit code 0, or the number of the line that failed.
typedef __SIZE_TYPE__ U;
typedef unsigned D;
#define API __declspec(dllimport)
API U __stdcall CreateThread(void *, U, D(__stdcall *)(void *), void *, D, D *);
API U __stdcall CreateEventW(void *, int, int, const void *);
API int __stdcall SetEvent(U);
API D __stdcall WaitForSingleObject(U, D);
API int __stdcall CloseHandle(U);
API __declspec(noreturn) void __stdcall ExitThread(D);
API __declspec(noreturn) void __stdcall FreeLibraryAndExitThread(U, D);
API __declspec(noreturn) void __stdcall ExitProcess(D);
API int __stdcall GetExitCodeThread(U, D *);
API U __stdcall LoadLibraryW(const unsigned short *);
API void *__stdcall GetProcAddress(U, const char *);
#ifdef LIBRARY
static volatile int attached, detached;
int __stdcall DllMain(void *module, D reason, void *reserved) {
    (void)module, (void)reserved;
    if (reason == 2) ++attached;
    if (reason == 3) ++detached;
    return 1;
}
__declspec(dllexport) int __stdcall State(void) { return attached * 100 + detached; }
#else
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static U library, go, runs;
static D __stdcall returns(void *arg) { return (void)arg, 7; }
static D __stdcall exits(void *arg) { (void)arg; ExitThread(7); }
static D __stdcall frees(void *path) { FreeLibraryAndExitThread(LoadLibraryW(path), 7); }
static D __stdcall waits(void *arg) {
    (void)arg;
    SetEvent(runs);
    return WaitForSingleObject(go, 10000) + 7;
}
static void ends(U thread) {
    D code = 0;
    CHECK(thread && !WaitForSingleObject(thread, 10000));
    CHECK(GetExitCodeThread(thread, &code) && code == 7);
    CloseHandle(thread);
}
void mainCRTStartup(void) {
    go = CreateEventW(0, 1, 0, 0);
    runs = CreateEventW(0, 1, 0, 0);
    U old = CreateThread(0, 0, waits, 0, 0, 0);
    // A thread that starts to run after the library was loaded would call it.
    CHECK(old && !WaitForSingleObject(runs, 10000));
    CHECK((library = LoadLibraryW(NAME)) != 0);
    int(__stdcall *state)(void) = (int(__stdcall *)(void))GetProcAddress(library, "State");
    CHECK(state && state() == 0);
    ends(CreateThread(0, 0, returns, 0, 0, 0));
    CHECK(state() == 101);
    ends(CreateThread(0, 0, exits, 0, 0, 0));
    CHECK(state() == 202);
    ends(CreateThread(0, 0, frees, (void *)NAME, 0, 0));
    CHECK(state() == 303);
    SetEvent(go);
    ends(old);
    CHECK(state() == 304);
    ExitProcess(0);
}
#endif
