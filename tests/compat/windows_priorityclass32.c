// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t H;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(H);
API H GetPriorityClass(H);
API int SetPriorityClass(H, H);
API int GetThreadPriority(H);
API int SetThreadPriority(H, int);
void mainCRTStartup(void) {
    const H process = (H)-1, thread = (H)-2;
    if (GetPriorityClass(process) != 0x20 || !SetThreadPriority(thread, -1)) ExitProcess(1);
    if (!SetPriorityClass(process, 0x8000) || GetPriorityClass(process) != 0x8000) ExitProcess(2);
    if (GetThreadPriority(thread) != -1) ExitProcess(3);
    if (SetPriorityClass(0, 0x20) || SetPriorityClass(process, 0x21)) ExitProcess(4);
    if (!SetPriorityClass(process, 0x20) || GetThreadPriority(thread) != -1) ExitProcess(5);
    ExitProcess(GetPriorityClass(process) != 0x20 ? 6 : 0);
}
