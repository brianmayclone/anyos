// SPDX-License-Identifier: MIT
// WM_SYSKEYDOWN, WM_SYSCHAR and WM_SYSKEYUP for Alt, keys with Alt, and F10.
// windows_system_keys.py presses the keys: F10, Alt, Alt+X, Ctrl+B, A, Q.
// Exit 0, 1 for another sequence of messages, 2 after a minute without the end.
// i686-w64-mingw32-gcc -Os -s -static -Wall -Wextra -o sk32.exe windows_system_keys.c -lgdi32
#include <windows.h>
#include <stdio.h>

typedef struct { UINT message; unsigned key; int alt; } Step;
static const Step wanted[] = {
    {WM_SYSKEYDOWN, VK_F10, 0},  {WM_SYSKEYUP, VK_F10, 0},
    {WM_SYSKEYDOWN, VK_MENU, 1}, {WM_SYSKEYUP, VK_MENU, 0},
    {WM_SYSKEYDOWN, VK_MENU, 1}, {WM_SYSKEYDOWN, 'X', 1}, {WM_SYSCHAR, 'x', 1}, {WM_SYSKEYUP, 'X', 1}, {WM_KEYUP, VK_MENU, 0},
    {WM_KEYDOWN, VK_CONTROL, 0}, {WM_KEYDOWN, 'B', 0}, {WM_CHAR, 2, 0}, {WM_KEYUP, 'B', 0}, {WM_KEYUP, VK_CONTROL, 0},
    {WM_KEYDOWN, 'A', 0}, {WM_CHAR, 'a', 0}, {WM_KEYUP, 'A', 0},
};
enum { STEPS = sizeof wanted / sizeof *wanted };

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    WNDCLASSA type = {.lpfnWndProc = DefWindowProcA, .hInstance = GetModuleHandleA(NULL), .lpszClassName = "SystemKeys"};
    RegisterClassA(&type);
    HWND window = CreateWindowA("SystemKeys", "Keys", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, 60, 300, 200, NULL, NULL, type.hInstance, NULL);
    ACCEL entry = {FALT | FVIRTKEY, 'Y', 7}; // is not pressed
    HACCEL table = CreateAcceleratorTableA(&entry, 1);
    if (!window || !table || !SetTimer(window, 1, 60000, NULL)) return 3;
    puts("SYSKEYS ready");
    unsigned step = 0, wrong = 0;
    MSG m;
    while (GetMessageA(&m, NULL, 0, 0) > 0) {
        if (m.message == WM_TIMER) return 2;
        // The Return key that started this program may end here.
        int start = m.message == WM_KEYUP && m.wParam == VK_RETURN;
        if (!start && m.message >= WM_KEYFIRST && m.message <= WM_KEYLAST) {
            if (m.message == WM_KEYDOWN && m.wParam == 'Q') break;
            int alt = m.lParam >> 29 & 1;
            int ok = step < STEPS && m.message == wanted[step].message && m.wParam == wanted[step].key && alt == wanted[step].alt;
            printf("SYSKEYS %u: %04x key %02x alt %d%s\n", step, m.message, (unsigned)m.wParam, alt, ok ? "" : " WRONG");
            wrong += !ok, ++step;
        }
        if (TranslateAcceleratorA(window, table, &m)) continue;
        TranslateMessage(&m);
        DispatchMessageA(&m);
    }
    printf("SYSKEYS %u of %u messages, %u wrong\n", step, (unsigned)STEPS, wrong);
    return wrong || step != STEPS;
}
