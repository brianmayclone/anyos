// SPDX-License-Identifier: MIT
// VirtualProtect and VirtualQuery on mapped images and files. A program may
// change its own copy of an image, never the file. PE32 and PE32+.
#include <stdint.h>
#include <stddef.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
typedef unsigned char B;
#define API __declspec(dllimport) __stdcall
API void ExitProcess(U);
API U GetLastError(void);
API U GetModuleFileNameW(H, W *, U);
API H CreateFileW(const W *, U, U, void *, U, U, H);
API H CreateFileMappingW(H, void *, U, U, U, const W *);
API void *MapViewOfFile(H, U, U, U, size_t);
API int UnmapViewOfFile(const void *);
API int CloseHandle(H);
API int VirtualProtect(void *, size_t, U, U *);
API size_t VirtualQuery(const void *, void *, size_t);
API int IsBadReadPtr(const void *, size_t);
API int IsBadWritePtr(void *, size_t);
typedef struct {
    B *base, *allocation;
    U initial;
    size_t bytes;
    U state, protect, type;
} Region;
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static U protection(const void *p, size_t *bytes) {
    Region r;
    CHECK(VirtualQuery(p, &r, sizeof r) == sizeof r && r.state == 0x1000);
    if (bytes) *bytes = r.bytes;
    return r.protect;
}
// Initialized data of the program itself. Nothing writes to it before.
#pragma section(".fresh", read, write)
__declspec(allocate(".fresh")) volatile U fresh[1024] = {42};
void mainCRTStartup(void) {
    static W name[260];
    U old = 0;
    size_t run;
    // Restoring the protection that was reported leaves the page writable.
    U seen = protection((void *)fresh, 0);
    CHECK(seen == 4 || seen == 8);
    CHECK(VirtualProtect((void *)fresh, 4, 4, &old) && old == seen);
    fresh[0]++;
    CHECK(VirtualProtect((void *)fresh, 4, old, &old) && old == 4);
    fresh[0]++;
    CHECK(fresh[0] == 44);
    CHECK(GetModuleFileNameW(0, name, 260));
    H file = CreateFileW(name, 0x80000000, 1, 0, 3, 0, 0);
    CHECK(file != UINTPTR_MAX);
    H image = CreateFileMappingW(file, 0, 0x1000002, 0, 0, 0), data = CreateFileMappingW(file, 0, 2, 0, 0, 0);
    CHECK(image && data);

    // An image: the first page becomes writable on its own.
    B *a = MapViewOfFile(image, 4, 0, 0, 0), *b = MapViewOfFile(image, 4, 0, 0, 0);
    CHECK(a && b && a != b && a[0] == 'M' && b[0] == 'M');
    CHECK(IsBadWritePtr(a, 1));
    CHECK(VirtualProtect(a, 512, 4, &old) && old == 2);
    CHECK(protection(a, &run) == 8 && run == 4096); // Not written to yet
    a[0] = 'X';
    a[511] ^= 0x55;
    CHECK(a[0] == 'X' && b[0] == 'M' && a[1] == 'Z');
    CHECK(protection(a, 0) == 4 && protection(a + 4096, 0) == 2 && protection(b, 0) == 2);
    CHECK(VirtualProtect(a, 1, 2, &old) && old == 4 && IsBadWritePtr(a, 1) && a[0] == 'X');
    CHECK(VirtualProtect(a, 1, 0x20, &old) && old == 2 && protection(a, 0) == 0x20);
    CHECK(VirtualProtect(a, 1, 1, &old) && old == 0x20 && IsBadReadPtr(a, 1) && protection(a, 0) == 1);
    CHECK(VirtualProtect(a, 1, 4, &old) && old == 1 && a[0] == 'X');
    CHECK(!VirtualProtect(a, 1, 3, &old) && GetLastError() == 87);
    CHECK(UnmapViewOfFile(a));
    a = MapViewOfFile(image, 4, 0, 0, 0);
    CHECK(a && a[0] == 'M');

    // Data opened for reading can be hidden, not written.
    B *c = MapViewOfFile(data, 4, 0, 0, 0);
    CHECK(c && c[0] == 'M' && !VirtualProtect(c, 1, 4, &old) && GetLastError() == 87);
    CHECK(VirtualProtect(c, 1, 1, &old) && old == 2 && IsBadReadPtr(c, 1));
    CHECK(VirtualProtect(c, 1, 2, &old) && old == 1 && c[0] == 'M' && IsBadWritePtr(c, 1));
    CHECK(UnmapViewOfFile(a) && UnmapViewOfFile(b) && UnmapViewOfFile(c));

    // Shared memory stays shared after a change of protection.
    H shared = CreateFileMappingW(UINTPTR_MAX, 0, 4, 0, 8192, 0);
    volatile B *d = MapViewOfFile(shared, 6, 0, 0, 0), *e = MapViewOfFile(shared, 6, 0, 0, 0);
    CHECK(d && e);
    d[0] = 1;
    CHECK(VirtualProtect((void *)d, 1, 2, &old) && old == 4 && IsBadWritePtr((void *)d, 1));
    e[0] = 2;
    CHECK(d[0] == 2 && VirtualProtect((void *)d, 1, 4, &old) && old == 2);
    d[0] = 3;
    CHECK(e[0] == 3 && UnmapViewOfFile((void *)d) && UnmapViewOfFile((void *)e));
    CHECK(CloseHandle(shared) && CloseHandle(image) && CloseHandle(data) && CloseHandle(file));
    ExitProcess(0);
}
