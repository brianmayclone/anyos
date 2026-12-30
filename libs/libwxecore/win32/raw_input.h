// SPDX-License-Identifier: MIT
// Included by messages.c on both ABIs. Only native foreground events
// enter this path. Posted messages are never interpreted as device data.

typedef struct {
    u16 page, usage;
    u32 flags;
    uintptr_t target;
} RawDevice;
typedef struct {
    u32 type, size;
    uintptr_t device, param;
    union {
        struct { u32 flags, buttons, state; int x, y; u32 extra; } mouse;
        struct { u16 scan, flags, reserved, vk; u32 message, extra; } key;
    };
} RawInput;
enum { RAW_HEADER = offsetof(RawInput, mouse) };
_Static_assert(sizeof(RawDevice) == 8 + sizeof(uintptr_t), "RAWINPUTDEVICE ABI");
_Static_assert(RAW_HEADER == 8 + 2 * sizeof(uintptr_t), "RAWINPUTHEADER ABI");
_Static_assert(sizeof(RawInput) == RAW_HEADER + 24, "RAWINPUT ABI");

typedef struct {
    uintptr_t h;
    u32 tid, position;
} RawPointer;
static RawPointer raw_pointers[WINDOWS];

// Registrations describe requested HID top-level collections, regardless
// of whether a matching device is currently connected. Reserve the first
// two slots for the mouse and keyboard so dispatch stays constant-time.
enum { RAW_REGISTRATIONS = 128, RAW_SINKS = 0x1100 };
// RIDEV_NOLEGACY and the flags that need it: RIDEV_CAPTUREMOUSE for the
// mouse, RIDEV_APPKEYS for the keyboard. RIDEV_NOHOTKEYS has the value of
// RIDEV_CAPTUREMOUSE and stands alone.
enum { RAW_ONLY = 0x30, RAW_CAPTURE = 0x200, RAW_APPKEYS = 0x400 };
static RawDevice registration[RAW_REGISTRATIONS];
int wxe_raw_mouse(void) { return registration[0].usage != 0; }

#ifdef _M_X64
// WINDOW_CURSOR selects a native surface of the calling thread.
static u32 raw_release_owner;
int wxe_raw_mouse_for(uintptr_t window) {
    return registration[0].usage && (!registration[0].target || registration[0].target == window);
}
#endif

static unsigned raw_index(const RawDevice *devices, RawDevice d) {
    if (d.page == 1 && (d.usage == 2 || d.usage == 6))
        return d.usage == 6;
    unsigned empty = RAW_REGISTRATIONS;
    for (unsigned i = 2; i < RAW_REGISTRATIONS; ++i) {
        if (devices[i].page == d.page && devices[i].usage == d.usage)
            return i;
        if (!devices[i].usage && empty == RAW_REGISTRATIONS)
            empty = i;
    }
    return empty;
}
// 0, or the error for the flags of one registration.
static u32 raw_flags_error(RawDevice d) {
    const int mouse = d.page == 1 && d.usage == 2, keys = d.page == 1 && d.usage == 6;
    const u32 only = d.flags & RAW_ONLY;
    if (d.flags & ~(1u | RAW_SINKS | 0x2000u | RAW_ONLY | RAW_CAPTURE | RAW_APPKEYS)) return 50;
    // RIDEV_EXCLUDE and RIDEV_PAGEONLY address whole pages.
    if (only && only != RAW_ONLY) return 50;
    if (only && !mouse && !keys) return 87;
    if (d.flags & RAW_CAPTURE && !keys && !(mouse && only)) return 1004;
    if (d.flags & RAW_APPKEYS && !(keys && only)) return 1004;
    return 0;
}
// The program asked for this input as WM_INPUT alone. Queue lock held.
static int raw_only(u32 msg) {
    const int keys = msg >= 0x100 && msg <= 0x109;
    return (keys || (msg >= 0x200 && msg <= 0x20e)) && registration[keys].usage &&
           (registration[keys].flags & RAW_ONLY) == RAW_ONLY;
}
typedef struct {
    uintptr_t target;
    u32 token, tid, removed;
    RawInput input;
} RawSlot;
static RawSlot raw_slots[1024];
static u32 raw_serial;

