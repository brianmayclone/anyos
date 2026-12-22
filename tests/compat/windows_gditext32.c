// SPDX-License-Identifier: MIT
// Compare counted UTF-8 (WXE ACP) with UTF-16 on a real PE32 popup DC.
#include <stdint.h>
typedef uintptr_t H;
typedef struct { int l, t, r, b; } Rect;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(unsigned);
API unsigned short RegisterClassExA(const void *);
API H CreateWindowExA(unsigned, const char *, const char *, unsigned, int, int,
                      int, int, H, H, H, void *);
API int DestroyWindow(H);
API H GetDC(H);
API int ReleaseDC(H, H);
API int DrawTextA(H, const char *, int, Rect *, unsigned);
API int DrawTextW(H, const uint16_t *, int, Rect *, unsigned);
API int TextOutA(H, int, int, const char *, int);
API int TextOutW(H, int, int, const uint16_t *, int);
API int GdiFlush(void);

static H __stdcall window_proc(H hwnd, unsigned msg, H w, H l) {
    (void)hwnd;
    (void)w;
    (void)l;
    return msg == 0x81;
}

static int compare(H dc, const char *s, int n, const uint16_t *wide, unsigned flags) {
    Rect a = {5, 6, 5, 6}, w = a;
    int height = DrawTextW(dc, wide, -1, &w, flags);
    return height > 0 && w.r > 5 && w.b > 6 && DrawTextA(dc, s, n, &a, flags) == height &&
           a.l == 5 && a.t == 6 && a.r == w.r && a.b == w.b;
}

void mainCRTStartup(void) {
    static const char name[] = "GdiText32";
    static const H cls[12] = {sizeof cls, 0, (H)window_proc, [10] = (H)name};
    if (!RegisterClassExA(cls)) ExitProcess(10);
    H h = CreateWindowExA(0, name, name, 0x90000000, 50, 50, 320, 140, 0, 0, 0, 0);
    if (!h) ExitProcess(11);
    H dc = GetDC(h);
    if (!dc) ExitProcess(12);
    static const char label[] = "Gr\xc3\xbc\xc3\x9f" "e &Men\xc3\xbc";
    static const uint16_t wide[] = L"Gr\u00fc\u00dfe &Men\u00fc";
    if (!compare(dc, label, -1, wide, 0x420)) ExitProcess(13);
    if (!compare(dc, label, 7, L"Gr\u00fc\u00dfe", 0xc20)) ExitProcess(14);
    if (!compare(dc, label, sizeof label - 1, wide, 0xc20)) ExitProcess(15);
    Rect r = {8, 8, 300, 36};
    if (!DrawTextA(dc, label, -1, &r, 0x25) || !TextOutA(dc, 8, 44, label, sizeof label - 1) ||
        !TextOutW(dc, 8, 72, wide, sizeof wide / sizeof *wide - 1)) ExitProcess(16);
    if (DrawTextA(dc, label, -2, &r, 0) || DrawTextA(dc, label, -1, 0, 0) ||
        TextOutA(dc, 0, 0, label, -1) || TextOutA(dc, 0, 0, 0, 1) ||
        !TextOutA(dc, 0, 0, label, 0)) ExitProcess(17);
    char counted[150];
    uint16_t reference[76];
    for (unsigned i = 0; i < 75; ++i) {
        counted[i * 2] = (char)0xc3;
        counted[i * 2 + 1] = (char)0xbc;
        reference[i] = 0xfc;
    }
    reference[75] = 0;
    if (!compare(dc, counted, sizeof counted, reference, 0xc20)) ExitProcess(18);
    if (!GdiFlush() || !ReleaseDC(h, dc)) ExitProcess(19);
    if (TextOutA(dc, 0, 0, label, 7) || DrawTextA(dc, label, -1, &r, 0x420)) ExitProcess(20);
    if (!DestroyWindow(h)) ExitProcess(21);
    ExitProcess(0);
}
