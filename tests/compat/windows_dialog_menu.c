// SPDX-License-Identifier: MIT
// Modeless dialogs must each own their copy of a template's menu.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef H (*Proc)(H, U, H, H);
#define API __declspec(dllimport)
#define CHECK(code, cond) do { if (!(cond)) ExitProcess(code); } while (0)
API __declspec(noreturn) void ExitProcess(U);
API U GetLastError(void);
API H GetModuleHandleA(const char *);
API H CreateDialogParamW(H, H, H, Proc, H);
API H GetDlgItem(H, int);
API H GetMenu(H);
API H GetSubMenu(H, int);
API int IsMenu(H);
API int GetMenuItemCount(H);
API U GetMenuItemID(H, int);
typedef struct { int left, top, right, bottom; } Rect;
typedef struct { int x, y; } Point;
API int ClientToScreen(H, Point *);
API int ShowWindow(H, int);
API int GetMenuItemRect(H, H, U, Rect *);
API H SendMessageW(H, U, H, H);
API int DestroyWindow(H);

API uint16_t RegisterClassExW(const void *);
API H CreateMenu(void);
API int SetMenu(H, H);
API int AppendMenuW(H, U, H, const uint16_t *);
API int DestroyMenu(H);
static H tree, transferred;
static H reject(H hwnd, U msg, H w, H l) {
    (void)w;
    (void)l;
    if (msg == 0x81) { // Transfer the menu in WM_NCCREATE before refusing creation.
        transferred = GetMenu(hwnd);
        CHECK(13, transferred && SetMenu(hwnd, 0));
        CHECK(14, AppendMenuW(tree, 0x10, transferred, L"Borrowed"));
    }
    return 0;
}

enum { INIT = 0x110, COMMAND = 0x111, ACTION = 407 };
static H owner;
static U commands, initialized;

static H dialog(H hwnd, U msg, H w, H l) {
    if (msg == INIT) {
        CHECK(1, IsMenu(GetMenu(hwnd)) && GetDlgItem(hwnd, 51));
        ++initialized;
        return 1;
    }
    if (msg == COMMAND) {
        CHECK(2, w == ACTION && !l);
        owner = hwnd;
        ++commands;
        return 1;
    }
    return 0;
}

static void check_bar(H window, H bar) {
    // The desktop can place a newly shown window between the two calls.
    // Compare screen rectangles only while the client origin stays fixed.
    for (U i = 0; i < 4; ++i) {
        Point before = {0}, after = {0};
        Rect first = {0}, second = {0};
        CHECK(26, ClientToScreen(window, &before));
        CHECK(20, GetMenuItemRect(window, bar, 0, &first) && GetMenuItemRect(window, bar, 1, &second));
        CHECK(27, ClientToScreen(window, &after));
        if (before.x != after.x || before.y != after.y) continue;
        CHECK(21, first.right > first.left && first.bottom > first.top &&
                  second.right > second.left && second.bottom > second.top);
        CHECK(22, first.right <= second.left);
        CHECK(28, first.top == second.top && first.bottom == second.bottom);
        CHECK(29, first.left == before.x && first.bottom == before.y);
        return;
    }
    ExitProcess(30);
}

void mainCRTStartup(void) {
    H module = GetModuleHandleA(0);
    H a = CreateDialogParamW(module, 101, 0, dialog, 0);
    CHECK(3, a && initialized == 1);
    H bar = GetMenu(a), popup = GetSubMenu(bar, 0);
    CHECK(4, GetMenuItemCount(bar) == 1 && IsMenu(popup));
    CHECK(5, GetMenuItemCount(popup) == 1 && GetMenuItemID(popup, 0) == ACTION);
    H b = CreateDialogParamW(module, 101, 0, dialog, 0);
    CHECK(6, b && b != a && initialized == 2);
    H other = GetMenu(b), child = GetSubMenu(other, 0);
    CHECK(7, other != bar && child != popup && IsMenu(child));
    CHECK(8, DestroyWindow(a) && !IsMenu(bar) && !IsMenu(popup));
    CHECK(9, IsMenu(other) && GetMenu(b) == other && GetSubMenu(other, 0) == child);
    // Measure the attached bar by position, without opening the submenu.
    CHECK(19, AppendMenuW(other, 0, 408, L"&Help") && SetMenu(b, other));
    check_bar(b, other);
    ShowWindow(b, 5);
    check_bar(b, other);
    Rect second = {0};
    CHECK(23, !GetMenuItemRect(b, other, 2, &second) && GetLastError() == 1456);
    CHECK(24, !GetMenuItemRect(b, child, 0, &second) && GetLastError() == 1401);
    CHECK(25, !GetMenuItemRect(a, other, 0, &second) && GetLastError() == 1400);
    U id = GetMenuItemID(child, 0);
    CHECK(10, id == ACTION && !commands);
    // Exercise command dispatch without requiring a mouse or popup selection.
    SendMessageW(b, COMMAND, id, 0);
    CHECK(11, commands == 1 && owner == b);
    CHECK(12, DestroyWindow(b) && !IsMenu(other) && !IsMenu(child));
    H wc[10] = {80, (H)reject, 32ull << 32, module, 0, 0, 0, 0, (H)L"RejectMenu", 0};
    tree = CreateMenu();
    CHECK(15, tree && RegisterClassExW(wc));
    CHECK(16, !CreateDialogParamW(module, 102, 0, dialog, 0));
    CHECK(17, transferred && IsMenu(transferred) && GetSubMenu(tree, 0) == transferred);
    CHECK(18, DestroyMenu(tree) && !IsMenu(transferred));
    ExitProcess(0);
}
