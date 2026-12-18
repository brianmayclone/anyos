// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
typedef uint64_t H;
typedef struct { void *base, *allocation; U initial, pad; H size; U state, protection, kind, tail; } Info;
#define API __declspec(dllimport)
API void *VirtualAlloc(void *, H, U, U);
API int VirtualFree(void *, H, U);
API int VirtualProtect(void *, H, U, U *);
API H VirtualQuery(void *, Info *, H);
API __declspec(noreturn) void ExitProcess(U);

void mainCRTStartup(void) {
    Info info;
    unsigned char *p = VirtualAlloc(0, 65536, 0x2000, 1);
    if (!p || ((H)p & 65535) || VirtualQuery(p, &info, sizeof info) != sizeof info ||
        info.size != 65536 || info.state != 0x2000 || info.protection || info.initial != 1)
        ExitProcess(1);
    if (VirtualAlloc(p, 8192, 0x1000, 4) != p || p[0] || p[8191])
        ExitProcess(2);
    p[0] = 37;
    p[8191] = 42;
    if (VirtualAlloc(p + 5, 8192, 0x1000, 4) != p || p[0] != 37 || p[8191] != 42 ||
        p[8192] || !VirtualQuery(p, &info, sizeof info) || info.size != 12288 ||
        info.state != 0x1000 || info.protection != 4 || info.allocation != p)
        ExitProcess(3);
    if (!VirtualQuery(p + 12288, &info, sizeof info) || info.state != 0x2000 ||
        info.size != 65536 - 12288 || VirtualAlloc(p + 61440, 4097, 0x1000, 4))
        ExitProcess(4);
    if (VirtualFree(p + 4096, 0, 0x8000) || VirtualFree(p, 4096, 0x8000) ||
        !VirtualFree(p, 0, 0x8000) || VirtualFree(p, 0, 0x8000) ||
        VirtualAlloc(p, 4096, 0x1000, 4))
        ExitProcess(5);
    // Change only write access on a private code page. Do not modify code.
    void *code = (void *)mainCRTStartup;
    static U data;
    U old;
    if (!VirtualProtect(code, 1, 0x40, &old) || old != 0x20 ||
        !VirtualQuery(code, &info, sizeof info) || info.protection != 0x40)
        ExitProcess(6);
    if (!VirtualProtect(code, 1, 0x20, &old) || old != 0x40 ||
        !VirtualQuery(code, &info, sizeof info) || info.protection != 0x20)
        ExitProcess(7);
    if (VirtualProtect(&data, 1, 0x40, &old) || VirtualProtect(code, ~(H)0, 0x40, &old) ||
        !VirtualQuery(&data, &info, sizeof info) || info.protection != 4)
        ExitProcess(8);
    ExitProcess(0);
}
