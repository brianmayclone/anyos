// SPDX-License-Identifier: MIT
// A program draws one picture over the whole window and then only the part that
// changes, as WPF does. The rest of the window has to stay as it was. Needs no
// input. The exit code is the line of the first failed check.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t DWORD;
typedef uint16_t WCHAR;
typedef uintptr_t H;
typedef struct { int left, top, right, bottom; } RECT;
typedef struct { DWORD style; void *procedure; int extra[2]; H instance, icon, cursor, brush; const WCHAR *menu, *name; } WNDCLASSW;
typedef struct { DWORD size; int width, height; uint16_t planes, bits; DWORD rest[7]; } BITMAPINFO;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(DWORD);
API(intptr_t) DefWindowProcW(H, DWORD, uintptr_t, intptr_t);
API(uint16_t) RegisterClassW(const WNDCLASSW *);
API(H) CreateWindowExW(DWORD, const WCHAR *, const WCHAR *, DWORD, int, int, int, int, H, H, H, void *);
API(int) DestroyWindow(H);
API(H) GetDC(H);
API(int) ReleaseDC(H, H);
API(int) FillRect(H, const RECT *, H);
API(int) StretchDIBits(H, int, int, int, int, int, int, int, int, const void *, const BITMAPINFO *, DWORD, DWORD);
API(H) GetStockObject(int);
API(DWORD) GetPixel(H, int, int);
typedef struct { H window; DWORD message; uintptr_t w; intptr_t l; DWORD time, x, y, more[2]; } MSG_;
API(H) CreateCompatibleDC(H);
API(H) CreateDIBSection(H, const BITMAPINFO *, DWORD, void *, H, DWORD);
API(H) SelectObject(H, H);
API(int) BitBlt(H, int, int, int, int, H, int, int, DWORD);
API(H) CreateThread(void *, size_t, DWORD(__stdcall *)(void *), void *, DWORD, DWORD *);
API(DWORD) WaitForSingleObject(H, DWORD);
API(int) PeekMessageW(MSG_ *, H, DWORD, DWORD, DWORD);
API(intptr_t) DispatchMessageW(const MSG_ *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { WIDTH = 320, HEIGHT = 200 };
static DWORD frame[WIDTH * HEIGHT], *section;
static const BITMAPINFO info = {.size = 40, .width = WIDTH, .height = -HEIGHT, .planes = 1, .bits = 32};
static void draw(H window, H memory, DWORD color) {
    const DWORD seen = (color >> 16 & 255) | (color & 0xff00) | (color & 255) << 16;
    const RECT part = {10, 10, 30, 30};
    for (int i = 0; i < WIDTH * HEIGHT; ++i) (memory ? section : frame)[i] = color;
    H dc = GetDC(window);
    if (memory) CHECK(BitBlt(dc, 0, 0, WIDTH, HEIGHT, memory, 0, 0, 0xcc0020));
    else CHECK(StretchDIBits(dc, 0, 0, WIDTH, HEIGHT, 0, 0, WIDTH, HEIGHT, frame, &info, 0, 0xcc0020) == HEIGHT);
    CHECK(ReleaseDC(window, dc));
    CHECK((dc = GetDC(window)));
    CHECK(FillRect(dc, &part, GetStockObject(4)));
    CHECK(GetPixel(dc, 20, 20) == 0);
    CHECK(GetPixel(dc, 200, 100) == seen && GetPixel(dc, 5, 5) == seen);
    CHECK(ReleaseDC(window, dc));
}
typedef struct { H window, memory; } Painter;
static DWORD __stdcall paint(void *data) {
    const Painter *p = data;
    draw(p->window, p->memory, 0x20c068);
    draw(p->window, p->memory, 0xc020a0);
    return 0;
}
void start(void) {
    WNDCLASSW type = {.procedure = (void *)DefWindowProcW, .name = L"PartialFrame"};
    CHECK(RegisterClassW(&type));
    const H window = CreateWindowExW(0, type.name, L"Partial frame", 0x90000000 /* popup, visible */, 100, 100, WIDTH, HEIGHT, 0, 0, 0, 0);
    CHECK(window);
    // First without earlier drawing of the thread, then with it
    H memory = CreateCompatibleDC(0), bitmap = CreateDIBSection(0, &info, 0, &section, 0, 0);
    CHECK(memory && bitmap && SelectObject(memory, bitmap));
    draw(window, 0, 0xd84028);
    draw(window, 0, 0x2068c0);
    Painter painter = {window, memory};
    H thread = CreateThread(0, 0, paint, &painter, 0, 0);
    for (MSG_ message; WaitForSingleObject(thread, 5);)
        while (PeekMessageW(&message, 0, 0, 0, 1)) DispatchMessageW(&message);
    CHECK(DestroyWindow(window));
    ExitProcess(0);
}
