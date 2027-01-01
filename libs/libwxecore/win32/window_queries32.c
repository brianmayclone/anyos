// SPDX-License-Identifier: MIT
// PE32 USER32 queries on windows in this process. Native combo boxes
// have one surface, so only report child handles that really exist.
#include "control_kit.h"
int __stdcall IsWindow(u32);
int __stdcall IsWindowVisible(u32);
int __stdcall GetWindowRect(u32, int *);
int __stdcall GetSystemMetrics(int);
u32 __stdcall GetWindowLongW(u32, int);
u32 __stdcall GetWindow(u32, u32);
int __stdcall GetClassNameW(u32, u16 *, int);
int __stdcall MapWindowPoints(u32, u32, void *, u32);
int __stdcall GetStringTypeW(u32, const u16 *, int, u16 *);

int WIN(IsCharLowerW, 4) IsCharLowerW(u16 c) {
    u16 type;
    return GetStringTypeW(1, &c, 1, &type) && (type & 2);
}

static int class_is(u32 h, const u16 *name) {
    u16 text[32];
    int n = GetClassNameW(h, text, 32);
    if (!n) return 0;
    for (int i = 0; i < n; ++i) {
        u16 ch = text[i];
        if (ch >= 'A' && ch <= 'Z') ch += 32;
        if (!name[i] || name[i] != ch) return 0;
    }
    return !name[n];
}

int __stdcall IsWindowEnabled(u32);
// A child counts even if nobody sees it, unless the flags leave it out.
u32 WIN(ChildWindowFromPointEx, 16) ChildWindowFromPointEx(u32 parent, int x, int y, u32 flags) {
    enum { SKIP_INVISIBLE = 1, SKIP_DISABLED = 2, SKIP_TRANSPARENT = 4 };
    int r[4], p[2] = {x, y};
    if (!GetClientRect(parent, r) || x < 0 || y < 0 || x >= r[2] || y >= r[3]) return 0;
    MapWindowPoints(parent, 0, p, 1);
    for (u32 h = GetWindow(parent, 5); h; h = GetWindow(h, 2)) {
        if ((flags & SKIP_INVISIBLE && !IsWindowVisible(h)) || (flags & SKIP_DISABLED && !IsWindowEnabled(h)) ||
            (flags & SKIP_TRANSPARENT && GetWindowLongW(h, -20) & 0x20) || !GetWindowRect(h, r)) continue;
        if (p[0] >= r[0] && p[1] >= r[1] && p[0] < r[2] && p[1] < r[3]) return h;
    }
    return parent;
}
u32 WIN(ChildWindowFromPoint, 12) ChildWindowFromPoint(u32 parent, int x, int y) {
    return ChildWindowFromPointEx(parent, x, y, 0);
}

u32 WIN(RealChildWindowFromPoint, 12) RealChildWindowFromPoint(u32 parent, int x, int y) {
    int r[4], p[2] = {x, y};
    if (!GetClientRect(parent, r) || x < 0 || y < 0 || x >= r[2] || y >= r[3]) return 0;
    MapWindowPoints(parent, 0, p, 1);
    u32 box = 0;
    for (u32 h = GetWindow(parent, 5); h; h = GetWindow(h, 2)) {
        if (!IsWindowVisible(h) || !GetWindowRect(h, r) ||
            p[0] < r[0] || p[1] < r[1] || p[0] >= r[2] || p[1] >= r[3]) continue;
        if ((GetWindowLongW(h, -16) & 15) != 7 || !class_is(h, L"button")) return h;
        if (!box) box = h;
    }
    return box ? box : parent;
}

typedef struct {
    u32 size;
    int item[4], button[4];
    u32 state, combo, edit, list;
} ComboInfo;
_Static_assert(sizeof(ComboInfo) == 52, "COMBOBOXINFO");
int WIN(GetComboBoxInfo, 8) GetComboBoxInfo(u32 h, ComboInfo *out) {
    if (!IsWindow(h)) { SetLastError(1400); return 0; }
    if (!out || out->size != sizeof *out) { SetLastError(87); return 0; }
    if (SendMessageW(h, 0x164, 0, U(out)) == 1) return 1;
    if (!class_is(h, L"combobox")) { SetLastError(87); return 0; }
    ComboInfo c = {.size = sizeof c, .combo = h};
    if (!GetClientRect(h, c.item)) return 0;
    if ((GetWindowLongW(h, -16) & 3) == 1) c.state = 0x8000; // CBS_SIMPLE
    else {
        int width = GetSystemMetrics(2);
        if (width > c.item[2]) width = c.item[2];
        c.button[2] = c.item[2];
        c.button[3] = c.item[3];
        c.button[0] = c.item[2] -= width;
        if (SendMessageW(h, 0x157, 0, 0) == 1) c.state = 8;
    }
    for (u32 child = GetWindow(h, 5); child; child = GetWindow(child, 2)) {
        if (class_is(child, L"edit")) c.edit = child;
        if (class_is(child, L"combolbox") || class_is(child, L"listbox")) c.list = child;
    }
    *out = c;
    return 1;
}
