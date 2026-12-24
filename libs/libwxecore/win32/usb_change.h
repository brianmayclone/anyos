// SPDX-License-Identifier: MIT
// USB arrivals and removals as the kernel reports them, and the path of the
// device interface that belongs to one.
#pragma once
#include "dispatcher.h"
enum { USB_REMOVED, USB_ADDED, USB_TREE_CHANGED };
typedef struct {
    unsigned char added, bus, port, address;
    uint16_t vendor, product;
} UsbChange;
static const unsigned char usb_interface[16] = { // GUID_DEVINTERFACE_USB_DEVICE
    0x10,0xbf,0xdc,0xa5,0x30,0x65,0xd2,0x11,0x90,0x1f,0x00,0xc0,0x4f,0xb9,0x51,0xed
};
// Returns the cursor behind the change. Cursor 0 asks for the current end.
#ifdef _M_IX86
static inline uint64_t usb_change(uint64_t cursor, UsbChange *out) {
    return wxe_call(0x188, (u32)cursor, (u32)(uintptr_t)out, 0, 0);
}
#else
DISPATCH_IMPORT uint64_t WxeDeviceChange(uint64_t cursor, UsbChange *out);
#define usb_change WxeDeviceChange
#endif

#define USB_PATH "\\\\?\\USB#VID_0000&PID_0000#000000#{a5dcbf10-6530-11d2-901f-00c04fb951ed}"
static inline void usb_path(const UsbChange *change, char path[sizeof USB_PATH]) {
    static const char digits[] = "0123456789ABCDEF";
    __builtin_memcpy(path, USB_PATH, sizeof USB_PATH);
    for (unsigned i = 0; i < 4; ++i) {
        path[15 - i] = digits[(change->vendor >> (4 * i)) & 15];
        path[24 - i] = digits[(change->product >> (4 * i)) & 15];
    }
    const unsigned char location[] = {change->bus, change->port, change->address};
    for (unsigned i = 0; i < 3; ++i) {
        path[26 + 2 * i] = digits[location[i] >> 4];
        path[27 + 2 * i] = digits[location[i] & 15];
    }
}
