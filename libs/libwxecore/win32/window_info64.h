// SPDX-License-Identifier: MIT
// Window queries and small helpers of the PE32+ USER32 surface.

DISPATCH_IMPORT u32 WxeWindowClassAtom(uintptr_t, int);
int IsMenu(uintptr_t);

// CreateWindowEx keeps the menu of a top-level window in the slot that holds
// the identifier of a child.
uintptr_t WIN(GetMenu, 4) GetMenu(uintptr_t h) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    uintptr_t menu = b && !child_parent(b) ? b->id : 0;
    leave();
    if (!b) return fail(1400);
    return IsMenu(menu) ? menu : 0;
}
int WIN(SetMenu, 8) SetMenu(uintptr_t h, uintptr_t menu) {
    if (menu && !IsMenu(menu)) return fail(1401);
    enter();
    Window64 *b = h ? binding(h) : NULL;
    int root = b && !child_parent(b);
    if (root) b->id = menu;
    leave();
    if (!root) return fail(b ? 1436 : 1400); // ERROR_CHILD_WINDOW_MENU
    menu_input(0);
    InvalidateRect(h, NULL, 0);
    return 1;
}

typedef struct {
    u32 size;
    int window[4], client[4];
    u32 style, extended, status, border_x, border_y;
    u16 atom, version;
} WindowInfo64;
_Static_assert(sizeof(WindowInfo64) == 60, "WINDOWINFO");
int WIN(GetWindowInfo, 8) GetWindowInfo(uintptr_t h, WindowInfo64 *info) {
    int r[4], client[4], origin[2] = {0, 0};
    if (!info) return fail(87);
    if (!GetWindowRect(h, r) || !GetClientRect(h, client) || !ClientToScreen(h, origin)) return fail(1400);
    *info = (WindowInfo64){.size = sizeof *info, .style = (u32)GetWindowLongW(h, -16),
        .extended = (u32)GetWindowLongW(h, -20), .status = GetActiveWindow() == h,
        .border_x = (u32)(origin[0] - r[0]), .border_y = (u32)(r[3] - origin[1] - client[3]),
        .atom = (u16)WxeWindowClassAtom(h, 1), .version = 0x0a00};
    __builtin_memcpy(info->window, r, sizeof r);
    for (int i = 0; i < 4; ++i) info->client[i] = client[i] + origin[i & 1];
    return 1;
}

typedef struct {
    u32 size;
    int bar[4];
    u32 state[6];
} TitleBarInfo64;
int WIN(GetTitleBarInfo, 8) GetTitleBarInfo(uintptr_t h, TitleBarInfo64 *info) {
    enum { INVISIBLE = 0x8000, UNAVAILABLE = 1, FOCUSABLE = 0x100000 };
    WindowInfo64 w;
    if (!info || info->size != sizeof *info) return fail(87);
    if (!GetWindowInfo(h, &w)) return 0;
    *info = (TitleBarInfo64){.size = sizeof *info};
    int caption = (w.style & 0xc00000) == 0xc00000;
    __builtin_memcpy(info->bar, w.window, sizeof info->bar);
    info->bar[3] = caption ? w.client[1] : w.window[1];
    info->state[0] = FOCUSABLE | (caption ? 0 : INVISIBLE);
    int system = caption && (w.style & 0x80000);
    int sizes = w.style & 0x30000;
    info->state[2] = !system || !sizes ? INVISIBLE : w.style & 0x20000 ? 0 : UNAVAILABLE;
    info->state[3] = !system || !sizes ? INVISIBLE : w.style & 0x10000 ? 0 : UNAVAILABLE;
    info->state[4] = system && (w.extended & 0x400) ? 0 : INVISIBLE;
    info->state[5] = system ? 0 : INVISIBLE;
    return 1;
}

// The most recently created visible popup owned by h, or h itself.
uintptr_t WIN(GetLastActivePopup, 4) GetLastActivePopup(uintptr_t h) {
    uintptr_t result = h, active = GetActiveWindow();
    u32 newest = 0;
    enter();
    if (!h || !binding(h)) {
        leave();
        return fail(1400);
    }
    for (unsigned i = 0; i < WINDOWS; ++i) {
        Window64 *b = &bindings[i];
        if (!b->h || b->parent != h || child_parent(b) || !b->shown) continue;
        if (b->h == active) { result = active; break; }
        if (b->serial > newest) newest = b->serial, result = b->h;
    }
    leave();
    return result;
}

