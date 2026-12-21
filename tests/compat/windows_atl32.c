// SPDX-License-Identifier: MIT
// Resolve the same dynamic entry points as ATL on a Windows desktop.
#include <stdint.h>
typedef uint32_t U;
typedef U (__stdcall *Proc)(U, U, U, U);
#define API __declspec(dllimport) __stdcall
U API LoadLibraryW(const uint16_t *);
API void *GetProcAddress(U, const char *);
U API VirtualQuery(const void *, U *, U);
__declspec(noreturn) void API ExitProcess(U);

static void (__stdcall *release)(void *);
static void *second;
static U __stdcall receive(U object, U msg, U w, U l) {
    if (msg != 0x401 || w != 0xfedcba98 || l != 0x81234567) ExitProcess(9);
    if (object == 2) release(second);
    return object + 0x80000000;
}

void mainCRTStartup(void) {
    U m = LoadLibraryW(L"atlthunk.dll");
    if (!m) ExitProcess(1);
    void *(__stdcall *allocate)(void) = GetProcAddress(m, "AtlThunk_AllocateData");
    void (__stdcall *init)(void *, Proc, U) = GetProcAddress(m, "AtlThunk_InitData");
    Proc (__stdcall *code)(void *) = GetProcAddress(m, "AtlThunk_DataToCode");
    release = GetProcAddress(m, "AtlThunk_FreeData");
    if (!allocate || !init || !code || !release) ExitProcess(2);
    void *first = allocate();
    second = allocate();
    if (!first || !second || first == second) ExitProcess(3);
    init(first, receive, 1);
    init(second, receive, 2);
    Proc a = code(first), b = code(second);
    if (!a || !b || a == b) ExitProcess(4);
    U info[7];
    if (VirtualQuery(a, info, sizeof info) != sizeof info || info[5] != 0x20 ||
        VirtualQuery(first, info, sizeof info) != sizeof info || info[5] != 4) ExitProcess(5);
    if (a(123, 0x401, 0xfedcba98, 0x81234567) != 0x80000001 ||
        b(456, 0x401, 0xfedcba98, 0x81234567) != 0x80000002) ExitProcess(6);
    init(first, receive, 3);
    if (code(first) != a || a(789, 0x401, 0xfedcba98, 0x81234567) != 0x80000003)
        ExitProcess(7);
    release(first);
    for (U i = 0; i < 2048; ++i) {
        void *slot = allocate();
        if (!slot) ExitProcess(8);
        release(slot);
    }
    ExitProcess(0);
}
