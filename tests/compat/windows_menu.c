// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
H API CreateMenu(void);
H API CreatePopupMenu(void);
int API AppendMenuA(H, U, H, const char *);
int API InsertMenuA(H, U, U, H, const char *);
int API ModifyMenuA(H, U, U, H, const char *);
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
int API SetMenuItemInfoW(H, U, int, const void *);
void API ExitProcess(U);
U API GetACP(void);

// A program shows the submenus of its menu bar in a popup menu as well.
static void shared_submenu(void) {
    H bar = CreateMenu(), popup = CreatePopupMenu(), file = CreatePopupMenu();
    if (!AppendMenuW(file, 0, 60, L"Open") || !AppendMenuW(bar, 0x10, file, L"File") ||
        !AppendMenuW(popup, 0x10, file, L"File") || GetSubMenu(popup, 0) != file) ExitProcess(50);
    if (CheckMenuItem(popup, 60, 8) || GetMenuState(bar, 60, 0) != 8) ExitProcess(51);
    // The popup menu goes, the bar keeps its submenu.
    if (!RemoveMenu(popup, 0, 0x400) || !DestroyMenu(popup) || !IsMenu(file) || GetSubMenu(bar, 0) != file)
        ExitProcess(52);
    popup = CreatePopupMenu();
    if (!AppendMenuW(popup, 0x10, file, L"File") || !DestroyMenu(popup) || GetSubMenu(bar, 0) != file ||
        GetMenuItemID(file, 0) != 60) ExitProcess(53);
    // The bar gives the submenu away, then it ends with the other menu.
    popup = CreatePopupMenu();
    if (!AppendMenuW(popup, 0x10, file, L"File") || !RemoveMenu(bar, 0, 0x400) || GetSubMenu(popup, 0) != file ||
        !DestroyMenu(popup) || IsMenu(file)) ExitProcess(54);
    // A destroyed submenu leaves no stale handle behind.
    popup = CreatePopupMenu();
    file = CreatePopupMenu();
    if (!AppendMenuW(bar, 0x10, file, L"File") || !AppendMenuW(popup, 0x10, file, L"File") || !DestroyMenu(bar) ||
        IsMenu(file) || GetSubMenu(popup, 0) || GetMenuItemCount(popup) != 1 || !DestroyMenu(popup)) ExitProcess(55);
}

static void ansi_menu(void) {
    H m = CreatePopupMenu();
    unsigned short s[8];
    // WXE currently uses UTF-8 for PE32 and Windows-1252 for PE64.
    U acp = GetACP();
    if (acp != 65001 && acp != 1252) ExitProcess(29);
    char euro_utf8[] = "&\xe2\x82\xac", euro_ansi[] = "&\x80";
    char *label = acp == 65001 ? euro_utf8 : euro_ansi;
    const char *cafe = acp == 65001 ? "Caf\xc3\xa9" : "Caf\xe9";
    const char *quoted = acp == 65001 ? "\xe2\x80\x9cOK\xe2\x80\x9d" : "\x93OK\x94";
    if (!m || !AppendMenuA(m, 0, 5, label)) ExitProcess(30);
    label[1] = '!';
    if (GetMenuStringW(m, 5, s, 8, 0) != 2 || s[0] != '&' || s[1] != 0x20ac || s[2])
        ExitProcess(31);
    if (!InsertMenuA(m, 5, 0, 6, cafe) || GetMenuItemID(m, 0) != 6 ||
        GetMenuStringW(m, 0, s, 8, 0x400) != 4 || s[3] != 0xe9 || s[4]) ExitProcess(32);
    if (!ModifyMenuA(m, 1, 0x408, 7, quoted) || GetMenuState(m, 7, 0) != 8 ||
        GetMenuStringW(m, 7, s, 8, 0) != 4 || s[0] != 0x201c || s[3] != 0x201d || s[4])
        ExitProcess(33);
    if (!AppendMenuA(m, 0x800, 0, 0) || GetMenuItemCount(m) != 3 ||
        !(GetMenuState(m, 2, 0x400) & 0x800) || GetMenuStringW(m, 2, s, 8, 0x400))
        ExitProcess(34);
    // MF_BITMAP takes a handle. Invalid handles must never be read as strings.
    const char *invalid = (const char *)(H)0x1234;
    if (AppendMenuA(m, 4, 8, invalid) || InsertMenuA(m, 6, 4, 9, invalid) ||
        ModifyMenuA(m, 7, 4, 10, invalid)) ExitProcess(35);
    if (AppendMenuA(m, 0x100, 8, invalid) || InsertMenuA(m, 6, 0x100, 9, invalid) ||
        ModifyMenuA(m, 7, 0x100, 10, invalid)) ExitProcess(37);
    static char oversized[32769];
    for (U i = 0; i < 32768; ++i) oversized[i] = 'a';
    if (AppendMenuA(m, 0, 8, oversized) || InsertMenuA(m, 6, 0, 9, oversized) ||
        ModifyMenuA(m, 7, 0, 10, oversized)) ExitProcess(38);
    if (GetMenuItemCount(m) != 3 || GetMenuItemID(m, 1) != 7 ||
        GetMenuStringW(m, 7, s, 8, 0) != 4 || s[0] != 0x201c || !DestroyMenu(m))
        ExitProcess(36);
}

