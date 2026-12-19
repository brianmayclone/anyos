// SPDX-License-Identifier: MIT
// Decode mapped DLGTEMPLATE / DLGTEMPLATEEX resources in the PE process.
// The native host owns widgets. Dialog callbacks run on the Windows stack.
#include "runtime.h"

typedef int(__stdcall *DialogProc)(u32, u32, u32, u32);
typedef struct {
    const u8 *p;
    u32 remaining;
    int bad;
} Reader;
typedef struct {
    const u16 *class_name, *title;
    u32 style, extended, id;
    int x, y, w, h;
} Item;
typedef struct {
    Item frame, items[128];
    u32 count, font;
} Template;
typedef struct {
    u32 hwnd, done;
    int result;
    DialogProc proc;
    u32 default_id, focus;
} Session;

extern void *malloc(size_t);
extern void free(void *);
u32 __stdcall GetDpiForSystem(void);
int __stdcall SetWindowTextW(u32, const u16 *);
int __stdcall MulDiv(int, int, int);
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);

static void skip(Reader *r, u32 n) {
    if (r->bad || n > r->remaining) {
        r->bad = 1;
        return;
    }
    r->p += n;
    r->remaining -= n;
}
static u16 word(Reader *r) {
    const u8 *p = r->p;
    skip(r, 2);
    return r->bad ? 0 : p[0] | (p[1] << 8);
}
static u32 dword(Reader *r) {
    u32 lo = word(r);
    return lo | ((u32)word(r) << 16);
}
static const u16 *field(Reader *r) {
    const u16 *start = (const u16 *)r->p;
    u16 first = word(r);
    if (first == 0xffff)
        return PTR(word(r));
    if (first)
        while (word(r)) {
        }
    return start;
}
static void geometry(Reader *r, Item *i) {
    i->x = (int16_t)word(r);
    i->y = (int16_t)word(r);
    i->w = (int16_t)word(r);
    i->h = (int16_t)word(r);
    if (i->w < 0 || i->h < 0)
        r->bad = 1;
}
static int parse(Reader r, Template *t) {
    if (r.remaining < 18 || (U(r.p) & 1))
        return 0;
    static const u16 *const classes[] = {L"Button",  L"Edit",      L"Static",
                                         L"ListBox", L"ScrollBar", L"ComboBox"};
    Item *f = &t->frame;
    u32 first = dword(&r);
    int ex = first == 0xffff0001;
    if (ex) {
        skip(&r, 4); // help ID
        f->extended = dword(&r);
        f->style = dword(&r);
    } else {
        f->style = first;
        f->extended = dword(&r);
    }
    t->count = word(&r);
    if (t->count > 128)
        return 0;
    geometry(&r, f);
    const u16 *menu = field(&r);
    f->class_name = field(&r);
    f->title = field(&r);
    // Custom window classes and menus need their own dispatch.
    if (r.bad || U(menu) <= 65535 || *menu || U(f->class_name) <= 65535 || *f->class_name ||
        U(f->title) <= 65535)
        return 0;
    t->font = 8;
    if (f->style & 0x40) {
        t->font = word(&r);
        if (ex)
            skip(&r, 4); // weight, italic, charset
        field(&r);
    }
    if (t->font < 1 || t->font > 96 || !f->w || !f->h)
        return 0;
    for (u32 j = 0; j < t->count; j++) {
        Item *i = &t->items[j];
        skip(&r, (-U(r.p)) & 3);
        if (ex) {
            skip(&r, 4);
            i->extended = dword(&r);
            i->style = dword(&r);
        } else {
            i->style = dword(&r);
            i->extended = dword(&r);
        }
        geometry(&r, i);
        i->id = ex ? dword(&r) : word(&r);
        i->class_name = field(&r);
        if (U(i->class_name) <= 65535) {
            unsigned k = U(i->class_name) - 0x80;
            if (k >= 6)
                return 0;
            i->class_name = classes[k];
        }
        i->title = field(&r);
        if (U(i->title) <= 65535)
            return 0; // icon/bitmap resource
        u32 extra = word(&r);
        if (extra) {
            if (!ex && extra < 2)
                return 0;
            skip(&r, ex ? extra : extra - 2);
        }
        if (r.bad)
            return 0;
    }
    return !r.bad;
}

