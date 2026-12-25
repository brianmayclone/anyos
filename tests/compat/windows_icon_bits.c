// SPDX-License-Identifier: MIT
// Icons and cursors from resource bits, and the Win32 errors of pipe states.
// Exit 0, or the failing line.
#include <stdint.h>
#define API __declspec(dllimport)
#define CALL __stdcall
typedef unsigned U;
typedef uintptr_t H;
typedef struct { U icon, x, y; H mask, color; } IconInfo;
typedef struct { int type, w, h, stride; uint16_t planes, bits; void *data; } Bitmap;
API __declspec(noreturn) void CALL ExitProcess(U);
API U CALL GetLastError(void);
API void CALL SetLastError(U);
API H CALL CreateIconFromResource(const void *, U, int, U);
API H CALL CreateIconFromResourceEx(const void *, U, int, U, int, int, U);
API int CALL GetIconInfo(H, IconInfo *);
API int CALL DestroyIcon(H);
API int CALL DestroyCursor(H);
API int CALL GetSystemMetrics(int);
API int CALL GetObjectW(H, int, void *);
API U CALL RtlNtStatusToDosError(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

// Hot spot, header, four pixels bottom-up and the mask.
static const U bits[] = {0x00010000, 40, 2, 4, 1 | 32 << 16, 0, 0, 0, 0, 0, 0,
                         0xff000001, 0xff000002, 0xff000003, 0x80000004, 0, 0};

static void measure(H h, int icon, int w, int v) {
    IconInfo info;
    Bitmap map;
    CHECK(h && GetIconInfo(h, &info) && info.icon == (U)icon);
    CHECK(GetObjectW(info.color, sizeof map, &map) && map.w == w && map.h == v);
    if (!icon) CHECK(info.x == 0 && info.y == (U)v / 2);
}

void CALL start(void) {
    const void *image = bits + 1;
    U size = sizeof bits - 4;
    H h = CreateIconFromResourceEx(image, size, 1, 0x30000, 0, 0, 0);
    measure(h, 1, 2, 2);
    CHECK(DestroyIcon(h));
    h = CreateIconFromResourceEx(image, size, 1, 0x30000, 16, 24, 0);
    measure(h, 1, 16, 24);
    CHECK(DestroyIcon(h));
    h = CreateIconFromResource(image, size, 1, 0x30000);
    measure(h, 1, GetSystemMetrics(11), GetSystemMetrics(12));
    CHECK(DestroyIcon(h));
    h = CreateIconFromResourceEx(bits, sizeof bits, 0, 0x30000, 0, 0, 0);
    measure(h, 0, 2, 2);
    CHECK(DestroyCursor(h));

    SetLastError(0);
    CHECK(!CreateIconFromResourceEx(0, size, 1, 0x30000, 0, 0, 0) && GetLastError());
    CHECK(!CreateIconFromResourceEx(image, 39, 1, 0x30000, 0, 0, 0));
    CHECK(!CreateIconFromResourceEx(image, 44, 1, 0x30000, 0, 0, 0));
    CHECK(!CreateIconFromResourceEx(image, size, 1, 0x10000, 0, 0, 0));

    CHECK(RtlNtStatusToDosError(0xc000014b) == 109); // broken
    CHECK(RtlNtStatusToDosError(0xc00000b0) == 233); // disconnected
    CHECK(RtlNtStatusToDosError(0xc00000b1) == 232); // closing
    CHECK(RtlNtStatusToDosError(0xc00000b2) == 535); // connected
    CHECK(RtlNtStatusToDosError(0xc00000b3) == 536); // listening
    CHECK(RtlNtStatusToDosError(0xc0000120) == 995); // cancelled
    CHECK(RtlNtStatusToDosError(0xc0001234) == 317); // unknown
    ExitProcess(0);
}
