// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API uintptr_t LoadLibraryA(const char *);
API void *GetProcAddress(uintptr_t, const char *);
API __declspec(noreturn) void ExitProcess(U);
API W *SysAllocStringByteLen(const char *, U);
API void SysFreeString(W *);
API U SysStringLen(const W *);
API U SysStringByteLen(const W *);
API U VariantCopy(void *, const void *);
void mainCRTStartup(void) {
    uintptr_t mod = LoadLibraryA("oleaut32.dll");
    if (!mod || GetProcAddress(mod, "SysAllocStringByteLen") != SysAllocStringByteLen ||
        GetProcAddress(mod, (const char *)150) != SysAllocStringByteLen)
        ExitProcess(1);
    W *s = SysAllocStringByteLen("A\0B", 3);
    if (!s || SysStringLen(s) != 1 || SysStringByteLen(s) != 3 ||
        s[0] != 'A' || s[1] != 'B' || s[2])
        ExitProcess(2);
    struct Variant {
        W type, reserved[3];
        W *value;
        uintptr_t unused;
    } src = {.type = 8, .value = s}, dest = {0};
    _Static_assert(sizeof(struct Variant) == 8 + 2 * sizeof(uintptr_t), "VARIANT ABI");
    if (VariantCopy(&dest, &src) || dest.type != 8 || dest.value == s || !dest.value)
        ExitProcess(3);
    SysFreeString(s);
    s = dest.value;
    if (SysStringByteLen(s) != 3 || s[1] != 'B' || s[2])
        ExitProcess(4);
    SysFreeString(s);
    s = SysAllocStringByteLen(0, 0);
    if (!s || *s || SysStringByteLen(s) || SysAllocStringByteLen(0, UINT32_MAX))
        ExitProcess(5);
    SysFreeString(s);
    ExitProcess(0);
}
