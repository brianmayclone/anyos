// SPDX-License-Identifier: MIT
// USER32 helpers of the PE32+ profile: ANSI forms, scroll bar styles,
// clipboard enumeration, desktops and keyboard names.
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT u32 MapVirtualKeyW(u32, u32);
DISPATCH_IMPORT int LoadStringW(uintptr_t, u32, u16 *, int);
DISPATCH_IMPORT int GetClipboardFormatNameW(u32, u16 *, int);
DISPATCH_IMPORT uintptr_t LoadAcceleratorsW(uintptr_t, const u16 *);
uintptr_t GetKeyboardLayout(u32);
int ToUnicodeEx(u32, u32, const u8 *, u16 *, int, u32, uintptr_t);
u16 *CharUpperW(u16 *);
u16 *CharLowerW(u16 *);
int GetStringTypeW(u32, const u16 *, int, u16 *);
int DrawTextExW(uintptr_t, u16 *, int, UserRect *, u32, void *);

u32 WIN(CharUpperBuffW, 8) CharUpperBuffW(u16 *s, u32 n) {
    if (!s) return 0;
    for (u32 i = 0; i < n; ++i) s[i] = (u16)(uintptr_t)CharUpperW((u16 *)(uintptr_t)s[i]);
    return n;
}
u32 WIN(CharLowerBuffW, 8) CharLowerBuffW(u16 *s, u32 n) {
    if (!s) return 0;
    for (u32 i = 0; i < n; ++i) s[i] = (u16)(uintptr_t)CharLowerW((u16 *)(uintptr_t)s[i]);
    return n;
}
u32 WIN(CharUpperBuffA, 8) CharUpperBuffA(char *s, u32 n) {
    if (!s) return 0;
    for (u32 i = 0; i < n; ++i) {
        // Double-byte characters keep both of their bytes.
        u16 wide;
        char byte;
        if (MultiByteToWideChar(0, 8, s + i, 1, &wide, 1) != 1) { ++i; continue; }
        wide = (u16)(uintptr_t)CharUpperW((u16 *)(uintptr_t)wide);
        if (WideCharToMultiByte(0, 0, &wide, 1, &byte, 1, NULL, NULL) == 1) s[i] = byte;
    }
    return n;
}
static int ansi_type(char c, u16 mask) {
    u16 wide, type;
    return MultiByteToWideChar(0, 8, &c, 1, &wide, 1) == 1 && GetStringTypeW(1, &wide, 1, &type) && (type & mask);
}
int WIN(IsCharAlphaA, 4) IsCharAlphaA(char c) { return ansi_type(c, 0x100); }
int WIN(IsCharAlphaNumericA, 4) IsCharAlphaNumericA(char c) { return ansi_type(c, 0x104); }
int WIN(IsCharUpperA, 4) IsCharUpperA(char c) { return ansi_type(c, 1); }

static int wide_type(u16 c, u16 mask) {
    u16 type;
    return GetStringTypeW(1, &c, 1, &type) && (type & mask);
}
int WIN(IsCharAlphaW, 4) IsCharAlphaW(u16 c) { return wide_type(c, 0x100); }
int WIN(IsCharAlphaNumericW, 4) IsCharAlphaNumericW(u16 c) { return wide_type(c, 0x104); }
int WIN(IsCharUpperW, 4) IsCharUpperW(u16 c) { return wide_type(c, 1); }
int WIN(IsCharLowerW, 4) IsCharLowerW(u16 c) { return wide_type(c, 2); }
int WIN(IsCharLowerA, 4) IsCharLowerA(char c) { return ansi_type(c, 2); }

// The OEM code page is 437 or 850, the conversion passes through UTF-16.
static int recode(u32 from, u32 to, const char *in, char *out, u32 n) {
    if (!in || !out) return 0;
    for (u32 i = 0; i < n; ++i) {
        u16 wide;
        char c = in[i];
        if (MultiByteToWideChar(from, 0, &c, 1, &wide, 1) == 1) WideCharToMultiByte(to, 0, &wide, 1, &c, 1, NULL, NULL);
        out[i] = c;
    }
    return 1;
}
int WIN(CharToOemBuffA, 12) CharToOemBuffA(const char *in, char *out, u32 n) { return recode(0, 1, in, out, n); }
int WIN(OemToCharBuffA, 12) OemToCharBuffA(const char *in, char *out, u32 n) { return recode(1, 0, in, out, n); }