#ifdef _M_IX86
int __stdcall PostMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
#else
int WIN(PostMessageW, 16) PostMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
#endif
int WIN(RegisterRawInputDevices, 12) RegisterRawInputDevices(const RawDevice *devices, u32 n, u32 size) {
    if (!devices || !n || n > 256 || size != sizeof(RawDevice))
        return fail(87);
    enter();
    RawDevice next[RAW_REGISTRATIONS];
    __builtin_memcpy(next, registration, sizeof next);
    for (u32 i = 0; i < n; ++i) {
        RawDevice d = devices[i];
        if (!d.page || !d.usage || ((d.flags & 1) && d.target) ||
            ((d.flags & (0x100 | 0x1000)) && !d.target)) {
            leave();
            return fail(87);
        }
        // RIDEV_DEVNOTIFY asks for news of devices as well; the merged ones
        // never leave. The desktop decides which window a click activates, so
        // RIDEV_CAPTUREMOUSE changes nothing. RIDEV_INPUTSINK and
        // RIDEV_EXINPUTSINK deliver to a hidden window, but only while a
        // window of this program has the input: no program reads what the
        // user types into another one.
        const u32 refused = raw_flags_error(d);
        if (refused) {
            leave();
            return fail(refused);
        }
        if (d.target && !raw_owner(d.target)) {
            leave();
            return fail(1400);
        }
        unsigned slot = raw_index(next, d);
        if (slot == RAW_REGISTRATIONS) {
            if (d.flags & 1)
                continue;
            leave();
            return fail(8);
        }
        next[slot] = d.flags & 1 ? (RawDevice){0} : d;
    }
#ifdef _M_X64
    int changed = registration[0].usage != next[0].usage || registration[0].target != next[0].target;
    uintptr_t request = wxe_raw_request();
    u32 owner = changed && request ? raw_owner(request) : 0;
    if (changed) wxe_reset_raw_request();
    if (owner && owner != me()) {
        raw_release_owner = owner;
        news_tell(owner);
    }
#endif
    __builtin_memcpy(registration, next, sizeof next);
    leave();
#ifdef _M_X64
    if (owner && owner == me()) wxe_sync_hidden(0, 0);
#endif
    // The devices present at registration arrive now (WM_INPUT_DEVICE_CHANGE
    // with GIDC_ARRIVAL and the device).
    for (u32 i = 0; i < n; ++i) {
        RawDevice d = devices[i];
        if ((d.flags & 0x2001) == 0x2000 && d.target && d.page == 1 && (d.usage == 2 || d.usage == 6))
            PostMessageW(d.target, 0xfe, 1, d.usage == 2 ? 1 : 2);
    }
    return 1;
}

u32 WIN(GetRegisteredRawInputDevices, 12) GetRegisteredRawInputDevices(RawDevice *out, u32 *count, u32 size) {
    if (!count || size != sizeof(RawDevice)) {
        fail(87);
        return UINT32_MAX;
    }
    RawDevice devices[RAW_REGISTRATIONS];
    u32 n = 0;
    enter();
    for (unsigned i = 0; i < RAW_REGISTRATIONS; ++i)
        if (registration[i].usage)
            devices[n++] = registration[i];
    leave();
    if (!out || *count < n) {
        *count = n;
        if (!out)
            return 0;
        fail(122);
        return UINT32_MAX;
    }
    __builtin_memcpy(out, devices, n * sizeof(RawDevice));
    *count = n;
    return n;
}

// anyOS merges all pointers and all keyboards into one device each.
enum { RAW_MOUSE = 1, RAW_KEYBOARD = 2 };
typedef struct { uintptr_t device; u32 type; } RawDeviceEntry;
u32 WIN(GetRawInputDeviceList, 12) GetRawInputDeviceList(RawDeviceEntry *out, u32 *count, u32 size) {
    if (!count || size != sizeof *out) return fail(87), UINT32_MAX;
    u32 room = *count;
    *count = 2;
    if (!out) return 0;
    if (room < 2) return fail(122), UINT32_MAX;
    out[0] = (RawDeviceEntry){RAW_MOUSE, 0};
    out[1] = (RawDeviceEntry){RAW_KEYBOARD, 1};
    return 2;
}
u32 WIN(GetRawInputDeviceInfoW, 16) GetRawInputDeviceInfoW(uintptr_t device, u32 command, void *out, u32 *size) {
    enum { DEVICE_NAME = 0x20000007, DEVICE_INFO = 0x2000000b, PREPARSED = 0x20000005 };
    static const u16 mouse[] = L"\\\\?\\HID#ANYOS_MOUSE#0#{378de44c-56ef-11d1-bc8c-00a0c91405dd}";
    static const u16 keyboard[] = L"\\\\?\\HID#ANYOS_KEYBOARD#0#{884b96c3-56ef-11d1-bc8c-00a0c91405dd}";
    if (!size) return fail(87), UINT32_MAX;
    if (device != RAW_MOUSE && device != RAW_KEYBOARD) return fail(6), UINT32_MAX;
    int keys = device == RAW_KEYBOARD;
    // RID_DEVICE_INFO: mouse id, buttons, rate and wheel, or the enhanced
    // 101/102 key layout with 12 function keys and 3 indicators.
    const u32 info[8] = {32, (u32)keys, keys ? 4 : 256, keys ? 0 : 5, keys ? 1 : 0, keys ? 12 : 0, keys ? 3 : 0,
                         keys ? 102 : 0};
    const void *data = info;
    u32 need = sizeof info, bytes = sizeof info;
    if (command == DEVICE_NAME) {
        data = keys ? keyboard : mouse;
        bytes = keys ? sizeof keyboard : sizeof mouse;
        need = bytes / 2; // Characters for this command only
    } else if (command == PREPARSED) {
        *size = 0; // No HID report descriptor
        return 0;
    } else if (command != DEVICE_INFO) return fail(87), UINT32_MAX;
    u32 room = *size;
    *size = need;
    if (!out) return 0;
    if (room < need) return UINT32_MAX;
    __builtin_memcpy(out, data, bytes);
    return need;
}

