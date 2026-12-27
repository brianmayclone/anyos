// SPDX-License-Identifier: MIT
// UpdateLayeredWindow: a picture with an opacity for each pixel. The checks
// cover the arguments, the size and that ordinary drawing changes nothing;
// the picture itself stays up for a while to be looked at.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#define I(t) __declspec(dllimport) t __stdcall
I(void) ExitProcess(U);
I(U) GetLastError(void);
I(void) Sleep(U);
typedef struct { U size, style; H (__stdcall *proc)(H, U, H, H); int extra, window; H instance, icon, cursor, brush; const W *menu, *name; H small; } Class;
I(H) GetModuleHandleW(const W *);
I(W) RegisterClassExW(const Class *);
I(H) DefWindowProcW(H, U, H, H);
I(H) CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
I(int) ShowWindow(H, int);
I(int) DestroyWindow(H);
I(int) GetWindowRect(H, int *);
I(int) GetClientRect(H, int *);
I(int) FillRect(H, const int *, H);
I(H) GetDC(H);
I(int) ReleaseDC(H, H);
I(int) UpdateLayeredWindow(H, H, const int *, const int *, H, const int *, U, const unsigned char *, U);
typedef struct { U size; H screen; const int *place, *extent; H source; const int *origin; U key;
    const unsigned char *blend; U flags; const int *dirty; } Update;
