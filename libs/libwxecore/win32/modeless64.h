// SPDX-License-Identifier: MIT
// Modeless dialogs use a registered guest class. DWLP_MSGRESULT,
// DWLP_DLGPROC and DWLP_USER are the first three pointer-sized slots.
#include "dialog_template.h"
DISPATCH_IMPORT uintptr_t WxeFindResource(uintptr_t, uintptr_t, uintptr_t, u32 *);
DISPATCH_IMPORT size_t WxeHeapSize(const void *);
DISPATCH_IMPORT size_t VirtualQuery(const void *, void *, size_t);
DISPATCH_IMPORT u32 GetDpiForSystem(void);
DISPATCH_IMPORT int GetSystemMetrics(int);
u16 WIN(RegisterClassExW, 4) RegisterClassExW(const void *);

extern uintptr_t CreateFontIndirectW(const void *);
static uintptr_t dialog_font(uintptr_t h) {
    enter();
    Window64 *b = binding(h);
    uintptr_t font = b ? b->dialog_font : 0;
    leave();
    return font;
}
// `ends` receives what neither the program nor the dialog manager uses. Texts
// stay narrow on the way through DefDlgProcA.
static uintptr_t dialog_rest(uintptr_t h, u32 m, uintptr_t w, uintptr_t l, WindowProc64 ends) {
    WindowProc64 proc = (WindowProc64)GetWindowLongPtrW(h, 8);
    if (!proc)
        return m == 0x31 ? dialog_font(h) : ends(h, m, w, l);
    SetWindowLongPtrW(h, 0, 0);
    uintptr_t result = proc(h, m, w, l);
    if (m == 0x110 || m == 0x37 || m == 0x39 || m == 0x2e || m == 0x2f ||
        (m >= 0x132 && m <= 0x138))
        return result;
    if (!IsWindow(h))
        return 0;
    if (result)
        return GetWindowLongPtrW(h, 0);
    if (m == 0x31)
        return dialog_font(h);
    if (m == 0x14) { // the dialog may choose the brush with WM_CTLCOLORDLG
        uintptr_t brush = proc(h, 0x136, w, h);
        if (brush && fill_background(h, w, brush)) return 1;
    }
    if (m == 0x10) {
        enter();
        Window64 *b = binding(h);
        int modal = b && b->modal_state;
        leave();
        if (modal)
            return SendMessageW(h, 0x111, 2, GetDlgItem(h, 2));
    }
    if (m == 0x400)
        return GetWindowLongPtrW(h, 24); // DM_GETDEFID
    if (m == 0x401) {
        SetWindowLongPtrW(h, 24, 0x534b0000u | (w & 0xffff));
        return 1;
    }
    return ends(h, m, w, l);
}
static uintptr_t modeless_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    return dialog_rest(h, m, w, l, (WindowProc64)DefWindowProcW);
}

// Dialog classes supplied by the program call DefDlgProc from their
// WNDPROC. The DLGPROC in DWLP_DLGPROC receives the resulting messages.
uintptr_t WIN(DefDlgProcW, 16) DefDlgProcW(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    return modeless_proc(h, m, w, l);
}
uintptr_t WIN(DefDlgProcA, 16) DefDlgProcA(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    return dialog_rest(h, m, w, l, (WindowProc64)DefWindowProcA);
}