int WIN(LoadStringA, 16) LoadStringA(uintptr_t module, u32 id, char *out, int cap) {
    const u16 *text = NULL;
    if (!out || cap < 1) return 0;
    int n = LoadStringW(module, id, (u16 *)&text, 0); // borrows the resource
    *out = 0;
    if (n < 1 || !text) return 0;
    while (n && WideCharToMultiByte(0, 0, text, n, NULL, 0, NULL, NULL) >= cap) --n;
    n = n ? WideCharToMultiByte(0, 0, text, n, out, cap - 1, NULL, NULL) : 0;
    out[n] = 0;
    return n;
}
int WIN(DrawTextExA, 24) DrawTextExA(uintptr_t dc, char *text, int n, UserRect *r, u32 flags, void *params) {
    if (!text) return 0;
    int units = MultiByteToWideChar(0, 0, text, n, NULL, 0);
    u16 *wide = malloc(((size_t)units + 5) * 2);
    if (!wide) return 0;
    MultiByteToWideChar(0, 0, text, n, wide, units);
    int result = DrawTextExW(dc, wide, n < 0 ? -1 : units, r, flags & ~0x10000u, params); // no DT_MODIFYSTRING
    free(wide);
    return result;
}

uintptr_t WIN(LoadAcceleratorsA, 8) LoadAcceleratorsA(uintptr_t module, const char *name) {
    u16 wide[256];
    if ((uintptr_t)name <= UINT16_MAX) return LoadAcceleratorsW(module, (const u16 *)name);
    return MultiByteToWideChar(0, 0, name, -1, wide, 256) ? LoadAcceleratorsW(module, wide) : 0;
}
uintptr_t WIN(CreateAcceleratorTableA, 8) CreateAcceleratorTableA(const AccelEntry *entries, int count) {
    return CreateAcceleratorTableW(entries, count);
}
int WIN(CopyAcceleratorTableA, 12) CopyAcceleratorTableA(uintptr_t id, AccelEntry *out, int cap) {
    return CopyAcceleratorTableW(id, out, cap);
}
int WIN(TranslateAcceleratorA, 12) TranslateAcceleratorA(uintptr_t h, uintptr_t id, const WinMessage *msg) {
    return TranslateAcceleratorW(h, id, msg);
}