int GetClassNameW(uintptr_t, u16 *, int);
int GetClassNameA(uintptr_t, char *, int);
u32 WIN(RealGetWindowClassW, 12) RealGetWindowClassW(uintptr_t h, u16 *out, u32 n) {
    return (u32)GetClassNameW(h, out, (int)n);
}
u32 WIN(RealGetWindowClassA, 12) RealGetWindowClassA(uintptr_t h, char *out, u32 n) {
    return (u32)GetClassNameA(h, out, (int)n);
}

// The compositor has no attention state for a title bar. The documented
// result is the caption state before the call.
int WIN(FlashWindow, 8) FlashWindow(uintptr_t h, int invert) {
    (void)invert;
    if (!IsWindow(h)) return fail(1400);
    return GetActiveWindow() == h;
}
typedef struct { u32 size; uintptr_t h; u32 flags, count, timeout; } FlashInfo64;
int WIN(FlashWindowEx, 4) FlashWindowEx(const FlashInfo64 *info) {
    if (!info || info->size != sizeof *info) return fail(87);
    return FlashWindow(info->h, 1);
}

int WIN(ShowWindowAsync, 8) ShowWindowAsync(uintptr_t h, int mode) {
    if (!IsWindow(h)) return fail(1400);
    if (GetWindowThreadProcessId(h, NULL) == me()) return ShowWindow(h, mode), 1;
    return SetWindowPos(h, 0, 0, 0, 0, 0, 0x4017 | (mode ? 0x40 : 0x80)); // SWP_ASYNCWINDOWPOS
}

// Base units belong to the system font: average width and character height.
int WIN(GetDialogBaseUnits, 0) GetDialogBaseUnits(void) { return 16 << 16 | 8; }

int WIN(SetDlgItemInt, 16) SetDlgItemInt(uintptr_t h, int id, u32 value, int is_signed) {
    u16 text[12], *p = text + 11;
    int negative = is_signed && (int)value < 0;
    if (negative) value = 0u - value;
    *p = 0;
    do *--p = (u16)('0' + value % 10); while (value /= 10);
    if (negative) *--p = '-';
    return SetDlgItemTextW(h, id, p);
}
u32 WIN(GetDlgItemInt, 16) GetDlgItemInt(uintptr_t h, int id, int *translated, int is_signed) {
    u16 text[32];
    uint64_t value = 0;
    int n = (int)GetDlgItemTextW(h, id, text, 32), i = 0, ok = 0;
    if (translated) *translated = 0;
    while (i < n && (text[i] == ' ' || text[i] == '\t')) ++i;
    int negative = is_signed && i < n && text[i] == '-';
    if (negative) ++i;
    for (; i < n && text[i] >= '0' && text[i] <= '9'; ++i, ok = 1) {
        value = value * 10 + text[i] - '0';
        if (value > (is_signed ? 0x7fffffffu + (u32)negative : UINT32_MAX)) return 0;
    }
    if (!ok || i != n) return 0;
    if (translated) *translated = 1;
    return negative ? 0u - (u32)value : (u32)value;
}

DISPATCH_IMPORT int FlsFree(u32);
DISPATCH_IMPORT void *FlsGetValue(u32);
static u32 extra_info_slot(void) {
    static u32 slot = UINT32_MAX;
    if (__atomic_load_n(&slot, __ATOMIC_ACQUIRE) == UINT32_MAX) {
        u32 fresh = FlsAlloc(NULL), empty = UINT32_MAX;
        if (!__atomic_compare_exchange_n(&slot, &empty, fresh, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            FlsFree(fresh);
    }
    return slot;
}
intptr_t WIN(GetMessageExtraInfo, 0) GetMessageExtraInfo(void) {
    return (intptr_t)FlsGetValue(extra_info_slot());
}
intptr_t WIN(SetMessageExtraInfo, 4) SetMessageExtraInfo(intptr_t value) {
    intptr_t old = GetMessageExtraInfo();
    FlsSetValue(extra_info_slot(), (void *)value);
    return old;
}

int WIN(WaitMessage, 0) WaitMessage(void) {
    return MsgWaitForMultipleObjectsEx(0, NULL, UINT32_MAX, 0x4ff, 0) != UINT32_MAX; // QS_ALLINPUT
}

// Session end is not vetoed by applications on anyOS. Keep the reason for
// the documented create, query and destroy sequence.
int WIN(ShutdownBlockReasonCreate, 8) ShutdownBlockReasonCreate(uintptr_t h, const u16 *reason) {
    if (!reason) return fail(87);
    return GetWindowThreadProcessId(h, NULL) == me() ? 1 : fail(5);
}
int WIN(ShutdownBlockReasonDestroy, 4) ShutdownBlockReasonDestroy(uintptr_t h) {
    return GetWindowThreadProcessId(h, NULL) == me() ? 1 : fail(5);
}
