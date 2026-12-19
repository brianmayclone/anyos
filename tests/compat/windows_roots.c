// SPDX-License-Identifier: MIT
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API H GetModuleHandleA(const char *);
API W RegisterClassExW(const void *);
API H CreateWindowExW(U, H, const W *, U, int, int, int, int, H, H, H, H);
API H DefWindowProcW(H, U, H, H);
API H SendMessageW(H, U, H, H);
API int DestroyWindow(H);
API int GetClientRect(H, int *);
API H GetDC(H);
API int ReleaseDC(H, H);

static H __stdcall proc(H hwnd, U message, H w, H l) {
    return message == 0x81 ? 1 : DefWindowProcW(hwnd, message, w, l);
}
void mainCRTStartup(void) {
    H module = GetModuleHandleA(NULL);
#ifdef _WIN64
    H wc[10] = {80, (H)proc, 0, module, 0, 0, 0, 0, (H)L"RootTest", 0};
#else
    U wc[12] = {48, 0, (U)proc, 0, 0, module, 0, 0, 0, 0, (U)L"RootTest", 0};
#endif
    U atom = RegisterClassExW(wc);
    H h = CreateWindowExW(0, atom, L"test", 0x90000000, 0, 0, 320, 100, 0, 0, module, 0);
    if (!atom || !h)
        ExitProcess(1);
    // Check independent surfaces for a popup and its owner on the same thread.
    H popup = CreateWindowExW(0x40001, atom, L"popup", 0x80000000,
                              10, 10, 323, 103, h, 0, module, 0);
    int rect[4];
    if (!popup || popup == h || !GetClientRect(h, rect) || rect[2] != 320 ||
        !GetClientRect(popup, rect) || rect[2] != 323)
        ExitProcess(11);
    H first = GetDC(h), second = GetDC(popup);
    if (!first || !second || first == second)
        ExitProcess(12);
    ReleaseDC(popup, second);
    ReleaseDC(h, first);
    if (!DestroyWindow(popup) || !GetClientRect(h, rect) || rect[2] != 320)
        ExitProcess(13);
    if (!DestroyWindow(h))
        ExitProcess(14);
    ExitProcess(0);
}
