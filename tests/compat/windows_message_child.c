// SPDX-License-Identifier: MIT
// Children of message-only windows, and their move into a visible window.
typedef __UINTPTR_TYPE__ u64; // a handle or parameter
typedef unsigned u32;
typedef unsigned short u16;
#define IMPORT __declspec(dllimport)
#define API __stdcall
typedef struct { u32 size, style; void *proc; int class_extra, window_extra; u64 instance, icon, cursor, background; const u16 *menu, *name; u64 small; } Class;
typedef struct { u64 h; u32 message; u64 w, l; u32 time; int x, y; } Message;
IMPORT void API ExitProcess(u32);
IMPORT void API Sleep(u32);
IMPORT u64 API GetModuleHandleW(const u16 *);
IMPORT u16 API RegisterClassExW(const Class *);
IMPORT u64 API CreateWindowExW(u32, const u16 *, const u16 *, u32, int, int, int, int, u64, u64, u64, void *);
IMPORT u64 API DefWindowProcW(u64, u32, u64, u64);
IMPORT u64 API SendMessageW(u64, u32, u64, u64);
IMPORT u64 API SetParent(u64, u64);
IMPORT u64 API GetParent(u64);
IMPORT int API GetClassNameW(u64, u16 *, int);
IMPORT u64 API GetAncestor(u64, u32);
IMPORT int API IsChild(u64, u64);
IMPORT u64 API GetWindow(u64, u32);
IMPORT int API IsWindow(u64);
IMPORT int API IsWindowVisible(u64);
IMPORT int API InvalidateRect(u64, const int *, int);
IMPORT int API ShowWindow(u64, int);
IMPORT int API SetWindowPos(u64, u64, int, int, int, int, u32);
IMPORT int API GetClientRect(u64, int *);
IMPORT int API ClientToScreen(u64, int *);
IMPORT int API DestroyWindow(u64);
IMPORT int API PeekMessageW(Message *, u64, u32, u32, u32);
IMPORT u64 API DispatchMessageW(const Message *);
IMPORT u64 API CreateSolidBrush(u32);
#define CHECK(code, ok) do { if (!(ok)) ExitProcess(code); } while (0)

