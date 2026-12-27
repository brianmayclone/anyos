// SPDX-License-Identifier: MIT
// No CRT or SDK. Windows ARM64 keeps the thread environment block in X18.
typedef unsigned int DWORD;
typedef void *HANDLE;

__declspec(dllimport) HANDLE CreateThread(void *, unsigned long long, DWORD (*)(void *),
                                         void *, DWORD, DWORD *);
__declspec(dllimport) DWORD WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) int GetExitCodeThread(HANDLE, DWORD *);
__declspec(dllimport) int CloseHandle(HANDLE);
__declspec(dllimport) __declspec(noreturn) void ExitProcess(DWORD);

static void *teb(void) {
    void *value;
    __asm__ volatile ("mov %0, x18" : "=r"(value));
    return value;
}

static DWORD worker(void *parent) {
    void *self = teb();
    return parent && self && self != parent ? 42 : 51;
}

void mainCRTStartup(void) {
    void *parent = teb();
    if (!parent) ExitProcess(52);
    HANDLE thread = CreateThread(0, 0, worker, parent, 0, 0);
    if (!thread) ExitProcess(53);
    DWORD code = 0;
    DWORD status = 42;
    if (WaitForSingleObject(thread, 5000) != 0) status = 54;
    else if (!GetExitCodeThread(thread, &code)) status = 55;
    else if (code != 42) status = 56;
    if (!CloseHandle(thread)) status = 57;
    if (teb() != parent) status = 58;
    ExitProcess(status);
}
