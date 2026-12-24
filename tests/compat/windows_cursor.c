// SPDX-License-Identifier: MIT
// Pointers from the resources of a program and from files: size, hot spot, sharing, and the
// pixels that invert the screen. Exits with 0.
#include <stdint.h>
#include "cursor_file.h"
typedef uintptr_t H;
typedef uint32_t U;
#define API __declspec(dllimport)
typedef struct { U icon, x, y; H mask, color; } Info;
typedef struct { U size; int width, height; uint16_t planes, depth; U rest[6]; U colors[2]; } Bits;
API H __stdcall GetModuleHandleA(const char *);
API __declspec(noreturn) void __stdcall ExitProcess(U);
API H __stdcall LoadCursorA(H, const char *);
API H __stdcall LoadCursorW(H, const uint16_t *);
API H __stdcall LoadImageW(H, const uint16_t *, U, int, int, U);
API int __stdcall DestroyCursor(H);
API int __stdcall GetIconInfo(H, Info *);
API H __stdcall LoadCursorFromFileW(const uint16_t *);
API U __stdcall GetTempPathW(U, uint16_t *);
API H __stdcall CreateFileW(const uint16_t *, U, U, const void *, U, U, H);
API int __stdcall WriteFile(H, const void *, U, U *, void *);
API int __stdcall CloseHandle(H);
API int __stdcall DeleteFileW(const uint16_t *);
API U __stdcall GetLastError(void);
API H __stdcall CreateCompatibleDC(H);
API int __stdcall GetDIBits(H, H, U, U, void *, Bits *, U);
API int __stdcall DeleteObject(H);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
#define ID(n) ((const uint16_t *)(uintptr_t)(n))

static U pixels[64 * 64];
// Fetch the image top down; report its hot spot and compare its size.
static int fetch(H cursor, int size, Info *info) {
    if (!GetIconInfo(cursor, info) || info->icon) return 0;
    Bits bits = {40, size, -size, 1, 32, {0}, {0}};
    H dc = CreateCompatibleDC(0);
    int rows = GetDIBits(dc, info->color, 0, (U)size, pixels, &bits, 0);
    return DeleteObject(info->mask) && DeleteObject(info->color) && rows == size;
}
// Load DATA as a file the ways programs do.
static int from_file(const void *data, U size) {
    uint16_t path[300];
    U n = GetTempPathW(260, path), done = 0;
    for (const uint16_t *p = L"wxe-cursor.tmp"; (path[n++] = *p); ++p) {}
    H file = CreateFileW(path, 0x40000000, 0, 0, 2, 0, 0);
    if (file == (H)-1 || !WriteFile(file, data, size, &done, 0) || done != size || !CloseHandle(file)) return 0;
    Info info;
    H natural = LoadImageW(0, path, 2, 0, 0, 0x10), system = LoadCursorFromFileW(path);
    H small = LoadImageW(0, path, 2, 16, 16, 0x10);
    int ok = natural && fetch(natural, 48, &info) && info.x == 7 && info.y == 11 && (pixels[0] & 0xffffff) == 0xffffff &&
             system && fetch(system, 32, &info) && info.x == 5 && info.y == 9 &&
             small && fetch(small, 16, &info) && info.x == 2 && info.y == 4 &&
             !LoadImageW(0, path, 1, 0, 0, 0x10); // not an icon
    return DestroyCursor(natural) && DestroyCursor(system) && DestroyCursor(small) && DeleteFileW(path) && ok &&
           !LoadCursorFromFileW(path) && GetLastError() == 2;
}
void mainCRTStartup(void) {
    H self = GetModuleHandleA(0);
    Info info;
    H one = LoadCursorW(self, ID(7));
    CHECK(1, one && one == LoadCursorW(self, ID(7)) && one == LoadCursorA(self, "#7"));
    CHECK(2, fetch(one, 32, &info) && info.x == 5 && info.y == 9);
    // See windows_cursor.py: a white dot, an inverted one, the rest empty.
    CHECK(3, (pixels[0] & 0xffffff) == 0xffffff && !(pixels[1] & 0xffffff));
#ifdef _M_X64
    CHECK(4, pixels[0] >> 24 == 255 && pixels[1] >> 24 == 255 && !(pixels[2] >> 24));
#endif
    H large = LoadImageW(self, ID(7), 2, 48, 48, 0);
    CHECK(5, large && large != one && fetch(large, 48, &info) && info.x == 7 && info.y == 11);
    H small = LoadImageW(self, ID(7), 2, 16, 16, 0);
    CHECK(6, small && fetch(small, 16, &info) && info.x == 2 && info.y == 4);
    CHECK(7, !LoadCursorW(self, ID(8)) && !LoadImageW(self, ID(7), 2, 200, 200, 0));
    CHECK(8, DestroyCursor(one) && GetIconInfo(one, &info)); // shared
    CHECK(9, DestroyCursor(large) && DestroyCursor(small) && !GetIconInfo(large, &info));
    CHECK(10, from_file(cursor_file, sizeof cursor_file));
    CHECK(11, from_file(animated_file, sizeof animated_file));
    ExitProcess(0);
}
