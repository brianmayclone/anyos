// SPDX-License-Identifier: MIT
// Unattended PE32 checks for window and drawing services used by setup
// programs. Each check exits with its own code. No files are created.
#include <stdint.h>
typedef uint32_t H;
typedef struct { int l, t, r, b; } Rect;
#define API __declspec(dllimport) __stdcall
#define CHECK(code, cond) do { if (!(cond)) ExitProcess(code); } while (0)
API __declspec(noreturn) void ExitProcess(H);
API H PackDDElParam(H, H, H);
API int UnpackDDElParam(H, H, H *, H *);
API H ReuseDDElParam(H, H, H, H, H);
API int FreeDDElParam(H, H);
API H CreateWindowExW(H, const uint16_t *, const uint16_t *, H, int, int, int, int, H, H, H, void *);
API int DestroyWindow(H);
API H GetDC(H);
API int LockWindowUpdate(H);
API int IsCharLowerW(uint16_t);
API H TabbedTextOutW(H, int, int, const uint16_t *, int, int, const int *, int);
API H GetTabbedTextExtentW(H, const uint16_t *, int, int, const int *);
API int GrayStringW(H, H, void *, const uint16_t *, int, int, int, int, int);
API int ReleaseDC(H, H);
API int CreateCaret(H, H, int, int);
API int DestroyCaret(void);
API int SetCaretPos(int, int);
API int GetCaretPos(int *);
API int ShowCaret(H);
API int HideCaret(H);
API int FillRect(H, const Rect *, H);
API H CreateCompatibleDC(H);
API H CreateCompatibleBitmap(H, int, int);
API H CreateHatchBrush(int, H);
API H CreateSolidBrush(H);
API int DeleteDC(H);
API int DeleteObject(H);
API H SelectObject(H, H);
API H GetObjectType(H);
API H GetLayout(H);
API H GetPixel(H, int, int);
API H SetBkColor(H, H);
API H SetBoundsRect(H, const Rect *, H);
API H GetBoundsRect(H, Rect *, H);
API int TransparentBlt(H, int, int, int, int, H, int, int, int, int, H);
API H SetMetaFileBitsEx(H, const void *);
API H GetMetaFileBitsEx(H, H, void *);
API H CopyMetaFileW(H, const uint16_t *);
API int DeleteMetaFile(H);

static void dde(void) {
    enum { ACK = 0x3e4, DATA = 0x3e5, REQUEST = 0x3e6, EXECUTE = 0x3e8 };
    H lo = 0, hi = 0, p = PackDDElParam(DATA, 0x11112222, 0x83334444);
    CHECK(1, p && UnpackDDElParam(DATA, p, &lo, &hi) && lo == 0x11112222 && hi == 0x83334444);
    p = ReuseDDElParam(p, DATA, ACK, 0x8000, 0xaaaa5555);
    CHECK(2, p && UnpackDDElParam(ACK, p, &lo, &hi) && lo == 0x8000 && hi == 0xaaaa5555);
    CHECK(3, FreeDDElParam(ACK, p));
    p = PackDDElParam(REQUEST, 0x1234, 0xff33);
    CHECK(4, p == 0xff331234 && UnpackDDElParam(REQUEST, p, &lo, &hi) && lo == 0x1234 && hi == 0xff33);
    p = PackDDElParam(EXECUTE, 0, 0x76543210);
    CHECK(5, p == 0x76543210 && UnpackDDElParam(EXECUTE, p, &lo, &hi) && !lo && hi == p);
}

static void metafile(void) {
    // METAHEADER followed by META_EOF. The duplicate must own its bytes.
    static const uint16_t data[] = {1, 9, 0x300, 12, 0, 0, 3, 0, 0, 3, 0, 0};
    uint16_t copy[12];
    CHECK(10, !SetMetaFileBitsEx(sizeof data - 2, data));
    H a = SetMetaFileBitsEx(sizeof data, data);
    CHECK(11, a && GetObjectType(a) == 9 && GetMetaFileBitsEx(a, 0, 0) == sizeof data);
    H b = CopyMetaFileW(a, 0);
    CHECK(12, b && b != a && DeleteMetaFile(a) && !GetObjectType(a));
    CHECK(13, GetMetaFileBitsEx(b, sizeof copy, copy) == sizeof copy);
    for (unsigned i = 0; i < 12; ++i) CHECK(14, copy[i] == data[i]);
    CHECK(15, DeleteMetaFile(b) && !DeleteMetaFile(b));
}