static Session *active;
static Session modeless;
static u32 class_atom;
#include "class_storage.h"
_Static_assert(sizeof(Extended) == 48, "WNDCLASSEXW");
static u32 WxeWindowClassAtom(u32 h, int kind) { return wxe_call(0x14f, h, kind, 0, 0); }
#include "class_fields.h"
extern void bind_class_icon(u32 window, u32 icon);
extern int icon_message(u32 window, u32 message, u32 kind, u32 icon);
static const u16 name[] = L"WXE32Dialog";
static int __stdcall forward(u32 hwnd, u32 message, u32 w, u32 l) {
    return active && active->hwnd == hwnd ? active->proc(hwnd, message, w, l) : 0;
}
// Marshal WNDCLASS[A/W] and WNDCLASSEX[A/W] into the existing WXE
// class service. The procedure always runs on the PE32 owner's stack.
static u16 register_class(const u32 *wc, int extended, int wide) {
    if (!wc || (extended && wc[0] != 48)) {
        SetLastError(87);
        return 0;
    }
    wc += extended;
    if (!wc[1] || !wc[9] || wc[2] > 65535 || wc[3] > 65535) {
        SetLastError(87);
        return 0;
    }
    Class item = {0};
    item.wc.size = sizeof(Extended);
    __builtin_memcpy(&item.wc.style, wc, 10 * sizeof(u32));
    if (extended) item.wc.small_icon = wc[10];
    if (item.wc.menu >= 65536 && !copy_name(item.menu, item.wc.menu, wide)) {
        SetLastError(87);
        return 0;
    }
    uint64_t native[10] = {0};
    native[0] = sizeof native | ((uint64_t)wc[0] << 32);
    native[1] = wc[1];
    native[3] = wc[4]; // hInstance
    native[8] = wc[9];
    // A concurrent CreateWindow by name can see the new atom as soon
    // as the service returns. Publish all its local metadata together.
    lock();
    u32 atom = wxe_call(wide ? 0x11b : 0x110, U(native), 0, 0, 0);
    if (!atom)
        SetLastError(1410);
    if (atom - FIRST_ATOM < COUNT)
        classes[atom - FIRST_ATOM] = item;
    unlock();
    return atom;
}
u32 wxe_class_background(u32 hwnd) {
    u32 index = wxe_call(0x14f, hwnd, 1, 0, 0) - 0xc000;
    if (index >= 128)
        return 0;
    lock();
    u32 background = classes[index].wc.background;
    unlock();
    return background;
}
u16 WIN(RegisterClassExW, 4) RegisterClassExW(const u32 *wc) { return register_class(wc, 1, 1); }
u16 WIN(RegisterClassExA, 4) RegisterClassExA(const u32 *wc) { return register_class(wc, 1, 0); }
u16 WIN(RegisterClassW, 4) RegisterClassW(const u32 *wc) { return register_class(wc, 0, 1); }
u16 WIN(RegisterClassA, 4) RegisterClassA(const u32 *wc) { return register_class(wc, 0, 0); }

