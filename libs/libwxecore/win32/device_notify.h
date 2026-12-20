// SPDX-License-Identifier: MIT
// Window-owner delivery from the native USB registration history. Keep
// DEVICEINTERFACE payloads alive for the synchronous callback only.
typedef struct {
    u32 size, type, reserved;
    unsigned char guid[16];
} DeviceFilter;
typedef struct {
    unsigned char added, bus, port, address;
    uint16_t vendor, product;
} UsbChange;
DISPATCH_IMPORT uint64_t WxeDeviceChange(uint64_t cursor, UsbChange *out);
static const unsigned char usb_interface[16] = {
    0x10,0xbf,0xdc,0xa5,0x30,0x65,0xd2,0x11,0x90,0x1f,0x00,0xc0,0x4f,0xb9,0x51,0xed
};
typedef struct {
    uintptr_t token, window;
    uint64_t cursor;
    u32 owner, last;
    int wide, usb;
} DeviceWatch;
enum { DEVICE_WATCHES = 64 };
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
    uint64_t cursor = usb ? WxeDeviceChange(0, NULL) : 0;
    if (usb && !cursor) return fail(50);
    enter();
    Window64 *window = h ? binding(h) : NULL;
    if (!window) {
        leave();
        return fail(1400);
    }
    for (unsigned i = 0; i < DEVICE_WATCHES; ++i) {
        if (watches[i].token) continue;
        uintptr_t token = 0x5744000000000000ull | (++watch_generation << 6) | i;
        watches[i] = (DeviceWatch){token, h, cursor, window->tid, 0, wide, usb};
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
    if (change.added == 2) {
        control_message(watch.window, 0x219, 7, 0, watch.wide); // DBT_DEVNODES_CHANGED
        return;
    }
    char path[] = "\\\\?\\USB#VID_0000&PID_0000#000000#{a5dcbf10-6530-11d2-901f-00c04fb951ed}";
    const char digits[] = "0123456789ABCDEF";
    for (unsigned i = 0; i < 4; ++i) {
        path[15-i] = digits[(change.vendor >> (4*i)) & 15];
        path[24-i] = digits[(change.product >> (4*i)) & 15];
    }
    const unsigned char location[] = {change.bus, change.port, change.address};
    for (unsigned i = 0; i < 3; ++i) {
        path[26+2*i] = digits[location[i] >> 4];
        path[27+2*i] = digits[location[i] & 15];
    }
    struct {
        DeviceFilter filter;
        union { uint16_t w[sizeof path]; char a[sizeof path]; } name;
    } packet = {.filter = {sizeof(DeviceFilter) + sizeof path * (watch.wide ? 2 : 1), 5, 0, {0}}};
    __builtin_memcpy(packet.filter.guid, usb_interface, sizeof usb_interface);
    if (watch.wide)
        for (unsigned i = 0; i < sizeof path; ++i) packet.name.w[i] = path[i];
    else
        __builtin_memcpy(packet.name.a, path, sizeof path);
    control_message(watch.window, 0x219, change.added ? 0x8000 : 0x8004, (uintptr_t)&packet, watch.wide);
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
        uint64_t next = WxeDeviceChange(item->cursor, &change);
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
