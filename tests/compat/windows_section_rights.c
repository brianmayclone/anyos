// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uintptr_t H;
typedef unsigned U;
#define API __declspec(dllimport) __stdcall
typedef struct {
    H base, allocation;
    U initial;
    H size;
    U state, protection, type;
} Region;
API H VirtualQuery(const void *, Region *, H);
API H CreateFileMappingW(H, void *, U, U, U, const uint16_t *);
API U *MapViewOfFile(H, U, U, U, H);
API int UnmapViewOfFile(const void *);
API int CloseHandle(H);
API U GetLastError(void);
API int GetHandleInformation(H, U *);
API int DuplicateHandle(H, H, H, H *, U, int, U);
API __declspec(noreturn) void ExitProcess(U);

void mainCRTStartup(void) {
    const H self = UINTPTR_MAX;
    H section = CreateFileMappingW(self, 0, 4, 0, 8192, 0), reduced, copy, denied;
    U flags;
    U *source = MapViewOfFile(section, 2, 0, 0, 0);
    if (!source)
        ExitProcess(1);
    *source = 0x12345678;
    if (!DuplicateHandle(self, section, self, &reduced, 5, 1, 0))
        ExitProcess(2);
    if (!GetHandleInformation(reduced, &flags) || flags != 1 ||
        !DuplicateHandle(self, reduced, self, &copy, 0, 0, 2) ||
        !GetHandleInformation(copy, &flags) || flags)
        ExitProcess(3);
    if (DuplicateHandle(self, copy, self, &denied, 6, 0, 0) || GetLastError() != 5 ||
        MapViewOfFile(reduced, 2, 0, 0, 0) || GetLastError() != 5 ||
        MapViewOfFile(copy, 2, 0, 0, 0) || GetLastError() != 5)
        ExitProcess(4);
    if (!CloseHandle(section) || !CloseHandle(reduced))
        ExitProcess(5);
    U *view = MapViewOfFile(copy, 4, 0, 0, 0);
    if (!view || *view != *source || !CloseHandle(copy))
        ExitProcess(6);
    Region r;
    if (VirtualQuery(source, &r, sizeof r) != sizeof r || r.base != (H)source ||
        r.allocation != (H)source || r.size != 8192 || r.state != 0x1000 ||
        r.type != 0x40000 || r.initial != 4 || r.protection != 4)
        ExitProcess(8);
    if (VirtualQuery(view + 1025, &r, sizeof r) != sizeof r || r.base != (H)view + 4096 ||
        r.allocation != (H)view || r.size != 4096 || r.state != 0x1000 ||
        r.type != 0x40000 || r.initial != 2 || r.protection != 2)
        ExitProcess(9);
    *source = 7;
    if (*view != 7 || !UnmapViewOfFile(source) || !UnmapViewOfFile(view))
        ExitProcess(7);
    ExitProcess(0);
}
