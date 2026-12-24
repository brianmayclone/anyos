// SPDX-License-Identifier: MIT
// GradientFill, TransparentBlt and AlphaBlend under their GDI32 names. The
// exit code names the first check that failed.
typedef unsigned U;
typedef unsigned short W;
typedef void *H;
#define API __declspec(dllimport)
typedef struct { int x, y; W red, green, blue, alpha; } Vertex;
typedef struct { U size; int width, height; W planes, bits; U rest[6]; } Header;
API int GradientFill(H, const Vertex *, U, const U *, U, U);
API int TransparentBlt(H, int, int, int, int, H, int, int, int, int, U);
API int GdiGradientFill(H, const Vertex *, U, const U *, U, U);
API int GdiTransparentBlt(H, int, int, int, int, H, int, int, int, int, U);
API int GdiAlphaBlend(H, int, int, int, int, H, int, int, int, int, U);
API H CreateCompatibleDC(H);
API H CreateDIBSection(H, const Header *, U, U **, H, U);
API H SelectObject(H, H);
API H CreateRectRgn(int, int, int, int);
API int SelectClipRgn(H, H);
API U GetLastError(void);
API _Noreturn void ExitProcess(U);
#define CHECK(n, what) do { if (!(what)) ExitProcess(n); } while (0)
enum { SIDE = 64 };
static U *a, *b;
static U at(const U *p, int x, int y) { return p[y * SIDE + x] & 0xffffff; }
static void clear(U *p, U color) { for (int i = 0; i < SIDE * SIDE; ++i) p[i] = color; }

void mainCRTStartup(void) {
    const Header header = {sizeof header, SIDE, -SIDE, 1, 32, {0}};
    H da = CreateCompatibleDC(0), db = CreateCompatibleDC(0);
    CHECK(1, SelectObject(da, CreateDIBSection(da, &header, 0, &a, 0, 0)) && SelectObject(db, CreateDIBSection(db, &header, 0, &b, 0, 0)));

    // From blue to red, once downwards and once from right to left
    Vertex v[6] = {{8, 8, 0, 0, 0xff00, 0}, {24, 40, 0xff00, 0, 0, 0}};
    const U pair[2] = {0, 1};
    clear(a, 0x123456);
    CHECK(2, GradientFill(da, v, 2, pair, 1, 1));
    CHECK(3, at(a, 8, 8) == 0x0000ff && at(a, 23, 8) == 0x0000ff && at(a, 8, 24) == 0x7f007f);
    CHECK(4, at(a, 7, 8) == 0x123456 && at(a, 24, 8) == 0x123456 && at(a, 8, 40) == 0x123456 && (at(a, 8, 39) >> 16) >= 0xf0);
    v[0].x = 24, v[1].x = 8;
    clear(a, 0);
    CHECK(5, GdiGradientFill(da, v, 2, pair, 1, 0));
    CHECK(6, at(a, 8, 8) == 0xff0000 && at(a, 16, 39) == 0x7f007f && !at(a, 24, 8) && (at(a, 23, 20) & 255) >= 0xe0);

    // Two triangles make a square without a gap and without a foreign pixel
    static const Vertex corners[4] = {{4, 4, 0xff00, 0xff00, 0, 0}, {60, 4, 0xff00, 0, 0, 0}, {60, 60, 0xff00, 0xff00, 0, 0}, {4, 60, 0xff00, 0, 0, 0}};
    static const U two[6] = {0, 1, 2, 0, 2, 3};
    clear(a, 0x55);
    CHECK(7, GradientFill(da, corners, 4, two, 2, 2));
    for (int y = 0; y < SIDE; ++y)
        for (int x = 0; x < SIDE; ++x) {
            const int inside = x >= 4 && x < 60 && y >= 4 && y < 60;
            CHECK(8, inside ? at(a, x, y) >> 16 >= 0xfe && !(at(a, x, y) & 255) : at(a, x, y) == 0x55);
        }
    CHECK(9, (at(a, 32, 32) >> 8 & 255) >= 0xfe && (at(a, 58, 5) >> 8 & 255) < 0x10); // the diagonal stays yellow
    static const U wrong[2] = {0, 9};
    CHECK(10, !GradientFill(da, v, 2, wrong, 1, 0) && GetLastError() == 87);

    // The clip region holds
    clear(a, 0);
    SelectClipRgn(da, CreateRectRgn(0, 0, 16, 16));
    CHECK(11, GradientFill(da, v, 2, pair, 1, 1) && at(a, 8, 8) == 0xff && !at(a, 20, 8) && !at(a, 8, 20));
    SelectClipRgn(da, 0);

    // Magenta is left out, also when the copy is enlarged
    clear(a, 0x222222);
    clear(b, 0xff00ff);
    b[0] = 0x00ff00, b[SIDE + 1] = 0x0000ff;
    CHECK(12, TransparentBlt(da, 10, 10, 2, 2, db, 0, 0, 2, 2, 0xff00ff));
    CHECK(13, at(a, 10, 10) == 0x00ff00 && at(a, 11, 10) == 0x222222 && at(a, 11, 11) == 0x0000ff);
    CHECK(14, GdiTransparentBlt(da, 20, 20, 8, 8, db, 0, 0, 2, 2, 0xff00ff));
    CHECK(15, at(a, 20, 20) == 0x00ff00 && at(a, 23, 23) == 0x00ff00 && at(a, 24, 20) == 0x222222 && at(a, 27, 27) == 0x0000ff);
    clear(b, 0xffffffff);
    CHECK(16, GdiAlphaBlend(da, 40, 40, 4, 4, db, 0, 0, 4, 4, 128 << 16) && at(a, 40, 40) != 0x222222 && at(a, 40, 40) != 0xffffff);
    ExitProcess(0);
}