static u64 named_parent, paint_target;
static u64 nested;
static int destroyed, painted, nested_painted;
static u64 API procedure(u64 h, u32 m, u64 w, u64 l) {
    if (m == 0x81) named_parent = ((u64 *)l)[3];
    if (m == 0x02) ++destroyed;
    if (m == 0x0f && h == paint_target) ++painted;
    if (m == 0x0f && h == nested) ++nested_painted;
    if (m == 0x8001) return w + 1;
    return DefWindowProcW(h, m, w, l);
}
static void pump(void) {
    Message m;
    for (int i = 0; i < 40; ++i, Sleep(10))
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
}
void mainCRTStartup(void) {
    u64 instance = GetModuleHandleW(0);
    Class c = {.size = sizeof c, .proc = procedure, .instance = instance,
               .background = CreateSolidBrush(0x00ff00), .name = L"WxeMessageChild"};
    CHECK(1, RegisterClassExW(&c));
    u64 hidden = CreateWindowExW(0, c.name, 0, 0, 0, 0, 1, 1, (u64)-3, 0, instance, 0);
    CHECK(2, hidden);
    u64 child = CreateWindowExW(0, c.name, 0, 0x46010000, 5, 6, 70, 80, hidden, 7, instance, 0);
    CHECK(3, child);
    CHECK(4, named_parent == hidden && GetParent(child) == hidden && GetAncestor(child, 1) == hidden);
    CHECK(5, IsChild(hidden, child) && !IsWindowVisible(child) && SendMessageW(child, 0x8001, 41, 0) == 42);
    u64 second = CreateWindowExW(0, c.name, 0, 0x46010000, 0, 0, 10, 10, hidden, 0, instance, 0);
    CHECK(6, second && second != child && GetParent(second) == hidden);
    u64 grandchild = CreateWindowExW(0, c.name, 0, 0x56000000, 1, 2, 10, 10, child, 0, instance, 0);
    CHECK(7, grandchild && GetParent(grandchild) == child && IsChild(hidden, grandchild));

    u64 top = CreateWindowExW(0, c.name, L"Child", 0x10cf0000, 60, 60, 400, 300, 0, 0, instance, 0);
    CHECK(8, top);
    CHECK(37, !SetParent(child, grandchild) && GetParent(child) == hidden && GetParent(grandchild) == child);
    paint_target = child;
    CHECK(9, SetParent(child, top) == hidden && GetParent(child) == top && GetAncestor(child, 2) == top);
    CHECK(10, SetWindowPos(child, 0, 20, 30, 200, 100, 0x14) && ShowWindow(child, 5) == 0);
    pump();
    int r[4], a[2] = {0, 0}, b[2] = {0, 0};
    CHECK(11, GetClientRect(child, r) && r[2] == 200 && r[3] == 100);
    CHECK(12, ClientToScreen(top, a) && ClientToScreen(child, b) && b[0] - a[0] == 20 && b[1] - a[1] == 30);
    CHECK(13, IsWindowVisible(child));
    CHECK(14, painted);
#ifndef _M_IX86
    // The moved child has its place among the others, as Windows Forms asks.
    u64 first = CreateWindowExW(0, c.name, 0, 0x56000000, 0, 0, 10, 10, top, 0, instance, 0);
    u64 last = CreateWindowExW(0, c.name, 0, 0x56000000, 0, 0, 10, 10, top, 0, instance, 0);
    CHECK(44, first && last && SetWindowPos(first, 0, 0, 0, 0, 0, 0x13) && SetWindowPos(child, first, 0, 0, 0, 0, 0x13));
    CHECK(45, GetWindow(first, 2) == child && GetWindow(child, 3) == first && GetWindow(child, 2) == last && GetWindow(last, 3) == child);
    CHECK(46, SetWindowPos(last, child, 0, 0, 0, 0, 0x13) && GetWindow(child, 2) == last);
    CHECK(47, SetWindowPos(child, 1, 0, 0, 0, 0, 0x13) && GetWindow(first, 1) == child && !GetWindow(child, 2));
    CHECK(48, SetWindowPos(child, 0, 0, 0, 0, 0, 0x13) && GetWindow(top, 5) == child && !GetWindow(child, 3) && GetWindow(child, 2) == first);
    CHECK(49, DestroyWindow(first) && DestroyWindow(last) && GetWindow(top, 5) == child && !GetWindow(child, 2));
#endif
    // The destination controls painting of the whole subtree. Damage
    // remains pending until that window becomes visible again.
    ShowWindow(top, 0);
    nested = grandchild;
    painted = nested_painted = 0;
    CHECK(41, !IsWindowVisible(top) && InvalidateRect(child, 0, 0) && InvalidateRect(nested, 0, 0));
    pump();
    CHECK(42, !painted && !nested_painted);
    ShowWindow(top, 5);
    pump();
    CHECK(43, painted && nested_painted);
    // Between two top-level windows, and back.
    u64 other = CreateWindowExW(0, c.name, L"Other", 0x10cf0000, 160, 160, 300, 200, 0, 0, instance, 0);
    CHECK(15, other && SetParent(child, other) == top && GetParent(child) == other && !IsChild(top, child));
    CHECK(16, SetParent(child, hidden) == other && GetParent(child) == hidden);
    CHECK(17, SetParent(child, top) == hidden);
    destroyed = 0;
    CHECK(18, DestroyWindow(hidden) && destroyed == 2 && !IsWindow(second) && IsWindow(child));
    destroyed = 0;
    CHECK(19, DestroyWindow(top) && destroyed == 3 && !IsWindow(child) && !IsWindow(grandchild));
    CHECK(20, DestroyWindow(other));
    // A hidden popup without a size holds children in the same way.
    hidden = CreateWindowExW(0, c.name, 0, 0x80000000, 0, 0, 0, 0, 0, 0, instance, 0);
    CHECK(21, hidden && !IsWindowVisible(hidden));
    child = CreateWindowExW(0, c.name, 0, 0x56000000, 0, 0, 30, 20, hidden, 0, instance, 0);
    CHECK(22, child);
    CHECK(23, named_parent == hidden && GetParent(child) == hidden && IsChild(hidden, child));
    top = CreateWindowExW(0, c.name, L"Third", 0x10cf0000, 60, 60, 400, 300, 0, 0, instance, 0);
    paint_target = child;
    painted = 0;
    CHECK(24, top && SetParent(child, top) == hidden && GetParent(child) == top && SetWindowPos(child, 0, 4, 5, 90, 60, 0x14));
    pump();
    CHECK(25, IsWindowVisible(child) && painted && GetClientRect(child, r) && r[2] == 90 && r[3] == 60);
    CHECK(26, SetParent(child, hidden) == top);
    destroyed = 0;
    CHECK(27, DestroyWindow(hidden) && destroyed == 2 && !IsWindow(child));
    CHECK(28, DestroyWindow(top));
    // A child may stay with another window while its own one is shown, and
    // comes back into a child of that window.
    hidden = CreateWindowExW(0, c.name, L"Own", 0x82000000, 80, 90, 300, 200, 0, 0, instance, 0);
    u64 middle = CreateWindowExW(0, c.name, 0, 0x56000000, 10, 20, 200, 150, hidden, 0, instance, 0);
    child = CreateWindowExW(0, c.name, 0, 0x56000000, 3, 4, 90, 60, middle, 0, instance, 0);
    top = CreateWindowExW(0, c.name, 0, 0x80000000, 0, 0, 40, 40, 0, 0, instance, 0);
    CHECK(29, hidden && middle && child && top && SetParent(child, top) == middle);
    CHECK(30, SetWindowPos(hidden, 0, 0, 0, 0, 0, 0x53) && IsWindowVisible(hidden));
#ifdef _M_IX86
    // Once the original host is visible the child cannot be lent to a third
    // host. The failed move must leave it in its existing hidden container.
    other = CreateWindowExW(0, c.name, L"Third host", 0x80000000, 0, 0, 40, 40, 0, 0, instance, 0);
    CHECK(38, other && !SetParent(child, other));
    CHECK(39, GetParent(child) == top && IsChild(top, child) && !IsChild(other, child));
    CHECK(40, DestroyWindow(other) && IsWindow(child));
#endif
    CHECK(31, SetParent(child, middle) == top && GetParent(child) == middle && GetAncestor(child, 2) == hidden);
    paint_target = child;
    painted = 0;
    CHECK(32, SetWindowPos(child, 0, 3, 4, 100, 70, 0x14));
    pump();
    CHECK(33, IsWindowVisible(child) && painted);
    a[0] = a[1] = b[0] = b[1] = 0;
    CHECK(34, ClientToScreen(hidden, a) && ClientToScreen(child, b) && b[0] - a[0] == 13 && b[1] - a[1] == 24);
    CHECK(35, GetClientRect(hidden, r) && r[2] == 300 && r[3] == 200);
    CHECK(36, DestroyWindow(top) && DestroyWindow(hidden));
    // An empty STATIC holds windows of the program, as WebView2 does in WPF.
    top = CreateWindowExW(0, c.name, L"Box", 0x10cf0000, 60, 60, 400, 300, 0, 0, instance, 0);
    u64 box = CreateWindowExW(0, L"static", L"", 0x52000000, 10, 20, 200, 150, top, 0, instance, 0);
    CHECK(44, top && box && GetParent(box) == top);
    child = CreateWindowExW(0, c.name, 0, 0x56000000, 3, 4, 90, 60, box, 0, instance, 0);
    CHECK(45, child && GetParent(child) == box && IsChild(top, child) && GetAncestor(child, 2) == top);
    paint_target = child;
    painted = 0;
    CHECK(46, SetWindowPos(child, 0, 5, 6, 100, 70, 0x14));
    pump();
    a[0] = a[1] = b[0] = b[1] = 0;
    CHECK(47, IsWindowVisible(child) && painted && ClientToScreen(top, a) && ClientToScreen(child, b));
    CHECK(48, b[0] - a[0] == 15 && b[1] - a[1] == 26);
    // The box moves with what it holds.
    other = CreateWindowExW(0, c.name, 0, 0x56000000, 30, 40, 300, 200, top, 0, instance, 0);
    CHECK(49, other && SetParent(box, other) == top && GetParent(box) == other && IsChild(other, child));
    b[0] = b[1] = 0;
    CHECK(50, SetWindowPos(box, 0, 10, 20, 0, 0, 0x15) && ClientToScreen(child, b) && b[0] - a[0] == 45 && b[1] - a[1] == 66);
    unsigned short text[16];
    CHECK(51, GetClassNameW(box, text, 16) == 6 && (text[0] | 32) == 's' && text[1] == 't' && text[5] == 'c');
    CHECK(52, DestroyWindow(top) && !IsWindow(box) && !IsWindow(child));
    ExitProcess(0);
}