static DialogProc window_proc(u32 h) { return PTR(wxe_call(0x12d, h, 0, 0, 0)); }
#include "button.h"
static u32 create_window(int wide, u32 ex, u32 cls, u32 title, u32 style, u32 x, u32 y, u32 cx, u32 cy,
                         u32 parent, u32 menu, u32 instance, u32 arg) {
    u32 h =
        wxe_call12(wide ? 0x112 : 0x111, ex, cls, title, style, x, y, cx, cy, parent, menu, instance, arg);
    if (!h)
        return 0;
    uint64_t native[10];
    DialogProc proc = PTR(wxe_call(0x11c, h, U(native), 0, 0));
    u32 index = proc ? wxe_call(0x14f, h, 1, 0, 0) - 0xc000 : UINT32_MAX;
    WindowInfo binding = {U(proc), instance, parent, style & 0x40000000 ? menu : 0, style, ex, 0, 0};
    u32 icon = 0;
    if (index < 128) {
        lock();
        binding.extra_size = classes[index].wc.window_extra;
        icon = classes[index].wc.icon ? classes[index].wc.icon : classes[index].wc.small_icon;
        unlock();
    }
    if (!bind_window(h, binding)) {
        wxe_call(0x119, h, 0, 0, 0);
        return 0;
    }
    if (!proc) {
        if (style & 0x08000000)
            wxe_call(0x147, h, 0, 0, 0);
        if (!(style & 0x10000000))
            wxe_call(0x117, h, 0, 0, 0);
        if ((style & 15) == 11 && is_button(cls, wide)) {
            wxe_owner_button(h);
            wxe_call(0x13a, parent, 0, 0, 0);
        }
        return h; // native child control
    }
    if (index < 128 && wxe_call(0x14f, h, 0, 0, 0))
        bind_class_icon(h, icon);
    u32 info[12] = {(u32)native[0], (u32)native[1],         (u32)native[2], (u32)native[3],
                    (u32)native[4], (u32)(native[4] >> 32), (u32)native[5], (u32)(native[5] >> 32),
                    (u32)native[6], (u32)native[7],         (u32)native[8], (u32)native[9]};
    int accepted = proc(h, 0x81, 0, U(info));
    if (!accepted || proc(h, 1, 0, U(info)) == -1) {
        if (wxe_call(0x119, h, 0, 0, 0)) {
            if (accepted)
                proc(h, 2, 0, 0);
            proc(h, 0x82, 0, 0);
        }
        unbind_window(h);
        return 0;
    }
    return h;
}
u32 WIN(CreateWindowExW, 48) CreateWindowExW(u32 ex, u32 cls, u32 title, u32 style, u32 x, u32 y, u32 cx,
                                             u32 cy, u32 parent, u32 menu, u32 instance, u32 arg) {
    return create_window(1, ex, cls, title, style, x, y, cx, cy, parent, menu, instance, arg);
}
u32 WIN(CreateWindowExA, 48) CreateWindowExA(u32 ex, u32 cls, u32 title, u32 style, u32 x, u32 y, u32 cx,
                                             u32 cy, u32 parent, u32 menu, u32 instance, u32 arg) {
    return create_window(0, ex, cls, title, style, x, y, cx, cy, parent, menu, instance, arg);
}
int __stdcall DestroyWindow(u32);
int WIN(DefWindowProcW, 16) DefWindowProcW(u32 h, u32 msg, u32 w, u32 l) {
    if (msg == 0x7f || msg == 0x80)
        return icon_message(h, msg, w, l);
    if (msg == 0xff)
        wxe_finish_input(h, l);
    if (msg == 0x10)
        DestroyWindow(h);
    if (msg == 0x81 || msg == 0x84)
        return 1; // WM_NCCREATE, HTCLIENT
    return 0;
}
int WIN(DefWindowProcA, 16) DefWindowProcA(u32 h, u32 msg, u32 w, u32 l) {
    return DefWindowProcW(h, msg, w, l);
}

