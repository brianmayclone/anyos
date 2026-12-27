// SPDX-License-Identifier: MIT
// Painting into a buffer: it has the coordinates of its target, starts empty,
// and reaches the target only when the program asks for that.
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
typedef struct { int left, top, right, bottom; } Rect;
typedef struct { U size, flags; const Rect *exclude; const U *blend; } Params;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API H CreateCompatibleDC(H);
API H CreateDIBSection(H, const void *, U, void **, H, U);
API H SelectObject(H, H);
API H CreateSolidBrush(U);
API int FillRect(H, const Rect *, H);
API U BufferedPaintInit(void);
API U BufferedPaintUnInit(void);
API H BeginBufferedPaint(H, const Rect *, U, const Params *, H *);
API U EndBufferedPaint(H, int);
API U BufferedPaintClear(H, const Rect *);
API U BufferedPaintSetAlpha(H, const Rect *, uint8_t);
API U GetBufferedPaintBits(H, U **, int *);
API H GetBufferedPaintDC(H);
API H GetBufferedPaintTargetDC(H);
API U GetBufferedPaintTargetRect(H, Rect *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define TO(x, y) (to[(y) * 20 + (x)] & 0xffffff)

void mainCRTStartup(void) {
    const U header[10] = {40, 20, (U)-20, 32u << 16 | 1};
    volatile U *to = 0;
    const H target = CreateCompatibleDC(0), sheet = CreateDIBSection(0, header, 0, (void **)&to, 0, 0);
    CHECK(target && sheet && to && SelectObject(target, sheet));
    const H red = CreateSolidBrush(0x0000ff), green = CreateSolidBrush(0x00ff00);
    const Rect all = {0, 0, 20, 20}, box = {5, 5, 15, 15}, corner = {5, 5, 7, 6}, hole = {10, 10, 12, 12};
    Rect told;
    CHECK(FillRect(target, &all, red) && TO(6, 6) == 0xff0000);
    CHECK(!BufferedPaintInit());
#ifdef _M_IX86
    enum { FIRST = 2 }; // no bottom-up sections for 32-bit programs yet
#else
    enum { FIRST = 1 };
#endif
    for (U format = FIRST; format <= 2; ++format) { // bottom-up, then top-down
        H dc = 0;
        U *bits = 0;
        int row = 0;
        H paint = BeginBufferedPaint(target, &box, format, 0, &dc);
        CHECK(paint && dc && dc != target && GetBufferedPaintDC(paint) == dc && GetBufferedPaintTargetDC(paint) == target);
        CHECK(!GetBufferedPaintTargetRect(paint, &told) && told.left == 5 && told.bottom == 15);
        CHECK(!GetBufferedPaintBits(paint, &bits, &row) && bits && row >= 10 && !bits[0]);
        CHECK(FillRect(dc, &corner, green) && !BufferedPaintSetAlpha(paint, &corner, 0x80));
        const int first = format == 1 ? 9 * row : 0;
        CHECK(((volatile U *)bits)[first] == 0x8000ff00 && ((volatile U *)bits)[first + 1] == 0x8000ff00);
        CHECK(!((volatile U *)bits)[first + 2] && TO(5, 5) == 0xff0000);
        CHECK(!EndBufferedPaint(paint, 0) && TO(5, 5) == 0xff0000 && EndBufferedPaint(paint, 1));
    }
    // Everything but the excluded part arrives, and nothing beside the box.
    const Params params = {sizeof params, 1, &hole, 0};
    H dc = 0, paint = BeginBufferedPaint(target, &box, 0, &params, &dc);
    CHECK(paint && FillRect(dc, &all, green) && !BufferedPaintClear(paint, &corner) && !EndBufferedPaint(paint, 1));
    CHECK(TO(5, 5) == 0);
    CHECK(TO(8, 5) == 0x00ff00 && TO(14, 14) == 0x00ff00);
    CHECK(TO(10, 10) == 0xff0000);
    CHECK(TO(4, 5) == 0xff0000 && TO(15, 15) == 0xff0000);
    CHECK(FillRect(target, &hole, green) && TO(10, 10) == 0x00ff00); // the clipping of the target is as before
    // With a blend function an empty buffer changes nothing.
    const U blend = 0x01ff0000;
    const Params mixed = {sizeof mixed, 1, 0, &blend};
    paint = BeginBufferedPaint(target, &box, 2, &mixed, &dc);
    CHECK(paint && !EndBufferedPaint(paint, 1) && TO(8, 5) == 0x00ff00);
    dc = 1;
    CHECK(!BeginBufferedPaint(0, &box, 2, 0, &dc) && !dc);
    CHECK(GetBufferedPaintTargetRect(1, &told) && !told.right && !GetBufferedPaintDC(1));
    CHECK(!BufferedPaintUnInit());
    ExitProcess(0);
}