// Steam's overlay asks with this one. Only the name of a device is a text.
u32 WIN(GetRawInputDeviceInfoA, 16) GetRawInputDeviceInfoA(uintptr_t device, u32 command, void *out, u32 *size) {
    if (command != 0x20000007 || !out || !size) return GetRawInputDeviceInfoW(device, command, out, size);
    u16 wide[96];
    u32 count = sizeof wide / 2;
    const u32 n = GetRawInputDeviceInfoW(device, command, wide, &count), room = *size;
    if (n == UINT32_MAX) return n;
    *size = n;
    if (room < n) return UINT32_MAX;
    for (u32 i = 0; i < n; ++i) ((char *)out)[i] = (char)wide[i];
    return n;
}

static RawSlot *raw_slot(uintptr_t token) {
    RawSlot *s = &raw_slots[token & 1023];
    return token && s->token == token && s->tid == me() ? s : NULL;
}
u32 WIN(GetRawInputData, 20) GetRawInputData(uintptr_t token, u32 cmd, void *out, u32 *count, u32 header) {
    if (!count || header != RAW_HEADER || (cmd != 0x10000003 && cmd != 0x10000005)) {
        fail(87);
        return UINT32_MAX;
    }
    enter();
    RawSlot *slot = raw_slot(token);
    if (!slot) {
        leave();
        fail(6);
        return UINT32_MAX;
    }
    RawInput input = slot->input;
    leave();
    u32 n = cmd == 0x10000005 ? RAW_HEADER : input.size;
    if (!out || *count < n) {
        *count = n;
        if (!out)
            return 0;
        fail(122);
        return UINT32_MAX;
    }
    __builtin_memcpy(out, &input, n);
    *count = n;
    return n;
}

void wxe_finish_input(uintptr_t h, uintptr_t token) {
    enter();
    RawSlot *s = raw_slot(token);
    if (s && s->target == h && s->removed)
        *s = (RawSlot){0};
    leave();
}
static void raw_destroy(uintptr_t h) {
    for (unsigned i = 0; i < WINDOWS; ++i)
        if (raw_pointers[i].h == h)
            raw_pointers[i] = (RawPointer){0};
    for (unsigned i = 0; i < RAW_REGISTRATIONS; ++i)
        if (registration[i].target == h)
            registration[i] = (RawDevice){0};
    for (unsigned i = 0; i < 1024; ++i)
        if (raw_slots[i].target == h)
            raw_slots[i] = (RawSlot){0};
}

