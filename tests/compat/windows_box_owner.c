// SPDX-License-Identifier: MIT
// Message boxes whose owner is the desktop, a message-only or a hidden window.
// Shows three boxes one after the other. Press Enter in each: exit code 0.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t Hwnd;
API(Hwnd) GetDesktopWindow(void);
API(Hwnd) CreateWindowExW(uint32_t, const uint16_t *, const uint16_t *, uint32_t, int, int, int, int,
                          Hwnd, uintptr_t, uintptr_t, void *);
API(int) MessageBoxW(Hwnd, const uint16_t *, const uint16_t *, uint32_t);
API(void) ExitProcess(unsigned);
void mainCRTStartup(void) {
    static const uint16_t name[] = {'S', 'T', 'A', 'T', 'I', 'C', 0};
    static const uint16_t text[][2] = {{'1', 0}, {'2', 0}, {'3', 0}};
    Hwnd owner[3] = {GetDesktopWindow(), CreateWindowExW(0, name, name, 0, 0, 0, 0, 0, (Hwnd)-3, 0, 0, 0),
                     CreateWindowExW(0, name, name, 0x80000000u, 0, 0, 100, 100, 0, 0, 0, 0)};
    for (int i = 0; i < 3; ++i) {
        if (!owner[i]) ExitProcess(10 + i);
        if (MessageBoxW(owner[i], text[i], name, 0) != 1) ExitProcess(1 + i);
    }
    ExitProcess(0);
}
