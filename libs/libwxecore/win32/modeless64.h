// SPDX-License-Identifier: MIT
// Modeless dialogs use a registered guest class. DWLP_MSGRESULT,
// DWLP_DLGPROC and DWLP_USER are the first three pointer-sized slots.
#include "dialog_template.h"
DISPATCH_IMPORT uintptr_t WxeFindResource(uintptr_t, uintptr_t, uintptr_t, u32 *);
DISPATCH_IMPORT size_t WxeHeapSize(const void *);
DISPATCH_IMPORT size_t VirtualQuery(const void *, void *, size_t);
DISPATCH_IMPORT u32 GetDpiForSystem(void);
u16 WIN(RegisterClassExW, 4) RegisterClassExW(const void *);

static uintptr_t modeless_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    WindowProc64 proc = (WindowProc64)GetWindowLongPtrW(h, 8);
    if (!proc)
        return DefWindowProcW(h, m, w, l);
    SetWindowLongPtrW(h, 0, 0);
    uintptr_t result = proc(h, m, w, l);
    if (m == 0x110 || m == 0x37 || m == 0x39 || m == 0x2e || m == 0x2f ||
        (m >= 0x132 && m <= 0x138))
        return result;
    if (!IsWindow(h))
        return 0;
    if (result)
        return GetWindowLongPtrW(h, 0);
    if (m == 0x400)
        return GetWindowLongPtrW(h, 24); // DM_GETDEFID
    if (m == 0x401) {
        SetWindowLongPtrW(h, 24, 0x534b0000u | (w & 0xffff));
        return 1;
    }
    return DefWindowProcW(h, m, w, l);
}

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

static int dialog_pixel(int value, int unit) {
    return (value * unit + (value < 0 ? -4 : 4)) / 8;
}
static uintptr_t create_modeless(uintptr_t instance, Reader data, uintptr_t parent,
                                 WindowProc64 proc, uintptr_t param) {
    if (!proc || !data.p)
        return fail(87);
    Template *t = malloc(sizeof *t);
    if (!t)
        return fail(8);
    if (!parse(data, t)) {
        free(t);
        return fail(1812);
    }
    Item *f = &t->frame;
    int dpi = GetDpiForSystem();
    int unit = (t->font * 2 * (dpi ? dpi : 96) + 48) / 96;
    int width = dialog_pixel(f->w, unit), height = dialog_pixel(f->h, unit);
    if (width < 1 || height < 1 || width > 4096 || height > 4096) {
        free(t);
        return fail(87);
    }
    u16 atom = dialog_atom();
    uintptr_t h = atom ? CreateWindowExW(f->extended, atom, f->title, f->style,
        dialog_pixel(f->x, unit), dialog_pixel(f->y, unit), width, height,
        parent, 0, instance, NULL) : 0;
    if (!h) {
        free(t);
        return 0;
    }
    uintptr_t focus = 0;
    for (u32 j = 0; j < t->count; ++j) {
        Item *i = t->items + j;
        uintptr_t child = CreateWindowExW(i->extended, (uintptr_t)i->class_name, i->title,
            i->style | 0x40000000, dialog_pixel(i->x, unit), dialog_pixel(i->y, unit),
            dialog_pixel(i->w, unit), dialog_pixel(i->h, unit), h, i->id, instance, NULL);
        if (!child) {
            free(t);
            DestroyWindow(h);
            return 0;
        }
        if (!focus && (i->style & 0x18010000) == 0x10010000)
            focus = child;
        if ((i->style & 15) == 1 && (i->class_name[0] == 'B' || i->class_name[0] == 'b'))
            SetWindowLongPtrW(h, 24, 0x534b0000u | (i->id & 0xffff));
    }
    free(t);
    SetWindowLongPtrW(h, 8, (uintptr_t)proc);
    if (SendMessageW(h, 0x110, focus, param) && focus && IsWindow(focus))
        SetFocus(focus);
    return IsWindow(h) ? h : 0;
}

uintptr_t WIN(CreateDialogParamW, 20)
CreateDialogParamW(uintptr_t instance, const u16 *key, uintptr_t parent, WindowProc64 proc, uintptr_t param) {
    u32 size = 0;
    const u8 *ptr = (const u8 *)WxeFindResource(instance, 5, (uintptr_t)key, &size);
    if (!ptr || size > 1024 * 1024)
        return fail(1814);
    return create_modeless(instance, (Reader){ptr, size, 0}, parent, proc, param);
}

uintptr_t WIN(CreateDialogIndirectParamW, 20)
CreateDialogIndirectParamW(uintptr_t instance, const u8 *ptr, uintptr_t parent,
                            WindowProc64 proc, uintptr_t param) {
    // The indirect API supplies no length. A private heap copy is bounded
    // by its allocation. A mapped image is bounded by the readable region.
    if (!ptr)
        return fail(87);
    size_t bytes = WxeHeapSize(ptr);
    if (bytes && bytes <= 1024 * 1024)
        return create_modeless(instance, (Reader){ptr, (u32)bytes, 0}, parent, proc, param);
    struct {
        uintptr_t base, allocation;
        u32 initial, reserved;
        size_t length;
        u32 state, protect, type, padding;
    } region;
    if (VirtualQuery(ptr, &region, sizeof region) != sizeof region ||
        region.state != 0x1000 || !(region.protect & 0xee) || (region.protect & 0x100) ||
        (uintptr_t)ptr - region.base >= region.length)
        return fail(87);
    bytes = region.length - ((uintptr_t)ptr - region.base);
    if (bytes > 1024 * 1024)
        bytes = 1024 * 1024;
    return create_modeless(instance, (Reader){ptr, (u32)bytes, 0}, parent, proc, param);
}
