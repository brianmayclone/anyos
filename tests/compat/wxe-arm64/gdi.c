// SPDX-License-Identifier: MIT
// Exercise both DIB orientations and the ninth ARM64 argument of BitBlt.
typedef unsigned DWORD;
typedef void *HANDLE;
typedef struct {
    DWORD size;
    int width, height;
    unsigned short planes, depth;
    DWORD compression, image_size;
    int x_resolution, y_resolution;
    DWORD colors, important;
} BITMAPINFOHEADER;
_Static_assert(sizeof(BITMAPINFOHEADER) == 40, "DIB header ABI");

#define IMPORT __declspec(dllimport)
IMPORT HANDLE CreateCompatibleDC(HANDLE);
IMPORT HANDLE CreateDIBSection(HANDLE, const BITMAPINFOHEADER *, DWORD, void **, HANDLE, DWORD);
IMPORT HANDLE SelectObject(HANDLE, HANDLE);
IMPORT int BitBlt(HANDLE, int, int, int, int, HANDLE, int, int, DWORD);
IMPORT int DeleteObject(HANDLE);
IMPORT int DeleteDC(HANDLE);
IMPORT __declspec(noreturn) void ExitProcess(DWORD);

enum { WIDTH = 11, HEIGHT = 9, SRCCOPY = 0x00cc0020, BACKGROUND = 0x00c5a873 };
typedef struct {
    HANDLE dc, bitmap, previous;
    DWORD *bits;
} Surface;

static void create(Surface *s, int height) {
    static BITMAPINFOHEADER info = {
        .size = sizeof(info), .width = WIDTH, .planes = 1, .depth = 32
    };
    info.height = height;
    s->dc = CreateCompatibleDC(0);
    if (!s->dc) ExitProcess(61);
    void *bits = 0;
    s->bitmap = CreateDIBSection(s->dc, &info, 0, &bits, 0, 0);
    if (!s->bitmap || !bits) ExitProcess(62);
    s->bits = bits;
    s->previous = SelectObject(s->dc, s->bitmap);
    if (!s->previous || s->previous == (HANDLE)-1) ExitProcess(63);
}

static void destroy(Surface *s) {
    if (SelectObject(s->dc, s->previous) != s->bitmap) ExitProcess(64);
    if (!DeleteObject(s->bitmap) || !DeleteDC(s->dc)) ExitProcess(65);
}

static DWORD pattern(int x, int y) {
    return ((x + 1) << 16) | ((y + 1) << 8) | (x * 7 + y * 13);
}

void mainCRTStartup(void) {
    Surface src, dst;
    create(&src, -HEIGHT); // top down
    create(&dst, HEIGHT);  // bottom up
    if (src.bits == dst.bits) ExitProcess(66);
    for (int y = 0; y < HEIGHT; y++) {
        for (int x = 0; x < WIDTH; x++) {
            src.bits[y * WIDTH + x] = pattern(x, y);
            dst.bits[y * WIDTH + x] = BACKGROUND;
        }
    }

    if (!BitBlt(dst.dc, 2, 1, 7, 5, src.dc, 1, 3, SRCCOPY)) ExitProcess(67);
    for (int y = 0; y < HEIGHT; y++) {
        for (int x = 0; x < WIDTH; x++) {
            DWORD actual = dst.bits[(HEIGHT - 1 - y) * WIDTH + x] & 0x00ffffff;
            if (x >= 2 && x < 9 && y >= 1 && y < 6) {
                if (actual != pattern(x - 1, y + 2)) ExitProcess(68);
            } else if (actual != BACKGROUND) {
                ExitProcess(69);
            }
            if ((src.bits[y * WIDTH + x] & 0x00ffffff) != pattern(x, y)) ExitProcess(70);
        }
    }
    destroy(&dst);
    destroy(&src);
    ExitProcess(42);
}
