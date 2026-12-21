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
API H CreateBitmap(int,int,U,U,const void *);
API int DeleteObject(H);
API int ImageList_AddMasked(H,H,U);
API int ImageList_GetImageCount(H);
API H CreateStatusWindowW(U,const uint16_t *,H,U);
API H CreateToolbarEx(H,U,U,int,H,H,const Button *,int,int,int,int,int,U);
static volatile int command, tree_notice;
static H bar;
API int PeekMessageW(void *,H,U,U,U);
typedef struct {
    U mask, index, sub, state, state_mask;
    uint16_t *text;
    int capacity, image;
    H data;
} Row;
static int queried;
static H proc(H h, U msg, H w, H l) {
    (void)h;
    if (msg == 0x4e && w == 81 && ((U *)l)[4] == -402u &&
        ((U *)l)[6] == 1 && ((H *)l)[17] == 0x100000077ull)
        tree_notice++;
    if (msg == 0x4e && w == 98 && ((U *)l)[4] == -177u) {
        Row *row = (Row *)(l + 24);
        if (row->index || row->sub || row->capacity < 2 || row->data != 0x100000077ull)
            ExitProcess(54);
        row->text[0] = 'Q';
        row->text[1] = 0;
        queried++;
    }
    if (msg == 0x111 && l == bar)
        command = (int)w;
    return 0;
}
static void click(int x) {
    SendMessageW(bar, 0x201, 1, (5 << 16) | x);
    SendMessageW(bar, 0x202, 0, (5 << 16) | x);
}
static void classic_controls(H parent, H module) {
    const U unsupported[] = {8, 0x80000000}, legacy[] = {8, 255};
    if (InitCommonControlsEx(unsupported) || !InitCommonControlsEx(legacy) ||
        !InitCommonControlsEx(legacy)) ExitProcess(12);
    const uint16_t *names[] = {L"SysHeader32", L"SysTreeView32", L"msctls_trackbar32",
                               L"msctls_updown32", L"msctls_hotkey32", L"SysAnimate32"};
    H combo = CreateWindowExW(0,L"ComboBox",0,0x50000003,0,30,120,200,parent,91,module,0);
    if (!combo || SendMessageW(combo,0x143,0,(H)L"One") != 0 ||
        SendMessageW(combo,0x14a,0,(H)L"Two") != 0 ||
        SendMessageW(combo,0x146,0,0) != 2 || SendMessageW(combo,0x14e,1,0) != 1 ||
        SendMessageW(combo,0x147,0,0) != 1 || SendMessageW(combo,0x14b,0,0) ||
        SendMessageW(combo,0x146,0,0) || !DestroyWindow(combo)) ExitProcess(47);
    for (U i = 0; i < 6; i++) {
        H h = CreateWindowExW(0,names[i],0,0x50000000,0,30,120,40,parent,80+i,module,0);
        if (!h) ExitProcess(20+i);
        switch (i) {
        case 0: {
            struct { U mask, width; const uint16_t *text; } item = {3, 60, L"Title"};
            if (SendMessageW(h,0x120a,0,(H)&item) || SendMessageW(h,0x1200,0,0) != 1)
                ExitProcess(30);
            break;
        }
        case 1: {
            struct { H parent, after, mask, id, state; const uint16_t *text; } item =
                {0,0,1,0,0,L"Root"};
            H root = SendMessageW(h,0x1132,0,(H)&item);
            item.parent = root;
            item.text = L"Leaf";
            H child = SendMessageW(h,0x1132,0,(H)&item);
            if (!root || !child || !SendMessageW(h,0x1102,2,root) ||
                SendMessageW(h,0x110a,4,root) != child ||
                SendMessageW(h,0x110a,3,child) != root ||
                !SendMessageW(h,0x110b,9,child) || SendMessageW(h,0x110a,9,0) != child)
                ExitProcess(31);
            SendMessageW(h,15,0,0);
            if (!SendMessageW(h,0x1101,0,root) || SendMessageW(h,0x1105,0,0))
                ExitProcess(32);
            struct { H parent, after, mask, id, state; char *text; U len, pad[3]; H data; }
                ansi = {0,0,5,0,0,"Choice",0,{0},0x100000077ull};
            SendMessageW(h,0x2005,0,0);
            ansi.id = SendMessageW(h,0x1100,0,(H)&ansi);
            char test[4];
            ansi.text = test;
            ansi.len = sizeof test;
            ansi.data = 0;
            if (!ansi.id || !SendMessageW(h,0x110c,0,(H)&ansi.mask) ||
                test[0] != 'C' || test[2] != 'o' || test[3] || ansi.data != 0x100000077ull)
                ExitProcess(45);
            SendMessageW(h,0x201,0,0);
            if (tree_notice != 1) ExitProcess(46);
            break;
        }
        case 2:
            SendMessageW(h,0x406,1,50<<16);
            SendMessageW(h,0x405,1,90);
            if (SendMessageW(h,0x400,0,0) != 50) ExitProcess(33);
            break;
        case 3:
            SendMessageW(h,0x46f,0,90000);
            SendMessageW(h,0x471,0,80000);
            if (SendMessageW(h,0x472,0,0) != 80000) ExitProcess(34);
            break;
        case 4:
            SendMessageW(h,0x401,0x241,0);
            if (SendMessageW(h,0x402,0,0) != 0x241) ExitProcess(35);
            break;
        case 5:
            if (SendMessageW(h,0x467,module,38) || !SendMessageW(h,0x467,module,37))
                ExitProcess(36);
            if (!SendMessageW(h,0x465,1,1<<16) || !SendMessageW(h,0x468,0,0) ||
                !SendMessageW(h,0x466,0,0) || SendMessageW(h,0x468,0,0))
                ExitProcess(37);
            break;
        }
        SendMessageW(h,15,0,0);
        if (!DestroyWindow(h)) ExitProcess(40+i);
    }
}
void mainCRTStartup(void) {
    static const uint16_t classic[] = {0, 0x8000, 0, 0, 0, 0, 0, 200, 80, 0, 0, 0};
    static const U init[] = {8,4};
    H module = GetModuleHandleA(0);
    H root = CreateDialogIndirectParamW(module, classic, 0, proc, 0);
    if (!root) ExitProcess(1);
    H panel = CreateWindowExW(0,L"ToolbarWindow32",0,0x50000000,0,0,240,100,root,60,module,0);
    if (!panel || !SendMessageW(panel,0x41e,sizeof(Button),0)) ExitProcess(52);
    H band = CreateWindowExW(0,L"ReBarWindow32",0,0x50000000,0,0,120,24,panel,61,module,0);
    H status = CreateStatusWindowW(0x50000000,L"status",panel,62);
    if (!band || !status || !DestroyWindow(status) || !DestroyWindow(band) ||
        !DestroyWindow(panel)) ExitProcess(53);
    if (!InitCommonControlsEx(init)) ExitProcess(1);
    classic_controls(root, module);
    H report = CreateWindowExW(0,L"SysListView32",0,0x50000001,0,0,240,100,root,98,module,0);
    Row row = {.mask=5, .text=(uint16_t *)UINTPTR_MAX, .data=0x100000077ull};
    H message[8];
    uint16_t buffer[8];
    SendMessageW(report,0xb,0,0);
    if (!report || SendMessageW(report,0x104d,0,(H)&row)) ExitProcess(55);
    PeekMessageW(message,0,0,0,0);
    if (queried) ExitProcess(56);
    SendMessageW(report,0xb,1,0);
    PeekMessageW(message,0,0,0,0);
    row.text = buffer;
    row.capacity = 8;
    if (queried != 1 || SendMessageW(report,0x1073,0,(H)&row) != 1 ||
        buffer[0] != 'Q' || buffer[1]) ExitProcess(57);
    row.state = row.state_mask = 3;
    if (!SendMessageW(report,0x102b,0,(H)&row) || SendMessageW(report,0x1032,0,0) != 1 ||
        SendMessageW(report,0x100c,UINTPTR_MAX,2) != 0 ||
        SendMessageW(report,0x100c,0,2) != UINTPTR_MAX ||
        SendMessageW(report,0x102c,0,3) != 3) ExitProcess(59);
    row.state = 0;
    if (!SendMessageW(report,0x102b,UINTPTR_MAX,(H)&row) || SendMessageW(report,0x1032,0,0) ||
        SendMessageW(report,0x100c,UINTPTR_MAX,3) != UINTPTR_MAX) ExitProcess(60);
    row.mask = 4;
    row.data = 0;
    if (!SendMessageW(report,0x104b,0,(H)&row) || row.data != 0x100000077ull ||
        !SendMessageW(report,0x1008,0,0) || SendMessageW(report,0x104b,0,(H)&row) ||
        !DestroyWindow(report)) ExitProcess(58);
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
    if (!DestroyWindow(bar) || !ImageList_Destroy(list)) ExitProcess(11);
    U strip[] = {0xff123456, 0xff0000ff, 0xffff0000, 0xff123456};
    H bmp = CreateBitmap(4,1,1,32,strip);
    list = ImageList_Create(2,1,33,1,1);
    if (!bmp || !list || ImageList_AddMasked(list,bmp,0x563412) ||
        ImageList_AddMasked(list,bmp,0xff000000) != 2 || ImageList_GetImageCount(list) != 4 ||
        ImageList_AddMasked(list,0,0) != -1 || ImageList_GetImageCount(list) != 4 ||
        !ImageList_Destroy(list)) ExitProcess(48);
    b[0].image = 1;
    bar = CreateToolbarEx(root,0x50000000,71,2,0,bmp,b,1,24,24,2,1,sizeof(Button));
    if (!bar || !DeleteObject(bmp) || SendMessageW(bar,0x418,0,0) != 1) ExitProcess(49);
    list = SendMessageW(bar,0x431,0,0);
    if (ImageList_GetImageCount(list) != 2) ExitProcess(50);
    SendMessageW(bar,15,0,0);
    command = 0;
    click(3);
    if (command != 42 || !DestroyWindow(bar) || ImageList_GetImageCount(list) ||
        !DestroyWindow(root)) ExitProcess(51);
    ExitProcess(0);
}