int AdjustWindowRectEx(int *, u32, int, u32);
static u16 dialog_atom(void) {
    static u16 atom;
    static u32 guard;
    while (__atomic_exchange_n(&guard, 1, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
    if (!atom) {
        uintptr_t wc[10] = {80, (uintptr_t)modeless_proc, 32ull << 32, 0, 0, 0, 16, 0,
                            (uintptr_t)L"WXE64Dialog", 0};
        atom = RegisterClassExW(wc);
    }
    __atomic_store_n(&guard, 0, __ATOMIC_RELEASE);
    return atom;
}

#include "dialog_center.h"
static int dialog_pixel(int value, int unit) {
    int64_t scaled = ((int64_t)value * unit + (value < 0 ? -4 : 4)) / 8;
    return scaled < INT32_MIN || scaled > INT32_MAX ? -1 : (int)scaled;
}
static int font_unit(u32 points) {
    int dpi = GetDpiForSystem();
    return ((int)points * 2 * (dpi ? dpi : 96) + 48) / 96;
}
static Template *read_template(Reader data) {
    if (!data.p) return fail(87), NULL;
    Template *t = malloc(sizeof *t);
    if (!t) return fail(8), NULL;
    if (parse(data, t)) return t;
    free(t);
    return fail(1812), NULL;
}
static uintptr_t create_dialog_font(const Template *t) {
    struct { int height, rest[3], weight; u8 kind[8]; u16 face[32]; } font = {
        .height = -(font_unit(t->font) * 2 / 3), .weight = 400, .kind = {0, 0, 0, 1}};
    static const u16 fallback[] = L"MS Shell Dlg";
    const u16 *face = t->face && *t->face ? t->face : fallback;
    for (unsigned i = 0; i < 31 && face[i]; ++i) font.face[i] = face[i];
    return CreateFontIndirectW(&font);
}
// Native controls keep the size of the desktop font and only report the
// font of the dialog. Classes of the program receive WM_SETFONT.
static void share_dialog_font(uintptr_t child, uintptr_t font) {
    enter();
    Window64 *b = binding(child);
    int native = b && !b->proc;
    if (native) b->font = font;
    leave();
    if (!native) SendMessageW(child, 0x30, font, 0);
}
uintptr_t LoadMenuW(uintptr_t, const u16 *);
void wxe_discard_root_menu(uintptr_t);

// A creation callback may have transferred the menu to another window
// before rejecting WM_NCCREATE. Leave the new owner in charge of it.
static void discard_dialog_menu(uintptr_t menu) {
    enter();
    for (unsigned i = 0; i < WINDOWS; ++i) {
        Window64 *b = &bindings[i];
        if (b->h && !child_parent(b) && b->id == menu) {
            leave();
            return;
        }
    }
    wxe_discard_root_menu(menu);
    leave();
}

// Takes over the template.
static uintptr_t build_dialog(uintptr_t instance, Template *t, uintptr_t parent,
                              WindowProc64 proc, uintptr_t param, int modal) {
    Item *f = &t->frame;
    int unit = font_unit(t->font);
    int width = dialog_pixel(f->w, unit), height = dialog_pixel(f->h, unit);
    // Programs create empty child dialogs to measure dialog units.
    int least = f->style & 0x40000000 ? 0 : 1;
    if (width < least) width = least;
    if (height < least) height = least;
    if (width > 4096 || height > 4096) {
        free(t);
        return fail(87);
    }
    // A child window uses the menu slot for its identifier.
    uintptr_t menu = 0;
    if (t->menu && !(f->style & 0x40000000u)) {
        menu = LoadMenuW(instance, t->menu);
        if (!menu) {
            free(t);
            return 0;
        }
    }
    // The template describes the client area. Windows with a caption are
    // created by their outer size.
    if ((f->style & 0x40c00000u) == 0x00c00000u) {
        int r[4] = {0, 0, width, height};
        if (AdjustWindowRectEx(r, f->style, menu != 0, f->extended)) {
            width = r[2] - r[0];
            height = r[3] - r[1];
        }
    }
    int x = dialog_pixel(f->x, unit), y = dialog_pixel(f->y, unit);
    dialog_center(f->style, width, height, &x, &y);
    uintptr_t atom = *f->class_name ? (uintptr_t)f->class_name : dialog_atom();
    uintptr_t h = atom ? CreateWindowExW(f->extended, atom, f->title, f->style, x, y, width, height,
        parent, menu, instance, NULL) : 0;
    if (!h) {
        // Creation can fail before binding or after window teardown.
        u32 error = GetLastError();
        if (menu) discard_dialog_menu(menu);
        free(t);
        SetLastError(error);
        return 0;
    }
    if (*f->class_name) {
        enter();
        Window64 *frame = binding(h);
        int valid = frame && frame->size >= 32;
        leave();
        if (!valid) {
            DestroyWindow(h);
            free(t);
            return fail(87);
        }
    }
    uintptr_t font = f->style & 0x40 ? create_dialog_font(t) : 0, focus = 0;
    if (font) {
        enter();
        Window64 *frame = binding(h);
        if (frame) frame->dialog_font = font;
        leave();
        if (!frame) DeleteObject(font), font = 0;
    }
    for (u32 j = 0; j < t->count; ++j) {
        Item *i = t->items + j;
        int cw = dialog_pixel(i->w, unit), ch = dialog_pixel(i->h, unit);
        if ((i->style & 31) == 3 && (i->class_name[0] | 32) == 's') {
            if (!cw) cw = GetSystemMetrics(11);
            if (!ch) ch = GetSystemMetrics(12);
        }
        uintptr_t child = CreateWindowExW(i->extended, (uintptr_t)i->class_name, i->title,
            i->style | 0x40000000, dialog_pixel(i->x, unit), dialog_pixel(i->y, unit),
            cw, ch, h, i->id, instance, NULL);
        if (!child) {
            free(t);
            DestroyWindow(h);
            return 0;
        }
        if (font) share_dialog_font(child, font);
        if (i->image) load_static_image(child, instance, i->image, (i->style & 31) == 3);
        if (!focus && (i->style & 0x18010000) == 0x10010000)
            focus = child;
        if ((i->style & 15) == 1 && (i->class_name[0] == 'B' || i->class_name[0] == 'b'))
            SetWindowLongPtrW(h, 24, 0x534b0000u | (i->id & 0xffff));
    }
    free(t);
    enter();
    Window64 *b = binding(h);
    if (b) {
        b->dialog_unit = unit;
        b->modal_state = modal;
    }
    leave();
    SetWindowLongPtrW(h, 8, (uintptr_t)proc);
    if (font && proc) SendMessageW(h, 0x30, font, 0);
    if (SendMessageW(h, 0x110, focus, param) && focus && IsWindow(focus))
        SetFocus(focus);
    return IsWindow(h) ? h : 0;
}

static uintptr_t create_dialog(uintptr_t instance, Reader data, uintptr_t parent,
                               WindowProc64 proc, uintptr_t param, int modal) {
    Template *t = read_template(data);
    return t ? build_dialog(instance, t, parent, proc, param, modal) : 0;
}

uintptr_t WIN(CreateDialogParamW, 20)
CreateDialogParamW(uintptr_t instance, const u16 *key, uintptr_t parent, WindowProc64 proc, uintptr_t param) {
    u32 size = 0;
    const u8 *ptr = (const u8 *)WxeFindResource(instance, 5, (uintptr_t)key, &size);
    if (!ptr || size > 1024 * 1024)
        return fail(1814);
    return create_dialog(instance, (Reader){ptr, size, 0}, parent, proc, param, 0);
}

static Reader indirect_template(const u8 *ptr) {
    // The indirect API supplies no length. A private heap copy is bounded
    // by its allocation. A mapped image is bounded by the readable region.
    if (!ptr) return (Reader){0};
    size_t bytes = WxeHeapSize(ptr);
    if (bytes && bytes <= 1024 * 1024) return (Reader){ptr, (u32)bytes, 0};
    struct {
        uintptr_t base, allocation;
        u32 initial, reserved;
        size_t length;
        u32 state, protect, type, padding;
    } region;
    if (VirtualQuery(ptr, &region, sizeof region) != sizeof region ||
        region.state != 0x1000 || !(region.protect & 0xee) || (region.protect & 0x100) ||
        (uintptr_t)ptr - region.base >= region.length)
        return (Reader){0};
    bytes = region.length - ((uintptr_t)ptr - region.base);
    if (bytes > 1024 * 1024)
        bytes = 1024 * 1024;
    return (Reader){ptr, (u32)bytes, 0};
}
static uintptr_t create_indirect(uintptr_t instance, const u8 *ptr, uintptr_t parent,
                                 WindowProc64 proc, uintptr_t param, int modal) {
    return create_dialog(instance, indirect_template(ptr), parent, proc, param, modal);
}

uintptr_t WIN(CreateDialogIndirectParamW, 20)
CreateDialogIndirectParamW(uintptr_t instance, const u8 *ptr, uintptr_t parent,
                           WindowProc64 proc, uintptr_t param) {
    return create_indirect(instance, ptr, parent, proc, param, 0);
}

uintptr_t WIN(CreateDialogIndirectParamA, 20)
CreateDialogIndirectParamA(uintptr_t instance, const u8 *ptr, uintptr_t parent,
                           WindowProc64 proc, uintptr_t param) {
    return CreateDialogIndirectParamW(instance, ptr, parent, proc, param);
}

int WIN(ShowWindow, 8) ShowWindow(uintptr_t, int);
int WIN(PeekMessageW, 20) PeekMessageW(WinMessage *, uintptr_t, u32, u32, u32);
void WIN(PostQuitMessage, 4) PostQuitMessage(int);

extern int wxe_end_task_dialog(uintptr_t, int);
int WIN(EndDialog, 8) EndDialog(uintptr_t h, uintptr_t result) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    int live = b && b->modal_state == 1;
    if (live) {
        b->modal_result = result;
        b->modal_state = 2;
    }
    u32 tid = live && b->tid != me() ? b->tid : 0;
    leave();
    if (tid) news_tell(tid);
    return live || wxe_end_task_dialog(h, (int)result) ? 1 : fail(1400);
}

// Shows a modal dialog until EndDialog and destroys it.
static uintptr_t run_dialog(uintptr_t h) {
    uintptr_t result = UINTPTR_MAX;
    int shown = 0;
    while (h) {
        u32 seen = news_number();
        enter();
        Window64 *b = binding(h);
        int state = b ? b->modal_state : 0;
        if (state == 2) result = b->modal_result;
        leave();
        if (!state) break;
        if (state == 2) {
            DestroyWindow(h);
            break;
        }
        if (!shown) {
            ShowWindow(h, 5);
            shown = 1;
            continue;
        }
        // Peek also dispatches synchronous messages. Recheck EndDialog
        // before waiting, even when there is no queued message.
        WinMessage msg;
        if (!PeekMessageW(&msg, 0, 0, 0, 1)) {
            news_wait(seen, 0, NULL, loop_pause());
        } else if (msg.msg == 0x12) {
            DestroyWindow(h);
            PostQuitMessage((int)msg.w);
            break;
        } else if (!IsDialogMessageW(h, &msg)) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    return result;
}
static uintptr_t modal_dialog(uintptr_t instance, const u8 *ptr, u32 resource_size,
                              uintptr_t parent, WindowProc64 proc, uintptr_t param) {
    if (parent && !IsWindow(parent))
        return fail(1400);
    int restore = parent && IsWindowEnabled(parent);
    if (restore) EnableWindow(parent, 0);
    uintptr_t h = resource_size
        ? create_dialog(instance, (Reader){ptr, resource_size, 0}, parent, proc, param, 1)
        : create_indirect(instance, ptr, parent, proc, param, 1);
    uintptr_t result = run_dialog(h);
    if (restore && IsWindow(parent)) EnableWindow(parent, 1);
    return result;
}

uintptr_t WIN(DialogBoxIndirectParamW, 20)
DialogBoxIndirectParamW(uintptr_t instance, const u8 *ptr, uintptr_t parent,
                        WindowProc64 proc, uintptr_t param) {
    return modal_dialog(instance, ptr, 0, parent, proc, param);
}

uintptr_t WIN(DialogBoxIndirectParamA, 20)
DialogBoxIndirectParamA(uintptr_t instance, const u8 *ptr, uintptr_t parent,
                        WindowProc64 proc, uintptr_t param) {
    return DialogBoxIndirectParamW(instance, ptr, parent, proc, param);
}

uintptr_t WIN(DialogBoxParamW, 20)
DialogBoxParamW(uintptr_t instance, const u16 *key, uintptr_t parent,
                WindowProc64 proc, uintptr_t param) {
    u32 size = 0;
    const u8 *ptr = (const u8 *)WxeFindResource(instance, 5, (uintptr_t)key, &size);
    if (!ptr || !size || size > 1024 * 1024) {
        fail(1814);
        return UINTPTR_MAX;
    }
    return modal_dialog(instance, ptr, size, parent, proc, param);
}

int WIN(SetDlgItemTextW, 12) SetDlgItemTextW(uintptr_t dialog, int id, const u16 *text) {
    uintptr_t child = GetDlgItem(dialog, id);
    return child && SendMessageW(child, 0x0c, 0, (uintptr_t)text);
}

u32 WIN(GetDlgItemTextW, 16) GetDlgItemTextW(uintptr_t dialog, int id, u16 *out, int capacity) {
    if (!out || capacity <= 0) return fail(87);
    uintptr_t child = GetDlgItem(dialog, id);
    return child ? (u32)SendMessageW(child, 0x0d, (u32)capacity, (uintptr_t)out) : 0;
}

// Resource IDs are passed in the low word. Both A and W resources carry
// UTF-16 templates, so only a string resource name needs conversion.
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
static const u16 *dialog_key(const char *key, u16 *name) {
    if ((uintptr_t)key <= 0xffff)
        return (const u16 *)key;
    return MultiByteToWideChar(0, 0, key, -1, name, 256) ? name : NULL;
}

uintptr_t WIN(CreateDialogParamA, 20)
CreateDialogParamA(uintptr_t instance, const char *key, uintptr_t parent, WindowProc64 proc, uintptr_t param) {
    u16 name[256];
    const u16 *wide = dialog_key(key, name);
    if (key && !wide) return 0;
    return CreateDialogParamW(instance, wide, parent, proc, param);
}

uintptr_t WIN(DialogBoxParamA, 20)
DialogBoxParamA(uintptr_t instance, const char *key, uintptr_t parent, WindowProc64 proc, uintptr_t param) {
    u16 name[256];
    const u16 *wide = dialog_key(key, name);
    if (key && !wide) return UINTPTR_MAX;
    return DialogBoxParamW(instance, wide, parent, proc, param);
}

uintptr_t WIN(SendDlgItemMessageA, 20)
SendDlgItemMessageA(uintptr_t dialog, int id, u32 message, uintptr_t w, uintptr_t l) {
    uintptr_t child = GetDlgItem(dialog, id);
    return child ? SendMessageA(child, message, w, l) : 0;
}

int WIN(SetDlgItemTextA, 12) SetDlgItemTextA(uintptr_t dialog, int id, const char *text) {
    return SendDlgItemMessageA(dialog, id, 0x0c, 0, (uintptr_t)text) != 0;
}

u32 WIN(GetDlgItemTextA, 16) GetDlgItemTextA(uintptr_t dialog, int id, char *out, int capacity) {
    if (!out || capacity <= 0) return fail(87);
    return (u32)SendDlgItemMessageA(dialog, id, 0x0d, (u32)capacity, (uintptr_t)out);
}

int WIN(MapDialogRect, 8) MapDialogRect(uintptr_t dialog, int *rect) {
    if (!rect) return fail(87);
    enter();
    Window64 *b = binding(dialog);
    int unit = b ? b->dialog_unit : 0;
    leave();
    if (!unit) return fail(1400);
    for (unsigned i = 0; i < 4; ++i)
        rect[i] = dialog_pixel(rect[i], unit);
    return 1;
}
