// SPDX-License-Identifier: MIT
// A program without the DYNAMIC_BASE flag stays at its address, although it
// has relocations. The exit code names the first failed check.
__declspec(dllimport) char *__stdcall GetModuleHandleA(const char *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
static int value = 7, *const volatile listed = &value; // in the relocations
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

void mainCRTStartup(void) {
    char *base = GetModuleHandleA(0);
    const unsigned char *pe = (unsigned char *)base + *(int *)(base + 60);
    CHECK(1, *(unsigned *)(pe + 160) && *(unsigned *)(pe + 164)); // there are relocations
    CHECK(2, !(*(unsigned short *)(pe + 94) & 0x40));
    CHECK(3, base == (char *)0x400000 && *(char **)(pe + 52) == base);
    CHECK(4, listed == &value && *listed == 7);
    ExitProcess(0);
}
