// SPDX-License-Identifier: MIT
// At the end of a process no other thread sees what the DLLs gave back, and the
// DLLs are told that the whole process starts or ends, not only they.
// Built twice: as exitorder.dll with DLL defined, and as the program.
#include <stdint.h>
typedef uint32_t u32;
#define API(r) __declspec(dllimport) r __stdcall
API(void) Sleep(u32);
API(u32) TlsAlloc(void);
API(int) TlsFree(u32);
API(int) TlsSetValue(u32, void *);
API(void *) TlsGetValue(u32);
API(u32) WaitForSingleObject(void *, u32);
API(int) TerminateProcess(void *, u32);
API(void *) GetCurrentProcess(void);
#ifdef DLL
static u32 slot;
static void *worker;
__declspec(dllexport) void enter(void) { TlsSetValue(slot, &slot); }
__declspec(dllexport) int entered(void) { return TlsGetValue(slot) == &slot; }
__declspec(dllexport) void watch(void *thread) { worker = thread; }
int __stdcall DllMain(void *module, u32 reason, void *reserved) {
    (void)module;
    if (reason < 2 && !reserved) TerminateProcess(GetCurrentProcess(), 7);
    if (reason == 1) slot = TlsAlloc();
    if (!reason) {
        TlsFree(slot);
        Sleep(100); // time for the worker to look
        if (WaitForSingleObject(worker, 3000)) TerminateProcess(GetCurrentProcess(), 8);
    }
    return 1;
}
#else
API(__declspec(noreturn) void) ExitProcess(u32);
API(void *) CreateThread(void *, uintptr_t, u32(__stdcall *)(void *), void *, u32, u32 *);
__declspec(dllimport) void enter(void);
__declspec(dllimport) int entered(void);
__declspec(dllimport) void watch(void *);
static volatile u32 ready;
static u32 __stdcall run(void *p) {
    (void)p;
    enter();
    ready = 1;
    while (entered()) {}
    TerminateProcess(GetCurrentProcess(), 9);
    return 0;
}
void mainCRTStartup(void) {
    watch(CreateThread(0, 0, run, 0, 0, 0));
    while (!ready) Sleep(1);
    ExitProcess(0);
}
#endif
