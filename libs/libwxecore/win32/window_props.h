// SPDX-License-Identifier: MIT
// USER32 properties belong to the window, not the thread. Capture the name
// before taking the queue lock. The data handle always belongs to the caller.
#pragma once
extern u16 wxe_uppercase(u16);
extern u32 __stdcall GlobalGetAtomNameW(u16, u16 *, int);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
extern void *malloc(size_t);

struct WindowProperty {
    struct WindowProperty *next;
    uintptr_t data;
    u16 name[];
};

static void free_properties(struct WindowProperty *list) {
    while (list) {
        struct WindowProperty *next = list->next;
        free(list);
        list = next;
    }
}

static int property_key(const void *key, int wide, u16 out[256]) {
    if (!key)
        return fail(87);
    if ((uintptr_t)key <= UINT16_MAX) {
        // Resolve MAKEINTATOM with the calling user's existing global table.
        if (!GlobalGetAtomNameW((u16)(uintptr_t)key, out, 256))
            return 0;
    } else if (!wide) {
        if (!MultiByteToWideChar(0, 0, key, -1, out, 256))
            return 0;
    }
    const u16 *s = wide && (uintptr_t)key > UINT16_MAX ? key : out;
    for (unsigned i = 0; i < 256; ++i) {
        if (!s[i]) {
            out[i] = 0;
            return i ? (int)i : fail(87);
        }
        out[i] = wxe_uppercase(s[i]);
    }
    return fail(87);
}

enum { PROP_GET, PROP_SET, PROP_REMOVE };
static uintptr_t window_property(uintptr_t h, const void *key, int wide, int op, uintptr_t data) {
    u16 name[256];
    int n = property_key(key, wide, name);
    if (!n) return 0;
    struct WindowProperty *new_item = NULL;
    if (op == PROP_SET) {
        size_t bytes = (n + 1) * sizeof(u16);
        new_item = malloc(sizeof(*new_item) + bytes);
        if (!new_item) return fail(8);
        new_item->data = data;
        __builtin_memcpy(new_item->name, name, bytes);
    }
    enter();
#ifdef _M_IX86
    Owner *window = find_window(h);
#else
    Window64 *window = h ? binding(h) : NULL;
#endif
    if (!window) {
        leave();
        if (new_item) free(new_item);
        return fail(1400);
    }
    struct WindowProperty **slot = &window->properties;
    while (*slot) {
        unsigned i = 0;
        while (name[i] && name[i] == (*slot)->name[i]) ++i;
        if (!name[i] && !(*slot)->name[i]) break;
        slot = &(*slot)->next;
    }
    struct WindowProperty *old = *slot;
    uintptr_t result = old ? old->data : 0;
    if (op == PROP_SET) {
        new_item->next = old ? old->next : NULL;
        *slot = new_item;
        result = 1;
    } else if (op == PROP_REMOVE && old) {
        *slot = old->next;
    }
    leave();
    if (old && op != PROP_GET) free(old);
    return result;
}

#define WINDOW_PROPERTIES(S, T, W) \
    uintptr_t WIN(GetProp##S, 8) GetProp##S(uintptr_t h, const T *name) { \
        return window_property(h, name, W, PROP_GET, 0); \
    } \
    int WIN(SetProp##S, 12) SetProp##S(uintptr_t h, const T *name, uintptr_t data) { \
        return window_property(h, name, W, PROP_SET, data) != 0; \
    } \
    uintptr_t WIN(RemoveProp##S, 8) RemoveProp##S(uintptr_t h, const T *name) { \
        return window_property(h, name, W, PROP_REMOVE, 0); \
    }
WINDOW_PROPERTIES(W, u16, 1)
WINDOW_PROPERTIES(A, char, 0)
#undef WINDOW_PROPERTIES

// The number that WM_HELP carries for a window. Zero takes it away.
static const u16 help_number[] = L"SysCH";
int WIN(SetWindowContextHelpId, 8) SetWindowContextHelpId(uintptr_t h, u32 number) {
    if (number) return SetPropW(h, help_number, number);
    RemovePropW(h, help_number);
    return IsWindow(h);
}
u32 WIN(GetWindowContextHelpId, 4) GetWindowContextHelpId(uintptr_t h) { return (u32)GetPropW(h, help_number); }