I(int) UpdateLayeredWindowIndirect(H, const Update *);
I(int) SetLayeredWindowAttributes(H, U, unsigned char, U);
I(int) GetLayeredWindowAttributes(H, U *, unsigned char *, U *);
I(int) SetWindowLongW(H, int, int);
I(H) CreateThread(void *, H, U (__stdcall *)(void *), void *, U, U *);
I(U) WaitForSingleObject(H, U);
I(int) GetExitCodeThread(H, U *);
I(H) CreateCompatibleDC(H);
I(H) CreateDIBSection(H, const void *, U, void **, H, U);
I(H) SelectObject(H, H);
I(H) CreateSolidBrush(U);
I(int) DeleteObject(H);
I(int) DeleteDC(H);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
enum { WIDE = 320, HIGH = 200 };
static int sized, moved;
static H __stdcall watch(H h, U m, H w, H l) {
    if (m == 5 && !sized++ && l != (70 | 40 << 16)) sized = 100;
    if (m == 3) ++moved;
    return DefWindowProcW(h, m, w, l);
}
typedef struct { H window; Update update; } Job;
// Renderers present from a thread of their own while the owner waits.
static U __stdcall present(void *p) {
    Job *job = p;
    if (!UpdateLayeredWindowIndirect(job->window, &job->update)) return 1;
    int other[2] = {WIDE - 1, HIGH};
    job->update.extent = other;
    if (UpdateLayeredWindowIndirect(job->window, &job->update)) return 2;
    return GetLastError() == 31 ? 0 : 3; // ERROR_GEN_FAILURE
}
void start(void) {
    H self = GetModuleHandleW(0);
    Class cls = {.size = sizeof cls, .proc = DefWindowProcW, .instance = self, .name = L"WxeLayered"};
    CHECK(12, RegisterClassExW(&cls));
    H plain = CreateWindowExW(0, cls.name, L"", 0x80000000, 0, 0, 50, 50, 0, 0, self, 0);
    H h = CreateWindowExW(0x80000, cls.name, L"", 0x80000000, 60, 60, 100, 100, 0, 0, self, 0);
    CHECK(1, h && plain);
    // A window that is created visible has its size before the call returns.
    cls.proc = watch;
    cls.name = L"WxeVisible";
    H seen = RegisterClassExW(&cls) ? CreateWindowExW(0, cls.name, L"", 0x90000000, 20, 40, 70, 40, 0, 0, self, 0) : 0;
    CHECK(13, seen && sized == 1 && moved == 1 && DestroyWindow(seen));
    int info[11] = {40, WIDE, -HIGH, 1 | 32 << 16};
    U *bits;
    H screen = GetDC(0), dc = CreateCompatibleDC(screen), bitmap = CreateDIBSection(dc, info, 0, (void **)&bits, 0, 0);
    CHECK(2, bitmap && SelectObject(dc, bitmap));
    // A disc whose opacity falls towards the edge, premultiplied
    for (int y = 0; y < HIGH; ++y)
        for (int x = 0; x < WIDE; ++x) {
            int dx = x - WIDE / 2, dy = y - HIGH / 2, a = 255 - (dx * dx + dy * dy) * 255 / 9000;
            if (a < 0) a = 0;
            bits[y * WIDE + x] = (U)a << 24 | (U)a << 16 | (U)(a / 2) << 8;
        }
    int at[2] = {300, 240}, size[2] = {WIDE, HIGH}, from[2] = {0, 0}, r[4];
    unsigned char blend[4] = {0, 0, 255, 1};
    CHECK(3, !UpdateLayeredWindow(plain, screen, at, size, dc, from, 0, blend, 2) && GetLastError() == 87);
    CHECK(4, !UpdateLayeredWindow(h, screen, at, size, 0, from, 0, blend, 2) && GetLastError() == 87);
    ShowWindow(h, 5);
    CHECK(5, UpdateLayeredWindow(h, screen, at, size, dc, from, 0, blend, 2));
    CHECK(6, GetClientRect(h, r) && r[2] == WIDE && r[3] == HIGH);
    CHECK(7, GetWindowRect(h, r) && r[0] == 300 && r[1] == 240);
    Job job = {h, {.size = sizeof(Update), .place = at, .extent = size, .source = dc, .origin = from, .blend = blend, .flags = 10}};
    U code = 9;
    H thread = CreateThread(0, 0, present, &job, 0, 0);
    CHECK(20, thread && !WaitForSingleObject(thread, 20000) && GetExitCodeThread(thread, &code));
    CHECK(20 + code, !code);
    CHECK(24, GetClientRect(h, r) && r[2] == WIDE && r[3] == HIGH);
    H own = GetDC(h), brush = CreateSolidBrush(0xffffff);
    CHECK(8, own && FillRect(own, (int[]){0, 0, WIDE, HIGH}, brush));
    ReleaseDC(h, own);
    Sleep(6000);
    blend[2] = 80;
    CHECK(9, UpdateLayeredWindow(h, 0, 0, size, dc, from, 0, blend, 2));
    Sleep(3000);
    at[0] = 340;
    CHECK(10, UpdateLayeredWindow(h, 0, at, 0, 0, 0, 0, 0, 0) && GetWindowRect(h, r) && r[0] == 340);
    // One opacity for a child
    U key, flags;
    unsigned char alpha;
    H child = CreateWindowExW(0x80000, L"WxeLayered", L"", 0x50000000, 0, 0, 40, 40, plain, 0, self, 0);
    CHECK(14, child && !SetLayeredWindowAttributes(plain, 0, 100, 2) && GetLastError() == 87);
    CHECK(15, !GetLayeredWindowAttributes(child, &key, &alpha, &flags) && GetLastError() == 87);
    CHECK(16, SetLayeredWindowAttributes(child, 0x123456, 90, 3));
    CHECK(17, GetLayeredWindowAttributes(child, &key, &alpha, &flags) && key == 0x123456 && alpha == 90 && flags == 3);
    // The same for a whole window, with a color, an opacity and both.
    H top = CreateWindowExW(0x80000, L"WxeLayered", L"", 0x80000000, 10, 10, 60, 60, 0, 0, self, 0);
    CHECK(18, top && !SetLayeredWindowAttributes(top, 0, 100, 0) && GetLastError() == 87);
    CHECK(19, SetLayeredWindowAttributes(top, 0xff00ff, 0, 1));
    ShowWindow(top, 5);
    CHECK(20, SetLayeredWindowAttributes(top, 0, 128, 2) && SetLayeredWindowAttributes(top, 0x123456, 90, 3));
    CHECK(21, GetLayeredWindowAttributes(top, &key, &alpha, &flags) && key == 0x123456 && alpha == 90 && flags == 3);
    // Without the style the attributes are gone, also when it comes back.
    CHECK(25, SetWindowLongW(top, -20, 0) & 0x80000);
    CHECK(26, !GetLayeredWindowAttributes(top, &key, &alpha, &flags));
    SetWindowLongW(top, -20, 0x80000);
    CHECK(27, !GetLayeredWindowAttributes(top, &key, &alpha, &flags) && GetLastError() == 87);
    CHECK(22, DestroyWindow(top));
    CHECK(11, DestroyWindow(h) && DestroyWindow(plain));
    DeleteDC(dc);
    DeleteObject(bitmap);
    DeleteObject(brush);
    ExitProcess(0);
}
