// SPDX-License-Identifier: MIT
// Verify PE32 image protections through the public Win32 ABI.
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API int IsBadCodePtr(const void *);
API void *VirtualAlloc(void *, U, U, U);
API int VirtualFree(void *, U, U);
API int IsBadReadPtr(const void *, U);
API int IsBadWritePtr(void *, U);
API int VirtualProtect(void *, U, U, U *);
API U VirtualQuery(void *, U *, U);
API U GetCurrentProcess(void);
API int FlushInstructionCache(U, const void *, U);
API U GetLastError(void);
API __declspec(noreturn) void ExitProcess(U);

__declspec(align(4096)) static unsigned char page[4096] = {1};
void mainCRTStartup(void) {
    U old = 0, info[7];
    if (!IsBadCodePtr(0) || !IsBadCodePtr(page) || IsBadCodePtr((const void *)mainCRTStartup))
        ExitProcess(7);
    void *data = VirtualAlloc(0, 4096, 0x3000, 4);
    if (!data || !IsBadCodePtr(data) || !VirtualFree(data, 0, 0x8000) || !IsBadCodePtr(data))
        ExitProcess(8);
    if (!VirtualProtect(page + 1, 7, 2, &old) || old != 4 ||
        VirtualQuery(page, info, sizeof info) != 28 || info[5] != 2)
        ExitProcess(1);
    if (IsBadReadPtr(page, sizeof page) || !IsBadWritePtr(page, 1) ||
        IsBadReadPtr(0, 0) || IsBadWritePtr(0, 0) ||
        !IsBadReadPtr(0, 1) || !IsBadWritePtr((void *)0xfffffff0u, 32))
        ExitProcess(4);
    if (!VirtualProtect(page, sizeof page, 4, &old) || old != 2 ||
        VirtualQuery(page, info, sizeof info) != 28 || info[5] != 4)
        ExitProcess(2);
    if (VirtualProtect(page, 0, 4, &old) || GetLastError() != 87 ||
        VirtualProtect(page, 1, 4, 0) || GetLastError() != 87 ||
        VirtualProtect((void *)0xfffffff0u, 32, 4, &old) || GetLastError() != 87 ||
        VirtualProtect(0, 1, 4, &old) || GetLastError() != 487)
        ExitProcess(3);
    if (IsBadWritePtr(page, sizeof page) || page[0] != 1)
        ExitProcess(5);
    U self = GetCurrentProcess();
    if (!FlushInstructionCache(self, page, sizeof page) ||
        !FlushInstructionCache(self, 0, 0) || FlushInstructionCache(0, page, 1) ||
        GetLastError() != 6 || FlushInstructionCache(self, (void *)0xfffffff0u, 32) ||
        GetLastError() != 87 || VirtualQuery(page, info, sizeof info) != 28 || info[5] != 4)
        ExitProcess(6);
    // A compiler writes code into private pages and then runs it.
    unsigned char *code = VirtualAlloc(0, 8192, 0x1000, 0x40); // a commit also reserves
    if (!code || IsBadCodePtr(code) || VirtualQuery(code, info, sizeof info) != 28 || info[5] != 0x40)
        ExitProcess(9);
    static const unsigned char text[] = {0xb8, 42, 0, 0, 0, 0xc3}; // mov eax, 42; ret
    for (U i = 0; i < sizeof text; ++i) code[i] = text[i];
    if (((int(__cdecl *)(void))code)() != 42)
        ExitProcess(10);
    if (!VirtualProtect(code, 1, 0x20, &old) || old != 0x40 || !IsBadWritePtr(code, 1) ||
        IsBadWritePtr(code + 4096, 1) || ((int(__cdecl *)(void))code)() != 42)
        ExitProcess(11);
    if (!VirtualProtect(code, 8192, 4, &old) || old != 0x20 || !IsBadCodePtr(code) || code[1] != 42)
        ExitProcess(12);
    if (!VirtualFree(code, 0, 0x8000) || VirtualProtect(code, 1, 4, &old) || GetLastError() != 487)
        ExitProcess(13);
    // MEM_TOP_DOWN takes the highest free place, whatever the protection.
    unsigned char *low = VirtualAlloc(0, 4096, 0x3000, 4), *top = VirtualAlloc(0, 0x50000, 0x102000, 0x40),
        *next = VirtualAlloc(0, 4096, 0x103000, 4);
    if (!low || !top || !next || (U)top & 0xffff || top <= low || next <= low || next >= top)
        ExitProcess(14);
    if (VirtualAlloc(top, 4096, 0x101000, 0x40) != top) // allowed for a commit, too
        ExitProcess(15);
    for (U i = 0; i < sizeof text; ++i) top[i] = text[i];
    next[0] = 1;
    if (((int(__cdecl *)(void))top)() != 42 || !VirtualFree(top, 0, 0x8000) ||
        !VirtualFree(next, 0, 0x8000) || !VirtualFree(low, 0, 0x8000))
        ExitProcess(16);
    ExitProcess(0);
}