u32 WIN(GetDlgItem, 8) GetDlgItem(u32 hwnd, int id) { return wxe_call(0x127, hwnd, id, 0, 0); }
int WIN(SetDlgItemTextW, 12) SetDlgItemTextW(u32 hwnd, int id, const u16 *s) {
    u32 child = GetDlgItem(hwnd, id);
    return child && SetWindowTextW(child, s);
}
int WIN(GetWindowTextW, 12) GetWindowTextW(u32 hwnd, u16 *s, int cap) {
    return cap > 0 ? (int)wxe_call(0x122, hwnd, U(s), cap, 0) : 0;
}
u32 WIN(GetDlgItemTextW, 16) GetDlgItemTextW(u32 hwnd, int id, u16 *s, int cap) {
    return GetWindowTextW(GetDlgItem(hwnd, id), s, cap);
}
int WIN(EnableWindow, 8) EnableWindow(u32 hwnd, int value) { return wxe_call(0x147, hwnd, value, 0, 0); }
int WIN(IsWindowEnabled, 4) IsWindowEnabled(u32 hwnd) { return wxe_call(0x148, hwnd, 0, 0, 0); }
int WIN(ShowWindow, 8) ShowWindow(u32 hwnd, int show) { return wxe_call(0x117, hwnd, show, 0, 0); }
u32 WIN(SetFocus, 4) SetFocus(u32 hwnd) {
    u32 old = wxe_call(0x126, hwnd, 0, 0, 0);
    if (active && wxe_dialog_target(active->hwnd, hwnd))
        active->focus = hwnd;
    return old;
}
int WIN(RegisterPointerDeviceNotifications, 8) RegisterPointerDeviceNotifications(u32 hwnd, int range) {
    return wxe_call(0x15e, hwnd, range, 0, 0);
}
int WIN(WTSRegisterSessionNotification, 8) WTSRegisterSessionNotification(u32 hwnd, u32 flags) {
    return wxe_call(0x159, hwnd, flags, 0, 0);
}
int WIN(WTSUnRegisterSessionNotification, 4) WTSUnRegisterSessionNotification(u32 hwnd) {
    return wxe_call(0x15a, hwnd, 0, 0, 0);
}
int WIN(WTSRegisterSessionNotificationEx, 12) WTSRegisterSessionNotificationEx(u32 server, u32 hwnd, u32 flags) {
    return wxe_call(0x15b, server, hwnd, flags, 0);
}
int WIN(WTSUnRegisterSessionNotificationEx, 8) WTSUnRegisterSessionNotificationEx(u32 server, u32 hwnd) {
    return wxe_call(0x15c, server, hwnd, 0, 0);
}
int WIN(AllowSetForegroundWindow, 4) AllowSetForegroundWindow(u32 pid) {
    return wxe_call(0x158, pid, 0, 0, 0);
}
int WIN(BringWindowToTop, 4) BringWindowToTop(u32 hwnd) {
    if (hwnd && wxe_call(0x151, hwnd, 0, 0, 0))
        return 1;
    SetLastError(1400);
    return 0;
}
int WIN(SetForegroundWindow, 4) SetForegroundWindow(u32 hwnd) {
    // Only the owning thread can activate its top-level native window.
    // Child controls have no independent compositor entry.
    if (!hwnd || !wxe_call(0x14f, hwnd, 0, 0, 0)) {
        SetLastError(1400);
        return 0;
    }
    return BringWindowToTop(hwnd);
}
u32 WIN(GetWindow, 8) GetWindow(u32 hwnd, u32 cmd) { return wxe_call(0x162, hwnd, cmd, 0, 0); }
short WIN(GetAsyncKeyState, 4) GetAsyncKeyState(int vk) { return (short)wxe_call(0x164, vk, 0, 0, 0); }
u32 WIN(GetForegroundWindow, 0) GetForegroundWindow(void) { return wxe_call(0x163, 0, 0, 0, 0); }
u32 WIN(FindWindowW, 8) FindWindowW(u32 cls, u32 title) { return wxe_call(0x167, cls, title, 0, 0); }
u32 WIN(FindWindowA, 8) FindWindowA(u32 cls, u32 title) { return wxe_call(0x168, cls, title, 0, 0); }
u32 WIN(GetTopWindow, 4) GetTopWindow(u32 hwnd) { return wxe_call(0x161, hwnd, 0, 0, 0); }
u32 WIN(GetParent, 4) GetParent(u32 hwnd) { return wxe_call(0x12c, hwnd, 0, 0, 0); }
int WIN(SetWindowPos, 28) SetWindowPos(u32 hwnd, u32 after, int x, int y, int w, int h, u32 flags) {
    int ok = wxe_call12(0x128, hwnd, after, x, y, w, h, flags, 0, 0, 0, 0, 0);
    if (ok && !(flags & 1))
        wxe_dc_resized(hwnd, w, h);
    return ok;
}
int WIN(MoveWindow, 24) MoveWindow(u32 hwnd, int x, int y, int w, int h, int repaint) {
    int ok = wxe_call12(0x129, hwnd, x, y, w, h, repaint, 0, 0, 0, 0, 0, 0);
    if (ok)
        wxe_dc_resized(hwnd, w, h);
    return ok;
}
// The shared WXE desktop has the same pseudo HWND as PE32+. Its
// bounds cover the whole screen, including the reserved work-area edges.
int __stdcall GetSystemMetrics(int index);
u32 WIN(GetDesktopWindow, 0) GetDesktopWindow(void) { return 1; }
int WIN(IsWindowVisible, 4) IsWindowVisible(u32 hwnd) {
    return hwnd == GetDesktopWindow() || (hwnd && wxe_call(0x130, hwnd, 0, 0, 0));
}
static int window_rect(u32 service, u32 hwnd, int *rect) {
    if (hwnd != GetDesktopWindow())
        return wxe_call(service, hwnd, U(rect), 0, 0);
    if (!rect) {
        SetLastError(87);
        return 0;
    }
    rect[0] = rect[1] = 0;
    rect[2] = GetSystemMetrics(0);
    rect[3] = GetSystemMetrics(1);
    return 1;
}
int WIN(GetClientRect, 8) GetClientRect(u32 hwnd, void *rect) { return window_rect(0x11d, hwnd, rect); }
int WIN(GetWindowRect, 8) GetWindowRect(u32 hwnd, void *rect) { return window_rect(0x11e, hwnd, rect); }
int __stdcall SendMessageW(u32, u32, u32, u32);
int wxe_local_send(u32 hwnd, u32 msg, u32 w, u32 l, int wide) {
    if (!wide && (msg == 0xc || msg == 0xd || msg == 0xe))
        return wxe_call(0x12b, hwnd, msg, w, l);
    if ((msg == 0x7f || msg == 0x80) && active && active->hwnd == hwnd)
        return icon_message(hwnd, msg, w, l);
    if (msg == 0x30 || msg == 0x31)
        return wxe_font_message(hwnd, msg, w);
    if (active && active->hwnd == hwnd && msg >= 0x400)
        return forward(hwnd, msg, w, l);
    DialogProc proc = window_proc(hwnd);
    if (proc && proc != forward)
        return proc(hwnd, msg, w, l);
    return wxe_call(0x12a, hwnd, msg, w, l);
}
u32 __stdcall GetWindowLongW(u32, int);
#include "link_notify.h"
int WIN(SendDlgItemMessageW, 20) SendDlgItemMessageW(u32 hwnd, int id, u32 msg, u32 w, u32 l) {
    return SendMessageW(GetDlgItem(hwnd, id), msg, w, l);
}
u32 WIN(IsDlgButtonChecked, 8) IsDlgButtonChecked(u32 hwnd, int id) {
    return SendDlgItemMessageW(hwnd, id, 0xf0, 0, 0);
}
int WIN(CheckDlgButton, 12) CheckDlgButton(u32 hwnd, int id, u32 state) {
    u32 child = GetDlgItem(hwnd, id);
    if (!child || state > 2)
        return 0;
    SendMessageW(child, 0xf1, state, 0);
    return IsDlgButtonChecked(hwnd, id) == state;
}
int WIN(EndDialog, 8) EndDialog(u32 hwnd, int result) {
    if (!active || active->hwnd != hwnd || active->done) {
        SetLastError(1400);
        return 0;
    }
    active->result = result;
    active->done = 1;
    // EndDialog can run during a synchronous send inside GetMessage.
    // Wake the modal loop even if no posted messages are pending.
    extern int __stdcall PostMessageW(u32, u32, u32, u32);
    if (active != &modeless)
        PostMessageW(hwnd, 0, 0, 0);
    return 1;
}

