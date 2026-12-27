// SPDX-License-Identifier: MIT
// Minimal PE32+ kernel32 for the native Windows ARM64 WXE thread tests.
// Only ntdll issues SVC. WXE's private services return Win32 results and
// set LastError in the calling thread's TEB on failure.
#if !defined(_M_ARM64)
#error "Build this file for Windows ARM64"
#endif

typedef unsigned int DWORD;
typedef unsigned long long SIZE_T;
typedef void *HANDLE;
typedef DWORD (*ThreadProc)(void *);
typedef void (*ExitThunk)(DWORD);

#define IMPORT __declspec(dllimport)
#define EXPORT __declspec(dllexport)
#define CURRENT_PROCESS ((HANDLE)-1)
#define CURRENT_THREAD ((HANDLE)-2)

IMPORT int NtTerminateProcess(HANDLE process, DWORD code);
IMPORT int NtTerminateThread(HANDLE thread, DWORD code);
IMPORT int NtClose(HANDLE handle);
IMPORT void WxeThreadExit(DWORD code);
IMPORT HANDLE WxeCreateThread(ExitThunk on_return, SIZE_T stack, ThreadProc entry,
                              void *arg, DWORD flags, DWORD *tid);
IMPORT DWORD WxeWaitForSingleObject(HANDLE handle, DWORD milliseconds);
IMPORT int WxeGetExitCodeThread(HANDLE handle, DWORD *code);

static unsigned char *current_teb(void) {
    unsigned char *teb;
    __asm__ volatile ("mov %0, x18" : "=r"(teb));
    return teb;
}

EXPORT DWORD GetLastError(void) {
    return *(volatile DWORD *)(current_teb() + 0x68);
}

EXPORT void SetLastError(DWORD error) {
    *(volatile DWORD *)(current_teb() + 0x68) = error;
}

EXPORT HANDLE CreateThread(const void *security, SIZE_T stack, ThreadProc entry,
                           void *arg, DWORD flags, DWORD *tid) {
    if (security) {
        SetLastError(50); // ERROR_NOT_SUPPORTED, as on Win64 WXE
        return 0;
    }
    // CREATE_SUSPENDED and STACK_SIZE_PARAM_IS_A_RESERVATION.
    if (!entry || (flags & ~0x10004u)) {
        SetLastError(87); // ERROR_INVALID_PARAMETER
        return 0;
    }
    // WXE 0x027a takes these six arguments in X0-X5. The kernel starts
    // PC=entry with X0=arg, X18=worker TEB and LR=on_return. A normal
    // return therefore delivers the worker's W0 to ntdll!WxeThreadExit.
    return WxeCreateThread(WxeThreadExit, stack, entry, arg, flags, tid);
}

EXPORT DWORD WaitForSingleObject(HANDLE handle, DWORD milliseconds) {
    // WXE 0x0274 accepts milliseconds including INFINITE, not NT intervals.
    return WxeWaitForSingleObject(handle, milliseconds);
}

EXPORT int GetExitCodeThread(HANDLE handle, DWORD *code) {
    if (!code) {
        SetLastError(87);
        return 0;
    }
    // WXE 0x027c resolves the thread handle and writes STILL_ACTIVE or
    // the saved exit code. The wait does not consume that value.
    return WxeGetExitCodeThread(handle, code);
}

EXPORT int CloseHandle(HANDLE handle) {
    if (NtClose(handle) == 0) return 1;
    SetLastError(6); // NtClose returns STATUS_INVALID_HANDLE on failure.
    return 0;
}

EXPORT __declspec(noreturn) void ExitThread(DWORD code) {
    NtTerminateThread(CURRENT_THREAD, code);
    __builtin_trap();
}

EXPORT __declspec(noreturn) void ExitProcess(DWORD code) {
    NtTerminateProcess(CURRENT_PROCESS, code);
    __builtin_trap();
}

EXPORT HANDLE GetCurrentProcess(void) { return CURRENT_PROCESS; }
EXPORT HANDLE GetCurrentThread(void) { return CURRENT_THREAD; }
EXPORT DWORD GetCurrentProcessId(void) {
    return *(volatile DWORD *)(current_teb() + 0x40);
}
EXPORT DWORD GetCurrentThreadId(void) {
    return *(volatile DWORD *)(current_teb() + 0x48);
}
