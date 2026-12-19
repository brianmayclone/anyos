// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef H (*Proc)(H, U, H, H);
#define API __declspec(dllimport)
API H GetProcessHeap(void);
API void *HeapAlloc(H, U, H);
API int HeapFree(H, U, void *);
API H GetModuleHandleA(const char *);
API __declspec(noreturn) void ExitProcess(U);
API H CreateDialogIndirectParamW(H, const void *, H, Proc, H);
API H CreateDialogParamW(H, H, H, Proc, H);
API H GetDlgItem(H, int);
API int DestroyWindow(H);
API H GetWindowLongPtrW(H, int);
API H SetWindowLongPtrW(H, int, H);
API H SendMessageW(H, U, H, H);

static int count, destroyed;
static H callback(H hwnd, U message, H w, H l) {
    if (message == 0x110) {
        ++count;
        if (!GetDlgItem(hwnd, 10) || GetWindowLongPtrW(hwnd, 8) != (H)callback)
            ExitProcess(3);
        SetWindowLongPtrW(hwnd, 16, l);
        return 0;
    }
    if (message == 0x4010) {
        SetWindowLongPtrW(hwnd, 0, GetWindowLongPtrW(hwnd, 16) + w);
        return 1;
    }
    if (message == 2)
        ++destroyed;
    return 0;
}

void mainCRTStartup(void) {
    H module = GetModuleHandleA(0);
    static const uint16_t classic[] = {
        0, 0x8000, 0, 0, 1, 0, 0, 140, 80, 0, 0, 0,
        0, 0x5000, 0, 0, 10, 10, 80, 12, 10, 0xffff, 0x82, 'T', 0, 0
    };
    H first = CreateDialogIndirectParamW(module, classic, 0, callback, 0x1234567880000000ull);
    if (!first || count != 1)
        ExitProcess(1);
    H second = CreateDialogParamW(module, 77, first, callback, 0x600000123ull);
    if (!second || first == second || count != 2)
        ExitProcess(2);
    if (SendMessageW(first, 0x4010, 8, 0) != 0x1234567880000008ull ||
        SendMessageW(second, 0x4010, 9, 0) != 0x60000012cull)
        ExitProcess(4);
    if (CreateDialogIndirectParamW(module, 0, 0, callback, 0) ||
        CreateDialogParamW(module, 99, 0, callback, 0))
        ExitProcess(5);
    if (!DestroyWindow(second) || !DestroyWindow(first) || destroyed != 2)
        ExitProcess(6);
    H heap = GetProcessHeap();
    uint16_t *copy = HeapAlloc(heap, 0, sizeof classic);
    if (!copy)
        ExitProcess(7);
    for (U i = 0; i < sizeof classic / sizeof *copy; ++i)
        copy[i] = classic[i];
    H third = CreateDialogIndirectParamW(module, copy, 0, callback, 0);
    if (!third || count != 3 || !DestroyWindow(third) || !HeapFree(heap, 0, copy))
        ExitProcess(8);
    ExitProcess(0);
}