int __stdcall GetMessageW(u32 *, u32, u32, u32);
int __stdcall TranslateMessage(const u32 *);
int __stdcall DispatchMessageW(const u32 *);

static int dialog_key(u32 window, const u32 *msg) {
    if (msg[1] != 0x100)
        return 0;
    u32 key = msg[2], target = msg[0];
    if (key != 9 && key != 13 && key != 27)
        return 0;
    Session *s = active && active->hwnd == window ? active : NULL;
    if (s && target == window && s->focus && wxe_dialog_target(window, s->focus))
        target = s->focus;
    DialogProc proc = window_proc(target);
    int code = proc && proc != forward ? proc(target, 0x87, key, U(msg)) : 0; // WM_GETDLGCODE
    if ((code & 4) || (key == 9 && (code & 2)))
        return 0; // DLGC_WANTALLKEYS / DLGC_WANTTAB
    if (key == 9) {
        u32 next = GetNextDlgTabItem(window, target, wxe_call(0x13b, 0x10, 0, 0, 0) & 0x8000);
        if (!next)
            return 0;
        SetFocus(next);
        return 1;
    }
    u32 id = 2; // IDCANCEL
    if (key == 13) {
        id = s ? s->default_id : 0;
        if (!s) {
            u32 def = SendMessageW(window, 0x400, 0, 0); // DM_GETDEFID
            if ((def >> 16) == 0x534b)
                id = def & 0xffff;
        }
        if (!id)
            id = 1;
    }
    u32 button = GetDlgItem(window, id);
    if (button && !IsWindowEnabled(button))
        return 1;
    if (!button && !s)
        return 0;
    int handled = s ? forward(window, 0x111, id, button) : SendMessageW(window, 0x111, id, button);
    if (!handled && s && active == s && !s->done && s != &modeless && (id == 1 || id == 2))
        EndDialog(window, id);
    return 1;
}

