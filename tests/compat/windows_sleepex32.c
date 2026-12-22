// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U SleepEx(U, int);
API U GetTickCount(void);

void mainCRTStartup(void) {
    for (int alertable = 0; alertable <= 1; ++alertable) {
        if (SleepEx(0, alertable)) ExitProcess(1);
        U start = GetTickCount();
        if (SleepEx(60, alertable)) ExitProcess(2);
        if (GetTickCount() - start < 40) ExitProcess(3);
    }
    ExitProcess(0);
}
