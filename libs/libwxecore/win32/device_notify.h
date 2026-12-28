// SPDX-License-Identifier: MIT
// Window-owner delivery from the native USB registration history. Keep
// DEVICEINTERFACE payloads alive for the synchronous callback only.
#include "usb_change.h"
typedef struct {
    u32 size, type, reserved;
    unsigned char guid[16];
} DeviceFilter;
typedef struct {
    uintptr_t token, window;
    uint64_t cursor;
    u32 owner, last;
    int wide, usb;
} DeviceWatch;
enum { DEVICE_WATCHES = 64 };
#ifdef _M_X64
#define WATCH_TOKEN ((uintptr_t)0x5744000000000000)
#define WATCH_MASK ((uintptr_t)0xffffffffffff)
static u32 watch_owner(uintptr_t h) {
    Window64 *window = h ? binding(h) : NULL;
    return window ? window->tid : 0;
}
static void watch_send(const DeviceWatch *watch, uintptr_t event, uintptr_t data) {
    control_message(watch->window, 0x219, event, data, watch->wide);
}
#else
#define WATCH_TOKEN ((uintptr_t)0x58000000)
#define WATCH_MASK ((uintptr_t)0xffffff)
int __stdcall SendMessageA(u32, u32, u32, u32);
static u32 watch_owner(uintptr_t h) {
    const Owner *window = h ? find_window(h) : NULL;
    return window ? window->tid : 0;
}
static void watch_send(const DeviceWatch *watch, uintptr_t event, uintptr_t data) {
    if (watch->wide) SendMessageW(watch->window, 0x219, event, data);
    else SendMessageA(watch->window, 0x219, event, data);
}
#endif
static DeviceWatch watches[DEVICE_WATCHES];
static uintptr_t watch_generation;
static u32 usb_watch_count;

static uintptr_t device_watch(uintptr_t h, const DeviceFilter *filter, u32 flags, int wide) {
    if (!filter || filter->size < 12 || flags & ~5u) return fail(87);
    if ((flags & 1) || filter->type != 5) return fail(50);
    if (filter->size < sizeof *filter) return fail(87);
    int usb = flags & 4;
    if (!usb) {
        usb = 1;
        for (unsigned j = 0; j < sizeof usb_interface; ++j)
            if (filter->guid[j] != usb_interface[j]) usb = 0;
    }
    uint64_t cursor = usb ? usb_change(0, NULL) : 0;
    if (usb && !cursor) return fail(50);
    enter();
    const u32 owner = watch_owner(h);
    if (!owner) {
        leave();
        return fail(1400);
    }
    for (unsigned i = 0; i < DEVICE_WATCHES; ++i) {
        if (watches[i].token) continue;
        uintptr_t token = WATCH_TOKEN | ((++watch_generation << 6) & WATCH_MASK) | i;
        watches[i] = (DeviceWatch){token, h, cursor, owner, 0, wide, usb};
        if (usb) __atomic_add_fetch(&usb_watch_count, 1, __ATOMIC_RELEASE);
        leave();
        return token;
    }
    leave();
    return fail(8);
}

uintptr_t WIN(RegisterDeviceNotificationW, 12)
RegisterDeviceNotificationW(uintptr_t h, const DeviceFilter *f, u32 flags) {
    return device_watch(h, f, flags, 1);
}
uintptr_t WIN(RegisterDeviceNotificationA, 12)
RegisterDeviceNotificationA(uintptr_t h, const DeviceFilter *f, u32 flags) {
    return device_watch(h, f, flags, 0);
}

static void clear_watch(DeviceWatch *item) {
    if (item->usb) __atomic_sub_fetch(&usb_watch_count, 1, __ATOMIC_RELEASE);
    *item = (DeviceWatch){0};
}

int WIN(UnregisterDeviceNotification, 4) UnregisterDeviceNotification(uintptr_t token) {
    enter();
    DeviceWatch *item = &watches[token & (DEVICE_WATCHES - 1)];
    int valid = token && item->token == token;
    if (valid) clear_watch(item);
    leave();
    return valid ? 1 : fail(6);
}

// release_binding holds the message lock.
static void device_release_window(uintptr_t h) {
    for (unsigned i = 0; i < DEVICE_WATCHES; ++i)
        if (watches[i].window == h) clear_watch(&watches[i]);
}

static void device_deliver(DeviceWatch watch, UsbChange change) {
    if (change.added == USB_TREE_CHANGED) {
        watch_send(&watch, 7, 0); // DBT_DEVNODES_CHANGED
        return;
    }
    char path[sizeof USB_PATH];
    usb_path(&change, path);
    struct {
        DeviceFilter filter;
        union { uint16_t w[sizeof path]; char a[sizeof path]; } name;
    } packet = {.filter = {sizeof(DeviceFilter) + sizeof path * (watch.wide ? 2 : 1), 5, 0, {0}}};
    __builtin_memcpy(packet.filter.guid, usb_interface, sizeof usb_interface);
    if (watch.wide)
        for (unsigned i = 0; i < sizeof path; ++i) packet.name.w[i] = path[i];
    else
        __builtin_memcpy(packet.name.a, path, sizeof path);
    watch_send(&watch, change.added ? 0x8000 : 0x8004, (uintptr_t)&packet);
}

static int device_poll(void) {
    int delivered = 0;
    if (!__atomic_load_n(&usb_watch_count, __ATOMIC_ACQUIRE)) return 0;
    u32 tid = me(), now = GetTickCount();
    enter();
    for (unsigned i = 0; i < DEVICE_WATCHES; ++i) {
        DeviceWatch *item = &watches[i];
        if (!item->usb || item->owner != tid || now - item->last < 10) continue;
        item->last = now;
        UsbChange change;
        uint64_t next = usb_change(item->cursor, &change);
        if (!next || next == item->cursor) continue;
        item->cursor = next;
        DeviceWatch snapshot = *item;
        leave();
        device_deliver(snapshot, change);
        delivered = 1;
        enter();
    }
    leave();
    return delivered;
}
