// SPDX-License-Identifier: MIT
// X18 stays the thread environment block through calls, interrupts, exceptions
// and changes of the processor. Twelve threads share four processors.
typedef unsigned int DWORD;
typedef unsigned long long QWORD;
typedef void *HANDLE;

__declspec(dllimport) HANDLE CreateThread(void *, QWORD, DWORD (*)(void *), void *, DWORD, DWORD *);
__declspec(dllimport) DWORD WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) int GetExitCodeThread(HANDLE, DWORD *);
__declspec(dllimport) int CloseHandle(HANDLE);
__declspec(dllimport) __declspec(noreturn) void ExitProcess(DWORD);

enum { THREADS = 12, ROUNDS = 60 };

static QWORD x18(void) {
    QWORD value;
    __asm__ volatile("mov %0, x18" : "=r"(value));
    return value;
}

// A service called with a wrong X18. The kernel must repair it.
static DWORD call_without_x18(QWORD service) {
    register QWORD number __asm__("x8") = service;
    register QWORD result __asm__("x0") = 0;
    __asm__ volatile("mov x18, #0x1234\nsvc #0" : "+r"(result) : "r"(number) : "memory");
    return (DWORD)result;
}

static DWORD worker(void *main_thread) {
    QWORD own = x18();
    if (!own || own == (QWORD)main_thread || *(QWORD *)(own + 0x30) != own) return 61;
    for (int round = 0; round < ROUNDS; round++) {
        // Long enough for several timer interrupts.
        for (int i = 0; i < 400000; i++)
            if (x18() != own) return 62;
        // Unknown, left to the runtime, and NtContinue without a context.
        static const struct { DWORD number, status; } calls[] = {
            {0xfff, 0xc0000002}, {0x1fff, 0xc000001c}, {0x13, 0xc0000005}};
        for (int i = 0; i < 3; i++) {
            if (call_without_x18(calls[i].number) != calls[i].status) return 63;
            if (x18() != own) return 64;
        }
        // Sleeping threads often continue on another processor.
        WaitForSingleObject(*(HANDLE *)main_thread, 1);
        if (x18() != own || *(QWORD *)(own + 0x30) != own) return 65;
    }
    return 42;
}

void mainCRTStartup(void) {
    HANDLE threads[THREADS];
    QWORD own = x18();
    DWORD status = 42;
    for (int i = 0; i < THREADS; i++)
        if (!(threads[i] = CreateThread(0, 0, worker, (void *)own, 0, 0))) ExitProcess(53);
    for (int i = 0; i < THREADS; i++) {
        DWORD code = 0;
        if (WaitForSingleObject(threads[i], 60000) != 0) status = 54;
        else if (!GetExitCodeThread(threads[i], &code)) status = 55;
        else if (code != 42) status = code;
        CloseHandle(threads[i]);
    }
    if (x18() != own) status = 58;
    ExitProcess(status);
}
