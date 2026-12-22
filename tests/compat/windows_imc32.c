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
API H ImmGetContext(H);
API H ImmAssociateContext(H, H);
API int ImmReleaseContext(H, H);
API int ImmGetOpenStatus(H);
API int ImmGetConversionStatus(H, unsigned *, unsigned *);

void mainCRTStartup(void) {
    static const char name[] = "Imc32";
    static const H cls[12] = {sizeof cls, 0, (H)window_proc, [10] = (H)name};
    if (!RegisterClassExA(cls)) ExitProcess(10);
    H h = CreateWindowExA(0, name, name, 0x90000000, 50, 50, 320, 140, 0, 0, 0, 0);
    if (!h) ExitProcess(11);
    H other = CreateWindowExA(0, name, name, 0x80000000, 50, 50, 100, 100, 0, 0, 0, 0);
    H imc = ImmGetContext(h);
    unsigned mode = 99, sentence = 99;
    if (!imc || !other || ImmGetOpenStatus(imc)) ExitProcess(1);
    if (!ImmGetConversionStatus(imc, &mode, &sentence) || mode || sentence) ExitProcess(2);
    if (ImmAssociateContext(h, 0) != imc || ImmGetContext(h)) ExitProcess(3);
    if (ImmGetContext(other) != imc || !ImmReleaseContext(other, imc)) ExitProcess(4);
    if (ImmAssociateContext(h, imc) || ImmGetContext(h) != imc) ExitProcess(5);
    if (!ImmReleaseContext(h, imc) || ImmReleaseContext(h, 0)) ExitProcess(6);
    DestroyWindow(h);
    DestroyWindow(other);
    ExitProcess(ImmGetContext(h) ? 7 : 0);
}
