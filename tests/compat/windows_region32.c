// SPDX-License-Identifier: MIT
// PE32 rectangular regions and ownership transfer to a top-level popup.
#include <stdint.h>
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(unsigned);
API unsigned short RegisterClassExA(const void *);
API H CreateWindowExA(unsigned, const char *, const char *, unsigned, int, int,
                      int, int, H, H, H, void *);
API int DestroyWindow(H);
API H CreateRectRgn(int, int, int, int);
API int SetRectRgn(H, int, int, int, int);
API int GetRgnBox(H, int *);
API int DeleteObject(H);
API int SetWindowRgn(H, H, int);
API int GetWindowRgn(H, H);

API H CreateRectRgnIndirect(const int *);
API int CombineRgn(H, H, H, int);
API int OffsetRgn(H, int, int);
API int RectInRegion(H, const int *);
API int PtInRegion(H, int, int);
API unsigned GetRegionData(H, unsigned, void *);
API H GetDC(H);
API int ReleaseDC(H, H);
API H WindowFromDC(H);
API int GetRandomRgn(H, H, int);
API H CreateICW(const uint16_t *, const uint16_t *, const uint16_t *, const void *);
API int DeleteDC(H);
API unsigned SetLayout(H, unsigned);
typedef struct { unsigned size, *words; } Bits;
API void RtlInitializeBitMap(Bits *, unsigned *, unsigned);
API void RtlSetBits(Bits *, unsigned, unsigned);
API void RtlClearBits(Bits *, unsigned, unsigned);
API unsigned RtlFindClearBitsAndSet(Bits *, unsigned, unsigned);
API unsigned short RtlCaptureStackBackTrace(unsigned, unsigned, void **, unsigned *);
API int AreDpiAwarenessContextsEqual(int, int);
API int GetThreadDpiAwarenessContext(void);
API int SetThreadDpiAwarenessContext(int);
API int IsValidDpiAwarenessContext(int);
API int PropVariantCopy(void *, const void *);
API int PropVariantClear(void *);

static H __stdcall window_proc(H hwnd, unsigned msg, H w, H l) {
    (void)hwnd;
    (void)w;
    (void)l;
    return msg == 0x81; // WM_NCCREATE
}

static int bounds(H r, int kind, int left, int top, int right, int bottom) {
    int b[4] = {1, 2, 3, 4};
    return GetRgnBox(r, b) == kind && b[0] == left && b[1] == top &&
           b[2] == right && b[3] == bottom;
}

// Set operations keep disjoint pieces sorted by row.
static int combined(void) {
    H a = CreateRectRgn(0, 0, 10, 10), b = CreateRectRgnIndirect((int[]){5, 5, 15, 15}), c = CreateRectRgn(0, 0, 0, 0);
    unsigned data[8 + 4 * 4];
    if (CombineRgn(c, a, b, 1) != 2 || !bounds(c, 2, 5, 5, 10, 10)) return 1;
    if (CombineRgn(c, a, b, 2) != 3 || !bounds(c, 3, 0, 0, 15, 15)) return 2;
    if (GetRegionData(c, 0, 0) != 32 + 3 * 16 || GetRegionData(c, 79, data)) return 3;
    if (GetRegionData(c, sizeof data, data) != 80 || data[0] != 32 || data[1] != 1 || data[2] != 3 ||
        data[8] != 0 || data[11] != 5 || data[12] != 0 || data[14] != 15 || data[16] != 5 || data[19] != 15) return 4;
    if (PtInRegion(c, 12, 2) || !PtInRegion(c, 12, 5) || PtInRegion(c, 15, 5)) return 5;
    if (RectInRegion(c, (int[]){11, 0, 14, 5}) || !RectInRegion(c, (int[]){11, 0, 14, 6})) return 6;
    if (OffsetRgn(c, 100, -5) != 3 || !bounds(c, 3, 100, -5, 115, 10) || !PtInRegion(c, 112, 0)) return 7;
    if (OffsetRgn(c, 0x4000000, 0) || !bounds(c, 3, 100, -5, 115, 10)) return 8;
    if (CombineRgn(a, a, a, 3) != 1 || CombineRgn(b, c, 0, 5) != 3 || !bounds(b, 3, 100, -5, 115, 10)) return 9;
    if (CombineRgn(b, b, a, 6) || CombineRgn(b, 0, a, 1) || CombineRgn(b, c, c, 4) != 1) return 10;
    return !DeleteObject(a) || !DeleteObject(b) || !DeleteObject(c) || CombineRgn(c, c, c, 5);
}
static __declspec(noinline) int trace(void **at) {
    return RtlCaptureStackBackTrace(0, 4, at, 0) ? (int)(H)__builtin_return_address(0) : 0;
}
static int runtime(void) {
    unsigned words[2] = {0};
    Bits map;
    RtlInitializeBitMap(&map, words, 40);
    RtlSetBits(&map, 0, 33);
    RtlClearBits(&map, 4, 4);
    if (words[0] != 0xffffff0f || words[1] != 1) return 1;
    if (RtlFindClearBitsAndSet(&map, 4, 0) != 4 || RtlFindClearBitsAndSet(&map, 7, 0) != 33 ||
        RtlFindClearBitsAndSet(&map, 1, 0) != ~0u) return 2;
    void *at[4] = {0};
    int back = trace(at);
    if (!back || (H)at[0] - (H)trace > 200) return 3;
    if (!AreDpiAwarenessContextsEqual(-2, -2) || AreDpiAwarenessContextsEqual(-2, -1) ||
        AreDpiAwarenessContextsEqual(-9, -9) || !GetThreadDpiAwarenessContext()) return 4;
    // A program may switch to every context that is said to be valid.
    for (int kind = 0; kind >= -6; --kind) {
        int before = GetThreadDpiAwarenessContext(), last = SetThreadDpiAwarenessContext(kind);
        if (IsValidDpiAwarenessContext(kind) != (last != 0) || GetThreadDpiAwarenessContext() != (last ? kind : before) ||
            (last && SetThreadDpiAwarenessContext(before) != kind)) return 6;
    }
    unsigned text[4] = {31, 0, (H)L"copy", 0}, copy[4];
    if (PropVariantCopy(copy, text) || copy[0] != 31 || copy[2] == text[2] ||
        ((uint16_t *)copy[2])[3] != 'y' || ((uint16_t *)copy[2])[4] || PropVariantClear(copy) || copy[0]) return 5;
    return 0;
}

