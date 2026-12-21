// SPDX-License-Identifier: MIT
// Freestanding Win32/Win64 check for contended, recursive critical sections.
typedef unsigned U32;
typedef void *Handle;
#define API __declspec(dllimport) __stdcall
API void ExitProcess(U32);
API int InitializeCriticalSectionAndSpinCount(void *, U32);
API U32 SetCriticalSectionSpinCount(void *, U32);
API void EnterCriticalSection(void *);
API int TryEnterCriticalSection(void *);
API void LeaveCriticalSection(void *);
API void DeleteCriticalSection(void *);
API Handle CreateThread(void *, __SIZE_TYPE__, U32 (__stdcall *)(void *), void *, U32, U32 *);
API U32 WaitForSingleObject(Handle, U32);
API U32 GetExitCodeThread(Handle, U32 *);
API int CloseHandle(Handle);
API Handle CreateEventW(void *, int, int, void *);
API int SetEvent(Handle);

static void *section[8];
static Handle ready;
static U32 __stdcall worker(void *arg) {
    if (TryEnterCriticalSection(arg) || !SetEvent(ready)) return 1;
    EnterCriticalSection(arg);
    U32 old = SetCriticalSectionSpinCount(arg, 0);
    LeaveCriticalSection(arg);
    return old == 0xffffffffu ? 42 : 2;
}

void mainCRTStartup(void) {
    if (!InitializeCriticalSectionAndSpinCount(section, 23) ||
        SetCriticalSectionSpinCount(section, 0xffffffffu) != 23) ExitProcess(3);
    EnterCriticalSection(section);
    if (!TryEnterCriticalSection(section)) ExitProcess(4);
    ready = CreateEventW(0, 0, 0, 0);
    U32 id = 0, code = 0;
    Handle thread = CreateThread(0, 0, worker, section, 0, &id);
    if (!thread || !ready || WaitForSingleObject(ready, 5000)) ExitProcess(5);
    LeaveCriticalSection(section);
    if (WaitForSingleObject(thread, 10) != 258) ExitProcess(7);
    LeaveCriticalSection(section);
    if (WaitForSingleObject(thread, 5000) || !GetExitCodeThread(thread, &code) ||
        code != 42 || SetCriticalSectionSpinCount(section, 7)) ExitProcess(6);
    CloseHandle(thread);
    CloseHandle(ready);
    DeleteCriticalSection(section);
    ExitProcess(0);
}