int WIN(IsDialogMessageW, 8) IsDialogMessageW(u32 window, const u32 *msg) {
    if (!msg || msg[1] == 0x12 || !wxe_dialog_target(window, msg[0]))
        return 0;
    if (dialog_key(window, msg))
        return 1;
    if (!window_proc(msg[0]))
        return 0;
    TranslateMessage(msg);
    DispatchMessageW(msg);
    return 1;
}
int WIN(IsDialogMessageA, 8) IsDialogMessageA(u32 window, const u32 *msg) {
    return IsDialogMessageW(window, msg);
}

static int modal(Template *t, Session *s, u32 instance, u32 param) {
    // Default dialog units approximate the average advance and line height
    // of an 8pt system font. Scale once at the process's effective DPI.
    int dpi = GetDpiForSystem();
    int unit = MulDiv(t->font * 2, dpi ? dpi : 96, 96);
    Item *f = &t->frame;
    int width = MulDiv(f->w, unit, 8), height = MulDiv(f->h, unit, 8);
    if (width < 1 || height < 1 || width > 4096 || height > 4096)
        return -1;
    if (!class_atom) {
        uint64_t wc[10] = {0};
        wc[0] = sizeof wc;
        wc[1] = U(forward);
        wc[8] = U(name);
        class_atom = wxe_call(0x11b, U(wc), 0, 0, 0);
        if (!class_atom)
            return -1;
    }
    u32 window = wxe_call12(0x112, f->extended, class_atom, U(f->title), f->style, 0x80000000, 0x80000000,
                            width, height, 0, 0, instance, 0);
    if (!window)
        return -1;
    s->hwnd = window;
    WindowInfo binding = {U(forward), instance, 0, 0, f->style, f->extended, U(s->proc), 0};
    if (!bind_window(window, binding))
        return -1;
    bind_class_icon(window, 0);
    u32 focus = 0, def = 0;
    for (u32 j = 0; j < t->count; j++) {
        Item *i = &t->items[j];
        u32 child = create_window(1, i->extended, U(i->class_name), U(i->title), i->style | 0x40000000,
                                  MulDiv(i->x, unit, 8), MulDiv(i->y, unit, 8), MulDiv(i->w, unit, 8),
                                  MulDiv(i->h, unit, 8), window, i->id, instance, 0);
        if (!child)
            return -1;
        if ((i->style & 0x18010000) == 0x10010000 && !focus)
            focus = child;
        if ((i->style & 15) == 1 && (i->class_name[0] == 'B' || i->class_name[0] == 'b'))
            def = i->id;
    }
    s->default_id = def;
    active = s;
    if (forward(window, 0x110, focus, param) && focus && !s->done)
        SetFocus(focus);
    if (s == &modeless)
        return (int)window;
    while (!s->done) {
        // UpdateWindow may already have staged input in the thread queue.
        u32 msg[7];
        int rc = GetMessageW(msg, window, 0, 0);
        if (s->done) break;
        if (rc <= 0)
            return rc < 0 ? -1 : 2;
        u32 event = (u32)msg[1], w = (u32)msg[2], l = (u32)msg[3];
        if (dialog_key(window, msg))
            continue;
        int handled = forward(window, event, w, l);
        if (event == 15 && !s->done)
            wxe_draw_buttons(window, 0);
        if (!handled && !s->done) {
            if (event == 0x10) {
                if (!forward(window, 0x111, 2, GetDlgItem(window, 2)) && !s->done)
                    EndDialog(window, 2);
            } else if (event == 0x111 && (w == 1 || w == 2))
                EndDialog(window, w);
        }
    }
    return s->result;
}

