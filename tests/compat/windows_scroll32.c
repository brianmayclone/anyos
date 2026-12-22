// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(unsigned);
API unsigned short RegisterClassExA(const void *);
API H CreateWindowExA(unsigned, const char *, const char *, unsigned, int, int,
                      int, int, H, H, H, void *);
API int DestroyWindow(H);

static H __stdcall window_proc(H hwnd, unsigned msg, H w, H l) {
    (void)hwnd;
    (void)w;
    (void)l;
    return msg == 0x81;
}
API int GetScrollPos(H, unsigned);
API int SetScrollPos(H, unsigned, int, int);
API int SetScrollInfo(H, unsigned, const int *, int);
API int GetScrollInfo(H, unsigned, int *);
API int GetScrollRange(H, unsigned, int *, int *);
API int SetScrollRange(H, unsigned, int, int, int);

void mainCRTStartup(void) {
    static const char name[] = "Scroll32";
    static const H cls[12] = {sizeof cls, 0, (H)window_proc, [10] = (H)name};
    if (!RegisterClassExA(cls)) ExitProcess(10);
    H h = CreateWindowExA(0, name, name, 0x90000000, 50, 50, 320, 140, 0, 0, 0, 0);
    if (!h) ExitProcess(11);
    int lo, hi;
    int info[] = {28, 7, -8, 41, 10, 48, 0};
    if (!GetScrollRange(h, 0, &lo, &hi) || lo || hi != 100) ExitProcess(1);
    if (SetScrollInfo(h, 1, info, 0) != 32 || GetScrollPos(h, 1) != 32) ExitProcess(2);
    if (GetScrollPos(h, 0) || SetScrollPos(h, 1, -30, 0) != 32) ExitProcess(3);
    if (!GetScrollInfo(h, 1, info) || info[5] != -8 || info[4] != 10) ExitProcess(4);
    if (!SetScrollRange(h, 1, 0, 5, 0) || GetScrollPos(h, 1)) ExitProcess(5);
    if (SetScrollRange(h, 3, 0, 1, 0) || SetScrollRange(h, 1, 5, 0, 0)) ExitProcess(6);
    DestroyWindow(h);
    ExitProcess(GetScrollInfo(h, 1, info) ? 7 : 0);
}
