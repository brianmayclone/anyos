// SPDX-License-Identifier: MIT
#pragma once
typedef uintptr_t Handle;
typedef struct {
    u32 size, style;
    Handle proc;
    int class_extra, window_extra;
    Handle instance, icon, cursor, background, menu, name, small_icon;
} Extended;

enum { FIRST_ATOM = 0xc000, COUNT = 128 };
typedef struct {
    Extended wc;
    unsigned char *extra;
    int unicode;
    int control; // number + 1 of the control whose procedure this class calls
    u16 name[256], menu[256];
} Class;
static Class classes[COUNT];
static u32 busy;

#ifdef _M_IX86
void *malloc(size_t);
void free(void *);
#else
DISPATCH_IMPORT void *malloc(size_t);
DISPATCH_IMPORT void free(void *);
#endif
// A class slot may have belonged to a previously unregistered class.
// Free at reuse so a successful registration always starts at zero.
static void publish_class(u32 atom, const Class *item) {
    u32 index = atom - FIRST_ATOM;
    if (index < COUNT) {
        if (classes[index].extra)
            free(classes[index].extra);
        classes[index] = *item;
    }
}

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