// ---- Window state
// Deliver a pending WM_PAINT now instead of waiting for an idle queue.
int WIN(UpdateWindow, 4) UpdateWindow(uintptr_t h) {
    return IsWindow(h) ? RedrawWindow(h, NULL, 0, 0x100) : fail(1400); // RDW_UPDATENOW
}
static int style_bits(uintptr_t h, u32 bits, int set) {
    u32 style = (u32)GetWindowLongW(h, -16), next = set ? style | bits : style & ~bits;
    if (style == next) return 0;
    SetWindowLongW(h, -16, next);
    SetWindowPos(h, 0, 0, 0, 0, 0, 0x37); // SWP_FRAMECHANGED
    return 1;
}
int WIN(ShowScrollBar, 12) ShowScrollBar(uintptr_t h, int bar, int show) {
    if (!IsWindow(h)) return fail(1400);
    if (bar < 0 || bar > 3) return fail(87);
    if (bar == 2) ShowWindow(h, show ? 5 : 0); // SB_CTL
    else style_bits(h, bar == 0 ? 0x100000 : bar == 1 ? 0x200000 : 0x300000, show);
    return 1;
}
int EnableWindow(uintptr_t, int);
int WIN(EnableScrollBar, 12) EnableScrollBar(uintptr_t h, u32 bar, u32 arrows) {
    if (!IsWindow(h)) return fail(1400);
    if (bar > 3 || arrows > 3) return fail(87);
    if (bar == 2) return EnableWindow(h, arrows != 3) == (arrows != 3);
    return fail(50); // window scroll bars have no separate disabled state
}
int WIN(CheckRadioButton, 16) CheckRadioButton(uintptr_t dialog, int first, int last, int chosen) {
    if (!IsWindow(dialog)) return fail(1400);
    for (int id = first; id <= last; ++id) if (GetDlgItem(dialog, id)) CheckDlgButton(dialog, id, id == chosen);
    return 1;
}
int WIN(GetComboBoxInfo, 8) GetComboBoxInfo(uintptr_t h, void *info) {
    if (!IsWindow(h)) return fail(1400);
    return info && *(u32 *)info == 64 ? SendMessageW(h, 0x164, 0, (uintptr_t)info) != 0 : fail(87);
}
u16 WIN(GetWindowWord, 8) GetWindowWord(uintptr_t h, int index) { return (u16)GetWindowLongW(h, index); }
u16 WIN(SetWindowWord, 12) SetWindowWord(uintptr_t h, int index, u16 value) {
    u32 old = (u32)GetWindowLongW(h, index);
    SetWindowLongW(h, index, (old & 0xffff0000u) | value);
    return (u16)old;
}
int WIN(CloseWindow, 4) CloseWindow(uintptr_t h) { return IsWindow(h) ? (ShowWindow(h, 6), 1) : fail(1400); }
int WIN(OpenIcon, 4) OpenIcon(uintptr_t h) { return IsWindow(h) ? (ShowWindow(h, 9), 1) : fail(1400); }
// The compositor animates windows itself, so only the final state applies.
int WIN(AnimateWindow, 12) AnimateWindow(uintptr_t h, u32 time, u32 flags) {
    (void)time;
    if (!IsWindow(h)) return fail(1400);
    ShowWindow(h, flags & 0x10000 ? 0 : flags & 0x20000 ? 5 : 8);
    return 1;
}
int WIN(ShowOwnedPopups, 8) ShowOwnedPopups(uintptr_t h, int show) {
    if (!IsWindow(h)) return fail(1400);
    for (unsigned i = 0; i < WINDOWS; ++i) {
        enter();
        Window64 *b = &bindings[i];
        uintptr_t popup = b->h && !child_parent(b) && b->parent == h ? b->h : 0;
        leave();
        if (popup) ShowWindow(popup, show ? 8 : 0);
    }
    return 1;
}
static uintptr_t update_lock;
int WIN(LockWindowUpdate, 4) LockWindowUpdate(uintptr_t h) {
    uintptr_t none = 0;
    if (!h) {
        // Drawing was not withheld, a repaint restores the common state.
        uintptr_t old = __atomic_exchange_n(&update_lock, 0, __ATOMIC_ACQ_REL);
        if (old) InvalidateRect(old, NULL, 0);
        return 1;
    }
    return __atomic_compare_exchange_n(&update_lock, &none, h, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE);
}
int WIN(SubtractRect, 12) SubtractRect(UserRect *out, const UserRect *a, const UserRect *b) {
    if (!out || !a || !b) return 0;
    UserRect r = *a;
    int l = b->left > a->left ? b->left : a->left, t = b->top > a->top ? b->top : a->top;
    int e = b->right < a->right ? b->right : a->right, d = b->bottom < a->bottom ? b->bottom : a->bottom;
    if (l < e && t < d) {
        if (t == a->top && d == a->bottom) {
            if (l == a->left) r.left = e;
            else if (e == a->right) r.right = l;
        } else if (l == a->left && e == a->right) {
            if (t == a->top) r.top = d;
            else if (d == a->bottom) r.bottom = t;
        }
    }
    if (IsRectEmpty(&r)) r = (UserRect){0};
    *out = r;
    return !IsRectEmpty(&r);
}

