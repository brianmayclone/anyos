// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef struct { int image, id; uint8_t state, style, reserved[6]; H data, string; } Button;
#define API __declspec(dllimport)
API H GetModuleHandleA(const char *);
API __declspec(noreturn) void ExitProcess(U);
API H CreateDialogIndirectParamW(H, const void *, H, H (*)(H,U,H,H), H);
API H CreateWindowExW(U, const uint16_t *, const uint16_t *, U, int, int, int, int, H, H, H, H);
API int DestroyWindow(H);
API H SendMessageW(H,U,H,H);
API int InitCommonControlsEx(const U *);
API H ImageList_Create(int,int,U,int,int);
API int ImageList_Destroy(H);
static volatile int command;
static H bar;
static H proc(H h, U msg, H w, H l) {
    (void)h;
    if (msg == 0x111 && l == bar)
        command = (int)w;
    return 0;
}
static void click(int x) {
    SendMessageW(bar, 0x201, 1, (5 << 16) | x);
    SendMessageW(bar, 0x202, 0, (5 << 16) | x);
}
void mainCRTStartup(void) {
    static const uint16_t classic[] = {0, 0x8000, 0, 0, 0, 0, 0, 200, 80, 0, 0, 0};
    static const U init[] = {8,4};
    H module = GetModuleHandleA(0);
    H root = CreateDialogIndirectParamW(module, classic, 0, proc, 0);
    if (!root || !InitCommonControlsEx(init)) ExitProcess(1);
    bar = CreateWindowExW(0,L"ToolbarWindow32",0,0x50000000,0,0,180,28,root,70,module,0);
    if (!bar || !SendMessageW(bar,0x41e,sizeof(Button),0)) ExitProcess(2);
    Button b[3] = {{.image=-2,.id=42,.state=4,.data=0x100000005ull},
                   {.image=8,.style=1}, {.image=-2,.id=73,.state=4,.style=2}};
    if (!SendMessageW(bar,0x414,3,(H)b) || SendMessageW(bar,0x418,0,0) != 3 ||
        SendMessageW(bar,0x419,73,0) != 2) ExitProcess(3);
    Button item;
    if (!SendMessageW(bar,0x417,0,(H)&item) || item.data != b[0].data) ExitProcess(4);
    int r[4];
    if (!SendMessageW(bar,0x41f,0,(24 << 16) | 30) || !SendMessageW(bar,0x41d,2,(H)r) ||
        r[0] != 38 || r[2] != 68 || r[3] != 24) ExitProcess(5);
    click(3);
    if (command != 42) ExitProcess(6);
    command = 0;
    SendMessageW(bar,0x401,42,0);
    click(3);
    click(32);
    if (command) ExitProcess(7);
    click(40);
    if (command != 73 || !SendMessageW(bar,0x40a,73,0)) ExitProcess(8);
    H list = ImageList_Create(16,16,32,1,1);
    if (!list || SendMessageW(bar,0x430,0,list) || SendMessageW(bar,0x431,0,0) != list) ExitProcess(9);
    SendMessageW(bar,15,0,0);
    if (!SendMessageW(bar,0x416,1,0) || SendMessageW(bar,0x418,0,0) != 2) ExitProcess(10);
    if (!DestroyWindow(bar) || !ImageList_Destroy(list) || !DestroyWindow(root)) ExitProcess(11);
    ExitProcess(0);
}