static void close_session(Session *s) {
    if (active == s) {
        forward(s->hwnd, 2, 0, 0);
        forward(s->hwnd, 0x82, 0, 0);
        active = NULL;
    }
    if (s->hwnd) {
        unbind_window(s->hwnd);
        wxe_call(0x119, s->hwnd, 0, 0, 0);
        wxe_call(0x116, 0, 0, 0, 0);
        s->hwnd = 0;
    }
}

static int open_dialog(u32 instance, const u16 *key, u32 parent, DialogProc proc, u32 param, int blocking) {
    if (!key || !proc) {
        SetLastError(87);
        return -1;
    }
    if (active || parent) {
        SetLastError(50);
        return -1;
    }
    u32 len = 0;
    u32 ptr = wxe_call(0x2a2, instance, 5, U(key), U(&len));
    if (!ptr || len > 1024 * 1024 || len > UINT32_MAX - ptr) {
        SetLastError(1814);
        return -1;
    }
    Template *t = malloc(sizeof *t);
    if (!t) {
        SetLastError(8);
        return -1;
    }
    Reader r = {PTR(ptr), len, 0};
    if (!parse(r, t)) {
        free(t);
        SetLastError(13);
        return -1;
    }
    Session local, *session = blocking ? &local : &modeless;
    *session = (Session){.result = -1, .proc = proc};
    int result = modal(t, session, instance, param);
    if (blocking || result == -1 || session->done)
        close_session(session);
    free(t);
    return result;
}