// ---- Clipboard
u32 WIN(EnumClipboardFormats, 4) EnumClipboardFormats(u32 previous) {
    u32 result = 0;
    clipboard_refresh(0);
    enter();
    int open = clipboard_thread == me(), found = !previous;
    for (unsigned i = 0; open && i < CLIP_FORMATS; ++i) {
        if (!clipboard_formats[i].data) continue;
        if (found) { result = clipboard_formats[i].format; break; }
        found = clipboard_formats[i].format == previous;
    }
    leave();
    SetLastError(open ? 0 : 1418);
    return result;
}
int WIN(CountClipboardFormats, 0) CountClipboardFormats(void) {
    int n = 0;
    clipboard_refresh(0);
    enter();
    for (unsigned i = 0; i < CLIP_FORMATS; ++i) n += clipboard_formats[i].data != NULL;
    leave();
    return n;
}
int WIN(GetClipboardFormatNameA, 12) GetClipboardFormatNameA(u32 format, char *out, int cap) {
    u16 wide[256];
    int n = GetClipboardFormatNameW(format, wide, 256);
    return n > 0 && out && cap > 1 ? WideCharToMultiByte(0, 0, wide, n + 1, out, cap, NULL, NULL) - 1 : 0;
}

// ---- One interactive desktop per session
enum { DESKTOP_HANDLE = 0x64 };
uintptr_t WIN(GetThreadDesktop, 4) GetThreadDesktop(u32 tid) { return tid ? DESKTOP_HANDLE : fail(87); }
uintptr_t WIN(OpenInputDesktop, 12) OpenInputDesktop(u32 flags, int inherit, u32 access) {
    (void)flags, (void)inherit, (void)access;
    return DESKTOP_HANDLE;
}
int WIN(CloseDesktop, 4) CloseDesktop(uintptr_t h) { return h == DESKTOP_HANDLE ? 1 : fail(6); }

