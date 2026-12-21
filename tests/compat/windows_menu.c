// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
H API CreateMenu(void);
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
    ExitProcess(0);
}
