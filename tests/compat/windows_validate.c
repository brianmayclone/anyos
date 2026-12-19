// SPDX-License-Identifier: MIT
// Native damage and an application-posted WM_PAINT are separate queue sources.
#include <stdint.h>
typedef uintptr_t H;
#define API __declspec(dllimport)
API __declspec(noreturn) void ExitProcess(unsigned);
API void Sleep(unsigned);
API unsigned short RegisterClassExA(const void *);
API H CreateWindowExA(unsigned, const char *, const char *, unsigned, int, int,
                      int, int, H, H, H, void *);
API int InvalidateRect(H, const int *, int);
API H CreateRectRgn(int, int, int, int);
API int GetUpdateRgn(H, H, int);
API int GetUpdateRect(H, int *, int);
API int PtInRegion(H, int, int);
API int GetRgnBox(H, int *);
API int DeleteObject(H);
API H BeginPaint(H, void *);
API int EndPaint(H, void *);
API int ValidateRect(H, const int *);
API int PeekMessageW(void *, H, unsigned, unsigned, unsigned);
API int PostMessageW(H, unsigned, H, H);
API void PostQuitMessage(int);

static H window_proc(H h, unsigned message, H w, H l) {
    (void)h;
    (void)w;
    (void)l;
    return message == 0x81;
}

static H message[6];
static int paint(H h, int remove) {
    return PeekMessageW(message, h, 15, 15, remove);
}

void mainCRTStartup(void) {
    static const char name[] = "Region";
    static const H cls[10] = {80, (H)window_proc, 0, 0, 0, 0, 0, 0, (H)name, 0};
    static const int left[] = {-4, 0, 60, 200}, right[] = {60, 0, 400, 200};
    static const int empty[] = {20, 10, 10, 50}, outside[] = {500, 60, 510, 100};
    if (!RegisterClassExA(cls))
        ExitProcess(1);
    H h = CreateWindowExA(0, name, name, 0x10000000, 0, 0, 320, 160, 0, 0, 0, 0);
    if (!h || ValidateRect((H)-2, 0) || ValidateRect(h, (const int *)1))
        ExitProcess(2);
    Sleep(200);
    for (unsigned i = 0; i < 32; ++i)
        PeekMessageW(message, 0, 0, 0, 1);
    if (!InvalidateRect(h, empty, 0) || !InvalidateRect(h, outside, 0) || paint(h, 1))
        ExitProcess(3);
    if (!InvalidateRect(h, 0, 0) || !ValidateRect(h, left) || !ValidateRect(h, right) || paint(h, 1))
        ExitProcess(4);
    if (!InvalidateRect(h, left, 0) || !InvalidateRect(h, right, 0) || !ValidateRect(h, left) ||
        !paint(h, 0) || !ValidateRect(h, outside) || !paint(h, 0) || !ValidateRect(h, right) ||
        paint(h, 1))
        ExitProcess(5);
    if (!InvalidateRect(h, 0, 0) || !paint(h, 1) || paint(h, 1))
        ExitProcess(6);
    if (!InvalidateRect(h, 0, 0) || !paint(h, 0) || !PostMessageW(h, 15, 123, 456) ||
        !ValidateRect(h, 0) || !paint(h, 1) || message[2] != 123 || message[3] != 456 || paint(h, 1))
        ExitProcess(7);
    H region = CreateRectRgn(1, 2, 3, 4), ps[10];
    static const int hole[] = {20, 10, 30, 40};
    int box[4];
    if (!region || GetUpdateRgn(h, 0, 0) || GetUpdateRgn((H)-2, region, 0) ||
        GetUpdateRgn(h, region, 0) != 1 || GetUpdateRect(h, box, 0))
        ExitProcess(8);
    if (!InvalidateRect(h, left, 0) || GetUpdateRgn(h, region, 0) != 2 ||
        !GetUpdateRect(h, box, 0) || box[0] || box[1] || box[2] != 60 ||
        !ValidateRect(h, hole) || !paint(h, 1) || paint(h, 1))
        ExitProcess(9);
    if (GetUpdateRgn(h, region, 0) != 3 || GetRgnBox(region, box) != 3 ||
        !PtInRegion(region, 3, 5) || PtInRegion(region, 25, 16) ||
        PtInRegion(region, 60, 2) || !PtInRegion(region, 35, 18))
        ExitProcess(10);
    if (!BeginPaint(h, ps) || GetUpdateRgn(h, region, 0) != 1 ||
        GetUpdateRect(h, box, 0) || !EndPaint(h, ps) || !DeleteObject(region))
        ExitProcess(11);
    PostQuitMessage(0);
    ExitProcess(0);
}
