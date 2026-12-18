// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API U LoadLibraryA(const char *);
API void *GetProcAddress(U, const char *);
API __declspec(noreturn) void ExitProcess(U);
API W *SysAllocStringByteLen(const char *, U);
API void SysFreeString(W *);
API U SysStringLen(const W *);
API U SysStringByteLen(const W *);
API U VariantCopy(void *, const void *);
void mainCRTStartup(void) {
    U mod = LoadLibraryA("oleaut32.dll");
    if (!mod || GetProcAddress(mod, "SysAllocStringByteLen") != SysAllocStringByteLen ||
        GetProcAddress(mod, (const char *)150) != SysAllocStringByteLen)
        ExitProcess(1);
    W *s = SysAllocStringByteLen("A\0B", 3);
    if (!s || SysStringLen(s) != 1 || SysStringByteLen(s) != 3 ||
        s[0] != 'A' || s[1] != 'B' || s[2])
        ExitProcess(2);
    U src[] = {8, 0, (U)s, 0}, dest[4] = {0};
    if (VariantCopy(dest, src) || dest[0] != 8 || dest[2] == (U)s)
        ExitProcess(3);
    SysFreeString(s);
    s = (W *)dest[2];
    if (SysStringByteLen(s) != 3 || s[1] != 'B' || s[2])
        ExitProcess(4);
    SysFreeString(s);
    s = SysAllocStringByteLen(0, 0);
    if (!s || *s || SysStringByteLen(s) || SysAllocStringByteLen(0, UINT32_MAX))
        ExitProcess(5);
    SysFreeString(s);
    ExitProcess(0);
}
