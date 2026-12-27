// SPDX-License-Identifier: MIT
// Common control helpers for registered Win64 windows. The owner thread
// dispatches callbacks newest first, followed by the window procedure.
typedef uintptr_t (*SubclassProc64)(uintptr_t, u32, uintptr_t, uintptr_t, uintptr_t, uintptr_t);
typedef struct Subclass64 {
    struct Subclass64 *next;
    SubclassProc64 proc;
    uintptr_t id, data, order;
} Subclass64;

static void unlink_subclass(Subclass64 **link) {
    Subclass64 *item = *link;
    *link = item->next;
    free(item);
}

static int edit_subclass(uintptr_t h, SubclassProc64 proc, uintptr_t id,
                         uintptr_t *data, int install) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    if (!b || !b->proc || b->tid != me() || !proc) {
        leave();
        return 0;
    }
    for (Subclass64 **link = &b->subclasses; *link; link = &(*link)->next) {
        Subclass64 *item = *link;
        if (item->proc != proc || item->id != id)
            continue;
        if (install)
            item->data = *data;
        else if (data)
            *data = item->data;
        else
            unlink_subclass(link);
        leave();
        return 1;
    }
    if (install) {
        Subclass64 *item = malloc(sizeof(*item));
        if (item) {
            *item = (Subclass64){b->subclasses, proc, id, *data, ++b->subclass_order};
            b->subclasses = item;
        }
        leave();
        return item != NULL;
    }
    leave();
    return 0;
}

__declspec(dllexport) int SetWindowSubclass(uintptr_t h, SubclassProc64 proc,
                                           uintptr_t id, uintptr_t data) {
    return edit_subclass(h, proc, id, &data, 1);
}
__declspec(dllexport) int GetWindowSubclass(uintptr_t h, SubclassProc64 proc,
                                           uintptr_t id, uintptr_t *data) {
    uintptr_t ignored;
    return edit_subclass(h, proc, id, data ? data : &ignored, 0);
}
__declspec(dllexport) int RemoveWindowSubclass(uintptr_t h, SubclassProc64 proc, uintptr_t id) {
    return edit_subclass(h, proc, id, NULL, 0);
}

// A callback can remove itself, destroy the window, or send a nested
// message. Keep only copied values across callbacks. A fresh message
// starts at the head, while DefSubclassProc resumes below the caller.
static uintptr_t dispatch_subclass(uintptr_t h, u32 serial, u32 m, uintptr_t w, uintptr_t l) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    if (!b || (serial && b->serial != serial) || (!serial && b->tid != me())) {
        leave();
        return 0;
    }
    uintptr_t saved = b->subclass_cursor;
    Subclass64 *next = b->subclasses;
    if (!serial)
        while (next && next->order >= saved)
            next = next->next;
    if (!next) {
        WindowProc64 proc = (WindowProc64)(b->proc ? b->proc : b->front);
        leave();
        return proc ? proc(h, m, w, l) : 0;
    }
    Subclass64 item = *next;
    serial = b->serial;
    b->subclass_cursor = item.order;
    leave();
    uintptr_t result = item.proc(h, m, w, l, item.id, item.data);
    enter();
    if (b->serial == serial)
        b->subclass_cursor = saved;
    leave();
    return result;
}

__declspec(dllexport) uintptr_t DefSubclassProc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    return dispatch_subclass(h, 0, m, w, l);
}