static void drawing(H display) {
    H dc = CreateCompatibleDC(display), image = CreateCompatibleBitmap(display, 24, 24);
    CHECK(20, dc && image && SelectObject(dc, image));
    CHECK(21, GetObjectType(dc) == 10 && GetObjectType(image) == 7 && !GetLayout(dc));
    enum { RED = 0xff, GREEN = 0xff00, BLUE = 0xff0000 };
    H brush = CreateHatchBrush(0, GREEN), base = CreateSolidBrush(BLUE);
    CHECK(22, brush && GetObjectType(brush) == 2 && !CreateHatchBrush(6, RED));
    Rect source = {0, 0, 8, 8}, all = {0, 0, 24, 24}, bounds;
    CHECK(23, base && FillRect(dc, &all, base) && DeleteObject(base));
    CHECK(24, SetBkColor(dc, RED) != UINT32_MAX && SetBoundsRect(dc, 0, 5));
    CHECK(25, FillRect(dc, &source, brush) && DeleteObject(brush) && !GetObjectType(brush));
    CHECK(26, GetBoundsRect(dc, &bounds, 1) == 3 && !bounds.l && !bounds.t && bounds.r == 8 && bounds.b == 8);
    CHECK(27, GetBoundsRect(dc, &bounds, 0) == 1);
    // Red is the transparent key. Only the horizontal green stroke is copied.
    CHECK(28, TransparentBlt(dc, 8, 8, 16, 16, dc, 0, 0, 8, 8, RED));
    unsigned marked = 0;
    for (int y = 0; y < 8; ++y) {
        H ink = GetPixel(dc, 0, y);
        CHECK(29, ink == GREEN || ink == RED);
        marked += ink == GREEN;
        for (int x = 0; x < 16; ++x)
            for (int j = 0; j < 2; ++j)
                CHECK(30, GetPixel(dc, 8 + x, 8 + 2 * y + j) == (ink == GREEN ? GREEN : BLUE));
    }
    CHECK(31, marked == 1 && DeleteDC(dc) && DeleteObject(image));
}

void mainCRTStartup(void) {
    dde();
    metafile();
    H h = CreateWindowExW(0, L"STATIC", L"PE32 drawing", 0x10cf0000, 10, 10, 300, 220, 0, 0, 0, 0);
    CHECK(40, h);
    H dc = GetDC(h);
    CHECK(41, dc && GetObjectType(dc) == 3);
    drawing(dc);
    CHECK(50, LockWindowUpdate(h) && !LockWindowUpdate(h) && LockWindowUpdate(0));
    CHECK(51, IsCharLowerW('b') && !IsCharLowerW('B'));
    int stop = 65;
    H size = GetTabbedTextExtentW(dc, L"A\tB", 3, 1, &stop);
    CHECK(52, (size & 65535) > 65 && (size >> 16));
    CHECK(53, TabbedTextOutW(dc, 0, 0, L"A\tB", 3, 1, &stop, 0) == size);
    CHECK(54, GrayStringW(dc, 0, 0, L"Gray", 0, 0, 30, 0, 0));
    int pos[2];
    CHECK(42, !GetCaretPos(pos) && !CreateCaret(UINT32_MAX, 0, 2, 12));
    CHECK(43, CreateCaret(h, 0, 2, 12) && SetCaretPos(4, 8) && GetCaretPos(pos) && pos[0] == 4 && pos[1] == 8);
    H before = GetPixel(dc, 4, 8);
    CHECK(44, before != UINT32_MAX && !ShowCaret(UINT32_MAX) && HideCaret(0) && ShowCaret(h) && ShowCaret(h));
    CHECK(45, GetPixel(dc, 4, 8) == before && SetCaretPos(-1, 4) && HideCaret(h));
    CHECK(46, DestroyCaret() && !DestroyCaret());
    CHECK(47, CreateCaret(h, 1, 0, 0) && GetCaretPos(pos) && !pos[0] && !pos[1] && ShowCaret(0));
    CHECK(48, ReleaseDC(h, dc) && DestroyWindow(h));
    CHECK(49, !GetCaretPos(pos) && !DestroyCaret());
    ExitProcess(0);
}