void mainCRTStartup(void) {
    int bad = combined();
    if (bad) ExitProcess(40 + bad);
    bad = runtime();
    if (bad) ExitProcess(60 + bad);
    static const char name[] = "Region32";
    static const H cls[12] = {sizeof cls, 0, (H)window_proc, [10] = (H)name};
    if (!RegisterClassExA(cls)) ExitProcess(10);
    H h = CreateWindowExA(0, name, name, 0x90000000, 50, 50, 80, 48, 0, 0, 0, 0);
    if (!h) ExitProcess(11);
    H dc = GetDC(h), seen = CreateRectRgn(0, 0, 0, 0);
    int view[4];
    if (!dc || WindowFromDC(dc) != h || GetRandomRgn(dc, seen, 4) != 1 || GetRgnBox(seen, view) != 2 ||
        view[0] < 50 || view[1] < 50 || view[2] - view[0] != 80) ExitProcess(30);
    if (SetLayout(dc, 0) || SetLayout(dc, 1) != ~0u || !ReleaseDC(h, dc) || !DeleteObject(seen)) ExitProcess(31);
    dc = CreateICW(L"DISPLAY", 0, 0, 0);
    if (!dc || WindowFromDC(dc) != 1 || !DeleteDC(dc)) ExitProcess(32);
    H r = CreateRectRgn(8, 3, -2, -4);
    H copy = CreateRectRgn(1, 2, 3, 4);
    if (!r || !copy || !bounds(r, 2, -2, -4, 8, 3)) ExitProcess(12);
    if (!SetRectRgn(r, 3, -1, 3, 8) || !bounds(r, 1, 0, 0, 0, 0)) ExitProcess(13);
    if (!SetRectRgn(r, -3, 1, 20, 10) || SetWindowRgn(0, r, 0) ||
        !bounds(r, 2, -3, 1, 20, 10)) ExitProcess(14);
    if (GetWindowRgn(h, copy) || !bounds(copy, 2, 1, 2, 3, 4)) ExitProcess(15);
    if (!SetWindowRgn(h, r, 1) || DeleteObject(r) || GetWindowRgn(h, r)) ExitProcess(16);
    if (GetWindowRgn(h, copy) != 2 || !bounds(copy, 2, -3, 1, 20, 10)) ExitProcess(17);
    if (!SetRectRgn(copy, 0, 0, 0, 0) || GetWindowRgn(h, copy) != 2 ||
        !bounds(copy, 2, -3, 1, 20, 10)) ExitProcess(18);
    // An empty mask differs from a window with no mask.
    H empty = CreateRectRgn(0, 0, 0, 0);
    if (!empty || !SetWindowRgn(h, empty, 0) || GetWindowRgn(h, copy) != 1 ||
        !bounds(copy, 1, 0, 0, 0, 0)) ExitProcess(19);
    if (!SetWindowRgn(h, 0, 0) || GetWindowRgn(h, copy)) ExitProcess(20);
    H last = CreateRectRgn(1, 1, 9, 9);
    if (!last || !SetWindowRgn(h, last, 0) || !DestroyWindow(h)) ExitProcess(22);
    if (GetWindowRgn(h, copy) || SetWindowRgn(h, copy, 0) ||
        !bounds(copy, 1, 0, 0, 0, 0)) ExitProcess(23);
    int box[4];
    if (!DeleteObject(copy) || GetRgnBox(copy, box) || DeleteObject(copy)) ExitProcess(21);
    ExitProcess(0);
}
