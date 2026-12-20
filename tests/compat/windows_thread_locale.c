// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API U GetThreadLocale(void);
API U GetUserDefaultLCID(void);
API uint16_t GetUserDefaultUILanguage(void);
API int SetThreadLocale(U);
API U GetLastError(void);
API H CreateThread(void *, H, U (__stdcall *)(void *), void *, U, U *);
API U WaitForSingleObject(H, U);
API int GetExitCodeThread(H, U *);
API int CloseHandle(H);
API __declspec(noreturn) void ExitProcess(U);

static U __stdcall worker(void *arg) {
    U id = (U)(uintptr_t)arg;
    return GetThreadLocale() != GetUserDefaultLCID() ||
           !SetThreadLocale(id) || GetThreadLocale() != id;
}

void mainCRTStartup(void) {
    U user = GetUserDefaultLCID(), ui = GetUserDefaultUILanguage(), status;
    U id = user == 0x407 ? 0x409 : 0x407;
    if (GetThreadLocale() != user || !SetThreadLocale(id) || GetThreadLocale() != id)
        ExitProcess(1);
    if (SetThreadLocale(0xdeadbeef) || GetLastError() != 87 || GetThreadLocale() != id)
        ExitProcess(2);
    H h = CreateThread(0, 0, worker, (void *)(uintptr_t)0x40c, 0, 0);
    if (!h || WaitForSingleObject(h, 3000) || !GetExitCodeThread(h, &status) ||
        status || !CloseHandle(h) || GetThreadLocale() != id)
        ExitProcess(3);
    if (GetUserDefaultLCID() != user || GetUserDefaultUILanguage() != ui ||
        !SetThreadLocale(0x400) || GetThreadLocale() != user)
        ExitProcess(4);
    ExitProcess(0);
}
