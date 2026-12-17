// SPDX-License-Identifier: MIT
// Called by the i386 probe through CreateProcessW. The x64 launch path
// must establish its own stack and GS-relative TEB.
#include <stdint.h>
__declspec(dllimport) void ExitProcess(uint32_t);
__declspec(dllimport) uint32_t GetCurrentProcessId(void);
__declspec(dllimport) int IsWow64Process(uintptr_t, int *);

void mainCRTStartup(void) {
    uint64_t pid;
    unsigned short selector;
    int wow = 1;
    __asm__ volatile("movq %%gs:0x40,%0" : "=r"(pid));
    __asm__ volatile("movw %%cs,%0" : "=r"(selector));
    ExitProcess(selector == 0x2b && pid == GetCurrentProcessId() && IsWow64Process(UINTPTR_MAX, &wow) && !wow
                    ? 64
                    : 1);
}