// ---- Keyboard
int WIN(GetKeyNameTextW, 12) GetKeyNameTextW(int data, u16 *out, int cap) {
    static const struct { u8 scan, extended; const u16 *name; } names[] = {
        {0x01, 0, L"Esc"}, {0x0e, 0, L"Backspace"}, {0x0f, 0, L"Tab"}, {0x1c, 0, L"Enter"}, {0x1c, 1, L"Num Enter"},
        {0x1d, 0, L"Ctrl"}, {0x1d, 1, L"Right Ctrl"}, {0x2a, 0, L"Shift"}, {0x36, 0, L"Right Shift"}, {0x38, 0, L"Alt"},
        {0x38, 1, L"Right Alt"}, {0x39, 0, L"Space"}, {0x3a, 0, L"Caps Lock"}, {0x46, 0, L"Scroll Lock"},
        {0x47, 1, L"Home"}, {0x48, 1, L"Up"}, {0x49, 1, L"Page Up"}, {0x4b, 1, L"Left"}, {0x4d, 1, L"Right"},
        {0x4f, 1, L"End"}, {0x50, 1, L"Down"}, {0x51, 1, L"Page Down"}, {0x52, 1, L"Insert"}, {0x53, 1, L"Delete"},
        {0x57, 0, L"F11"}, {0x58, 0, L"F12"}};
    if (!out || cap < 1) return fail(87);
    u32 scan = ((u32)data >> 16) & 0xff, extended = ((u32)data >> 24) & 1, n = 0;
    u16 own[4] = {0};
    const u16 *text = own;
    for (unsigned i = 0; i < sizeof names / sizeof *names; ++i)
        if (names[i].scan == scan && names[i].extended == extended) text = names[i].name;
    if (text == own) {
        if (scan >= 0x3b && scan <= 0x44) {
            u32 f = scan - 0x3a;
            own[n++] = 'F';
            if (f > 9) own[n++] = '1';
            own[n] = (u16)('0' + f % 10);
        } else own[0] = (u16)MapVirtualKeyW(MapVirtualKeyW(scan, 1), 2);
    }
    for (n = 0; text[n] && (int)n < cap - 1; ++n) out[n] = text[n];
    out[n] = 0;
    return (int)n;
}
int WIN(GetKeyNameTextA, 12) GetKeyNameTextA(int data, char *out, int cap) {
    u16 wide[32];
    if (!out || cap < 1) return fail(87);
    int n = GetKeyNameTextW(data, wide, 32);
    n = n ? WideCharToMultiByte(0, 0, wide, n < cap ? n : cap - 1, out, cap - 1, NULL, NULL) : 0;
    out[n] = 0;
    return n;
}
// The session has one layout, every handle maps keys through it.
u32 WIN(MapVirtualKeyExW, 12) MapVirtualKeyExW(u32 code, u32 type, uintptr_t layout) {
    (void)layout;
    return MapVirtualKeyW(code, type);
}
u32 WIN(MapVirtualKeyExA, 12) MapVirtualKeyExA(u32 code, u32 type, uintptr_t layout) {
    return MapVirtualKeyExW(code, type, layout);
}
int WIN(GetKeyboardLayoutNameW, 4) GetKeyboardLayoutNameW(u16 *out) {
    if (!out) return fail(87);
    u32 id = (u32)GetKeyboardLayout(0) & 0xffff;
    for (int i = 7; i >= 0; --i, id >>= 4) out[i] = L"0123456789ABCDEF"[id & 15];
    out[8] = 0;
    return 1;
}
int WIN(GetKeyboardLayoutNameA, 4) GetKeyboardLayoutNameA(char *out) {
    u16 wide[9];
    if (!out) return fail(87);
    GetKeyboardLayoutNameW(wide);
    for (int i = 0; i < 9; ++i) out[i] = (char)wide[i];
    return 1;
}
int WIN(ToAsciiEx, 24) ToAsciiEx(u32 key, u32 scan, const u8 *state, u16 *out, u32 flags, uintptr_t layout) {
    u16 wide[4];
    char bytes[2] = {0};
    if (!out) return 0;
    int n = ToUnicodeEx(key, scan, state, wide, 4, flags, layout), count = n < 0 ? 1 : n > 2 ? 2 : n;
    if (count) WideCharToMultiByte(0, 0, wide, count, bytes, 2, NULL, NULL);
    *out = (u16)((u8)bytes[0] | (u8)bytes[1] << 8);
    return n < 0 ? n : count;
}
int WIN(ToAscii, 20) ToAscii(u32 key, u32 scan, const u8 *state, u16 *out, u32 flags) {
    return ToAsciiEx(key, scan, state, out, flags, GetKeyboardLayout(0));
}
// The session selects the layout, applications can only confirm it.
uintptr_t WIN(ActivateKeyboardLayout, 8) ActivateKeyboardLayout(uintptr_t layout, u32 flags) {
    (void)flags;
    uintptr_t current = GetKeyboardLayout(0);
    return layout <= 1 || layout == current ? current : fail(87);
}

// ---- Threads and input
// A thread becomes a GUI thread with its message queue.
int WIN(IsGUIThread, 4) IsGUIThread(int convert) {
    if (convert) return ensure_queue();
    enter();
    int found = queue_slot(me()) < THREADS;
    leave();
    return found;
}
// Only input to this process is known. Without any, the start counts.
u32 GetTickCount(void);
int WIN(GetLastInputInfo, 4) GetLastInputInfo(u32 *info) {
    static u32 start;
    if (!info || info[0] != 8) return fail(87);
    enter();
    if (!start) start = GetTickCount();
    info[1] = last_input_ticks ? last_input_ticks : start;
    leave();
    return 1;
}

