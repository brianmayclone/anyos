// SPDX-License-Identifier: MIT
// The component tree of a setup: a tree view on a dialog page that is shown
// after it was filled, with state images, clicks and a subclass.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef intptr_t I;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
typedef I(__stdcall *Proc)(H, U, H, I);
typedef struct { H hwnd; U message; H w; I l; U time; int x, y; } Msg;
typedef struct { U mask; H item; U state, state_mask; wchar_t *text; int capacity, image, selected, children; I data; } Item;
typedef struct { H parent, after; Item item; } Insert;
typedef struct { int x, y; U flags; H item; } Hit;
typedef struct { H hwnd, id; int code; } Notify;
API __declspec(noreturn) void ExitProcess(U);
API H GetModuleHandleW(const wchar_t *);
API void Sleep(U);
API H CreateDialogIndirectParamW(H, const void *, H, Proc, I);
API I DialogBoxIndirectParamW(H, const void *, H, Proc, I);
API int EndDialog(H, I);
API H SetTimer(H, H, U, void *);
API int PostMessageW(H, U, H, I);
API H GetDlgItem(H, int);
API int ShowWindow(H, int);
API int DestroyWindow(H);
API I SendMessageW(H, U, H, I);
API int PeekMessageW(Msg *, H, U, U, U);
API int TranslateMessage(const Msg *);
API I DispatchMessageW(const Msg *);
API I CallWindowProcW(Proc, H, U, H, I);
API H GetDC(H);
API int ReleaseDC(H, H);
#ifdef _WIN64
API I SetWindowLongPtrW(H, int, I);
#else
API I SetWindowLongW(H, int, I);
#define SetWindowLongPtrW SetWindowLongW
#endif
API U GetPixel(H, int, int);
API H CreateSolidBrush(U);
API H CreateCompatibleDC(H);
API H CreateCompatibleBitmap(H, int, int);
API H SelectObject(H, H);
API int FillRect(H, const int *, H);
API int DeleteDC(H);
API int DeleteObject(H);
API H ImageList_Create(int, int, U, int, int);
API int ImageList_AddMasked(H, H, U);
API int ImageList_Destroy(H);
API void InitCommonControls(void);

enum { TREE = 1032, ROOT_STYLE = 0x10c80000 };
static U paints, clicks, changes;
static Proc before;

static I __stdcall page_proc(H h, U m, H w, I l) {
    (void)h, (void)w;
    if (m == 0x110) return 1;
    if (m == 0x4e && ((Notify *)l)->id == TREE) {
        if (((Notify *)l)->code == -2) ++clicks;             // NM_CLICK
        if (((Notify *)l)->code == -451) ++changes;          // TVN_SELCHANGEDW
    }
    return 0;
}
static I __stdcall tree_proc(H h, U m, H w, I l) {
    if (m == 15) ++paints;
    return CallWindowProcW(before, h, m, w, l);
}
// DLGTEMPLATE without a menu, class or title.
static const struct __attribute__((packed)) {
    U style, ex; uint16_t count; int16_t x, y, w, h; uint16_t menu, cls, title;
} top = {ROOT_STYLE, 0, 0, 20, 20, 200, 120, 0, 0, 0};
static const struct __attribute__((packed)) {
    U style, ex; uint16_t count; int16_t x, y, w, h; uint16_t menu, cls, title;
    U item_style, item_ex; int16_t ix, iy, iw, ih; uint16_t id; wchar_t name[14]; uint16_t text, extra;
} page = {0x40000000, 0, 1, 5, 5, 180, 100, 0, 0, 0,
          0x50000007, 0, 0, 0, 160, 90, TREE, L"SysTreeView32", 0, 0};
// A modal dialog runs its own loop. It has to serve the windows inside it.
static I __stdcall modal_proc(H h, U m, H w, I l) {
    static U ticks;
    (void)w, (void)l;
    if (m == 0x110) {
        H child = CreateDialogIndirectParamW(GetModuleHandleW(0), &page, h, page_proc, 0), tree = GetDlgItem(child, TREE);
        before = (Proc)SetWindowLongPtrW(tree, -4, (I)tree_proc);
        paints = clicks = 0;
        ShowWindow(child, 8);
        PostMessageW(tree, 0x201, 1, 5 << 16 | 60);
        SetTimer(h, 1, 50, 0);
    }
    if (m == 0x113 && ((paints && clicks) || ++ticks == 60)) EndDialog(h, paints ? clicks ? 5 : 4 : 3);
    return m == 0x110;
}
static void pump(void) {
    Msg m;
    for (int i = 0; i < 60; ++i) {
        while (PeekMessageW(&m, 0, 0, 0, 1)) TranslateMessage(&m), DispatchMessageW(&m);
        Sleep(5);
    }
}
static H add(H tree, H parent, const wchar_t *text, I data, U state) {
    Insert in = {parent, (H)(I)-65534, {.mask = 0xd, .state = state, .state_mask = 32, .text = (wchar_t *)text, .data = data}};
    return (H)SendMessageW(tree, 0x1132, 0, (I)&in);
}
static int same(const wchar_t *a, const wchar_t *b) {
    while (*a && *a == *b) a++, b++;
    return *a == *b;
}

