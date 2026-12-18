// SPDX-License-Identifier: MIT
// Win64 class metadata stays in the PE process. Each instance enters
// wxe_class_proc so it can acquire its own WNDPROC and window bytes.
#include "dispatcher.h"

typedef uintptr_t Handle;
typedef struct {
    u32 size, style;
    Handle proc;
    int class_extra, window_extra;
    Handle instance, icon, cursor, background, menu, name, small_icon;
} Extended;
_Static_assert(sizeof(Extended) == 80 && offsetof(Extended, name) == 64, "WNDCLASSEXW");

DISPATCH_IMPORT u16 WxeRegisterClassA(const Extended *);
DISPATCH_IMPORT u16 WxeRegisterClassW(const Extended *);
DISPATCH_IMPORT u16 WxeLookupClassW(const u16 *);
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT u32 WxeWindowClassAtom(Handle, int);
extern Handle wxe_class_proc(Handle, u32, Handle, Handle);

enum { FIRST_ATOM = 0xc000, COUNT = 128 };
typedef struct {
    Extended wc;
    u16 name[256], menu[256];
} Class;
static Class classes[COUNT];
static u32 busy;

static void lock(void) {
    while (__atomic_exchange_n(&busy, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void unlock(void) {
    __atomic_store_n(&busy, 0, __ATOMIC_RELEASE);
}

// Class names and menu resource names may originate in a temporary
// registration buffer. Store stable UTF-16 copies in the class slot.
static int copy_name(u16 *to, Handle value, int wide) {
    if (!wide)
        return MultiByteToWideChar(0, 0, (const char *)value, -1, to, 256) > 0;
    const u16 *from = (const u16 *)value;
    for (unsigned i = 0; i < 256; ++i)
        if (!(to[i] = from[i])) return 1;
    return 0;
}

static u16 register_class(const void *p, int wide, int extended) {
    if (!p || (extended && *(const u32 *)p != sizeof(Extended))) {
        SetLastError(87);
        return 0;
    }
    // WNDCLASS starts with style and four padding bytes. Its members
    // from lpfnWndProc through lpszClassName have the same Win64 offsets.
    Extended wc;
    __builtin_memcpy(&wc, p, extended ? sizeof wc : offsetof(Extended, small_icon));
    if (!extended) {
        wc.style = wc.size;
        wc.size = sizeof wc;
        wc.small_icon = 0;
    }
    if (!wc.name || wc.proc < 65536 || (u32)wc.window_extra > 65535 || (u32)wc.class_extra > 65535) {
        SetLastError(87);
        return 0;
    }
    Class item = {.wc = wc};
    if (wc.name < 65536 || !copy_name(item.name, wc.name, wide) ||
        (wc.menu >= 65536 && !copy_name(item.menu, wc.menu, wide))) {
        SetLastError(87);
        return 0;
    }
    wc.proc = (Handle)wxe_class_proc;
    // A window can be created by name on a second thread immediately
    // after registration. Publish its metadata before that thread reads it.
    lock();
    u32 atom = wide ? WxeRegisterClassW(&wc) : WxeRegisterClassA(&wc);
    if (atom - FIRST_ATOM < COUNT)
        classes[atom - FIRST_ATOM] = item;
    unlock();
    if (!atom)
        SetLastError(1410);
    return (u16)atom;
}

u16 WIN(RegisterClassA, 4) RegisterClassA(const void *p) { return register_class(p, 0, 0); }
u16 WIN(RegisterClassW, 4) RegisterClassW(const void *p) { return register_class(p, 1, 0); }
u16 WIN(RegisterClassExA, 4) RegisterClassExA(const void *p) { return register_class(p, 0, 1); }
u16 WIN(RegisterClassExW, 4) RegisterClassExW(const void *p) { return register_class(p, 1, 1); }

int WIN(GetClassInfoExW, 12) GetClassInfoExW(Handle instance, const u16 *key, Extended *out) {
    if (!key || !out) {
        SetLastError(87);
        return 0;
    }
    // Serialize the atom lookup with the publication of a new registration.
    // The kernel removes the atom on UnregisterClass, even for empty slots.
    lock();
    u32 index = WxeLookupClassW(key) - FIRST_ATOM;
    if (index >= COUNT || !classes[index].wc.proc || classes[index].wc.instance != instance) {
        unlock();
        SetLastError(1411);
        return 0;
    }
    Class *slot = &classes[index];
    Extended result = slot->wc;
    result.name = (Handle)slot->name;
    if (result.menu >= 65536)
        result.menu = (Handle)slot->menu;
    unlock();
    *out = result;
    return 1;
}

Handle wxe_class_background(Handle h) {
    u32 index = WxeWindowClassAtom(h, 1) - FIRST_ATOM;
    if (index >= COUNT)
        return 0;
    lock();
    Handle background = classes[index].wc.background;
    unlock();
    return background;
}

Handle wxe_class_info(Handle h, u32 *extra, Handle *icon) {
    // The kernel checks ownership and pins the atom while any window
    // exists. A slot reused after unregistration is fully overwritten.
    u32 index = WxeWindowClassAtom(h, 1) - FIRST_ATOM;
    if (index >= COUNT)
        return 0;
    lock();
    Extended item = classes[index].wc;
    unlock();
    *extra = item.window_extra;
    *icon = item.icon ? item.icon : item.small_icon;
    return item.proc;
}
