// SPDX-License-Identifier: MIT
// Decode mapped DLGTEMPLATE / DLGTEMPLATEEX resources in the PE process.
// The native host owns widgets. Dialog callbacks run on the Windows stack.
#include "runtime.h"

typedef int(__stdcall *DialogProc)(u32, u32, u32, u32);
#include "dialog_template.h"
typedef struct Session {
    struct Session *below; // the dialog that was open before this one
    u32 hwnd, done, closing, taken, opening;
    int result;
    DialogProc proc;
    u32 default_id, focus, parent, owner, font;
    int unit_x, unit_y;
} Session;

extern void *malloc(size_t);
extern void free(void *);
u32 __stdcall GetDpiForSystem(void);
int __stdcall SetWindowTextW(u32, const u16 *);
int wxe_elsewhere(uintptr_t); // window_text.c
#include "owner_requests.h"
#include "focus32.h"
#include "sibling_order.h"
int __stdcall SendMessageW(u32, u32, u32, u32);
int __stdcall MulDiv(int, int, int);
int __stdcall AdjustWindowRectEx(int *, u32, int, u32);
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);

size_t wxe_heap_size(const void *);
int __stdcall ShowWindow(u32, int);
static Session *active; // the newest open dialog, without the pages
// Dialogs that outlive the call that opened them: windows of their own and
// pages on another dialog. Each has its own procedure, keyboard state and
// resource metrics.
enum { KEPT = 128 };
static Session kept[KEPT];
static int is_kept(const Session *s) { return s >= kept && s < kept + KEPT; }
static Session *keep_session(void) {
    for (unsigned i = 0; i < KEPT; ++i)
        if (!__atomic_exchange_n(&kept[i].taken, 1, __ATOMIC_ACQUIRE)) return &kept[i];
    return NULL;
}
static Session *dialog_for(u32 hwnd) {
    if (!hwnd) return NULL;
    for (Session *s = active; s; s = s->below)
        if (s->hwnd == hwnd) return s;
    for (unsigned i = 0; i < KEPT; ++i)
        if (kept[i].hwnd == hwnd) return &kept[i];
    return NULL;
}

static void forget_session(Session *s) {
    for (Session **at = &active; *at; at = &(*at)->below)
        if (*at == s) {
            *at = s->below;
            return;
        }
}

