// SPDX-License-Identifier: MIT
// A data-only PE32+ image, never loaded as an executable. The virtual
// section begins at 4096 while the corresponding file payload is at 512.
#include <stdint.h>
typedef uintptr_t H;
typedef unsigned U;
typedef uint16_t W;
#define API __declspec(dllimport)
API H VirtualQuery(const void *, void *, H);
API const void *ImageNtHeader(const void *);
API H CreateFileW(const W *, U, U, void *, U, U, H);
API int DeleteFileW(const W *);
API int CloseHandle(H);
API U GetLastError(void);
API int WriteFile(H, const void *, U, U *, void *);
API U SetFilePointer(H, int, void *, U);
API H CreateFileMappingW(H, void *, U, U, U, const W *);
API void *MapViewOfFile(H, U, U, U, H);
API int UnmapViewOfFile(const void *);
API __declspec(noreturn) void ExitProcess(U);

static U image[256] = {
    [0] = 0x5a4d, [15] = 0x80,
    [0x80/4] = 0x4550, [0x84/4] = 0x18664, [0x94/4] = 0x202200f0,
    [0x98/4] = 0x20b, [0xb0/4] = 0x80000000, [0xb4/4] = 1,
    [0xb8/4] = 4096, [0xbc/4] = 512, [0xd0/4] = 8192, [0xd4/4] = 512,
    [0xdc/4] = 3, [0x104/4] = 16,
    [0x188/4] = 0x7461642e, [0x18c/4] = 'a',
    [0x190/4] = 4096, [0x194/4] = 4096, [0x198/4] = 512,
    [0x19c/4] = 512, [0x1ac/4] = 0x40000040,
    [128] = 0x1234abcd, [255] = 0x87654321
};
static void write_image(H h) {
    U n;
    if (SetFilePointer(h,0,0,0) || !WriteFile(h,image,sizeof image,&n,0) || n != sizeof image)
        ExitProcess(2);
}
static int inspect(H file, U flags, U type) {
    H mapping = CreateFileMappingW(file, 0, flags, 0, 0, 0);
    if (!mapping) return 0;
    const U *view = MapViewOfFile(mapping, 4, 0, 0, 0);
    if (!CloseHandle(mapping) || !view) return 0;
    struct {
        H base, allocation;
        U initial, partition;
        H size;
        U state, protection, type, pad;
    } info;
    if (VirtualQuery(view, &info, sizeof info) != sizeof info || info.type != type ||
        info.base != (H)view || info.allocation != (H)view || info.state != 0x1000 ||
        info.initial != 2 || info.protection != 2) return 0;
    if (type == 0x1000000) {
        if (ImageNtHeader(view) != view + 0x80 / 4 ||
            VirtualQuery(view + 1024, &info, sizeof info) != sizeof info ||
            info.type != type || info.allocation != (H)view || info.protection != 2)
            return 0;
    } else if (ImageNtHeader(view)) return 0;
    return UnmapViewOfFile(view);
}
void mainCRTStartup(void) {
    const W *name = L"wxe-image-section-probe.bin";
    H h = CreateFileW(name,0xc0000000,3,0,1,0,0);
    if (h == UINTPTR_MAX) ExitProcess(1);
    write_image(h);
    if (!inspect(h, 2, 0x40000)) ExitProcess(9);
    if (!inspect(h, 0x1000002, 0x1000000)) ExitProcess(10);
    if (!inspect(h, 0x11000002, 0x1000000)) ExitProcess(11);
    H m = CreateFileMappingW(h,0,0x1000002,0,0,0);
    if (!m || SetFilePointer(h,0,0,1) != sizeof image) ExitProcess(3);
    if (MapViewOfFile(m,2,0,0,0) || GetLastError() != 5 || MapViewOfFile(m,0x24,0,0,0))
        ExitProcess(4);
    // An image needs no access right, a plain file does.
    const U *bare = MapViewOfFile(m,0,0,0,0);
    if (!bare || bare[0] != 0x5a4d || bare[1024] != 0x1234abcd || !UnmapViewOfFile(bare)) ExitProcess(12);
    H plain = CreateFileMappingW(h,0,2,0,0,0);
    if (!plain || MapViewOfFile(plain,0,0,0,0) || !CloseHandle(plain)) ExitProcess(13);
    const U *view = MapViewOfFile(m,4,0,0,0);
    if (!view || !CloseHandle(m)) ExitProcess(5);
    image[0x19c/4] = 1024;
    write_image(h);
    if (CreateFileMappingW(h,0,0x1000002,0,0,0) || GetLastError() != 193)
        ExitProcess(6);
    // The section of a very large image takes no memory until it is mapped.
    image[0x19c/4] = 512, image[0x190/4] = 0x17fff000, image[0xd0/4] = 0x18000000;
    write_image(h);
    H large[8];
    for (int i = 0; i < 8; ++i)
        if (!(large[i] = CreateFileMappingW(h,0,0x1000002,0,0,0))) ExitProcess(14);
    for (int i = 0; i < 8; ++i)
        if (!CloseHandle(large[i])) ExitProcess(15);
    if (!CloseHandle(h) || !DeleteFileW(name)) ExitProcess(7);
    if (view[0] != 0x5a4d || view[128] || view[1024] != 0x1234abcd ||
        view[1151] != 0x87654321 || view[1152] || view[2047] || !UnmapViewOfFile(view))
        ExitProcess(8);
    ExitProcess(0);
}
