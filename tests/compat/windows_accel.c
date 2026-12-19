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
API int DestroyWindow(H);
typedef struct {
    uint8_t flags, padding;
    uint16_t key, command;
} Accel;
API H CreateAcceleratorTableW(const Accel *, int);
API int CopyAcceleratorTableW(H, Accel *, int);
API int TranslateAcceleratorW(H, H, const void *);
API int DestroyAcceleratorTable(H);

static U commands;
static H __stdcall proc(H hwnd, U message, H w, H l) {
    if (message == 0x111 && !l) {
        if (w != 0x1002a)
            ExitProcess(10);
        ++commands;
        return 0;
    }
    return message == 0x81 ? 1 : DefWindowProcW(hwnd, message, w, l);
}
void mainCRTStartup(void) {
    H module = GetModuleHandleA(NULL);
    H wc[10] = {80, (H)proc, 0, module, 0, 0, 0, 0, (H)L"Accelerators", 0};
    U atom = RegisterClassExW(wc);
    H root = CreateWindowExW(0, atom, L"Keys", 0x90000000, 0, 0, 320, 100, 0, 0, module, 0);
    if (!atom || !root)
        ExitProcess(1);
    Accel entries[3] = {{9, 0, 0x22, 18}, {1, 0, 0x22, 42}, {0, 0, 'a', 42}};
    H t = CreateAcceleratorTableW(entries, 3);
    if (!t || CopyAcceleratorTableW(t, NULL, 0) != 3)
        ExitProcess(2);
    entries[1].command = 0;
    Accel copy[2];
    if (CopyAcceleratorTableW(t, copy, 2) != 2 || copy[1].command != 42)
        ExitProcess(3);
    H msg[6] = {root, 0x100, 0x22, 1, 0, 0};
    if (!TranslateAcceleratorW(root, t, msg) || commands != 1)
        ExitProcess(4);
    msg[1] = 0x101;
    if (TranslateAcceleratorW(root, t, msg))
        ExitProcess(5);
    msg[1] = 0x102;
    msg[2] = 'a';
    if (!TranslateAcceleratorW(root, t, msg) || commands != 2)
        ExitProcess(6);
    if (!DestroyAcceleratorTable(t) || DestroyAcceleratorTable(t) ||
        TranslateAcceleratorW(root, t, msg) || CopyAcceleratorTableW(t, copy, 2))
        ExitProcess(7);
    DestroyWindow(root);
    ExitProcess(0);
}