int WIN(DialogBoxParamW, 20)
    DialogBoxParamW(u32 instance, const u16 *key, u32 parent, DialogProc proc, u32 param) {
    return open_dialog(instance, key, parent, proc, param, 1);
}
u32 WIN(CreateDialogParamW, 20)
    CreateDialogParamW(u32 instance, const u16 *key, u32 parent, DialogProc proc, u32 param) {
    int result = open_dialog(instance, key, parent, proc, param, 0);
    return result == -1 ? 0 : modeless.hwnd;
}
int WIN(DestroyWindow, 4) DestroyWindow(u32 hwnd) {
    if (active == &modeless && modeless.hwnd == hwnd && !modeless.done) {
        modeless.done = 1;
        close_session(&modeless);
        return 1;
    }
    if (active && active->hwnd == hwnd)
        return 0;
    u32 result = wxe_call(0x119, hwnd, 0, 0, 0);
    if (result > 65535) {
        DialogProc proc = PTR(result);
        proc(hwnd, 2, 0, 0);
        proc(hwnd, 0x82, 0, 0);
    }
    if (result)
        unbind_window(hwnd);
    return result != 0;
}
int WIN(DispatchMessageW, 4) DispatchMessageW(const u32 *msg) {
    if (!msg)
        return 0;
    DialogProc proc = window_proc(msg[0]);
    int result = proc ? proc(msg[0], msg[1], msg[2], msg[3]) : 0;
    if (proc && msg[1] == 15)
        wxe_draw_buttons(msg[0], 0);
    return result;
}
int WIN(TranslateMessage, 4) TranslateMessage(const u32 *msg) {
    if (!msg || msg[1] != 0x100)
        return 0;
    uint64_t wide[6] = {msg[0], msg[1], msg[2], msg[3], 0, 0};
    return wxe_call(0x12e, U(wide), 0, 0, 0);
}

int WIN(GetMessageA, 16) GetMessageA(u32 *out, u32 hwnd, u32 low, u32 high) {
    return GetMessageW(out, hwnd, low, high);
}
int WIN(DispatchMessageA, 4) DispatchMessageA(const u32 *msg) { return DispatchMessageW(msg); }

// WXE's UI bridge pre-registers the progress, bar and extended combo
// classes at startup. InitCommonControls requests the legacy set without
// a result. The Ex variant must report unsupported class groups.
void WIN(InitCommonControls, 0) InitCommonControls(void) {}
int WIN(InitCommonControlsEx, 4) InitCommonControlsEx(const u32 *request) {
    if (!request || request[0] != 8) {
        SetLastError(87);
        return 0;
    }
    if (request[1] & ~(4u | 32u | 512u | 1024u | 16384u)) {
        SetLastError(50);
        return 0;
    }
    return 1;
}

// Both registrations use the session's USER atom table. WXE already
// provides per-user name interning, including stable IDs across processes.
u32 WIN(RegisterWindowMessageW, 4) RegisterWindowMessageW(const u16 *name) {
    return wxe_call(0x145, U(name), 0, 0, 0);
}
u32 WIN(RegisterWindowMessageA, 4) RegisterWindowMessageA(const char *name) {
    u16 text[256];
    return MultiByteToWideChar(0, 0, name, -1, text, 256) ? RegisterWindowMessageW(text) : 0;
}
u32 WIN(RegisterClipboardFormatW, 4) RegisterClipboardFormatW(const u16 *name) {
    return RegisterWindowMessageW(name);
}
u32 WIN(RegisterClipboardFormatA, 4) RegisterClipboardFormatA(const char *name) {
    return RegisterWindowMessageA(name);
}
int WIN(GetClipboardFormatNameW, 12) GetClipboardFormatNameW(u32 id, u16 *out, int n) {
    return wxe_call(0x146, id, U(out), n, 0);
}

int WIN(UnregisterClassW, 8) UnregisterClassW(const u16 *key, u32 instance) {
    return wxe_call(0x14b, U(key), instance, 0, 0);
}
int WIN(UnregisterClassA, 8) UnregisterClassA(const char *key, u32 instance) {
    return wxe_call(0x14a, U(key), instance, 0, 0);
}