// Called with the queue lock held. Reserve a slot only for WM_INPUT, and
// retire a previously consumed packet if DefWindowProc was not called.
static void raw_removed(uintptr_t token) {
    RawSlot *s = raw_slot(token);
    if (s) {
        for (unsigned i = 0; i < 1024; ++i)
            if (raw_slots[i].tid == me() && raw_slots[i].removed)
                raw_slots[i] = (RawSlot){0};
        s->removed = 1;
    }
}
// `motion` is set while the pointer reports relative motion.
static void raw_event(uintptr_t h, u32 msg, u32 w, u32 l, const int *motion) {
    int key = msg == 0x100 || msg == 0x101 || msg == 0x104 || msg == 0x105; // Alt and F10 are system keys
    int wheel = msg == 0x20a;
    if (!key && !wheel && (msg < 0x200 || msg > 0x208 || msg == 0x203 || msg == 0x206))
        return;
    RawDevice reg = registration[key];
    if (!reg.usage || !queue_room(2))
        return;
    u32 source_tid = raw_owner(h);
    uintptr_t target = reg.target ? reg.target : h;
    u32 tid = reg.target ? raw_owner(target) : source_tid;
    if (!source_tid || !tid)
        return;
    RawInput input = {.type = key, .size = RAW_HEADER + (key ? 16 : 24), .device = key ? 2 : 1};
    if (key) {
        // The native message carries a set-1 scan code and the E0 bit.
        input.key.scan = (l >> 16) & 255;
        input.key.vk = w;
        input.key.message = msg;
        input.key.flags = (msg & 1) | (((l >> 24) & 1) << 1);
    } else {
        static const u32 button[] = {0, 1, 2, 0, 4, 8, 0, 16, 32};
        // RI_MOUSE_WHEEL carries the signed delta in the high word.
        input.mouse.buttons = wheel ? 0x400 | (w & 0xffff0000) : button[msg - 0x200];
        RawPointer *free_slot = NULL;
        // Wheel positions use screen coordinates and carry no motion.
        for (unsigned i = 0; i < WINDOWS && !wheel; ++i) {
            RawPointer *p = raw_pointers + i;
            if (p->h == h && motion) {
                *p = (RawPointer){0}; // Absolute motion starts anew later
                break;
            }
            if (p->h == h) {
                input.mouse.x = (int16_t)l - (int16_t)p->position;
                input.mouse.y = (int16_t)(l >> 16) - (int16_t)(p->position >> 16);
                free_slot = p;
                break;
            }
            if (!p->h && !free_slot)
                free_slot = p;
        }
        if (motion && !wheel) {
            input.mouse.x = motion[0];
            input.mouse.y = motion[1];
        } else if (free_slot)
            *free_slot = (RawPointer){h, source_tid, l};
    }
    for (u32 i = 0; i < 1024; ++i) {
        u32 token = 0x70000000 | (++raw_serial & 0x0fffffff);
        RawSlot *s = &raw_slots[token & 1023];
        if (s->token)
            continue;
        *s = (RawSlot){.token = token, .tid = tid, .target = target, .input = input};
        queue[count++] = (Message){.tid = tid, .category = 0x400,
            .data = {.h = target, .msg = 0xff, .l = token, .ticks = GetTickCount()}};
        if (tid != me()) news_tell(tid); // the target waits on a thread of its own
        return;
    }
}

#ifdef _M_X64
static void raw_release_thread(u32 tid) {
    if (raw_release_owner == tid) raw_release_owner = 0;
    for (unsigned i = 0; i < WINDOWS; ++i)
        if (raw_pointers[i].tid == tid)
            raw_pointers[i] = (RawPointer){0};
    for (unsigned i = 0; i < 1024; ++i)
        if (raw_slots[i].tid == tid)
            raw_slots[i] = (RawSlot){0};
    for (unsigned i = 0; i < RAW_REGISTRATIONS; ++i) {
        uintptr_t h = registration[i].target;
        if (h) {
            u32 owner = raw_owner(h);
            if (!owner || owner == tid)
                registration[i] = (RawDevice){0};
        }
    }
}