// ---- Popup placement
typedef struct { int x, y; } PopupPoint;
uintptr_t MonitorFromPoint(PopupPoint, u32);
int GetMonitorInfoW(uintptr_t, void *);
static int popup_overlaps(const UserRect *a, const UserRect *b) {
    return a->left < b->right && b->left < a->right && a->top < b->bottom && b->top < a->bottom;
}
static int popup_clamp(int at, int size, int low, int high) {
    if (at + size > high) at = high - size;
    return at < low ? low : at;
}
int WIN(CalculatePopupWindowPosition, 20)
CalculatePopupWindowPosition(const PopupPoint *anchor, const int *size, u32 flags, const UserRect *exclude,
                             UserRect *out) {
    struct { u32 size; UserRect full, work; u32 flags; } monitor = {.size = 40};
    if (!anchor || !size || !out) return fail(87);
    if (!GetMonitorInfoW(MonitorFromPoint(*anchor, 2), &monitor)) return 0;
    UserRect area = flags & 0x10000 ? monitor.work : monitor.full; // TPM_WORKAREA
    int w = size[0], h = size[1];
    int x = anchor->x - (flags & 4 ? w / 2 : flags & 8 ? w : 0);
    int y = anchor->y - (flags & 0x10 ? h / 2 : flags & 0x20 ? h : 0);
    x = popup_clamp(x, w, area.left, area.right);
    y = popup_clamp(y, h, area.top, area.bottom);
    UserRect r = {x, y, x + w, y + h};
    if (exclude && popup_overlaps(&r, exclude)) {
        // TPM_VERTICAL keeps the column and moves above or below first.
        int below = exclude->bottom + h <= area.bottom, above = exclude->top - h >= area.top;
        int right = exclude->right + w <= area.right, left = exclude->left - w >= area.left;
        int moved_y = flags & 0x20 ? (above ? exclude->top - h : exclude->bottom)
                                   : (below ? exclude->bottom : exclude->top - h);
        int moved_x = flags & 8 ? (left ? exclude->left - w : exclude->right)
                                : (right ? exclude->right : exclude->left - w);
        int vertical = flags & 0x40 ? above || below : !(left || right) && (above || below);
        if (vertical) y = moved_y;
        else if (left || right) x = moved_x;
        r = (UserRect){x, y, x + w, y + h};
    }
    *out = r;
    return 1;
}

// ---- DDE packing: WM_DDE_ACK, ADVISE, DATA and POKE carry two values
void *GlobalAlloc(u32, size_t);
void *GlobalLock(void *);
int GlobalUnlock(void *);
void *GlobalFree(void *);
static int dde_packed(u32 msg) { return msg == 0x3e2 || msg == 0x3e4 || msg == 0x3e5 || msg == 0x3e7; }
intptr_t WIN(PackDDElParam, 12) PackDDElParam(u32 msg, uintptr_t low, uintptr_t high) {
    if (!dde_packed(msg)) return (intptr_t)((low & 0xffff) | (high & 0xffff) << 16);
    void *h = GlobalAlloc(2, 16);
    uintptr_t *p = h ? GlobalLock(h) : NULL;
    if (!p) return 0;
    p[0] = low, p[1] = high;
    GlobalUnlock(h);
    return (intptr_t)h;
}
int WIN(UnpackDDElParam, 16) UnpackDDElParam(u32 msg, intptr_t value, uintptr_t *low, uintptr_t *high) {
    uintptr_t pair[2] = {(uintptr_t)value & 0xffff, ((uintptr_t)value >> 16) & 0xffff};
    if (dde_packed(msg)) {
        uintptr_t *p = value ? GlobalLock((void *)value) : NULL;
        if (!p) return 0;
        pair[0] = p[0], pair[1] = p[1];
        GlobalUnlock((void *)value);
    }
    if (low) *low = pair[0];
    if (high) *high = pair[1];
    return 1;
}
int WIN(FreeDDElParam, 8) FreeDDElParam(u32 msg, intptr_t value) {
    return !dde_packed(msg) || !GlobalFree((void *)value);
}

// WXE has no watchdog that replaces an unresponsive window.
int IsWindow(uintptr_t);
int WIN(IsHungAppWindow, 4) IsHungAppWindow(uintptr_t h) { return (void)h, 0; }
// Every window can be captured.
int WIN(GetWindowDisplayAffinity, 8) GetWindowDisplayAffinity(uintptr_t h, u32 *out) {
    if (!out) return fail(87);
    if (!IsWindow(h)) return fail(1400);
    *out = 0;
    return 1;
}
int WIN(SetWindowDisplayAffinity, 8) SetWindowDisplayAffinity(uintptr_t h, u32 affinity) {
    if (!IsWindow(h)) return fail(1400);
    return affinity ? fail(50) : 1;
}
