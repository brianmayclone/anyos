// SPDX-License-Identifier: MIT
// Drawing with GetDC after a new window size, without BeginPaint in between.
#include <stdint.h>
#define API(t) __declspec(dllimport) t __stdcall
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct {
    U size, style;
    void *proc;
    int extra, more;
    H module, icon, cursor, brush;
    const W *menu, *name;
    H small;
} Class;
API(void) ExitProcess(U);
API(W) RegisterClassExW(const Class *);
API(H) CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API(intptr_t) DefWindowProcW(H, U, H, intptr_t);
API(int) SetWindowPos(H, H, int, int, int, int, U);
API(int) GetClientRect(H, int *);
API(H) GetDC(H);
API(int) ReleaseDC(H, H);
API(int) FillRect(H, const int *, H);
API(H) CreateSolidBrush(U);
API(U) GetPixel(H, int, int);

enum { RED = 0x0000ff, GREEN = 0x00ff00 };
static intptr_t __stdcall proc(H h, U m, H w, intptr_t l) {
    return m == 0x14 ? 1 : DefWindowProcW(h, m, w, l); // WM_ERASEBKGND
}
static void fill(H window, int x, int y, H brush) {
    H dc = GetDC(window);
    int r[4] = {x, y, x + 10, y + 10};
    if (!dc || !FillRect(dc, r, brush)) ExitProcess(2);
    ReleaseDC(window, dc);
}
static void expect(H window, int x, int y, U color, U code) {
    H dc = GetDC(window);
    U got = GetPixel(dc, x, y);
    ReleaseDC(window, dc);
    if (got != color) ExitProcess(code);
}
static void check(H window, U code) {
    H red = CreateSolidBrush(RED), green = CreateSolidBrush(GREEN);
    int client[4];
    if (!SetWindowPos(window, 0, 0, 0, 300, 200, 6)) ExitProcess(3);
    fill(window, 20, 30, red);
    expect(window, 25, 35, RED, code);
    if (!SetWindowPos(window, 0, 0, 0, 500, 400, 6) || !GetClientRect(window, client)) ExitProcess(4);
    int x = client[2] - 10, y = client[3] - 10;
    fill(window, x, y, green);
    expect(window, x + 9, y + 9, GREEN, code + 1);
    expect(window, 25, 35, RED, code + 2);
    if (!SetWindowPos(window, 0, 0, 0, 200, 150, 6)) ExitProcess(5);
    expect(window, 25, 35, RED, code + 3);
    expect(window, x + 9, y + 9, 0xffffffff, code + 4);
}
void start(void) {
    Class c = {.size = sizeof c, .proc = proc, .name = L"ResizeDraw"};
    if (!RegisterClassExW(&c)) ExitProcess(1);
    H window = CreateWindowExW(0, c.name, L"Resize", 0x10cf0000, 40, 60, 300, 200, 0, 0, 0, 0);
    H child = CreateWindowExW(0, c.name, L"", 0x50000000, 0, 0, 300, 200, window, 0, 0, 0);
    if (!window || !child) ExitProcess(1);
    check(window, 10);
    check(child, 20);
    ExitProcess(0);
}
