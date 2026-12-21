// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
H API CreateMenu(void);
H API CreatePopupMenu(void);
int API AppendMenuW(H, U, H, const unsigned short *);
int API ModifyMenuW(H, U, U, H, const unsigned short *);
int API GetMenuStringW(H, U, unsigned short *, int, U);
U API GetMenuState(H, U, U);
U API CheckMenuItem(H, U, U);
H API GetSubMenu(H, int);
int API RemoveMenu(H, U, U);
int API IsMenu(H);
int API DestroyMenu(H);
int API InsertMenuW(H, U, U, H, const unsigned short *);
int API GetMenuItemCount(H);
U API GetMenuItemID(H, int);
int API EnableMenuItem(H, U, U);
int API DeleteMenu(H, U, U);
int API SetMenuItemBitmaps(H, U, U, H, H);
int API GetMenuItemInfoW(H, U, int, void *);
void API ExitProcess(U);

void mainCRTStartup(void) {
    H m = CreateMenu();
    unsigned short s[] = L"Text";
    if (!m || !InsertMenuW(m, ~0u, 0x400, 7, s)) ExitProcess(10);
    s[0] = 'Z';
    if (!InsertMenuW(m, 7, 0x800, 0, 0) || !InsertMenuW(m, 1, 0x400, 9, L"Nine"))
        ExitProcess(11);
    if (GetMenuItemCount(m) != 3 || GetMenuItemID(m, 1) != 9 || GetMenuItemID(m, 2) != 7)
        ExitProcess(12);
    if (EnableMenuItem(m, 7, 3) || !SetMenuItemBitmaps(m, 7, 0, 123, 456)) ExitProcess(13);
    static struct {
        U size, mask, type, state, id;
        H submenu, checked, unchecked, data;
        unsigned short *text;
        U length;
        H bitmap;
    } info;
    info.size = sizeof info;
    info.mask = 0x14b;
    if (!GetMenuItemInfoW(m, 2, 1, &info) || info.length != 4 || info.state != 3 ||
        info.checked != 456 || info.unchecked != 123 || info.id != 7) ExitProcess(14);
    info.text = s;
    info.length = 3;
    if (!GetMenuItemInfoW(m, 7, 0, &info) || info.length != 2 || s[0] != 'T' || s[2])
        ExitProcess(15);
    if (!DeleteMenu(m, 0, 0x400) || !DeleteMenu(m, 9, 0) || GetMenuItemID(m, 0) != 7 ||
        !DestroyMenu(m)) ExitProcess(16);
    H fresh = CreateMenu();
    if (!fresh || GetMenuItemCount(fresh) || InsertMenuW(m, 0, 0x400, 42, L"Stale") ||
        DestroyMenu(m) || !DestroyMenu(fresh)) ExitProcess(17);
    H root = CreateMenu(), sub = CreatePopupMenu(), leaf = CreatePopupMenu();
    if (!root || !sub || !leaf || !AppendMenuW(leaf, 0, 77, L"Save && Close") ||
        !AppendMenuW(sub, 0x10, leaf, L"&More") || !AppendMenuW(root, 0x10, sub, L"&File") ||
        GetSubMenu(root, 0) != sub || GetSubMenu(sub, 0) != leaf || GetSubMenu(leaf, 0) ||
        GetMenuItemID(root, 0) != ~0u || GetMenuItemID(leaf, 0) != 77) ExitProcess(18);
    if (GetMenuState(root, 0, 0x400) != 0x110 ||
        GetMenuStringW(leaf, 77, 0, 0, 0) != 13 ||
        GetMenuStringW(root, 0, s, 4, 0x400) != 3 || s[0] != '&' || s[2] != 'i' || s[3])
        ExitProcess(24);
    if (EnableMenuItem(leaf, 77, 3) || CheckMenuItem(leaf, 0, 0x408) ||
        GetMenuState(leaf, 77, 0) != 11 || CheckMenuItem(leaf, 77, 0) != 8 ||
        GetMenuState(leaf, 0, 0x400) != 3) ExitProcess(25);
    if (ModifyMenuW(leaf, 2, 0x400, 55, L"Missing") || CheckMenuItem(leaf, 55, 8) != ~0u ||
        GetMenuState(leaf, 55, 0) != ~0u || !ModifyMenuW(leaf, 77, 8, 78, L"OK") ||
        GetMenuState(leaf, 78, 0) != 8 || GetMenuItemCount(leaf) != 1 ||
        GetMenuStringW(leaf, 78, s, 5, 0) != 2 || s[0] != 'O' || s[1] != 'K' || s[2])
        ExitProcess(26);
    if (!ModifyMenuW(root, 0, 0x410, sub, L"File") || GetSubMenu(root, 0) != sub ||
        GetSubMenu(sub, 0) != leaf || ModifyMenuW(root, 0, 0x410, leaf, L"Owned"))
        ExitProcess(27);
    info.mask = 4;
    if (!GetMenuItemInfoW(root, 0, 1, &info) || info.submenu != sub ||
        AppendMenuW(leaf, 0x10, root, L"Cycle") || AppendMenuW(root, 0x10, leaf, L"Second parent") ||
        AppendMenuW(root, 0x10, m, L"Stale") || GetMenuItemCount(root) != 1) ExitProcess(19);
    if (!RemoveMenu(root, 0, 0x400) || !IsMenu(sub) || GetSubMenu(sub, 0) != leaf ||
        GetMenuItemCount(root) || !InsertMenuW(root, 0, 0x410, sub, L"Again") ||
        !DeleteMenu(root, 0, 0x400) || IsMenu(sub) || IsMenu(leaf)) ExitProcess(20);
    sub = CreatePopupMenu();
    if (!AppendMenuW(root, 0x10, sub, L"Direct") || !DestroyMenu(sub) ||
        GetMenuItemCount(root)) ExitProcess(21);
    sub = CreatePopupMenu();
    if (!sub || !AppendMenuW(root, 0x10, sub, L"Submenu") ||
        !ModifyMenuW(root, 0, 0x400, 42, L"Command") || IsMenu(sub) ||
        GetMenuItemID(root, 0) != 42 || !DeleteMenu(root, 42, 0)) ExitProcess(28);
    H parent = root;
    for (U i = 0; i < 80; ++i) {
        H next = CreatePopupMenu();
        if (!next || !AppendMenuW(parent, 0x10, next, L"Nested")) ExitProcess(22);
        parent = next;
    }
    if (!DestroyMenu(root) || IsMenu(root) || IsMenu(parent)) ExitProcess(23);
    ExitProcess(0);
}