void mainCRTStartup(void) {
    InitCommonControls();
    H main = CreateDialogIndirectParamW(GetModuleHandleW(0), &top, 0, page_proc, 0);
    H child = CreateDialogIndirectParamW(GetModuleHandleW(0), &page, main, page_proc, 0);
    H tree = GetDlgItem(child, TREE);
    if (!main || !child || !tree) ExitProcess(!main ? 1 : !child ? 9 : 10);
    before = (Proc)SetWindowLongPtrW(tree, -4, (I)tree_proc);

    // Six state images in different colors, the first one is number 0.
    static const U colors[] = {0x0000ff, 0x00c000, 0xff0000, 0x00c0c0, 0xc0c000, 0x808080};
    H screen = GetDC(0), dc = CreateCompatibleDC(screen), bitmap = CreateCompatibleBitmap(screen, 96, 16);
    H old = SelectObject(dc, bitmap);
    for (int i = 0; i < 6; ++i) {
        int r[] = {i * 16, 0, i * 16 + 16, 16};
        H brush = CreateSolidBrush(colors[i]);
        FillRect(dc, r, brush);
        DeleteObject(brush);
    }
    SelectObject(dc, old);
    H list = ImageList_Create(16, 16, 0x21, 6, 0);
    if (!list || ImageList_AddMasked(list, bitmap, 0xff00ff)) ExitProcess(2);
    if (SendMessageW(tree, 0x1109, 2, (I)list) || SendMessageW(tree, 0x1108, 2, 0) != (I)list) ExitProcess(3);
    if (SendMessageW(tree, 0x111c, 0, 0) < 16) ExitProcess(4); // TVM_GETITEMHEIGHT

    H first = add(tree, 0, L"Program", 10, 0), group = add(tree, 0, L"Languages", 20, 0);
    H inner = add(tree, group, L"German", 21, 0), last = add(tree, 0, L"Themes", 30, 0);
    if (!first || !group || !inner || !last || SendMessageW(tree, 0x110a, 3, inner) != (I)group) ExitProcess(5);
    H all[] = {first, group, inner, last};
    for (int i = 0; i < 4; ++i) {
        Item item = {.mask = 8, .item = all[i], .state = (U)(i + 1) << 12, .state_mask = 0xf000};
        if (!SendMessageW(tree, 0x113f, 0, (I)&item)) ExitProcess(6); // TVM_SETITEMW
    }
    wchar_t text[20];
    Item renamed = {.mask = 1, .item = last, .text = L"Styles"};
    Item got = {.mask = 13, .item = last, .state_mask = ~0u, .text = text, .capacity = 20};
    if (!SendMessageW(tree, 0x113f, 0, (I)&renamed) || !SendMessageW(tree, 0x113e, 0, (I)&got) ||
        !same(text, L"Styles") || got.data != 30 || (got.state & 0xf000) != 0x4000) ExitProcess(7);
    if (paints) ExitProcess(8);

    ShowWindow(child, 8); // SW_SHOWNA
    pump();
    if (!paints) ExitProcess(20);
    int r[4];
    // TVM_GETITEMRECT takes the item in the rectangle.
    *(H *)r = first;
    if (!SendMessageW(tree, 0x1104, 1, (I)r) || r[2] <= r[0] || r[3] <= r[1]) ExitProcess(21);
    int height = r[3] - r[1], middle = r[1] + height / 2;
    *(H *)r = inner;
    if (SendMessageW(tree, 0x1104, 1, (I)r)) ExitProcess(22); // in a closed group
    Hit hit = {.x = 0, .y = middle};
    int icon = -1;
    for (; hit.x < 80; ++hit.x) {
        SendMessageW(tree, 0x1111, 0, (I)&hit);
        if (hit.flags == 0x40 && icon < 0) icon = hit.x; // TVHT_ONITEMSTATEICON
        if (hit.flags == 4) break;                       // TVHT_ONITEMLABEL
    }
    if (icon < 0) ExitProcess(23);
    if (hit.flags != 4 || hit.item != first) ExitProcess(24);
    hit.y = middle + 5 * height;
    if (SendMessageW(tree, 0x1111, 0, (I)&hit) || hit.flags != 1) ExitProcess(25); // TVHT_NOWHERE
    dc = GetDC(tree);
    if (GetPixel(dc, icon + 8, middle) != colors[1]) ExitProcess(26);
    if (GetPixel(dc, icon + 8, middle + 2 * height) != colors[4]) ExitProcess(27);
    // The label is drawn, in a color that differs from the background.
    U ink = 0;
    for (int y = 1; y < height - 1; ++y)
        for (int x = hit.x + 1; x < hit.x + 40; ++x) ink += GetPixel(dc, x, y) != GetPixel(dc, 150, y);
    if (ink < 40) ExitProcess(28);
    ReleaseDC(tree, dc);
    // A click on the state image tells the parent and leaves the group closed.
    SendMessageW(tree, 0x201, 1, (I)((middle + height) << 16 | (icon + 4)));
    SendMessageW(tree, 0x202, 0, (I)((middle + height) << 16 | (icon + 4)));
    pump();
    if (clicks != 1) ExitProcess(30);
    if (SendMessageW(tree, 0x1111, 0, (I)&(Hit){.x = icon, .y = middle + 2 * height}) != (I)last) ExitProcess(31);
    SendMessageW(tree, 0x1102, 2, group); // TVE_EXPAND
    if (SendMessageW(tree, 0x1111, 0, (I)&(Hit){.x = 60, .y = middle + 2 * height}) != (I)inner) ExitProcess(32);
    SendMessageW(tree, 0x110b, 9, last);
    if (!changes || SendMessageW(tree, 0x110a, 9, 0) != (I)last) ExitProcess(33);
    if (!DestroyWindow(main) || !ImageList_Destroy(list)) ExitProcess(40);
    I result = DialogBoxIndirectParamW(GetModuleHandleW(0), &top, 0, modal_proc, 0);
    ExitProcess(result == 5 ? 0 : 50 + (U)result);
}
