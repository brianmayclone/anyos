// SPDX-License-Identifier: MIT
// Window calls of i386 programs that need no state of their own.
#include "power_notify.h"

static u32 extra_info_slot(void) {
    static u32 slot = UINT32_MAX;
    u32 __stdcall FlsAlloc(void *);
    int __stdcall FlsFree(u32);
    if (__atomic_load_n(&slot, __ATOMIC_ACQUIRE) == UINT32_MAX) {
        u32 fresh = FlsAlloc(NULL), empty = UINT32_MAX;
        if (!__atomic_compare_exchange_n(&slot, &empty, fresh, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            FlsFree(fresh);
    }
    return slot;
}
int WIN(GetMessageExtraInfo, 0) GetMessageExtraInfo(void) {
    void *__stdcall FlsGetValue(u32);
    return (int)U(FlsGetValue(extra_info_slot()));
}
int WIN(SetMessageExtraInfo, 4) SetMessageExtraInfo(int value) {
    int __stdcall FlsSetValue(u32, void *);
    int old = GetMessageExtraInfo();
    FlsSetValue(extra_info_slot(), PTR(value));
    return old;
}

int __stdcall ShowWindow(u32, int);
int __stdcall SetWindowPos(u32, u32, int, int, int, int, u32);
#include "defer_position32.h"
int WIN(ShowWindowAsync, 8) ShowWindowAsync(u32 h, int mode) {
    if (!wxe_own_window(h)) return fail(1400);
    if (GetWindowThreadProcessId(h, NULL) == me()) return ShowWindow(h, mode), 1;
    return SetWindowPos(h, 0, 0, 0, 0, 0, 0x4017 | (mode ? 0x40 : 0x80)); // SWP_ASYNCWINDOWPOS
}

// The keyboard follows the native host, so this is its state now.
int WIN(GetKeyboardState, 4) GetKeyboardState(u8 *state) {
    if (!state) return fail(87);
    for (int i = 0; i < 256; ++i) state[i] = GetKeyState(i) < 0 ? 0x80 : 0;
    return 1;
}
// The session selects the layout, applications can only confirm it.
u32 __stdcall GetKeyboardLayout(u32);
u32 WIN(ActivateKeyboardLayout, 8) ActivateKeyboardLayout(u32 layout, u32 flags) {
    (void)flags;
    u32 current = GetKeyboardLayout(0);
    return layout <= 1 || layout == current ? current : (u32)fail(87);
}

// Descend through the windows of this program, which are enumerated from the
// top. The compositor owns the windows of others.
typedef struct { int x, y; u32 found; } PointSearch;
int __stdcall IsWindowVisible(u32);
int __stdcall IsWindowEnabled(u32);
u32 __stdcall GetDlgItem(u32, int);
int __stdcall CheckDlgButton(u32, int, u32);
int __stdcall SetDlgItemTextW(u32, int, const u16 *);
u32 __stdcall GetDlgItemTextW(u32, int, u16 *, int);
#include "ansi_user.h"
#include "dialog_items.h"
static int __stdcall point_window(u32 h, int data) {
    PointSearch *search = PTR(data);
    int r[4];
    if (!IsWindowVisible(h) || !IsWindowEnabled(h) || !GetWindowRect(h, r) || search->x < r[0] ||
        search->y < r[1] || search->x >= r[2] || search->y >= r[3]) return 1;
    search->found = h;
    return 0;
}
u32 WIN(WindowFromPoint, 8) WindowFromPoint(int x, int y) {
    u32 __stdcall GetWindow(u32, u32);
    PointSearch search = {x, y, 0};
    EnumWindows((EnumChildProc)point_window, (int)U(&search));
    for (u32 child = search.found ? GetWindow(search.found, 5) : 0; child;) // GW_CHILD
        child = GetWindow(child, point_window(child, (int)U(&search)) ? 2 : 5); // GW_HWNDNEXT
    return search.found;
}

// WXE has no configurable delivery between integrity levels. Never report
// that a requested exception to the filter was installed.
int WIN(ChangeWindowMessageFilter, 8) ChangeWindowMessageFilter(u32 message, u32 action) {
    (void)message;
    return fail(action == 1 || action == 2 ? 50 : 87);
}
int WIN(ChangeWindowMessageFilterEx, 16) ChangeWindowMessageFilterEx(u32 h, u32 message, u32 action, u32 *filter) {
    (void)message;
    if (action > 2 || (filter && filter[0] != 8)) return fail(87);
    if (filter) filter[1] = 0;
    return fail(wxe_own_window(h) ? 50 : 1400);
}

// Every window shares the awareness of its process. The hosting behavior is
// only a property of the thread, kept in the USER32 area of its TEB.
int __stdcall GetThreadDpiAwarenessContext(void);
int WIN(GetWindowDpiAwarenessContext, 4) GetWindowDpiAwarenessContext(u32 h) {
    return wxe_own_window(h) ? GetThreadDpiAwarenessContext() : fail(1400);
}
#define dpi_hosting DWORD(teb() + 0x44)
int WIN(GetThreadDpiHostingBehavior, 0) GetThreadDpiHostingBehavior(void) { return (int)dpi_hosting; }
int WIN(SetThreadDpiHostingBehavior, 4) SetThreadDpiHostingBehavior(int mode) {
    if (mode != 0 && mode != 1) return fail(87) - 1; // DPI_HOSTING_BEHAVIOR_INVALID
    int previous = (int)dpi_hosting;
    dpi_hosting = (u32)mode;
    return previous;
}
int WIN(GetWindowDpiHostingBehavior, 4) GetWindowDpiHostingBehavior(u32 h) {
    return wxe_own_window(h) ? 0 : fail(1400) - 1;
}
int WIN(EnableNonClientDpiScaling, 4) EnableNonClientDpiScaling(u32 h) { return wxe_own_window(h) ? 1 : fail(1400); }
// Windows and the screen use the same pixels.
int WIN(LogicalToPhysicalPointForPerMonitorDPI, 8) LogicalToPhysicalPointForPerMonitorDPI(u32 h, int *point) {
    return !point ? fail(87) : h && !wxe_own_window(h) ? fail(1400) : 1;
}
int WIN(PhysicalToLogicalPointForPerMonitorDPI, 8) PhysicalToLogicalPointForPerMonitorDPI(u32 h, int *point) {
    return LogicalToPhysicalPointForPerMonitorDPI(h, point);
}

// Base units belong to the system font: average width and character height.
int WIN(GetDialogBaseUnits, 0) GetDialogBaseUnits(void) { return 16 << 16 | 8; }
int WIN(ShowScrollBar, 12) ShowScrollBar(u32 h, int bar, int show) {
    if (!wxe_own_window(h)) return fail(1400);
    if (bar < 0 || bar > 3) return fail(87);
    if (bar == 2) return ShowWindow(h, show ? 5 : 0), 1; // SB_CTL
    u32 bits = bar == 0 ? 0x100000 : bar == 1 ? 0x200000 : 0x300000;
    u32 style = (u32)GetWindowLongW(h, -16), next = show ? style | bits : style & ~bits;
    if (style == next) return 1;
    SetWindowLongW(h, -16, next);
    SetWindowPos(h, 0, 0, 0, 0, 0, 0x37); // SWP_FRAMECHANGED
    return 1;
}
int __stdcall EnableWindow(u32, int);
int WIN(EnableScrollBar, 12) EnableScrollBar(u32 h, u32 bar, u32 arrows) {
    if (!wxe_own_window(h)) return fail(1400);
    if (bar > 3 || arrows > 3) return fail(87);
    if (bar == 2) return EnableWindow(h, arrows != 3) == (arrows != 3);
    return fail(50); // window scroll bars have no separate disabled state
}
// The compositor animates windows itself, so only the final state applies.
int WIN(AnimateWindow, 12) AnimateWindow(u32 h, u32 time, u32 flags) {
    (void)time;
    if (!wxe_own_window(h)) return fail(1400);
    ShowWindow(h, flags & 0x10000 ? 0 : flags & 0x20000 ? 5 : 8);
    return 1;
}
// The desktop draws menu bars, their places are not known here. Programs that
// paint the bar themselves leave it alone after this answer.
int WIN(GetMenuBarInfo, 16) GetMenuBarInfo(u32 h, int object, int item, const u32 *info) {
    (void)object, (void)item;
    return fail(!IsWindow(h) ? 1400 : !info || info[0] != 48 ? 87 : 50);
}
