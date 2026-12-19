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
#ifdef _WIN64
API H BeginDeferWindowPos(int);
API H DeferWindowPos(H, H, H, int, int, int, int, U);
API int EndDeferWindowPos(H);
API int GetClientRect(H, int *);
#endif

static H __stdcall proc(H hwnd, U message, H w, H l) {
    return message == 0x81 ? 1 : DefWindowProcW(hwnd, message, w, l);
}
typedef struct {
    U mask, state, state_mask;
    W *text;
    int capacity, image;
    H param;
} Item;
void mainCRTStartup(void) {
    H module = GetModuleHandleA(NULL);
#ifdef _WIN64
    H wc[10] = {80, (H)proc, 0, module, 0, 0, 0, 0, (H)L"TabsTest", 0};
#else
    U wc[12] = {48, 0, (U)proc, 0, 0, module, 0, 0, 0, 0, (U)L"TabsTest", 0};
#endif
    U atom = RegisterClassExW(wc);
    H h = CreateWindowExW(0, atom, L"test", 0x90000000, 0, 0, 320, 100, 0, 0, module, 0);
    if (!atom || !h)
        ExitProcess(1);
    H tabs = CreateWindowExW(0, (H)L"SysTabControl32", NULL, 0x50000000, 0, 0,
                             300, 30, h, 99, module, 0);
    if (!tabs || SendMessageW(tabs, 0x1304, 0, 0))
        ExitProcess(2);
    Item item = {.mask = 9, .text = L"One", .param = UINTPTR_MAX - 100};
    if (SendMessageW(tabs, 0x133e, 0, (H)&item))
        ExitProcess(3);
    item.text = L"Zwei";
    if (SendMessageW(tabs, 0x133e, 1, (H)&item) != 1 || SendMessageW(tabs, 0x1304, 0, 0) != 2)
        ExitProcess(4);
    if (SendMessageW(tabs, 0x130c, 1, 0) || SendMessageW(tabs, 0x130b, 0, 0) != 1)
        ExitProcess(5);
    int first[4], second[4];
    if (SendMessageW(tabs, 0x132c, 0, 0) != 1 ||
        !SendMessageW(tabs, 0x130a, 0, (H)first) ||
        !SendMessageW(tabs, 0x130a, 1, (H)second) ||
        first[2] <= first[0] || first[3] <= first[1] || second[0] < first[2] ||
        SendMessageW(tabs, 0x130a, 2, (H)first) || SendMessageW(tabs, 0x130a, 0, 0) ||
        SendMessageW(tabs, 0x130b, 0, 0) != 1)
        ExitProcess(12);
    W text[5] = {0};
    item = (Item){.mask = 9, .text = text, .capacity = 5};
    if (!SendMessageW(tabs, 0x133c, 1, (H)&item) || text[0] != 'Z' ||
        text[3] != 'i' || text[4] || item.param != UINTPTR_MAX - 100)
        ExitProcess(6);
    if (!SendMessageW(tabs, 0x1308, 0, 0) || SendMessageW(tabs, 0x130b, 0, 0) ||
        !SendMessageW(tabs, 0x1309, 0, 0) || SendMessageW(tabs, 0x1304, 0, 0))
        ExitProcess(7);
    H tip = CreateWindowExW(8, (H)L"tooltips_class32", NULL, 0x80000001, 0, 0, 0, 0,
                            tabs, 0, module, 0);
    struct {
        U size, flags;
        H owner, id;
        int rect[4];
        H instance;
        const W *text;
        H param, reserved;
    } tool = {sizeof tool, 0x11, h, tabs, {0}, 0, L"Documents", 0, 0};
    if (!tip || !SendMessageW(tip, 0x432, 0, (H)&tool) ||
        SendMessageW(tip, 0x40d, 0, 0) != 1)
        ExitProcess(8);
    tool.text = L"Dokumente";
    SendMessageW(tip, 0x439, 0, (H)&tool);
    SendMessageW(tip, 0x433, 0, (H)&tool);
    if (SendMessageW(tip, 0x40d, 0, 0))
        ExitProcess(9);
    tool.size = 4;
    if (SendMessageW(tip, 0x432, 0, (H)&tool))
        ExitProcess(10);
#ifdef _WIN64
    int bounds[4];
    H batch = BeginDeferWindowPos(1);
    if (!batch || !(batch = DeferWindowPos(batch, tabs, 0, 3, 5, 210, 41, 4)) ||
        !(batch = DeferWindowPos(batch, tabs, 0, 4, 6, 0, 0, 5)) ||
        !GetClientRect(tabs, bounds) || bounds[2] != 300 || !EndDeferWindowPos(batch) ||
        !GetClientRect(tabs, bounds) || bounds[2] != 210 || bounds[3] != 41 ||
        EndDeferWindowPos(batch))
        ExitProcess(11);
#endif
    DestroyWindow(tip);
    DestroyWindow(h);
    ExitProcess(0);
}