void mainCRTStartup(void) {
    shared_submenu();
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
        GetSubMenu(sub, 0) != leaf)
        ExitProcess(27);
    info.mask = 4;
    if (!GetMenuItemInfoW(root, 0, 1, &info) || info.submenu != sub ||
        AppendMenuW(leaf, 0x10, root, L"Cycle") || !AppendMenuW(root, 0x10, leaf, L"Second parent") ||
        GetSubMenu(root, 1) != leaf || AppendMenuW(leaf, 0x10, sub, L"Cycle") || !RemoveMenu(root, 1, 0x400) ||
        GetSubMenu(sub, 0) != leaf ||
        AppendMenuW(root, 0x10, m, L"Stale") || GetMenuItemCount(root) != 1) ExitProcess(19);
    if (!RemoveMenu(root, 0, 0x400) || !IsMenu(sub) || GetSubMenu(sub, 0) != leaf ||
        GetMenuItemCount(root) || !InsertMenuW(root, 0, 0x410, sub, L"Again") ||
        !DeleteMenu(root, 0, 0x400) || IsMenu(sub) || IsMenu(leaf)) ExitProcess(20);
    sub = CreatePopupMenu();
    if (!AppendMenuW(root, 0x10, sub, L"Direct") || !DestroyMenu(sub) ||
        GetMenuItemCount(root)) ExitProcess(21);
    sub = CreatePopupMenu();
    if (!sub || !AppendMenuW(root, 0x10, sub, L"Submenu") ||
        !ModifyMenuW(root, 0, 0x400, 0, L"Titel") || !IsMenu(sub) || GetSubMenu(root, 0) != sub ||
        GetMenuItemID(root, 0) != ~0u || GetMenuStringW(root, 0, s, 4, 0x400) != 3 || s[0] != 'T' ||
        !DeleteMenu(root, 0, 0x400) || IsMenu(sub)) ExitProcess(28);
    // Another submenu takes the place of the old one, and 0 removes it.
    H other = CreatePopupMenu();
    sub = CreatePopupMenu();
    if (!sub || !other || !AppendMenuW(root, 0x10, sub, L"Old") ||
        !ModifyMenuW(root, 0, 0x410, other, L"New") || IsMenu(sub) || GetSubMenu(root, 0) != other)
        ExitProcess(39);
    info.mask = 4;
    info.submenu = 0;
    if (!SetMenuItemInfoW(root, 0, 1, &info) || GetSubMenu(root, 0) || IsMenu(other) ||
        !DeleteMenu(root, 0, 0x400)) ExitProcess(40);
    // Commands are found by their number in submenus too, titles are not.
    sub = CreatePopupMenu();
    other = CreatePopupMenu();
    if (!sub || !other || !AppendMenuW(sub, 0, 90, L"Save") || !AppendMenuW(other, 0, 91, L"Deep") ||
        !AppendMenuW(sub, 0x10, other, L"More") || !AppendMenuW(root, 0x10, sub, L"File") ||
        !AppendMenuW(root, 0, 92, L"Exit")) ExitProcess(41);
    if (!ModifyMenuW(root, 90, 0, 90, L"Sichern") || GetMenuStringW(sub, 0, s, 8, 0x400) != 7 ||
        s[1] != 'i' || CheckMenuItem(root, 91, 8) || GetMenuState(other, 0, 0x400) != 8 ||
        EnableMenuItem(root, 91, 1) || GetMenuState(root, 91, 0) != 9 || GetMenuItemCount(root) != 2 ||
        CheckMenuItem(other, 90, 8) != ~0u) ExitProcess(42);
    if (!InsertMenuW(root, 91, 0, 93, L"Before") || GetMenuItemID(other, 0) != 93 ||
        !DeleteMenu(root, 93, 0) || GetMenuItemCount(other) != 1 || !DeleteMenu(root, 92, 0) ||
        GetMenuItemCount(root) != 1 || !DeleteMenu(root, 0, 0x400) || IsMenu(other)) ExitProcess(43);
    H parent = root;
    for (U i = 0; i < 80; ++i) {
        H next = CreatePopupMenu();
        if (!next || !AppendMenuW(parent, 0x10, next, L"Nested")) ExitProcess(22);
        parent = next;
    }
    if (!DestroyMenu(root) || IsMenu(root) || IsMenu(parent)) ExitProcess(23);
    ansi_menu();
    ExitProcess(0);
}
