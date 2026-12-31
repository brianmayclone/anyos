// SPDX-License-Identifier: MIT
// A setup program of 295 MB maps its own file twice more. Its place in memory
// is random, so run it several times. The exit code names the failed check.
#define I __declspec(dllimport)
I char *__stdcall GetModuleHandleA(const char *);
I void *__stdcall VirtualAlloc(void *, unsigned, unsigned, unsigned);
I __declspec(noreturn) void __stdcall ExitProcess(unsigned);
#define SIZE 299008000u
char room[SIZE];

void mainCRTStartup(void) {
    room[SIZE - 1] = 1;
    void *first = VirtualAlloc(0, SIZE, 0x3000, 4);
    void *second = first ? VirtualAlloc(0, SIZE, 0x3000, 4) : 0;
    if (!first) ExitProcess(1);
    if (!second) ExitProcess(2);
    // It still moves, within 16 MiB.
    unsigned base = (unsigned)GetModuleHandleA(0);
    if (base < 0x8000000 || base >= 0x9000000) ExitProcess(3);
    ExitProcess(0);
}
