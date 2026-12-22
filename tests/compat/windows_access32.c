// SPDX-License-Identifier: MIT
// Two deliberate accesses to the PE32 null guard. An installed frame
// inspects each exception and resumes after the two-byte instruction.
#include <stdint.h>
typedef uint32_t U;
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);
static volatile U step;
static int __cdecl accept(const U *record, void *registration, U *context, void *dispatcher) {
    (void)registration;
    (void)dispatcher;
    if (record[0] != 0xc0000005 || record[1] || !record[3] || record[3] != context[46] ||
        record[4] != 2 || record[5] != step || record[6] != 4 || context[44] != 4)
        ExitProcess(10 + step);
    const unsigned char *instruction = (const unsigned char *)context[46];
    if (instruction[0] != (step ? 0x89 : 0x8b) || instruction[1] != 0)
        ExitProcess(20 + step);
    context[46] += 2;  // Eip
    context[44] = 100 + step++;  // Eax
    return 0;  // ExceptionContinueExecution
}
void mainCRTStartup(void) {
    void *reg[2], *head;
    __asm__ volatile("movl %%fs:0,%0" : "=r"(reg[0]));
    reg[1] = accept;
    __asm__ volatile("movl %0,%%fs:0" : : "r"(reg) : "memory");
    U a = 4, b = 4;
    __asm__ volatile("movl (%%eax),%%eax" : "+a"(a) : : "memory");
    __asm__ volatile("movl %%eax,(%%eax)" : "+a"(b) : : "memory");
    __asm__ volatile("movl %%fs:0,%0" : "=r"(head) : : "memory");
    __asm__ volatile("movl %0,%%fs:0" : : "r"(reg[0]) : "memory");
    ExitProcess(head == reg && step == 2 && a == 100 && b == 101 ? 0 : 30);
}
