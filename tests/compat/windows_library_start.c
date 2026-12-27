// SPDX-License-Identifier: MIT
// A library is loaded while other threads start and end. None of them may
// call it before its own DLL_PROCESS_ATTACH is over. A thread that starts
// afterwards does. Exit code 0, or the number of the line that failed.
typedef __SIZE_TYPE__ U;
typedef unsigned D;
#define API __declspec(dllimport)
API U __stdcall CreateThread(void *, U, D(__stdcall *)(void *), void *, D, D *);
API D __stdcall WaitForSingleObject(U, D);
API int __stdcall CloseHandle(U);
API void __stdcall Sleep(D);
API __declspec(noreturn) void __stdcall ExitProcess(D);
API U __stdcall LoadLibraryW(const unsigned short *);
API void *__stdcall GetProcAddress(U, const char *);
#ifdef LIBRARY
static volatile int ready, early, attached;
int __stdcall DllMain(void *module, D reason, void *reserved) {
    (void)module, (void)reserved;
    if (reason == 1) {
        Sleep(400);
        ready = 1;
    } else if (!ready) {
        early = 1;
    } else if (reason == 2) {
        attached = 1;
    }
    return 1;
}
__declspec(dllexport) int __stdcall State(void) { return early * 2 + attached; }
#else
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static U library;
static D __stdcall nothing(void *arg) { return (void)arg, 0; }
static D __stdcall load(void *path) {
    library = LoadLibraryW(path);
    return 0;
}
static void run(void) {
    U thread = CreateThread(0, 0, nothing, 0, 0, 0);
    CHECK(thread && !WaitForSingleObject(thread, 5000));
    CloseHandle(thread);
}
void mainCRTStartup(void) {
    U loader = CreateThread(0, 0, load, (void *)NAME, 0, 0);
    CHECK(loader);
    while (WaitForSingleObject(loader, 5)) run();
    CHECK(library);
    int(__stdcall *state)(void) = (int(__stdcall *)(void))GetProcAddress(library, "State");
    CHECK(state);
    CHECK(!(state() & 2));
    run();
    CHECK(state() == 1);
    ExitProcess(0);
}
#endif
