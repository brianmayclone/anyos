// SPDX-License-Identifier: MIT
// A picture of an image list follows the pointer and leaves nothing behind.
// Exit code 0, or the line that failed.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t H;
typedef uint32_t U;
API(__declspec(noreturn) void) ExitProcess(U);
API(H) GetModuleHandleW(const wchar_t *);
API(H) CreateWindowExW(U, const wchar_t *, const wchar_t *, U, int, int, int, int, H, H, H, void *);
API(U) RegisterClassW(const void *);
API(H) DefWindowProcW(H, U, H, H);
API(int) DestroyWindow(H);
API(int) GetWindowRect(H, int *);
API(int) ClientToScreen(H, int *);
API(H) GetDC(H);
API(int) ReleaseDC(H, H);
API(U) GetPixel(H, int, int);
API(int) PatBlt(H, int, int, int, int, U);
API(H) CreateCompatibleDC(H);
API(H) CreateCompatibleBitmap(H, int, int);
API(H) SelectObject(H, H);
API(int) DeleteDC(H);
API(int) DeleteObject(H);
API(H) ImageList_Create(int, int, U, int, int);
API(int) ImageList_Add(H, H, H);
API(int) ImageList_Destroy(H);
API(int) ImageList_BeginDrag(H, int, int, int);
API(void) ImageList_EndDrag(void);
API(int) ImageList_DragEnter(H, int, int);
API(int) ImageList_DragLeave(H);
API(int) ImageList_DragMove(int, int);
API(int) ImageList_DragShowNolock(int);
API(H) ImageList_GetDragImage(int *, int *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static H window;
static int offset[2];
static U pixel(int x, int y) {
    const H dc = GetDC(window);
    const U color = GetPixel(dc, x, y);
    ReleaseDC(window, dc);
    return color;
}
static int move(int x, int y) { return ImageList_DragMove(x + offset[0], y + offset[1]); }
void mainCRTStartup(void) {
    const struct { U style; H (__stdcall *proc)(H, U, H, H); int a, b; H module, icon, cursor, brush; const wchar_t *menu, *name; }
        kind = {.proc = DefWindowProcW, .module = GetModuleHandleW(0), .name = L"DragTest"};
    CHECK(RegisterClassW(&kind));
    window = CreateWindowExW(0, kind.name, L"Drag", 0x10cf0000, 80, 80, 320, 240, 0, 0, kind.module, 0);
    int frame[4], corner[2] = {0, 0};
    CHECK(window && GetWindowRect(window, frame) && ClientToScreen(window, corner));
    offset[0] = corner[0] - frame[0], offset[1] = corner[1] - frame[1];
    H dc = GetDC(window);
    PatBlt(dc, 0, 0, 320, 240, 0xff0062); // white
    ReleaseDC(window, dc);
    // A black square of 16 pixels.
    dc = GetDC(0);
    const H memory = CreateCompatibleDC(dc), bitmap = CreateCompatibleBitmap(dc, 16, 16), old = SelectObject(memory, bitmap);
    PatBlt(memory, 0, 0, 16, 16, 0x42);
    SelectObject(memory, old), DeleteDC(memory), ReleaseDC(0, dc);
    const H list = ImageList_Create(16, 16, 0x20, 1, 1);
    CHECK(list && !ImageList_Add(list, bitmap, 0) && DeleteObject(bitmap));
    CHECK(!ImageList_DragMove(1, 1) && !ImageList_GetDragImage(0, 0));
    CHECK(ImageList_BeginDrag(list, 0, 4, 6) && !ImageList_BeginDrag(list, 0, 0, 0));
    int at[2], hot[2];
    CHECK(ImageList_DragEnter(window, 50 + offset[0], 60 + offset[1]));
    CHECK(ImageList_GetDragImage(at, hot) && at[0] == 50 + offset[0] && hot[0] == 4 && hot[1] == 6);
    CHECK(pixel(46, 54) == 0 && pixel(61, 69) == 0 && pixel(45, 54) == 0xffffff && pixel(62, 69) == 0xffffff);
    // The list may go away during the drag.
    CHECK(ImageList_Destroy(list) && move(58, 60));
    CHECK(pixel(46, 54) == 0xffffff && pixel(53, 54) == 0xffffff && pixel(54, 54) == 0 && pixel(69, 69) == 0);
    CHECK(ImageList_DragShowNolock(0) && pixel(60, 60) == 0xffffff && move(100, 100) && pixel(100, 100) == 0xffffff);
    CHECK(ImageList_DragShowNolock(1) && pixel(100, 100) == 0);
    CHECK(ImageList_DragLeave(window) && pixel(100, 100) == 0xffffff);
    ImageList_EndDrag();
    CHECK(!ImageList_DragMove(1, 1) && DestroyWindow(window));
    ExitProcess(0);
}