int WIN(MapDialogRect, 8) MapDialogRect(u32 hwnd, int *rect) {
    Session *s = dialog_for(hwnd);
    if (!s || !rect) {
        SetLastError(s ? 87 : 1400);
        return 0;
    }
    for (unsigned i = 0; i < 4; ++i)
        rect[i] = MulDiv(rect[i], (i & 1) ? s->unit_y : s->unit_x, 8);
    return 1;
}
static u32 class_atom;
#include "class_storage.h"
#include "static_box.h"
_Static_assert(sizeof(Extended) == 48, "WNDCLASSEXW");
static u32 WxeWindowClassAtom(u32 h, int kind) { return wxe_call(0x14f, h, kind, 0, 0); }
static u16 WxeLookupClassW(const u16 *key, Handle instance) {
    return wxe_call(0x15d, U(key), instance, 0, 0);
}
#include "builtin_class.h"
// A program derives a class from a control by changing a copy of its
// WNDCLASS. The extra bytes of the copy tell so before the first window
// exists, which some frameworks need: their procedure takes the first message
// of every window only once.
enum { CONTROL_EXTRA = 64 };
static int queried_control;
static int queried_base(int window_extra) {
    int control = __atomic_load_n(&queried_control, __ATOMIC_RELAXED);
    return window_extra >= CONTROL_EXTRA && window_extra < CONTROL_EXTRA + 64 ? control : 0;
}
extern void wxe_classic_class(const u16 *name);
extern u32 wxe_ansi_proc(u32 proc);
#include "class_fields.h"
extern u32 __stdcall LoadBitmapW(u32, const u16 *);
extern u32 wxe_image_message(u32, u32, u32, int, int);
extern int wxe_delete_bitmap(u32);
extern void wxe_static_icon(u32 child, u32 instance, u32 id);
extern void bind_class_icon(u32 window, u32 icon);
extern int icon_message(u32 window, u32 message, u32 kind, u32 icon);
static const u16 name[] = L"WXE32Dialog";
u32 __stdcall GetWindowLongW(u32, int);
static int __stdcall forward(u32 hwnd, u32 message, u32 w, u32 l) {
    if (!dialog_for(hwnd)) return 0;
    DialogProc proc = PTR(GetWindowLongW(hwnd, 4));
    return proc ? proc(hwnd, message, w, l) : 0;
}
// A CBT hook or the program may have replaced the procedure of the dialog.
extern u32 wxe_window_proc(u32 h);
static int tell(u32 hwnd, u32 message, u32 w, u32 l) {
    DialogProc proc = PTR(wxe_window_proc(hwnd));
    return proc ? proc(hwnd, message, w, l) : 0;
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
    Class item = {.unicode = wide};
    item.wc.size = sizeof(Extended);
    __builtin_memcpy(&item.wc.style, wc, 10 * sizeof(u32));
    if (extended) item.wc.small_icon = wc[10];
    item.control = queried_base(item.wc.window_extra);
    if (item.wc.name < 65536 || !copy_name(item.name, item.wc.name, wide) ||
        (item.wc.menu >= 65536 && !copy_name(item.menu, item.wc.menu, wide))) {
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
    publish_class(atom, &item);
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

// The procedure of a window that the calling thread owns.
extern DialogProc wxe_own_proc(u32 h);
int __stdcall WxeClientRect(u32, int *);
static DialogProc window_proc(u32 h) { return PTR(wxe_window_proc(h)); }
#include "button.h"
static int rich_edit_class(u32 cls, int wide) {
    if (cls <= 65535) return 0;
    const char *names[] = {"richedit20a", "richedit20w", "richedit50w"};
    for (unsigned i = 0; i < 3; ++i) {
        for (unsigned j = 0; ; ++j) {
            unsigned c = wide ? ((const u16 *)cls)[j] : ((const u8 *)cls)[j];
            if (c >= 'A' && c <= 'Z') c += 32;
            if (c != (unsigned)names[i][j]) break;
            if (!c) return 1;
        }
    }
    return 0;
}

int __stdcall DestroyWindow(u32);
int wxe_creation_refused(u32, const void *);
int wxe_destruction_refused(u32);
int wxe_focus_refused(u32, u32);
// A child hears of its first size and place right after WM_CREATE. Panels lay
// out their contents then.
void wxe_first_shown(u32); // first_size32.h
void wxe_child_layer(uintptr_t, int); // sibling_layer.h
u32 wxe_make_carrier(u32 parent, u32 style); // carrier32.h
void wxe_drop_carrier(u32), wxe_keep_carrier(u32 h, u32 carrier);
u32 wxe_named_parent(u32);
int wxe_peer_window(u32), wxe_peer_place(u32, const void *, u32); // foreign32.h
u32 wxe_peer_parent(u32), wxe_foreign_container(u32);
static void order_new(u32 h, u32 style) {
    if (wxe_starts_behind(h, style) && wxe_call12(0x128, h, 1, 0, 0, 0, 0, 0x17 | SWP_BEHIND_SIBLINGS, 0, 0, 0, 0, 0))
        wxe_child_layer(h, 0);
}
static u32 created(u32 h, u32 style, u32 x, u32 y) {
    int r[4];
    order_new(h, style);
    DialogProc proc = style & 0x40000000 ? wxe_own_proc(h) : NULL;
    if (proc && WxeClientRect(h, r)) proc(h, 5, 0, (u16)r[2] | (u32)(u16)r[3] << 16);
    if (proc && (proc = wxe_own_proc(h))) proc(h, 3, 0, (u16)x | (u32)(u16)y << 16);
    if ((style & 0x50000000) == 0x10000000) wxe_first_shown(h);
    return window_proc(h) ? h : 0;
}
static u32 create_window(int wide, u32 ex, u32 cls, u32 title, u32 style, u32 x, u32 y, u32 cx, u32 cy,
                         u32 parent, u32 menu, u32 instance, u32 arg) {
    // A class derived from a control creates that control under its own name.
    const u16 *own_name = NULL;
    u16 key[256];
    if (cls == LISTBOX_ATOM) cls = wide ? U(L"ListBox") : U("ListBox");
    if (cls == SCROLLBAR_ATOM) cls = wide ? U(L"ScrollBar") : U("ScrollBar");
    if (builtin_index(cls, wide) == 2 && own_static_box(style, PTR(title), wide)) cls = wide ? U(L"WxeStatic") : U("WxeStatic");
    int text = cls >= 65536 && copy_name(key, cls, wide);
    if (text) wxe_classic_class(key);
    u32 derived = builtin_index(cls, wide) < 0 ? WxeLookupClassW(text ? key : PTR(cls), instance) - 0xc000u : UINT32_MAX;
    DialogProc hook = NULL;
    u32 class_name = cls;
    if (derived < 128) {
        lock();
        int base = wxe_base_class(classes[derived].wc.proc);
        if (base < 0 && classes[derived].control && (style & 0x40000000)) {
            base = classes[derived].control - 1;
            hook = PTR(classes[derived].wc.proc);
        }
        unlock();
        if (base >= 0) {
            own_name = classes[derived].name;
            cls = U(wide ? (const void *)builtin_classes[base].name : builtin_classes[base].ansi);
        }
    }
    const u32 carrier = wxe_make_carrier(parent, style);
    u32 h = wxe_call12(wide ? 0x112 : 0x111, ex, cls, title, style, x, y, cx, cy, carrier ? carrier : parent, menu, instance, arg);
    if (!h) {
        wxe_drop_carrier(carrier);
        return 0;
    }
    uint64_t native[10];
    DialogProc proc = PTR(wxe_call(0x11c, h, U(native), 0, 0));
    u32 index = proc ? wxe_call(0x14f, h, 1, 0, 0) - 0xc000 : UINT32_MAX;
    WindowInfo binding = {U(proc), instance, parent, style & 0x40000000 ? menu : 0, style, ex, 0, 0, 0, 0, NULL};
    if (!proc) binding.builtin_name = own_name ? own_name : builtin_name(cls, wide);
    binding.button = !proc && is_button(cls, wide);
    binding.rich_edit = !proc && rich_edit_class(cls, wide);
    u32 icon = 0;
    if (index < 128) {
        lock();
        binding.proc = classes[index].wc.proc;
        proc = PTR(binding.proc);
        binding.extra_size = classes[index].wc.window_extra;
        icon = classes[index].wc.icon ? classes[index].wc.icon : classes[index].wc.small_icon;
        unlock();
    }
    if (hook) {
        lock();
        binding.proc = U(hook);
        binding.extra_size = classes[derived].wc.window_extra;
        unlock();
    }
    if (!bind_window(h, binding)) {
        wxe_call(0x119, h, 0, 0, 0);
        wxe_drop_carrier(carrier);
        return 0;
    }
    wxe_keep_carrier(h, carrier);
    if (!proc) {
        if (style & 0x08000000)
            wxe_call(0x147, h, 0, 0, 0);
        if (!(style & 0x10000000))
            wxe_call(0x117, h, 0, 0, 0);
        // SS_TYPEMASK has five bits, BS_TYPEMASK has four.
        int owner_static = (style & 31) == 13 && builtin_index(cls, wide) == 2;
        if (owner_static || ((style & 15) == 11 && binding.button)) {
            wxe_owner_draw(h, owner_static ? 5 : 4); // ODT_STATIC / ODT_BUTTON
            wxe_call(0x13a, parent, 0, 0, 0);
        }
        u32 info[12] = {arg, instance, menu, parent, cy, cx, y, x, style, title, class_name, ex};
        if (wxe_creation_refused(h, info)) {
            DestroyWindow(h);
            return 0;
        }
        hook = window_proc(h); // the CBT hook may have set one
        if (hook) {
            // WM_NCCREATE may install the procedure of this one window.
            if (!hook(h, 0x81, 0, U(info)) || !(hook = window_proc(h)) || hook(h, 1, 0, U(info)) == -1) {
                DestroyWindow(h);
                return 0;
            }
            return created(h, style, x, y);
        }
        order_new(h, style);
        return h; // native child control
    }
    if (index < 128 && wxe_call(0x14f, h, 0, 0, 0))
        bind_class_icon(h, icon);
    u32 info[12] = {(u32)native[0], (u32)native[1],         (u32)native[2], carrier ? parent : (u32)native[3],
                    (u32)native[4], (u32)(native[4] >> 32), (u32)native[5], (u32)(native[5] >> 32),
                    (u32)native[6], (u32)native[7],         (u32)native[8], (u32)native[9]};
    if (wxe_creation_refused(h, info) || !(proc = window_proc(h))) {
        wxe_call(0x119, h, 0, 0, 0);
        unbind_window(h);
        return 0;
    }
    int accepted = proc(h, 0x81, 0, U(info));
    if (derived < 128 && (style & 0x40000000)) {
        lock();
        int control = classes[derived].control;
        unlock();
        if (control) {
            // The first window of the class told us what it is. Replace it.
            wxe_call(0x119, h, 0, 0, 0);
            unbind_window(h);
            return create_window(wide, ex, cls, title, style, x, y, cx, cy, parent, menu, instance, arg);
        }
    }
    // WM_NCCREATE may install the instance procedure or destroy the window.
    proc = window_proc(h);
    if (!proc)
        return 0;
    if (!accepted || proc(h, 1, 0, U(info)) == -1) {
        if (wxe_call(0x119, h, 0, 0, 0)) {
            if (accepted && (proc = window_proc(h)))
                proc(h, 2, 0, 0);
            if ((proc = window_proc(h)))
                proc(h, 0x82, 0, 0);
        }
        unbind_window(h);
        return 0;
    }
    return created(h, style, x, y);
}
u32 WIN(CreateWindowExW, 48) CreateWindowExW(u32 ex, u32 cls, u32 title, u32 style, u32 x, u32 y, u32 cx,
                                             u32 cy, u32 parent, u32 menu, u32 instance, u32 arg) {
    return create_window(1, ex, cls, title, style, x, y, cx, cy, parent, menu, instance, arg);
}
u32 WIN(CreateWindowExA, 48) CreateWindowExA(u32 ex, u32 cls, u32 title, u32 style, u32 x, u32 y, u32 cx,
                                             u32 cy, u32 parent, u32 menu, u32 instance, u32 arg) {
    return create_window(0, ex, cls, title, style, x, y, cx, cy, parent, menu, instance, arg);
}
typedef struct {
    u32 hwnd, after;
    int x, y, w, h;
    u32 flags;
} WindowPos;
// DefWindowProc derives WM_SIZE and WM_MOVE of a child from
// WM_WINDOWPOSCHANGED, and WM_SIZE of a top-level window. Its WM_MOVE comes
// from the desktop.
int wxe_root_size_changed(u32 h, u32 *state, u32 *size); // size_report.h
static int placed(u32 h, const WindowPos *place) {
    DialogProc proc = wxe_own_proc(h);
    if (proc && h < 0x40000000) {
        const WindowPos *root = place;
        u32 state, size;
        if (root && root->hwnd == h && !(root->flags & 1) && wxe_root_size_changed(h, &state, &size)) proc(h, 5, state, size);
        return 0;
    }
    if (!proc || !place || place->hwnd != h) return 0;
    WindowPos p = *place;
    if (!(p.flags & 1)) proc(h, 5, 0, (u16)p.w | (u32)(u16)p.h << 16);
    if (!(p.flags & 2) && (proc = wxe_own_proc(h))) proc(h, 3, 0, (u16)p.x | (u32)(u16)p.y << 16);
    return 0;
}
#include "print_window.h"
u32 __stdcall BeginPaint(u32, void *);
int __stdcall EndPaint(u32, const void *);
u32 __stdcall GetFocus(void);
u32 __stdcall SetFocus(u32);
uintptr_t __stdcall GetAncestor(uintptr_t, u32);
int __stdcall ClientToScreen(u32, void *);
short __stdcall GetKeyState(int);
#include "default_input.h"
int WIN(DefWindowProcW, 16) DefWindowProcW(u32 h, u32 msg, u32 w, u32 l) {
    if (msg == 0x47) return placed(h, PTR(l));
    if (msg == 0x0c) return wxe_call(0x120, h, l, 0, 0); // SetWindowText would send it again
    if (msg == 0x0d) return (int)w > 0 ? (int)wxe_call(0x122, h, l, w, 0) : 0;
    if (msg == 0x0e) // WM_GETTEXTLENGTH
        return wxe_call(0x124, h, 0, 0, 0);
    if (msg == 0x0f) {
        u32 paint[16]; // PAINTSTRUCT
        if (BeginPaint(h, paint)) EndPaint(h, paint);
        return 0;
    }
    if (msg == 0x06) { // An activated window gets the keyboard, unless a control has it
        if (wxe_focus_activated((u16)w && !(w >> 16))) SetFocus(h);
        return 0;
    }
    if (msg == 0x14) return wxe_default_erase(h, w);
    uintptr_t answer;
    if (default_input(h, msg, w, l, &answer)) return (int)answer;
    if (msg == 0x317) return wxe_print_window(h, w, l), 0;
    if (msg == 0x7f || msg == 0x80)
        return icon_message(h, msg, w, l);
    if (msg == 0xff)
        wxe_finish_input(h, l);
    if (msg == 0x10)
        DestroyWindow(h);
    if (msg == 0x112) switch (w & 0xfff0) { // WM_SYSCOMMAND
    case 0xf020: ShowWindow(h, 6); break;
    case 0xf030: ShowWindow(h, 3); break;
    case 0xf120: ShowWindow(h, 9); break;
    case 0xf060: SendMessageW(h, 0x10, 0, 0); break;
    }
    if (msg == 0x81 || msg == 0x84 || msg == 0x86)
        return 1; // WM_NCCREATE, HTCLIENT, WM_NCACTIVATE
    return 0;
}
static int native_text_a(u32 h, char *out, int cap) {
    if (!out || cap <= 0) return 0;
    int n = (int)wxe_call(0x123, h, U(out), cap, 0);
    return n > 0 && n < cap ? n : 0;
}
int WIN(DefWindowProcA, 16) DefWindowProcA(u32 h, u32 msg, u32 w, u32 l) {
    if (msg == 0x0c) return wxe_call(0x121, h, l, 0, 0);
    if (msg == 0x0d) return native_text_a(h, PTR(l), (int)w);
    if (msg == 0x0e)
        return wxe_call(0x125, h, 0, 0, 0);
    return DefWindowProcW(h, msg, w, l);
}

u32 wxe_control_with_id(u32 parent, u32 id); // messages.c
u32 __stdcall GetLastError(void);
int __stdcall GetDlgCtrlID(uintptr_t);
u32 WIN(GetDlgItem, 8) GetDlgItem(u32 hwnd, int id) {
    u32 before = GetLastError(), found = wxe_call(0x127, hwnd, id, 0, 0);
    if (found && GetDlgCtrlID(found) == id) return found;
    u32 changed = hwnd ? wxe_control_with_id(hwnd, (u32)id) : 0;
    if (changed) SetLastError(before);
    else if (found) SetLastError(1421); // the control has another identifier by now
    return changed;
}
int WIN(SetDlgItemTextW, 12) SetDlgItemTextW(u32 hwnd, int id, const u16 *s) {
    u32 child = GetDlgItem(hwnd, id);
    return child && SetWindowTextW(child, s);
}
int __stdcall GetWindowTextW(u32, u16 *, int); // window_text.c
u32 WIN(GetDlgItemTextW, 16) GetDlgItemTextW(u32 hwnd, int id, u16 *s, int cap) {
    return GetWindowTextW(GetDlgItem(hwnd, id), s, cap);
}
int __stdcall SendMessageA(u32, u32, u32, u32);
int __stdcall SendMessageW(u32, u32, u32, u32);
// Registered Unicode procedures expect a WCHAR buffer even when called
// through an ANSI API. Send both requests through the owning thread.
static int unicode_text_a(u32 hwnd, char *s, int cap) {
    if (s) s[0] = 0;
    int units = SendMessageW(hwnd, 0x0e, 0, 0);
    if (units <= 0 || cap == 1) return 0;
    if (s && units > cap) units = cap;
    if (units > 65536) { SetLastError(87); return 0; }
    u16 *wide = malloc((units + 1) * sizeof(*wide));
    if (!wide) { SetLastError(8); return 0; }
    int n = SendMessageW(hwnd, 0x0d, units + 1, U(wide));
    int count = 0;
    if (n > 0 && n <= units) {
        if (!s) count = WideCharToMultiByte(0, 0, wide, n, NULL, 0, NULL, NULL);
        else {
            char *bytes = malloc(3 * n);
            if (bytes) {
                count = WideCharToMultiByte(0, 0, wide, n, bytes, 3 * n, NULL, NULL);
                if (count >= cap) count = cap - 1;
                for (int i = 0; i < count; ++i) s[i] = bytes[i];
                s[count] = 0;
                free(bytes);
            } else SetLastError(8);
        }
    }
    free(wide);
    return count;
}
int WIN(GetWindowTextA, 12) GetWindowTextA(u32 hwnd, char *s, int cap) {
    if (!s || cap <= 0) {
        SetLastError(87);
        return 0;
    }
    if (window_proc(hwnd) && IsWindowUnicode(hwnd)) return unicode_text_a(hwnd, s, cap);
    return SendMessageA(hwnd, 0x0d, cap, U(s));
}
int WIN(GetWindowTextLengthA, 4) GetWindowTextLengthA(u32 hwnd) {
    if (window_proc(hwnd) && IsWindowUnicode(hwnd)) return unicode_text_a(hwnd, NULL, 0);
    return SendMessageA(hwnd, 0x0e, 0, 0);
}
u32 WIN(GetDlgItemTextA, 16) GetDlgItemTextA(u32 hwnd, int id, char *s, int cap) {
    u32 child = GetDlgItem(hwnd, id);
    return child ? GetWindowTextA(child, s, cap) : 0;
}
int WIN(SetDlgItemTextA, 12) SetDlgItemTextA(u32 hwnd, int id, const char *s) {
    u32 child = GetDlgItem(hwnd, id);
    if (!child) return 0;
    if (!window_proc(child) || !IsWindowUnicode(child))
        return SendMessageA(child, 0x0c, 0, U(s)) != 0;
    if (!s) return SendMessageW(child, 0x0c, 0, 0) != 0;
    int n = MultiByteToWideChar(0, 0, s, -1, NULL, 0);
    if (n <= 0 || n > 65537) return 0;
    u16 *wide = malloc(n * sizeof(*wide));
    if (!wide) { SetLastError(8); return 0; }
    int ok = MultiByteToWideChar(0, 0, s, -1, wide, n) == n &&
             SendMessageW(child, 0x0c, 0, U(wide));
    free(wide);
    return ok;
}
int __stdcall EnableWindow(u32, int);
int __stdcall IsWindowEnabled(u32);
int wxe_startup_show(u32 style, int mode);
void wxe_apply_style(u32); // window_style32.h
int WIN(ShowWindow, 8) ShowWindow(u32 hwnd, int show) {
    if ((hwnd >= 0x40000000 && wxe_elsewhere(hwnd)) || wxe_peer_window(hwnd)) return SendMessageW(hwnd, SHOW_WINDOW, show, 0);
    show = wxe_startup_show(GetWindowLongW(hwnd, -16), show);
    if (show && hwnd < 0x40000000) wxe_apply_style(hwnd);
    int before = wxe_call(0x117, hwnd, show, 0, 0);
    // Hidden and minimized windows (0, 2, 6, 7, 11) have no size to tell yet.
    if (!before && show > 0 && show <= 10 && !(0xc5 >> show & 1)) wxe_first_shown(hwnd);
    return before;
}
u32 WIN(GetFocus, 0) GetFocus(void) {
    const u32 control = wxe_call(0x156, 0, 0, 0, 0);
    return control ? control : wxe_focus_root();
}
uintptr_t __stdcall GetFocus(void);
u32 WIN(SetFocus, 4) SetFocus(u32 hwnd) {
    const u32 before = GetFocus();
    if (wxe_focus_refused(hwnd, before)) return 0;
    // The thread of a window tells it. Here only the focus moves.
    const int step = hwnd && wxe_elsewhere(hwnd) ? FOCUS_KNOWN : wxe_focus_leave(hwnd, before);
    if (step == FOCUS_TAKEN) return before;
    u32 old = wxe_call(0x126, hwnd, 0, 0, 0);
    for (Session *s = active; s; s = s->below)
        if (wxe_dialog_target(s->hwnd, hwnd)) {
            s->focus = hwnd;
            break;
        }
    if (step == FOCUS_MOVES) wxe_focus_arrive(hwnd, before);
    return old;
}
// The user chose a control of the desktop. The program may have moved the focus
// since then, and that counts.
void wxe_focus_follow(uintptr_t h) {
    if (h && GetFocus() == h) SetFocus((u32)h);
}
int WIN(GetPointerDevices, 8) GetPointerDevices(u32 *count, void *entries) {
    return wxe_call(0x171, U(count), U(entries), 0, 0);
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
    if (hwnd && wxe_call(0x151, hwnd, 0, 0, 0)) {
        wxe_child_layer(hwnd, 1);
        return 1;
    }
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
u32 __stdcall GetParent(u32);
u32 WIN(GetWindow, 8) GetWindow(u32 hwnd, u32 cmd) {
    if (cmd == 4 && hwnd && window_proc(hwnd)) { // GW_OWNER, a child has none
        if (GetWindowLongW(hwnd, -16) & 0x40000000) return 0;
        // GetParent names the owner of a popup only.
        u32 owner = GetParent(hwnd);
        if (!owner) owner = GetWindowLongW(hwnd, -8);
        return owner == (u32)-3 ? 0 : owner; // HWND_MESSAGE
    }
    return wxe_call(0x162, hwnd, cmd, 0, 0);
}
short WIN(GetAsyncKeyState, 4) GetAsyncKeyState(int vk) { return (short)wxe_call(0x164, vk, 0, 0, 0); }
u32 WIN(GetForegroundWindow, 0) GetForegroundWindow(void) { return wxe_call(0x163, 0, 0, 0, 0); }
u32 WIN(FindWindowExW, 16) FindWindowExW(u32 parent, u32 after, u32 cls, u32 title) {
    return wxe_call(0x16f, parent, after, cls, title);
}
u32 WIN(FindWindowExA, 16) FindWindowExA(u32 parent, u32 after, u32 cls, u32 title) {
    return wxe_call(0x170, parent, after, cls, title);
}
u32 WIN(FindWindowW, 8) FindWindowW(u32 cls, u32 title) { return wxe_call(0x167, cls, title, 0, 0); }
u32 WIN(FindWindowA, 8) FindWindowA(u32 cls, u32 title) { return wxe_call(0x168, cls, title, 0, 0); }
u32 WIN(GetTopWindow, 4) GetTopWindow(u32 hwnd) { return wxe_call(0x161, hwnd, 0, 0, 0); }
int wxe_departing(uintptr_t);
uintptr_t __stdcall GetAncestor(uintptr_t, u32);
u32 WIN(GetParent, 4) GetParent(u32 hwnd) {
    Session *s = dialog_for(hwnd);
    if (s && s->owner) return s->owner;
    u32 parent = wxe_foreign_container(hwnd);
    if (!parent) parent = wxe_peer_parent(hwnd);
    if (!parent) parent = wxe_named_parent(hwnd);
    if (!parent) parent = wxe_call(0x12c, hwnd, 0, 0, 0);
    if (!parent && wxe_departing(hwnd)) {
        parent = GetAncestor(hwnd, 1); // GA_PARENT
        if (parent == 1) parent = 0; // the desktop
    }
    return parent;
}
int __stdcall GetWindowRect(u32, void *);
int __stdcall SetWindowPos(u32, u32, int, int, int, int, u32);
static int place_window(u32 hwnd, u32 after, int x, int y, int w, int h, u32 flags) {
    if (hwnd < 0x40000000) wxe_apply_style(hwnd);
    flags = wxe_child_layout(hwnd, after, flags);
    // A root without a caption that covers the monitor becomes fullscreen.
    // The kernel checks the bounds, this private bit only names candidates.
    if (hwnd > 1 && hwnd < 0x40000000 && !(GetWindowLongW(hwnd, -16) & 0x40c00000)) flags |= 0x80000000u;
    int ok = wxe_call12(0x128, hwnd, after, x, y, w, h, flags, 0, 0, 0, 0, 0);
    if (ok && flags & SWP_BEHIND_SIBLINGS) wxe_child_layer(hwnd, 0);
    if (ok && flags & SWP_ABOVE_SIBLINGS) wxe_child_layer(hwnd, 1);
    if (ok && !(flags & 1))
        wxe_dc_resized(hwnd);
    return ok;
}
// A request from another thread, see owner_requests.h
int wxe_place_requested(u32 hwnd, const WindowPos *p) {
    return p ? SetWindowPos(hwnd, p->after, p->x, p->y, p->w, p->h, p->flags & ~0x4000u) : 0;
}
// The program hears of the new place before the call returns. Frameworks
// keep their own copy of the bounds and base the next change on it.
int WIN(SetWindowPos, 28) SetWindowPos(u32 hwnd, u32 after, int x, int y, int w, int h, u32 flags) {
    WindowPos p = {hwnd, after, x, y, w, h, flags};
    // The kernel moves top-level windows for every thread.
    if ((hwnd >= 0x40000000 || !(flags & 1)) && wxe_elsewhere(hwnd))
        return SendMessageW(hwnd, PLACE_WINDOW, 0, U(&p));
    if (wxe_peer_window(hwnd)) return wxe_peer_place(hwnd, &p, flags);
    DialogProc proc = wxe_own_proc(hwnd);
    if (proc && !(flags & 0x400)) { // SWP_NOSENDCHANGING
        proc(hwnd, 0x46, 0, U(&p));
        if (!(proc = wxe_own_proc(hwnd))) return 0;
        p.hwnd = hwnd;
    }
    int before[4], now[4];
    int measured = proc && GetWindowRect(hwnd, before);
    int ok = place_window(hwnd, p.after, p.x, p.y, p.w, p.h, p.flags);
    if (!ok || !proc) return ok;
    if (measured && GetWindowRect(hwnd, now)) {
        if (before[0] == now[0] && before[1] == now[1]) p.flags |= 2;                             // SWP_NOMOVE
        if (before[2] - before[0] == now[2] - now[0] && before[3] - before[1] == now[3] - now[1]) // SWP_NOSIZE
            p.flags |= 1;
        if ((p.flags & 7) == 7 && !(p.flags & 0xe0)) return ok; // nothing changed
        if (hwnd < 0x40000000) // The desktop may have limited the size.
            p.x = now[0], p.y = now[1], p.w = now[2] - now[0], p.h = now[3] - now[1];
    }
    if ((proc = wxe_own_proc(hwnd))) proc(hwnd, 0x47, 0, U(&p));
    return ok;
}
int WIN(MoveWindow, 24) MoveWindow(u32 hwnd, int x, int y, int w, int h, int repaint) {
    return SetWindowPos(hwnd, 0, x, y, w, h, 0x14 | (repaint ? 0 : 8));
}
// The shared WXE desktop has the same pseudo HWND as PE32+. Its
// bounds cover the whole screen, including the reserved work-area edges.
int __stdcall GetSystemMetrics(int index);
u32 WIN(GetDesktopWindow, 0) GetDesktopWindow(void) { return 1; }
int WIN(IsWindowVisible, 4) IsWindowVisible(u32 hwnd) {
    return hwnd == GetDesktopWindow() || (hwnd && wxe_call(0x130, hwnd, 0, 0, 0));
}
int __stdcall WxeClientRect(u32, int *);
int __stdcall WxeWindowRect(u32, int *);
int WIN(GetClientRect, 8) GetClientRect(u32 hwnd, void *rect) { return WxeClientRect(hwnd, rect); }
int WIN(GetWindowRect, 8) GetWindowRect(u32 hwnd, void *rect) { return WxeWindowRect(hwnd, rect); }
// A normal placement uses the host's current rectangle. The desktop
// has no separate icon position or maximized coordinates for PE32 dialogs.
typedef struct {
    u32 length, flags, show;
    int min_x, min_y, max_x, max_y;
    int left, top, right, bottom;
} Placement32;
_Static_assert(sizeof(Placement32) == 44, "WINDOWPLACEMENT");

#include "placement.h"
#include "dialog_center.h"
int WIN(GetWindowPlacement, 8) GetWindowPlacement(u32 hwnd, Placement32 *placement) {
    if (!placement || placement->length != sizeof(*placement)) {
        SetLastError(87);
        return 0;
    }
    int r[4];
    if (!hwnd || !GetWindowRect(hwnd, r)) {
        SetLastError(1400);
        return 0;
    }
    placement_from_screen(hwnd, r);
    *placement = (Placement32){sizeof(*placement), 0, IsWindowVisible(hwnd) ? 1 : 0,
                               -1, -1, -1, -1, r[0], r[1], r[2], r[3]};
    return 1;
}
int __stdcall SetWindowPos(u32, u32, int, int, int, int, u32);
int __stdcall ShowWindow(u32, int);
int WIN(SetWindowPlacement, 8) SetWindowPlacement(u32 hwnd, const Placement32 *placement) {
    if (!placement || placement->length != sizeof(*placement)) {
        SetLastError(87);
        return 0;
    }
    const u32 *raw = (const u32 *)placement;
    const int *r = (const int *)raw + 7; // rcNormalPosition
    // The caller names the restored rectangle, it applies unless maximized.
    int at[2] = {r[0], r[1]};
    placement_to_screen(hwnd, at);
    if (raw[2] != 3 && !SetWindowPos(hwnd, 0, at[0], at[1], r[2] - r[0], r[3] - r[1], 0x14)) return 0;
    ShowWindow(hwnd, (int)raw[2]);
    return 1;
}
// Keep custom WM_GETTEXTLENGTH handlers on the window owner's thread.
int WIN(GetWindowTextLengthW, 4) GetWindowTextLengthW(u32 hwnd) {
    return SendMessageW(hwnd, 0x0e, 0, 0);
}
// A subclass can forward to the original built-in procedure without
// redispatching through the replacement GWL_WNDPROC.
#include "edit_stream.h"
#include "edit_lines.h"
int __stdcall wxe_control_w(u32 hwnd, u32 msg, u32 w, u32 l) {
    // The native control exists by now, so a subclass may go ahead.
    if (msg == 0x81 || msg == 1) return msg == 0x81;
    if (msg == 0x46) return 0;
    if (msg == 0x47) return placed(hwnd, PTR(l));
    if (msg == 0xf1 && w <= 1) wxe_radio_tab_stop(hwnd, w); // BM_SETCHECK
    if (msg == 0x87) return wxe_button_dialog_code(hwnd); // WM_GETDLGCODE
    if (msg == 0x449 && wxe_richedit_target(hwnd)) return edit_stream_in(hwnd, w, PTR(l)); // EM_STREAMIN
    if (msg == 0x170 || msg == 0x171)
        return wxe_image_message(hwnd, msg + 2, w, 0, 1);
    if ((msg == 0x172 || msg == 0x173) && w <= 1)
        return wxe_image_message(hwnd, msg, l, 0, w);
    if (msg == 0x30 || msg == 0x31)
        return wxe_font_message(hwnd, msg, w);
    uintptr_t result;
    if (wxe_edit_line_message(hwnd, msg, w, l, 1, &result)) return (int)result;
    return wxe_call(0x12a, hwnd, msg, w, l);
}
int __stdcall wxe_control_a(u32 hwnd, u32 msg, u32 w, u32 l) {
    if (msg == 0xd) return native_text_a(hwnd, PTR(l), (int)w);
    // CB_ messages with a text: add, item text and its length, insert, find, select.
    int combo = msg == 0x143 || (msg >= 0x148 && msg <= 0x14d && msg != 0x14b) || msg == 0x158;
    if (msg == 0xc || msg == 0xe || msg == 0xc2 || combo)
        return wxe_call(0x12b, hwnd, msg, w, l);
    uintptr_t result;
    if (msg == 0xc4 && wxe_edit_line_message(hwnd, msg, w, l, 0, &result)) return (int)result;
    return wxe_control_w(hwnd, msg, w, l);
}
// A dialog procedure answers with TRUE and leaves the result in DWL_MSGRESULT,
// except for these messages. The default handling follows FALSE.
static int dialog_answers(u32 msg) {
    return msg == 0x2e || msg == 0x2f || msg == 0x37 || msg == 0x39 || msg == 0x110 || (msg >= 0x132 && msg <= 0x138);
}
u32 __stdcall SetWindowLongW(u32, int, u32);
int wxe_local_send(u32 hwnd, u32 msg, u32 w, u32 l, int wide) {
    if (msg == 0x7f || msg == 0x80) {
        const Session *s = dialog_for(hwnd);
        if (s && !s->parent) return icon_message(hwnd, msg, w, l);
    }
    DialogProc proc = window_proc(hwnd);
    if (proc == forward && msg < 0x400) {
        SetWindowLongW(hwnd, 0, 0);
        int answer = forward(hwnd, msg, w, l);
        if (answer) return dialog_answers(msg) ? answer : (int)GetWindowLongW(hwnd, 0);
    }
    if (proc && (proc != forward || msg >= 0x400))
        return (wide ? proc : (DialogProc)PTR(wxe_ansi_proc(U(proc))))(hwnd, msg, w, l);
    return (wide ? wxe_control_w : wxe_control_a)(hwnd, msg, w, l);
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
extern int wxe_end_task_dialog(uintptr_t, int);
int WIN(EndDialog, 8) EndDialog(u32 hwnd, int result) {
    Session *s = dialog_for(hwnd);
    if (!s && wxe_end_task_dialog(hwnd, result)) return 1;
    if (!s || s->parent || s->done) {
        SetLastError(1400);
        return 0;
    }
    s->result = result;
    s->done = 1;
    // EndDialog can run during a synchronous send inside GetMessage.
    // Wake the modal loop even if no posted messages are pending.
    extern int __stdcall PostMessageW(u32, u32, u32, u32);
    if (!is_kept(s))
        PostMessageW(hwnd, 0, 0, 0);
    return 1;
}

int __stdcall GetMessageW(u32 *, u32, u32, u32);
int __stdcall TranslateMessage(const u32 *);
int __stdcall DispatchMessageW(const u32 *);
void __stdcall PostQuitMessage(int);

// Hardware Alt chords are resolved in wxeui. Windows clients may also
// feed WM_SYSCHAR directly into the dialog message loop.
static int push_mnemonic(u32 window, u32 key) {
    if (key >= 'a' && key <= 'z') key -= 'a' - 'A';
    if (!((key >= 'A' && key <= 'Z') || (key >= '0' && key <= '9')))
        return 0;
    u32 child = GetWindow(window, 5); // GW_CHILD, then GW_HWNDNEXT
    for (unsigned i = 0; child && i < 128; ++i, child = GetWindow(child, 2)) {
        if (!(wxe_button_dialog_code(child) & 0x30) ||
            !IsWindowEnabled(child) || !IsWindowVisible(child))
            continue;
        u16 text[256];
        int n = GetWindowTextW(child, text, 256);
        for (int j = 0; j + 1 < n && j < 255; ++j) {
            if (text[j] != '&') continue;
            u16 c = text[++j]; // && encodes one literal ampersand
            if (c >= 'a' && c <= 'z') c -= 'a' - 'A';
            if (c != key) continue;
            u32 id = GetWindowLongW(child, -12) & 0xffff;
            tell(window, 0x111, id, child);
            return 1;
        }
    }
    return 0;
}

#include "dialog_arrows.h"

static int dialog_key(u32 window, const u32 *msg) {
    if (msg[1] == 0x106 && dialog_for(window))
        return push_mnemonic(window, msg[2]);
    if (msg[1] != 0x100)
        return 0;
    u32 key = msg[2], target = msg[0];
    if (key != 9 && key != 13 && key != 27 && (key < 0x25 || key > 0x28))
        return 0;
    Session *s = dialog_for(window);
    if (s && target == window && s->focus && wxe_dialog_target(window, s->focus))
        target = s->focus;
    if ((key == 9 || key >= 0x25) && target == window) {
        u32 focus = GetFocus();
        if (focus && wxe_dialog_target(window, focus)) target = focus;
    }
    DialogProc proc = window_proc(target);
    int code = proc && proc != forward ? proc(target, 0x87, key, U(msg)) :
               wxe_button_dialog_code(target); // WM_GETDLGCODE
    if (key >= 0x25) return radio_arrow(window, target, key, code);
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
    // A focused push button handles Enter even if another button is
    // the dialog default. A checkbox or an edit keeps the default action.
    int focused = key == 13 && (code & 0x30) && GetParent(target) == window;
    if (focused) {
        id = GetWindowLongW(target, -12) & 0xffff; // GWL_ID
    } else if (key == 13) {
        id = s ? s->default_id : 0;
        if (!s) {
            u32 def = SendMessageW(window, 0x400, 0, 0); // DM_GETDEFID
            if ((def >> 16) == 0x534b)
                id = def & 0xffff;
        }
        if (!id)
            id = 1;
    }
    u32 button = focused ? target : GetDlgItem(window, id);
    if (button && !IsWindowEnabled(button))
        return 1;
    if (!button && !s)
        return 0;
    // Default buttons dispatch WM_COMMAND. The procedure can advance
    // a wizard page without ending its modal session.
    if (s)
        tell(window, 0x111, id, button);
    else
        SendMessageW(window, 0x111, id, button);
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

// The first show follows WM_INITDIALOG and tells the dialog its size and
// place. Programs arrange their controls then.
static void first_shown(Session *s, u32 window, u32 x, u32 y) {
    int r[4];
    if (s->done || !IsWindowVisible(window)) return;
    if (!s->parent) return wxe_first_shown(window);
    if (!WxeClientRect(window, r)) return;
    tell(window, 5, 0, (u16)r[2] | (u32)(u16)r[3] << 16);
    if (!s->done) tell(window, 3, 0, (u16)x | (u32)(u16)y << 16);
}

u32 __stdcall CreateFontW(int, int, int, int, int, u32, u32, u32, u32, u32, u32, u32, u32, const u16 *);

u32 __stdcall CreateCompatibleDC(u32);
u32 __stdcall SelectObject(u32, u32);
int __stdcall GetTextExtentPoint32W(u32, const u16 *, int, int *);
int __stdcall DeleteDC(u32);

static int face_is(const u16 *face, const u16 *lower) {
    while (*lower && (*face | 32) == *lower) { ++face; ++lower; }
    return !*face && !*lower;
}

static void measure_units(u32 font, int *ux, int *uy) {
    static const u16 alphabet[] = L"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    u32 dc = CreateCompatibleDC(0);
    if (!dc) return;
    int size[2];
    if (SelectObject(dc, font) && GetTextExtentPoint32W(dc, alphabet, 52, size) &&
        size[0] >= 26 && size[1] > 0) {
        // Horizontal units are quarters of the rounded alphabet average.
        // Session stores both axes in eighths.
        *ux = 2 * ((size[0] / 26 + 1) / 2);
        *uy = size[1];
    }
    DeleteDC(dc);
}

static int modal(Template *t, Session *s, u32 instance, u32 param) {
    int dpi = GetDpiForSystem();
    if (!dpi) dpi = 96;
    // Keep eighths on both axes. Legacy MS Sans Serif at 8 pt has a
    // 6 x 13 dialog base, unlike the default 8 x 16 fixed-width face.
    int ux = MulDiv(t->font * 2, dpi, 96), uy = ux;
    if (t->frame.style & 0x40) {
        s->font = CreateFontW(-MulDiv(t->font, dpi, 72), 0, 0, 0, t->weight, t->italic,
                              0, 0, t->charset, 0, 0, 0, 0, t->face ? t->face : L"MS Shell Dlg");
        if (!s->font) return -1;
        // Preserve the two legacy 8 pt raster layouts when GDI substitutes
        // an outline font for the requested face.
        const u16 *face = t->face ? t->face : L"MS Shell Dlg";
        if (t->font == 8 && face_is(face, L"ms sans serif")) {
            ux = 2 * MulDiv(6, dpi, 96);
            uy = MulDiv(13, dpi, 96);
        } else if (t->font != 8 || !face_is(face, L"ms shell dlg")) {
            measure_units(s->font, &ux, &uy);
        }
    }
    s->unit_x = ux;
    s->unit_y = uy;
    Item *f = &t->frame;
    int width = MulDiv(f->w, ux, 8), height = MulDiv(f->h, uy, 8);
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
    u32 x = s->parent ? MulDiv(f->x, ux, 8) : 0x80000000u;
    u32 y = s->parent ? MulDiv(f->y, uy, 8) : 0x80000000u;
    u32 parent = s->parent ? s->parent : s->owner;
    // The template describes the client area, a window is created by its outer size.
    if ((f->style & 0x40c00000u) == 0x00c00000u) {
        int r[4] = {0, 0, width, height};
        if (AdjustWindowRectEx(r, f->style, 0, f->extended)) {
            width = r[2] - r[0];
            height = r[3] - r[1];
        }
    }
    int left, top;
    if (dialog_center(f->style, width, height, &left, &top)) x = (u32)left, y = (u32)top;
    u32 window = wxe_call12(0x112, f->extended, class_atom, U(f->title), f->style, x, y,
                            width, height, parent, 0, instance, 0);
    if (!window)
        return -1;
    s->hwnd = window;
    WindowInfo binding = {U(forward), instance, parent, 0, f->style, f->extended, U(s->proc), 0, 0, 0, L"#32770"};
    if (!bind_window(window, binding))
        return -1;
    bind_class_icon(window, 0);
    const u32 info[12] = {param, instance, 0, parent, height, width, y, x, f->style, U(f->title), U(L"#32770"), f->extended};
    if (wxe_creation_refused(window, info)) return -1;
    // Only a replaced procedure can hear of the creation. The dialog
    // procedure starts with WM_INITDIALOG.
    DialogProc entry = window_proc(window);
    if (entry != forward) {
        if (!entry) return -1;
        entry(window, 0x81, 0, U(info));
        if (!(entry = window_proc(window)) || entry(window, 1, 0, U(info)) == -1) return -1;
    }
    if (s->font) wxe_bind_font(window, s->font);
    u32 focus = 0, def = 0, custom[128], ncustom = 0;
    for (u32 j = 0; j < t->count; j++) {
        Item *i = &t->items[j];
        int width = MulDiv(i->w, ux, 8), height = MulDiv(i->h, uy, 8);
        if (i->image_id && (i->style & 31) == 3 && !(i->style & 0x40)) // SS_REALSIZECONTROL
            width = height = 32;
        u32 child = create_window(1, i->extended, U(i->class_name), U(i->title), i->style | 0x40000000,
                                  MulDiv(i->x, ux, 8), MulDiv(i->y, uy, 8), width, height,
                                  window, i->id, instance, 0);
        if (!child)
            return -1;
        if (s->font) {
            // As on Win64, native widgets keep their desktop rendering.
            if (window_proc(child)) custom[ncustom++] = child;
            else wxe_bind_font(child, s->font);
        }
        if (i->image_id && (i->style & 31) == 3)
            wxe_static_icon(child, instance, i->image_id);
        else if (i->image_id) {
            u32 bitmap = LoadBitmapW(instance, (const u16 *)i->image_id);
            if (bitmap && !wxe_image_message(child, 0x172, bitmap, 1, 0))
                wxe_delete_bitmap(bitmap);
        }
        if ((i->style & 0x18010000) == 0x10010000 && !focus)
            focus = child;
        if ((i->style & 15) == 1 && (i->class_name[0] == 'B' || i->class_name[0] == 'b'))
            def = i->id;
    }
    s->default_id = def;
    if (!s->parent) {
        s->below = active;
        active = s;
    }
    // A custom control can close the dialog synchronously in WM_SETFONT.
    // Dispatch only once dialog_for can find this session.
    for (u32 j = 0; j < ncustom; ++j) {
        if (GetParent(custom[j]) == window) SendMessageW(custom[j], 0x30, s->font, 0);
        if (!s->hwnd || s->done) return is_kept(s) ? -1 : s->result;
    }
    if (tell(window, 0x110, focus, param) && focus && !s->done)
        SetFocus(focus);
    if (is_kept(s)) {
        first_shown(s, window, x, y);
        return s->hwnd == window ? (int)window : -1;
    }
    // DialogBox displays the initialized modal window even when the
    // resource omits WS_VISIBLE. A modeless dialog keeps its template style.
    if (!s->done && !IsWindowVisible(window))
        ShowWindow(window, 5);
    first_shown(s, window, x, y);
    while (!s->done) {
        // UpdateWindow may already have staged input in the thread queue.
        u32 msg[7];
        int rc = GetMessageW(msg, 0, 0, 0);
        if (rc < 0) return -1;
        if (!rc) {
            PostQuitMessage((int)msg[2]); // also ends the loops outside
            return s->done ? s->result : 2;
        }
        if (s->done && msg[0] == window) break;
        // The other windows of the thread keep working behind the dialog.
        if (msg[0] != window && !wxe_dialog_target(window, msg[0])) {
            TranslateMessage(msg);
            DispatchMessageW(msg);
            continue;
        }
        u32 event = (u32)msg[1], w = (u32)msg[2], l = (u32)msg[3];
        if (dialog_key(window, msg))
            continue;
        u32 dest = event == 0x111 && l ? GetParent(l) : msg[0];
        Session *page = dialog_for(dest);
        if (page && page->parent) {
            tell(dest, event, w, l);
            continue;
        }
        // Windows inside the dialog have procedures of their own.
        if (dest != window && window_proc(dest)) {
            TranslateMessage(msg);
            DispatchMessageW(msg);
            continue;
        }
        DialogProc current = window_proc(window);
        int handled = current ? current(window, event, w, l) : 0;
        if (event == 15 && !s->done)
            wxe_draw_controls(window, 0);
        if (!handled && !s->done) {
            if (event == 0x10) {
                if (!tell(window, 0x111, 2, GetDlgItem(window, 2)) && !s->done)
                    EndDialog(window, 2);
            }
        }
    }
    return s->result;
}

unsigned wxe_end_tree(uintptr_t, uintptr_t *);
void wxe_end_done(const uintptr_t *, unsigned);
void wxe_end_messages(const uintptr_t *, unsigned, unsigned);
int wxe_end_early(uintptr_t);

static void close_session(Session *s);
// The dialogs that belong to a window end with it.
static void close_owned(u32 window) {
    for (unsigned i = 0; i < KEPT; ++i)
        if (kept[i].hwnd && !kept[i].closing && (kept[i].parent == window || kept[i].owner == window))
            close_session(&kept[i]);
}
static void close_session(Session *s) {
    uintptr_t tree[256];
    unsigned windows = 0;
    if (s->hwnd && dialog_for(s->hwnd) == s) {
        s->done = s->closing = 1;
        close_owned(s->hwnd);
        windows = wxe_end_tree(s->hwnd, tree);
        tell(s->hwnd, 2, 0, 0);
        wxe_end_messages(tree, windows, 1);
        tell(s->hwnd, 0x82, 0, 0);
        forget_session(s);
    }
    if (s->hwnd) {
        unbind_window(s->hwnd);
        wxe_call(0x119, s->hwnd, 0, 0, 0);
        wxe_end_done(tree, windows);
        s->hwnd = 0;
    }
    // Window teardown releases the selected fonts before their owner.
    if (s->font) {
        wxe_release_dialog_font(s->font);
        s->font = 0;
    }
    // open_template still looks at a dialog that ends while it opens.
    if (!s->opening) __atomic_store_n(&s->taken, 0, __ATOMIC_RELEASE);
}

int wxe_own_window(u32);
u32 __stdcall VirtualQuery(const void *, u32 *, u32);

static int open_template(u32 instance, const u16 *key, u32 parent, DialogProc proc,
                         u32 param, int blocking, int indirect) {
    if (!key || !proc) {
        SetLastError(87);
        return -1;
    }
    if (parent == GetDesktopWindow()) parent = 0;
    if (parent && !wxe_own_window(parent)) {
        SetLastError(1400);
        return -1;
    }
    if (blocking && parent) parent = GetAncestor(parent, 2); // GA_ROOT owns it
    u32 len = 0;
    u32 ptr = U(key);
    if (indirect) {
        // DLGTEMPLATE strings are UTF-16 for both A and W. Bound the reader
        // by the readable mapping and, for heap blocks, the allocation.
        u32 region[7];
        if (VirtualQuery(key, region, sizeof region) != sizeof region ||
            region[4] != 0x1000 || !(region[5] & 0xee) || (region[5] & 0x100) ||
            ptr < region[0] || ptr - region[0] >= region[3]) {
            SetLastError(87);
            return -1;
        }
        len = region[3] - (ptr - region[0]);
        u32 bytes = wxe_heap_size(PTR(ptr)); // preserves LastError
        if (bytes && bytes < len) len = bytes;
        if (len > 1024 * 1024) len = 1024 * 1024;
    } else {
        ptr = wxe_call(0x2a2, instance, 5, U(key), U(&len));
        if (!ptr || len > 1024 * 1024 || len > UINT32_MAX - ptr) {
            SetLastError(1814);
            return -1;
        }
    }
    Template *t = malloc(sizeof *t);
    if (!t) {
        SetLastError(8);
        return -1;
    }
    Reader r = {PTR(ptr), len, 0};
    if (!parse(r, t) || *t->frame.class_name) {
        free(t);
        SetLastError(13);
        return -1;
    }
    // Owned popups have their own surface. Only WS_CHILD pages live on
    // the parent dialog's surface and use coordinates relative to it.
    u32 owner = 0;
    if (blocking) t->frame.style &= ~0x40000000u; // never a page
    if (parent && !(t->frame.style & 0x40000000)) {
        owner = parent;
        parent = 0;
    }
    if (parent && !dialog_for(parent)) {
        free(t);
        SetLastError(50);
        return -1;
    }
    Session local, *session = blocking ? &local : keep_session();
    if (!session) {
        free(t);
        SetLastError(8);
        return -1;
    }
    *session = (Session){.taken = 1, .opening = 1, .result = -1, .proc = proc, .parent = parent, .owner = owner};
    int locked = blocking && owner && IsWindowEnabled(owner);
    if (locked) EnableWindow(owner, 0);
    int result = modal(t, session, instance, param);
    session->opening = 0;
    // Before the dialog goes, or the desktop activates another program.
    if (locked && wxe_own_window(owner)) EnableWindow(owner, 1);
    if (blocking || result == -1 || session->done)
        close_session(session);
    if (locked && wxe_own_window(owner)) SetForegroundWindow(owner);
    free(t);
    return result;
}

static int open_dialog(u32 instance, const u16 *key, u32 parent, DialogProc proc, u32 param, int blocking) {
    return open_template(instance, key, parent, proc, param, blocking, 0);
}

u32 WIN(CreateDialogIndirectParamW, 20)
CreateDialogIndirectParamW(u32 instance, const u16 *data, u32 parent, DialogProc proc, u32 param) {
    int result = open_template(instance, data, parent, proc, param, 0, 1);
    return result == -1 ? 0 : (u32)result;
}

int WIN(DialogBoxIndirectParamW, 20)
DialogBoxIndirectParamW(u32 instance, const u16 *data, u32 parent, DialogProc proc, u32 param) {
    return open_template(instance, data, parent, proc, param, 1, 1);
}

u32 WIN(CreateDialogIndirectParamA, 20)
CreateDialogIndirectParamA(u32 instance, const u16 *data, u32 parent, DialogProc proc, u32 param) {
    return CreateDialogIndirectParamW(instance, data, parent, proc, param);
}

int WIN(DialogBoxIndirectParamA, 20)
DialogBoxIndirectParamA(u32 instance, const u16 *data, u32 parent, DialogProc proc, u32 param) {
    return DialogBoxIndirectParamW(instance, data, parent, proc, param);
}

int WIN(DialogBoxParamW, 20)
    DialogBoxParamW(u32 instance, const u16 *key, u32 parent, DialogProc proc, u32 param) {
    return open_dialog(instance, key, parent, proc, param, 1);
}
u32 WIN(CreateDialogParamW, 20)
    CreateDialogParamW(u32 instance, const u16 *key, u32 parent, DialogProc proc, u32 param) {
    int result = open_dialog(instance, key, parent, proc, param, 0);
    return result == -1 ? 0 : (u32)result;
}

// Dialog templates use UTF-16 for both entry points. Preserve integer IDs.
static int open_dialog_a(u32 instance, const char *key, u32 parent, DialogProc proc,
                         u32 param, int blocking) {
    u16 name[256];
    const u16 *wide = (const u16 *)key;
    if (U(key) > 0xffff) {
        if (!MultiByteToWideChar(0, 0, key, -1, name, 256)) return -1;
        wide = name;
    }
    return open_dialog(instance, wide, parent, proc, param, blocking);
}

int WIN(DialogBoxParamA, 20)
DialogBoxParamA(u32 instance, const char *key, u32 parent, DialogProc proc, u32 param) {
    return open_dialog_a(instance, key, parent, proc, param, 1);
}

u32 WIN(CreateDialogParamA, 20)
CreateDialogParamA(u32 instance, const char *key, u32 parent, DialogProc proc, u32 param) {
    int result = open_dialog_a(instance, key, parent, proc, param, 0);
    return result == -1 ? 0 : (u32)result;
}

int __stdcall SendMessageA(u32, u32, u32, u32);
int WIN(SendDlgItemMessageA, 20) SendDlgItemMessageA(u32 hwnd, int id, u32 msg, u32 w, u32 l) {
    u32 child = GetDlgItem(hwnd, id);
    return child ? SendMessageA(child, msg, w, l) : 0;
}

int WIN(DestroyWindow, 4) DestroyWindow(u32 hwnd) {
    if (!hwnd) { SetLastError(1400); return 0; }
    if (wxe_departing(hwnd)) return wxe_end_early(hwnd); // from a WM_DESTROY of this tree
    Session *s = dialog_for(hwnd);
    if (s && is_kept(s)) {
        if (s->closing || wxe_destruction_refused(hwnd)) return 0;
        close_session(s); // also after EndDialog
        return 1;
    }
    if (s) return 0; // DialogBox destroys its own window
    if (wxe_destruction_refused(hwnd)) return 0;
    close_owned(hwnd);
    uintptr_t tree[256];
    int control = wxe_builtin_name(hwnd) != NULL; // the kernel tells only registered classes
    unsigned windows = wxe_end_tree(hwnd, tree);
    u32 result = wxe_call(0x119, hwnd, 0, 0, 0);
    if (result) {
        // A native control without a procedure of the program hears nothing.
        unsigned first = result > 65535 || control ? 0 : 1;
        wxe_end_messages(tree, windows, first);
        if (first || !windows) unbind_window(hwnd); // else released with its last message
    }
    wxe_end_done(tree, windows);
    return result != 0;
}
int WIN(DispatchMessageW, 4) DispatchMessageW(const u32 *msg) {
    if (!msg)
        return 0;
    if (msg[1] == 0x113 && msg[3]) {
        typedef void (__stdcall *TimerProc)(u32, u32, u32, u32);
        ((TimerProc)(uintptr_t)msg[3])(msg[0], msg[1], msg[2], msg[4]);
        return 0;
    }
    DialogProc proc = window_proc(msg[0]);
    int result = proc ? proc(msg[0], msg[1], msg[2], msg[3]) : 0;
    if (proc && msg[1] == 15)
        wxe_draw_controls(msg[0], 0);
    return result;
}
int WIN(TranslateMessage, 4) TranslateMessage(const u32 *msg) {
    if (!msg || (msg[1] != 0x100 && msg[1] != 0x104))
        return 0;
    uint64_t wide[6] = {msg[0], msg[1], msg[2], msg[3], 0, 0};
    if (wxe_call(0x12e, U(wide), 0, 0, 0)) return 1;
    // key_target.h passed the key on to a field. Its character is waiting under
    // the address of the top-level window.
    const u32 root = (u32)GetAncestor(msg[0], 2); // GA_ROOT
    if (!root || root == msg[0]) return 0;
    wide[0] = root;
    return wxe_call(0x12e, U(wide), 0, 0, 0);
}

int WIN(GetMessageA, 16) GetMessageA(u32 *out, u32 hwnd, u32 low, u32 high) {
    return GetMessageW(out, hwnd, low, high);
}
int WIN(DispatchMessageA, 4) DispatchMessageA(const u32 *msg) { return DispatchMessageW(msg); }

// WXE's UI bridge pre-registers the progress, bar and extended combo
// classes at startup. InitCommonControls requests the legacy set without
// a result. The Ex variant must report unsupported class groups.
#include "property_sheet.h"

void WIN(InitCommonControls, 0) InitCommonControls(void) {}
int WIN(InitCommonControlsEx, 4) InitCommonControlsEx(const u32 *request) {
    if (!request || request[0] != 8) {
        SetLastError(87);
        return 0;
    }
    if (request[1] & ~(255u | 512u | 1024u | 16384u)) { // The other classes are registered once their name appears.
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
int WIN(AddClipboardFormatListener, 4) AddClipboardFormatListener(u32 hwnd) {
    return wxe_call(0x172, hwnd, 0, 0, 0);
}
int WIN(RemoveClipboardFormatListener, 4) RemoveClipboardFormatListener(u32 hwnd) {
    return wxe_call(0x173, hwnd, 0, 0, 0);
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