// The native destroy thunk invokes the application's WM_DESTROY procedure.
// Never run an application callback under the message queue lock.
void wxe_gdi_destroy(uintptr_t);
DISPATCH_IMPORT int WxeDestroyWindow(uintptr_t);
int WIN(DestroyWindow, 4) DestroyWindow(uintptr_t);
static void window_placed(uintptr_t, uintptr_t);
DISPATCH_IMPORT int GetWindowRect(uintptr_t, void *);
DISPATCH_IMPORT int GetClientRect(uintptr_t, void *);
DISPATCH_IMPORT int ClientToScreen(uintptr_t, void *);
DISPATCH_IMPORT int WxeClientFrame(uintptr_t, int, uint64_t, u32);
DISPATCH_IMPORT int WxeNativeSetTextW(uintptr_t, const void *);
DISPATCH_IMPORT int WxeNativeSetTextA(uintptr_t, const void *);
DISPATCH_IMPORT int WxeNativeGetTextW(uintptr_t, void *, int);
DISPATCH_IMPORT int WxeNativeGetTextA(uintptr_t, void *, int);
DISPATCH_IMPORT int WxeNativeTextLengthW(uintptr_t);
DISPATCH_IMPORT int WxeNativeTextLengthA(uintptr_t);
static int caption_hit(uintptr_t h, uintptr_t point);
static void keep_normal(uintptr_t h);
static uintptr_t caption_button(uintptr_t h, int down, uintptr_t hit, uintptr_t point);
int WIN(ShowWindow, 8) ShowWindow(uintptr_t, int);
uintptr_t WIN(SendMessageW, 16) SendMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
static void focus_activation(uintptr_t, uintptr_t);
static uintptr_t default_erase(uintptr_t, uintptr_t);
static void default_paint(uintptr_t);
static uintptr_t icon_message64(uintptr_t, int, uintptr_t, uintptr_t);
#include "print_window.h"
DISPATCH_IMPORT uintptr_t GetAncestor(uintptr_t, u32);
int WIN(GetWindowLongW, 8) GetWindowLongW(uintptr_t, int);
short WIN(GetKeyState, 4) GetKeyState(int);
#include "default_input.h"
uintptr_t WIN(DefWindowProcW, 16) DefWindowProcW(uintptr_t h, u32 msg, uintptr_t w, uintptr_t l) {
    (void)w;
    if (msg == 0x83 && l) { // WM_NCCALCSIZE
        int outer[4], client[4], origin[2] = {0, 0};
        if (GetWindowRect(h, outer) && GetClientRect(h, client) && ClientToScreen(h, origin)) {
            u32 *r = (u32 *)l;
            r[0] += (u32)origin[0] - outer[0];
            r[1] += (u32)origin[1] - outer[1];
            r[2] -= (u32)outer[2] - origin[0] - client[2];
            r[3] -= (u32)outer[3] - origin[1] - client[3];
        }
        return 0;
    }
    // The stored text. SetWindowText and GetWindowText would send this message again.
    if (msg == 0x0c) return WxeNativeSetTextW(h, (const void *)l);
    if (msg == 0x0d) return w && l ? WxeNativeGetTextW(h, (void *)l, w > INT32_MAX ? INT32_MAX : (int)w) : 0;
    if (msg == 0x0e) return WxeNativeTextLengthW(h);
    if (msg == 0x0f) return default_paint(h), 0;
    if (msg == 0x14) return default_erase(h, w);
    uintptr_t answer;
    if (default_input(h, msg, w, l, &answer)) return answer;
    if (msg == 0x317) return wxe_print_window(h, w, (u32)l), 0;
    if (msg == 0x7f || msg == 0x80) return icon_message64(h, msg == 0x80, w, l);
    if (msg == 0x47)
        window_placed(h, l);
    if (msg == 6)
        focus_activation(h, w);
    if ((msg == 0xa1 || msg == 0xa3) && w == 2) {
        if (msg == 0xa3) keep_normal(h);
        WxeClientFrame(h,msg == 0xa1 ? 2 : 3,0,0);
        return 0;
    }
    if (msg == 0xa1 || msg == 0xa2)
        return caption_button(h, msg == 0xa1, w, l);
    if (msg == 0x112) { // WM_SYSCOMMAND
        switch (w & 0xfff0) {
        case 0xf010: WxeClientFrame(h, 2, 0, 0); break;
        case 0xf020: ShowWindow(h, 6); break;
        case 0xf030: ShowWindow(h, 3); break;
        case 0xf120: ShowWindow(h, 9); break;
        case 0xf060: SendMessageW(h, 0x10, 0, 0); break;
        }
        return 0;
    }
    if (msg == 0x84 && caption_hit(h,l)) return 2;
    if (msg == 0x81 || msg == 0x84 || msg == 0x86)
        return 1; // WM_NCCREATE, HTCLIENT, WM_NCACTIVATE
    if (msg == 0xff)
        wxe_finish_input(h, l);
    if (msg == 0x10)
        DestroyWindow(h);
    return 0;
}
uintptr_t WIN(DefWindowProcA, 16) DefWindowProcA(uintptr_t h, u32 msg, uintptr_t w, uintptr_t l) {
    switch (msg) {
    case 0x0c: return WxeNativeSetTextA(h, (const void *)l);
    case 0x0d: return w && l ? WxeNativeGetTextA(h, (void *)l, w > INT32_MAX ? INT32_MAX : (int)w) : 0;
    case 0x0e: return WxeNativeTextLengthA(h);
    }
    return DefWindowProcW(h, msg, w, l);
}
#endif
