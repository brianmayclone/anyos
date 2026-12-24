// SPDX-License-Identifier: MIT
// Device notifications by callback instead of by window message. A thread per
// registration waits for USB changes. Registrations for other interfaces and
// for single devices are valid, but WXE has no events for them.
#include "usb_change.h"
typedef u32 (__stdcall *Worker)(void *);
DISPATCH_IMPORT DispatchHandle __stdcall CreateThread(const u32 *, uintptr_t, Worker, void *, u32, u32 *);
DISPATCH_IMPORT DispatchHandle __stdcall CreateEventW(const u32 *, int, int, const u16 *);
DISPATCH_IMPORT int __stdcall SetEvent(DispatchHandle);
DISPATCH_IMPORT u32 __stdcall GetCurrentThreadId(void);
extern void *malloc(size_t);
extern void free(void *);

enum { CR_SUCCESS = 0, CR_OUT_OF_MEMORY = 2, CR_INVALID_POINTER = 3, CR_INVALID_FLAG = 4, CR_FAILURE = 0x13, CR_INVALID_DATA = 0x1f };
enum { ALL_INTERFACES = 1, ALL_DEVICES = 2 };
enum { INTERFACE_FILTER, HANDLE_FILTER, DEVICE_FILTER };
enum { INTERFACE_ARRIVAL, INTERFACE_REMOVAL, POLL_MS = 250 };
typedef struct {
    u32 size, flags, type, reserved;
    union { unsigned char guid[16]; uintptr_t handle; u16 device[200]; } u;
} Filter;
_Static_assert(sizeof(Filter) == 416, "CM_NOTIFY_FILTER");
typedef struct {
    u32 type, reserved;
    unsigned char guid[16];
    u16 link[sizeof USB_PATH];
} Event;
typedef struct Watch Watch;
typedef u32 (__stdcall *Notify)(Watch *, void *, u32, const Event *, u32);
struct Watch {
    Watch *self; // identifies a live registration
    void *context;
    Notify call;
    DispatchHandle stop, thread;
    uint64_t cursor;
    u32 tid;
};

static void report(Watch *w, const UsbChange *change) {
    char path[sizeof USB_PATH];
    Event event = {.type = INTERFACE_FILTER};
    if (change->added == USB_TREE_CHANGED) return;
    usb_path(change, path);
    __builtin_memcpy(event.guid, usb_interface, sizeof usb_interface);
    for (unsigned i = 0; i < sizeof path; ++i) event.link[i] = (unsigned char)path[i];
    w->call(w, w->context, change->added ? INTERFACE_ARRIVAL : INTERFACE_REMOVAL, &event, sizeof event);
}

static u32 __stdcall watch(void *p) {
    Watch *w = p;
    while (dispatch_wait(w->stop, POLL_MS) == 0x102) { // WAIT_TIMEOUT
        UsbChange change;
        uint64_t next;
        while ((next = usb_change(w->cursor, &change)) != 0 && next != w->cursor) {
            w->cursor = next;
            report(w, &change);
        }
    }
    return 0;
}

static int same_guid(const unsigned char *a, const unsigned char *b) {
    for (unsigned i = 0; i < 16; ++i)
        if (a[i] != b[i]) return 0;
    return 1;
}

u32 WIN(CM_Register_Notification, 16)
CM_Register_Notification(const Filter *filter, void *context, Notify call, Watch **out) {
    if (out) *out = NULL;
    if (!filter || !call || !out) return CR_INVALID_POINTER;
    if (filter->size != sizeof *filter || filter->type > DEVICE_FILTER || filter->reserved) return CR_INVALID_DATA;
    if (filter->flags & ~3u || (filter->flags & ALL_INTERFACES && filter->type != INTERFACE_FILTER) ||
        (filter->flags & ALL_DEVICES && filter->type != DEVICE_FILTER))
        return CR_INVALID_FLAG;
    if (filter->type == HANDLE_FILTER && (!filter->u.handle || filter->u.handle == UINTPTR_MAX)) return CR_INVALID_DATA;
    Watch *w = malloc(sizeof *w);
    if (!w) return CR_OUT_OF_MEMORY;
    *w = (Watch){.self = w, .context = context, .call = call};
    *out = w; // the first callback may come before this function returns
    int usb = filter->type == INTERFACE_FILTER &&
              (filter->flags & ALL_INTERFACES || same_guid(filter->u.guid, usb_interface));
    if (usb && (w->cursor = usb_change(0, NULL)) != 0) {
        w->stop = CreateEventW(NULL, 1, 0, NULL);
        w->thread = w->stop ? CreateThread(NULL, 0, watch, w, 0, &w->tid) : 0;
        if (!w->thread) {
            if (w->stop) dispatch_close(w->stop);
            *out = NULL;
            free(w);
            return CR_FAILURE;
        }
    }
    return CR_SUCCESS;
}

// Returns after the last callback, so a callback must not call it.
u32 WIN(CM_Unregister_Notification, 4) CM_Unregister_Notification(Watch *w) {
    if (!w || w->self != w) return CR_INVALID_DATA;
    if (w->thread) {
        if (w->tid == GetCurrentThreadId()) return CR_FAILURE;
        SetEvent(w->stop);
        dispatch_wait(w->thread, UINT32_MAX);
        dispatch_close(w->thread);
        dispatch_close(w->stop);
    }
    w->self = NULL;
    free(w);
    return CR_SUCCESS;
}
