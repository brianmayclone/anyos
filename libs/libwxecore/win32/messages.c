// SPDX-License-Identifier: MIT
// Application-posted messages stay in process. WXE's single-reader
// surface queue is drained only by its owner. No user pointer crosses
// the kernel boundary when another thread posts a message.
#include "desktop_window.h"
#include "dispatcher.h"
int wxe_pump_activation(void);

enum { THREADS = 128, WINDOWS = 256, LIMIT = 512, POSTED = 10000 };
typedef struct {
    uintptr_t h;
    u32 msg;
    uintptr_t w, l;
    u32 ticks;
    int x, y;
#ifdef _M_X64
    u32 reserved;
#endif
} WinMessage;
_Static_assert(sizeof(WinMessage) == (sizeof(uintptr_t) == 8 ? 48 : 28), "MSG ABI");
typedef struct {
    u32 tid, category, seen, hook, sender;
    u32 internal_paint;
    WinMessage data;
} Message;
static u32 threads[THREADS], count, lock, reserved;
#include "message_queue.h"
#ifdef _M_X64
static u32 last_input_ticks;
#endif
static u32 last_message_time[THREADS], last_device[THREADS];
static u32 last_position[THREADS], native_position[THREADS];
static unsigned queue_slot(u32 tid);
// Mouse buttons as of the last mouse message that a thread removed, in the
// MK_ layout of its wParam. BUTTONS_KNOWN is set by the first one.
enum { BUTTONS_KNOWN = 0x10000 };
static u32 queue_buttons[THREADS];
static int queue_button(int vk);
#ifdef _M_X64
static unsigned char queue_keys[THREADS][256];
#endif
// The input association is symmetric. Keep the edges, not just the
// current groups, so detaching a link can split a group again.
typedef struct {
    int min, max, pos;
    u32 page;
} ScrollState;
static unsigned char attached[THREADS][THREADS];
#ifdef _M_IX86
#include "accprop.h"
extern void *calloc(size_t, size_t);
extern void free(void *);
typedef struct {
    u32 h, tid, root, user, dialog_user, dialog_result, system_menu;
    WindowInfo info;
    int draw_type, drawing;
    u8 *extra;
    u32 serial;
    struct WindowProperty *properties;
    u32 touch_policy;
    u32 bitmap, resource_bitmap;
    ScrollState scroll[3];
    Annotation *annotations;
    int imc_detached;
    uintptr_t menu;
} Owner;
static u32 generation;
static Owner owners[WINDOWS];
static u32 me(void) { return DWORD(teb() + 0x24); }
#else
DISPATCH_IMPORT u32 WxeWindowOwner(uintptr_t);
DISPATCH_IMPORT int WxeTryMessage(uint64_t *);
DISPATCH_IMPORT u32 WxePollIdle(u32, u32 *);
DISPATCH_IMPORT void WxePostQuit(int);
DISPATCH_IMPORT u32 GetCurrentThreadId(void);
DISPATCH_IMPORT u32 GetCurrentProcessId(void);
DISPATCH_IMPORT u32 FlsAlloc(void (*)(void *));
DISPATCH_IMPORT int FlsSetValue(u32, void *);
static u32 me(void) { return GetCurrentThreadId(); }
// PE32 cleans up at thread exit in its bootstrap. Win64 uses the same
// FLS destructor path as its COM apartments.
static u32 slot = UINT32_MAX;
static void release_queue(void *);
#endif
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }
static int fail(u32 e) {
    SetLastError(e);
    return 0;
}
// WXE never wraps timer callbacks in an exception-swallowing handler.
// UOI_TIMERPROC_EXCEPTION_SUPPRESSION = FALSE is therefore idempotent.
// Desktop/station mutations and suppressing exceptions remain unsupported.
int WIN(SetUserObjectInformationW, 16)
    SetUserObjectInformationW(uintptr_t object, int index, const void *data, u32 bytes) {
    if (index != 7)
        return fail(index == 1 ? 50 : 87);
    if (object != UINTPTR_MAX)
        return fail(6);
    if (!data || bytes != sizeof(u32))
        return fail(87);
    u32 suppress;
    __builtin_memcpy(&suppress, data, sizeof suppress);
    return !suppress || fail(50);
}
int WIN(SetUserObjectInformationA, 16)
    SetUserObjectInformationA(uintptr_t object, int index, const void *data, u32 bytes) {
    return SetUserObjectInformationW(object, index, data, bytes);
}

// The WXE desktop has no active input method contexts. Disabling
// composition is idempotent. Scope a request to this process, the
// calling thread, or a live UI queue in our own process.
int WIN(ImmDisableIME, 4) ImmDisableIME(u32 thread) {
    if (!thread || thread == UINT32_MAX || thread == me())
        return 1;
    enter();
    int found = 0;
    for (int i = 0; i < THREADS; ++i)
        if (threads[i] == thread) {
            found = 1;
            break;
        }
    leave();
    return found || fail(87);
}
static u32 input_device(u32 replacement) {
    u32 device = 0, tid = me();
    enter();
    for (unsigned i = 0; i < THREADS; ++i)
        if (threads[i] == tid) {
            device = last_device[i];
            if (replacement != UINT32_MAX) last_device[i] = replacement;
            break;
        }
    leave();
    return device;
}

int WIN(GetCurrentInputMessageSource, 4) GetCurrentInputMessageSource(u32 *out) {
    if (!out) return fail(87);
    out[0] = input_device(UINT32_MAX);
    // anyUI does not distinguish physical from injected host events.
    out[1] = 0; // IMO_UNAVAILABLE
    return 1;
}

static int ensure_queue(void) {
    u32 tid = me();
    enter();
    int free_slot = -1;
    for (int i = 0; i < THREADS; i++) {
        if (threads[i] == tid) {
            leave();
            return 1;
        }
        if (!threads[i])
            free_slot = i;
    }
#ifndef _M_IX86
    if (free_slot >= 0) {
        if (slot == UINT32_MAX)
            slot = FlsAlloc(release_queue);
        if (slot == UINT32_MAX || !FlsSetValue(slot, (void *)(uintptr_t)tid)) {
            leave();
            return fail(8);
        }
    }
#endif
    if (free_slot >= 0) {
        threads[free_slot] = tid;
        last_message_time[free_slot] = last_device[free_slot] = 0;
        last_position[free_slot] = native_position[free_slot] = 0;
        queue_buttons[free_slot] = 0;
#ifdef _M_X64
        __builtin_memset(queue_keys[free_slot], 0, 256);
#endif
    }
    leave();
    return free_slot >= 0 ? 1 : fail(8);
}
#ifdef _M_IX86
int __stdcall WxeClientToScreen(u32, void *);
int __stdcall WxeScreenToClient(u32, void *);
int WIN(ClientToScreen, 8) ClientToScreen(u32 h, void *point) {
    return WxeClientToScreen(h, point);
}
int WIN(ScreenToClient, 8) ScreenToClient(u32 h, void *point) {
    return WxeScreenToClient(h, point);
}
static Owner *find_window(u32 h) {
    for (unsigned i = 0; h && i < WINDOWS; ++i)
        if (owners[i].h == h)
            return &owners[i];
    return NULL;
}

// The current keyboard layout has no composition engine. A thread still
// has a default input context, which a window can detach and reattach.
static u32 thread_imc(u32 tid) { return 0x49000000u | (tid & 0xffffff); }

u32 WIN(ImmGetContext, 4) ImmGetContext(u32 hwnd) {
    enter();
    Owner *o = find_window(hwnd);
    u32 h = o && !o->imc_detached ? thread_imc(o->tid) : 0;
    leave();
    if (!o) SetLastError(1400);
    return h;
}

u32 WIN(ImmAssociateContext, 8) ImmAssociateContext(u32 hwnd, u32 h) {
    enter();
    Owner *o = find_window(hwnd);
    if (!o || o->tid != me() || (h && h != thread_imc(o->tid))) {
        leave();
        return fail(o ? 6 : 1400);
    }
    u32 previous = o->imc_detached ? 0 : thread_imc(o->tid);
    o->imc_detached = !h;
    leave();
    SetLastError(0);
    return previous;
}

int WIN(ImmReleaseContext, 8) ImmReleaseContext(u32 hwnd, u32 h) {
    enter();
    Owner *o = find_window(hwnd);
    int valid = o && h == thread_imc(o->tid);
    leave();
    return valid;
}

int WIN(ImmGetOpenStatus, 4) ImmGetOpenStatus(u32 h) {
    if (h != thread_imc(me())) SetLastError(6);
    return 0;
}

int WIN(ImmGetConversionStatus, 12) ImmGetConversionStatus(u32 h, u32 *conversion, u32 *sentence) {
    if (h != thread_imc(me())) return fail(6);
    if (conversion) *conversion = 0;
    if (sentence) *sentence = 0;
    return 1;
}

// STM_SETIMAGE returns the old handle. Only bitmaps loaded by the dialog
// template are owned by the control, and replacing one transfers ownership.
extern int wxe_present_icon(u32 hwnd, u32 handle);
extern int wxe_present_bitmap(u32 hwnd, u32 bitmap);
extern int wxe_delete_bitmap(u32 bitmap);
u32 wxe_image_message(u32 hwnd, u32 message, u32 bitmap, int from_template, int icon) {
    enter();
    Owner *o = find_window(hwnd);
    if (!o || o->tid != me() || (o->info.style & 31) != (icon ? 3 : 14)) {
        leave();
        return 0;
    }
    u32 old = o->bitmap, serial = o->serial;
    leave();
    if (message == 0x173)
        return old;
    if (!(icon ? wxe_present_icon : wxe_present_bitmap)(hwnd, bitmap))
        return 0;
    enter();
    o = find_window(hwnd);
    int ok = o && o->serial == serial;
    if (ok) {
        o->bitmap = bitmap;
        o->resource_bitmap = from_template && !icon ? bitmap : 0;
    }
    leave();
    return from_template ? ok : old;
}

static u32 raw_owner(uintptr_t h) {
    Owner *o = find_window(h);
    return o ? o->tid : 0;
}

extern u32 __stdcall CreateMenu(void);
extern int __stdcall IsMenu(u32);
extern int __stdcall DestroyMenu(u32);
extern void wxe_init_system_menu(u32 menu, u32 style);

u32 WIN(GetSystemMenu, 8) GetSystemMenu(u32 h, int revert) {
    enter();
    Owner *owner = find_window(h);
    if (!owner || !(owner->info.style & 0x80000)) {
        leave();
        return owner ? 0 : fail(1400);
    }
    if (revert) {
        if (owner->system_menu)
            DestroyMenu(owner->system_menu);
        owner->system_menu = 0;
    } else if (!IsMenu(owner->system_menu)) {
        owner->system_menu = CreateMenu();
        if (owner->system_menu)
            wxe_init_system_menu(owner->system_menu, owner->info.style);
    }
    u32 menu = owner->system_menu;
    leave();
    return menu;
}

int WIN(IsWindow, 4) IsWindow(u32 h) {
    if (h == DESKTOP_WINDOW) return 1;
    enter();
    int valid = h && raw_owner(h) != 0;
    leave();
    return valid;
}

typedef u32 (__stdcall *WindowProc32)(u32, u32, u32, u32);
u32 WIN(CallWindowProcW, 20) CallWindowProcW(WindowProc32 proc, u32 h, u32 m, u32 w, u32 l) {
    return proc ? proc(h, m, w, l) : fail(87);
}
extern u32 wxe_ansi_proc(u32);
u32 WIN(CallWindowProcA, 20) CallWindowProcA(WindowProc32 proc, u32 h, u32 m, u32 w, u32 l) {
    return CallWindowProcW((WindowProc32)wxe_ansi_proc((u32)proc), h, m, w, l);
}

#else
static u32 raw_owner(uintptr_t h);
static void release_children(uintptr_t h);
static void discard(u32 tid, uintptr_t h);
#endif

struct WindowProperty;
static void free_properties(struct WindowProperty *list);
#include "raw_input.h"
#ifdef _M_X64
u32 WIN(GetWindowThreadProcessId, 8) GetWindowThreadProcessId(uintptr_t, u32 *);
#include "message_hooks64.h"
#include "peers64.h"
#include "window64.h"
#include "dialog64.h"
#include "erase64.h"
#include "controls64.h"
#include "dwm.h"
#include "uxtheme.h"
#include "device_notify.h"
#include "accelerator64.h"
#include "modeless64.h"
#include "toolbar64.h"
static int mdi_show(uintptr_t, int);
#else
int __stdcall GetWindowRect(uintptr_t, void *);
int __stdcall IsWindow(uintptr_t);
short __stdcall GetKeyState(int);
int __stdcall SendMessageW(u32, u32, u32, u32);
void *malloc(size_t);
#include "message_hooks64.h"
#include "accelerator64.h"
#include "dwm.h"
#include "uxtheme.h"
#endif

#ifdef _M_IX86
u32 __stdcall GetWindowLongW(u32, int);
int __stdcall GetClientRect(u32, void *);
#endif
int WIN(GetDlgCtrlID, 4) GetDlgCtrlID(uintptr_t h) { return (int)GetWindowLongW(h, -12); }

static int point_origin(uintptr_t h, u32 *origin, int *rtl) {
    if (!h || h == 1) return 1;
    if (!ClientToScreen(h, origin)) return 0;
    *rtl = !!(GetWindowLongW(h, -20) & 0x00400000); // WS_EX_LAYOUTRTL
    if (*rtl) {
        u32 rect[4];
        if (!GetClientRect(h, rect)) return 0;
        origin[0] += rect[2] - rect[0];
    }
    return 1;
}

int WIN(MapWindowPoints, 16) MapWindowPoints(uintptr_t from, uintptr_t to, u32 *points, u32 count) {
    u32 a[2] = {0}, b[2] = {0};
    int src_rtl = 0, dst_rtl = 0;
    if (count && !points) return fail(87);
    if (!point_origin(from, a, &src_rtl) || !point_origin(to, b, &dst_rtl))
        return fail(1400);
    // Offset in source coordinates, followed by reflection at the new origin.
    u32 dx = src_rtl ? b[0] - a[0] : a[0] - b[0], dy = a[1] - b[1];
    for (u32 i = 0; i < count; ++i) {
        u32 *p = points + 2ull * i;
        p[0] += dx;
        p[1] += dy;
        if (src_rtl != dst_rtl) p[0] = 0u - p[0];
    }
    if (count == 2 && src_rtl != dst_rtl && (int)points[0] > (int)points[2]) {
        u32 left = points[0];
        points[0] = points[2];
        points[2] = left;
    }
    return (dx & 0xffff) | (dy << 16);
}

#ifdef _M_IX86

int __stdcall InvalidateRect(u32, const int *, int);
int __stdcall UpdateWindow(u32);
typedef Owner SendBinding;
static SendBinding *send_binding(uintptr_t h) { return find_window(h); }
int __stdcall DefWindowProcA(u32, u32, u32, u32);
int __stdcall DefWindowProcW(u32, u32, u32, u32);
u32 __stdcall GetWindow(u32, u32);
int __stdcall ShowWindow(u32, int);
typedef int(__stdcall *EnumOwnProc)(uintptr_t, intptr_t);
int __stdcall EnumWindows(EnumOwnProc, intptr_t);
#include "sent.h"

// Resolve ownership while the window table is locked. The shared send
// queue checks the serial again before touching the destination window.
extern int wxe_local_send(u32, u32, u32, u32, int);
static uintptr_t control_message(uintptr_t h, u32 m, uintptr_t w, uintptr_t l, int wide) {
    enter();
    Owner *o = find_window(h);
    u32 serial = o && o->tid != me() ? o->serial : 0;
    leave();
    if (serial)
        return send_to_owner((WinMessage){.h = h, .msg = m, .w = w, .l = l}, wide, serial);
    if (!h || !__atomic_load_n(&hook_count, __ATOMIC_ACQUIRE)) return wxe_local_send(h, m, w, l, wide);
    const struct { uintptr_t l, w; u32 msg; uintptr_t hwnd; } call = {l, w, m, h};
    run_hook(CALL_HOOK, 0, 1, (uintptr_t)&call);
    uintptr_t result = wxe_local_send(h, m, w, l, wide);
    const struct { uintptr_t result, l, w; u32 msg; uintptr_t hwnd; } info = {result, l, w, m, h};
    run_hook(RETURN_HOOK, 0, 1, (uintptr_t)&info);
    return result;
}
// Notifications and bounded calls reach the windows of this process.
typedef struct { WinMessage m; int wide, bounded, ok; u32 ms; } Delivery;
static int __stdcall deliver_to(uintptr_t h, intptr_t data) {
    Delivery *d = (Delivery *)data;
    WinMessage m = d->m;
    m.h = h;
    enter();
    Owner *o = find_window(h);
    u32 serial = o ? o->serial : 0, tid = o ? o->tid : 0;
    leave();
    if (!tid) d->ok = fail(1400);
    else if (tid == me()) d->m.ticks = control_message(h, m.msg, m.w, m.l, d->wide);
    else if (!d->bounded) d->ok &= queue_send(m, d->wide, serial, 1) != 0;
    else {
        int done = 1;
        d->m.ticks = queue_bounded(m, d->wide, serial, 0, SEND_MESSAGE, d->ms, &done);
        d->ok &= done;
    }
    return 1;
}
static int deliver_all(Delivery *d) {
    if (d->m.h == 0xffff) return EnumWindows(deliver_to, (intptr_t)d) && (d->bounded || d->ok);
    deliver_to(d->m.h, (intptr_t)d);
    return d->ok;
}
static int notify_message(uintptr_t h, u32 m, uintptr_t w, uintptr_t l, int wide) {
    // System messages carrying caller-owned buffers cannot outlive this call.
    switch (m) {
    case 1: case 0x0c: case 0x0d: case 0x1a: case 0x1b: case 0x24: case 0x2b: case 0x2c: case 0x2d: case 0x39:
    case 0x46: case 0x47: case 0x4a: case 0x4e: case 0x53: case 0x7c: case 0x7d: case 0x81: case 0x83:
    case 0x214: case 0x216: case 0x2e0: return fail(1159);
    }
    return deliver_all(&(Delivery){{.h = h, .msg = m, .w = w, .l = l}, wide, 0, 1, 0});
}
int WIN(SendNotifyMessageW, 16) SendNotifyMessageW(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    return notify_message(h, m, w, l, 1);
}
int WIN(SendNotifyMessageA, 16) SendNotifyMessageA(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    return notify_message(h, m, w, l, 0);
}
static int message_timeout(uintptr_t h, u32 m, uintptr_t w, uintptr_t l, u32 ms, uintptr_t *out, int wide) {
    Delivery d = {{.h = h, .msg = m, .w = w, .l = l}, wide, 1, 1, ms};
    int ok = deliver_all(&d);
    if (out) *out = ok && h != 0xffff ? d.m.ticks : 0;
    return ok;
}
// Hung receivers are only recognised by the timeout, so the flags do not matter.
int WIN(SendMessageTimeoutW, 28) SendMessageTimeoutW(uintptr_t h, u32 m, uintptr_t w, uintptr_t l, u32 flags, u32 ms, uintptr_t *out) {
    return (void)flags, message_timeout(h, m, w, l, ms, out, 1);
}
int WIN(SendMessageTimeoutA, 28) SendMessageTimeoutA(uintptr_t h, u32 m, uintptr_t w, uintptr_t l, u32 flags, u32 ms, uintptr_t *out) {
    return (void)flags, message_timeout(h, m, w, l, ms, out, 0);
}
// Releases the sender of the innermost message this thread is handling.
int WIN(ReplyMessage, 4) ReplyMessage(uintptr_t result) {
    enter();
    Sent *s = NULL;
    for (unsigned i = 0; i < THREADS; ++i)
        if (sends[i].state == SENT_RUNNING && sends[i].target == me() && (!s || sends[i].ticket > s->ticket)) s = sends + i;
    int waiting = s && s->sender;
    if (waiting) finish_send(s, result, SENT_DONE);
    leave();
    return waiting;
}
static int __stdcall show_popup(uintptr_t h, intptr_t data) {
    const uintptr_t *owner = (const uintptr_t *)data;
    if (GetWindow(h, 4) == owner[0]) ShowWindow(h, owner[1] ? 8 : 0);
    return 1;
}
int WIN(ShowOwnedPopups, 8) ShowOwnedPopups(uintptr_t h, int show) {
    const uintptr_t owner[2] = {h, show};
    return IsWindow(h) ? (EnumWindows(show_popup, (intptr_t)owner), 1) : fail(1400);
}
// There is no MDICLIENT class, so frames and documents are ordinary windows.
int WIN(DefFrameProcA, 20) DefFrameProcA(u32 h, u32 client, u32 m, u32 w, u32 l) { return (void)client, DefWindowProcA(h, m, w, l); }
int WIN(DefFrameProcW, 20) DefFrameProcW(u32 h, u32 client, u32 m, u32 w, u32 l) { return (void)client, DefWindowProcW(h, m, w, l); }
int WIN(DefMDIChildProcA, 16) DefMDIChildProcA(u32 h, u32 m, u32 w, u32 l) { return DefWindowProcA(h, m, w, l); }
int WIN(DefMDIChildProcW, 16) DefMDIChildProcW(u32 h, u32 m, u32 w, u32 l) { return DefWindowProcW(h, m, w, l); }
int WIN(TranslateMDISysAccel, 8) TranslateMDISysAccel(u32 client, const void *message) { return (void)client, (void)message, 0; }

int WIN(SendMessageW, 16) SendMessageW(u32 h, u32 m, u32 w, u32 l) {
    return control_message(h, m, w, l, 1);
}
int WIN(SendMessageA, 16) SendMessageA(u32 h, u32 m, u32 w, u32 l) {
    return control_message(h, m, w, l, 0);
}

Annotation **wxe_acc_lock(u32 hwnd, u32 *serial) {
    enter();
    Owner *o = find_window(hwnd);
    if (!o || (*serial && *serial != o->serial)) {
        leave();
        return NULL;
    }
    *serial = o->serial;
    return &o->annotations;
}

void wxe_acc_unlock(void) { leave(); }

// Native controls receive their input from the owning anyUI window.
// Snapshot HWNDs before asking the UI host about visibility or focus.
int wxe_dialog_target(u32 dialog, u32 target) {
    enter();
    Owner *root = find_window(dialog);
    Owner *child = find_window(target);
    int valid = root && root->tid == me() && child && child->root == dialog;
    leave();
    return valid;
}

u32 WIN(GetNextDlgTabItem, 12) GetNextDlgTabItem(u32 dialog, u32 current, int back) {
    u32 tabs[WINDOWS], n = 0;
    enter();
    Owner *root = find_window(dialog);
    Owner *start = find_window(current);
    if (!root || root->tid != me() || (current && (!start || start->root != dialog))) {
        leave();
        return fail(1400);
    }
    int index = start && start != root ? (int)(start - owners) : (back ? 0 : WINDOWS - 1);
    for (int step = 0; step < WINDOWS; ++step) {
        index = (index + (back ? WINDOWS - 1 : 1)) % WINDOWS;
        const Owner *o = &owners[index];
        if (o->h && o->root == dialog && o != root && (o->info.style & 0x10000))
            tabs[n++] = o->h;
    }
    leave();
    for (u32 i = 0; i < n; ++i)
        if (wxe_call(0x130, tabs[i], 0, 0, 0) && wxe_call(0x148, tabs[i], 0, 0, 0))
            return tabs[i];
    return 0;
}

int bind_window(u32 h, WindowInfo info) {
    if (!ensure_queue())
        return 0;
    u8 *extra = info.extra_size ? calloc(info.extra_size, 1) : NULL;
    if (info.extra_size && !extra)
        return fail(8);
    enter();
    Owner *parent = info.style & 0x40000000 ? find_window(info.parent) : NULL;
    for (unsigned i = 0; i < WINDOWS; i++)
        if (!owners[i].h) {
            if (!++generation)
                ++generation;
            owners[i] = (Owner){.serial = generation, .h = h, .tid = me(),
                                .root = parent ? parent->root : h,
                                .scroll = {{.max = 100}, {.max = 100}, {0}},
                                .info = info, .extra = extra};
            leave();
            return 1;
        }
    leave();
    if (extra)
        free(extra);
    return fail(8);
}

enum {
    GWL_USERDATA = -21,
    GWL_EXSTYLE = -20,
    GWL_STYLE = -16,
    GWL_ID = -12,
    GWL_HWNDPARENT = -8,
    GWL_HINSTANCE = -6,
    GWL_WNDPROC = -4,
    DWL_MSGRESULT = 0,
    DWL_DLGPROC = 4,
    DWL_USER = 8
};
// Copy the current procedure under the queue lock, then invoke it with
// the lock released. The kernel knows only the original class procedure.
u32 wxe_button_dialog_code(u32 hwnd) {
    enter();
    Owner *owner = find_window(hwnd);
    u32 code = 0;
    if (owner && owner->info.button) {
        code = 0x2000; // DLGC_BUTTON
        switch (owner->info.style & 15) {
        case 0: case 12: case 14: code |= 0x20; break; // DLGC_UNDEFPUSHBUTTON
        case 1: case 13: case 15: code |= 0x10; break; // DLGC_DEFPUSHBUTTON
        case 4: case 9: code |= 0x40; break; // DLGC_RADIOBUTTON
        case 7: code = 0x100; break; // Group boxes behave as static labels.
        }
    }
    leave();
    return code;
}

const u16 *wxe_builtin_name(u32 h) {
    enter();
    Owner *owner = find_window(h);
    const u16 *name = owner ? owner->info.builtin_name : NULL;
    leave();
    return name;
}

int wxe_richedit_target(u32 h) {
    enter();
    Owner *owner = find_window(h);
    int rich = owner && owner->info.rich_edit;
    leave();
    return rich;
}
u32 wxe_window_proc(u32 h) {
    enter();
    Owner *owner = find_window(h);
    u32 proc = owner ? owner->info.proc : 0;
    leave();
    return proc;
}
u32 wxe_own_proc(u32 h) {
    enter();
    Owner *owner = find_window(h);
    u32 proc = owner && owner->tid == me() ? owner->info.proc : 0;
    leave();
    return proc;
}
extern int __stdcall wxe_control_w(u32, u32, u32, u32);
extern int __stdcall wxe_control_a(u32, u32, u32, u32);
extern int wxe_base_class(u32);
static u32 window_long(u32 h, int index, int write, u32 value, int wide) {
    if (h == DESKTOP_WINDOW) {
        if (write) return fail(5);
        return index == -16 ? (u32)DESKTOP_STYLE : 0;
    }
    enter();
    Owner *owner = find_window(h);
    if (!owner) {
        leave();
        return fail(1400); // ERROR_INVALID_WINDOW_HANDLE
    }
    WindowInfo *info = &owner->info;
    if (index >= 0 && !info->dialog_proc) {
        // cbWndExtra uses byte offsets, including unaligned LONGs. Keep
        // the copy under the same lock as destruction and other writers.
        if ((u32)index + sizeof(u32) > info->extra_size) {
            leave();
            return fail(1413);
        }
        u32 old;
        __builtin_memcpy(&old, owner->extra + index, sizeof(old));
        if (write)
            __builtin_memcpy(owner->extra + index, &value, sizeof(value));
        leave();
        return old;
    }
    u32 *field = NULL;
    switch (index) {
    case GWL_USERDATA:
        field = &owner->user;
        break;
    case GWL_EXSTYLE:
        field = &info->extended;
        break;
    case GWL_STYLE:
        field = &info->style;
        break;
    case GWL_ID:
        field = &info->id;
        break;
    case GWL_HWNDPARENT:
        field = &info->parent;
        break;
    case GWL_HINSTANCE:
        field = &info->instance;
        break;
    case GWL_WNDPROC:
        if (info->proc || info->style & 0x40000000u)
            field = &info->proc;
        break;
    case DWL_MSGRESULT:
        if (info->dialog_proc)
            field = &owner->dialog_result;
        break;
    case DWL_DLGPROC:
        if (info->dialog_proc)
            field = &info->dialog_proc;
        break;
    case DWL_USER:
        if (info->dialog_proc)
            field = &owner->dialog_user;
        break;
    }
    int subclass = (index == GWL_WNDPROC || index == DWL_DLGPROC) && value;
    if (!field || (write && !subclass && index != GWL_USERDATA && index != DWL_MSGRESULT && index != DWL_USER)) {
        leave();
        return fail(field ? 50 : 1413); // unsupported mutation or invalid index
    }
    u32 old = *field;
    if (index == GWL_WNDPROC) {
        if (!old)
            old = wide ? U(wxe_control_w) : U(wxe_control_a);
        if (!wide) old = wxe_ansi_proc(old);
        if (value == U(wxe_control_w) || value == U(wxe_control_a) || wxe_base_class(value) >= 0)
            value = 0;
    }
    if (write)
        *field = value;
    int query_child = index == GWL_STYLE && !info->proc && owner->tid == me();
    leave();
    // The host can also change the visibility of controls in a rebar.
    // Never hold the queue lock across a synchronous host request.
    if (query_child) {
        old &= ~0x18000000u;
        if (wxe_call(0x130, h, 0, 0, 0))
            old |= 0x10000000;
        if (!wxe_call(0x148, h, 0, 0, 0))
            old |= 0x08000000;
    }
    return old;
}
u32 WIN(GetWindowLongW, 8) GetWindowLongW(u32 h, int index) { return window_long(h, index, 0, 0, 1); }
u32 WIN(GetWindowLongA, 8) GetWindowLongA(u32 h, int index) { return window_long(h, index, 0, 0, 0); }
// A hidden dialog need not be minimized. Use the same style bits as PE64.
int WIN(IsIconic, 4) IsIconic(u32 h) {
    return (GetWindowLongW(h, GWL_STYLE) & 0x20000000u) != 0;
}
int WIN(IsZoomed, 4) IsZoomed(u32 h) {
    return (GetWindowLongW(h, GWL_STYLE) & 0x01000000u) != 0;
}
u32 WIN(SetWindowLongW, 12) SetWindowLongW(u32 h, int index, u32 value) {
    return window_long(h, index, 1, value, 1);
}
u32 WIN(SetWindowLongA, 12) SetWindowLongA(u32 h, int index, u32 value) {
    return window_long(h, index, 1, value, 0);
}
#endif
// Scroll state is owned by the HWND. Keep updates atomic across range,
// page and position changes, then invalidate outside the window lock.
typedef struct {
    u32 size, mask;
    int min, max;
    u32 page;
    int pos, track;
} ScrollInfo;
enum { SC_RANGE = 1, SC_PAGE = 2, SC_POS = 4, SC_TRACK = 16 };

static int scroll_info(uintptr_t h, u32 bar, ScrollInfo *info, int set, int redraw, int *old) {
    if (bar > 2 || !info || (info->size != sizeof(*info) && info->size != 24) ||
        (info->mask & ~31u) || (info->size == 24 && (info->mask & SC_TRACK)))
        return fail(87);
    u32 mask = info->mask;
    if (set && (mask & SC_RANGE) &&
        (info->min > info->max || (int64_t)info->max - info->min > INT32_MAX))
        return fail(87);
    enter();
#ifdef _M_IX86
    Owner *b = find_window(h);
#else
    Window64 *b = h ? binding(h) : NULL;
#endif
    if (!b) {
        leave();
        return fail(1400);
    }
    ScrollState *s = &b->scroll[bar];
    if (old) *old = s->pos;
    if (set) {
        if (mask & SC_RANGE) {
            s->min = info->min;
            s->max = info->max;
        }
        if (mask & SC_PAGE) s->page = info->page;
        if (mask & SC_POS) s->pos = info->pos;
        u32 count = (u32)(s->max - s->min) + 1;
        if (s->page > count) s->page = count;
        int last = s->max - (s->page ? (int)(s->page - 1) : 0);
        if (s->pos < s->min) s->pos = s->min;
        if (s->pos > last) s->pos = last;
    } else {
        if (mask & SC_RANGE) {
            info->min = s->min;
            info->max = s->max;
        }
        if (mask & SC_PAGE) info->page = s->page;
        if (mask & SC_TRACK) info->track = s->pos;
    }
    if (set || (mask & SC_POS)) info->pos = s->pos;
    leave();
    if (set && redraw) InvalidateRect(h, NULL, 0);
    return 1;
}
int WIN(GetScrollInfo, 12) GetScrollInfo(uintptr_t h, u32 bar, ScrollInfo *info) {
    return scroll_info(h, bar, info, 0, 0, NULL);
}
int WIN(SetScrollInfo, 16) SetScrollInfo(uintptr_t h, u32 bar, const ScrollInfo *info, int redraw) {
    if (!info || (info->size != 24 && info->size != sizeof(*info))) return fail(87);
    ScrollInfo copy = {.size = info->size, .mask = info->mask, .min = info->min,
                       .max = info->max, .page = info->page, .pos = info->pos};
    return scroll_info(h, bar, &copy, 1, redraw, NULL) ? copy.pos : 0;
}
int WIN(GetScrollRange, 16) GetScrollRange(uintptr_t h, u32 bar, int *min, int *max) {
    ScrollInfo info = {.size = sizeof(info), .mask = SC_RANGE};
    if (!min || !max) return fail(87);
    if (!GetScrollInfo(h, bar, &info)) return 0;
    *min = info.min;
    *max = info.max;
    return 1;
}
int WIN(SetScrollRange, 20) SetScrollRange(uintptr_t h, u32 bar, int min, int max, int redraw) {
    ScrollInfo info = {.size = sizeof(info), .mask = SC_RANGE, .min = min, .max = max};
    return scroll_info(h, bar, &info, 1, redraw, NULL);
}
int WIN(GetScrollPos, 8) GetScrollPos(uintptr_t h, u32 bar) {
    ScrollInfo info = {.size = sizeof(info), .mask = SC_POS};
    return GetScrollInfo(h, bar, &info) ? info.pos : 0;
}
int WIN(SetScrollPos, 16) SetScrollPos(uintptr_t h, u32 bar, int pos, int redraw) {
    ScrollInfo info = {.size = sizeof(info), .mask = SC_POS, .pos = pos};
    int old;
    return scroll_info(h, bar, &info, 1, redraw, &old) ? old : 0;
}

#include "window_props.h"
#include "rectangles.h"
#include "win_events.h"

enum { TOUCH_DEFAULT, TOUCH_CLIENT, TOUCH_NONE };
int WIN(RegisterTouchHitTestingWindow, 8) RegisterTouchHitTestingWindow(uintptr_t hwnd, u32 policy) {
    if (policy > TOUCH_NONE)
        return fail(87);
    enter();
#ifdef _M_IX86
    Owner *window = find_window(hwnd);
#else
    Window64 *window = hwnd ? binding(hwnd) : NULL;
#endif
    if (window)
        window->touch_policy = policy;
    leave();
    return window ? 1 : fail(1400);
}

// Called under the queue lock for native WM_TOUCHHITTESTING only. DEFAULT
// allows registered descendants, NONE excludes the entire subtree. Never
// derive a touch hit test from a mouse event.
static int permits_touch_test(uintptr_t hwnd) {
    for (unsigned depth = 0; hwnd && depth < WINDOWS; ++depth) {
#ifdef _M_IX86
        const Owner *window = find_window(hwnd);
        if (!window) return 0;
        uintptr_t parent = window->info.style & 0x40000000u ? window->info.parent : 0;
#else
        const Window64 *window = binding(hwnd);
        if (!window) return 0;
        uintptr_t parent = window->child_of;
#endif
        if (window->touch_policy == TOUCH_NONE || (!depth && window->touch_policy != TOUCH_CLIENT))
            return 0;
        if (!parent) return 1;
        hwnd = parent;
    }
    return 0;
}

// Only WS_CHILD links establish descent. An owned popup has an owner,
// but is never a child of that window. Keep a single consistent snapshot.
static int child_locked(uintptr_t parent, uintptr_t hwnd) {
    if (!parent || !hwnd || parent == hwnd)
        return 0;
    for (unsigned depth = 0; hwnd && depth < WINDOWS; ++depth) {
#ifdef _M_IX86
        const Owner *window = find_window(hwnd);
        if (!window) break;
        uintptr_t next = window->info.style & 0x40000000u ? window->info.parent : 0;
#else
        const Window64 *window = binding(hwnd);
        if (!window) break;
        uintptr_t next = child_parent(window);
#endif
        if (hwnd == parent) return 1;
        hwnd = next;
    }
    return 0;
}

int WIN(IsChild, 8) IsChild(uintptr_t parent, uintptr_t hwnd) {
    enter();
    int found = child_locked(parent, hwnd);
    leave();
    return found;
}

#ifdef _M_IX86
typedef int (__stdcall *EnumChildProc)(u32, intptr_t);
static int enumerate_windows(u32 parent, u32 tid, EnumChildProc callback, intptr_t data) {
    if (!callback) return fail(87);
    // Snapshot generations under the queue lock. A callback can destroy
    // an entire page and create new controls in those same slots.
    struct { u32 slot, serial; } items[WINDOWS];
    unsigned count = 0;
    enter();
    for (unsigned i = 0; i < WINDOWS; ++i) {
        const Owner *o = owners + i;
        if (!o->h || o->info.parent == UINT32_MAX - 2 || (tid && o->tid != tid))
            continue;
        if (parent ? child_locked(parent, o->h) : !(o->info.style & 0x40000000u)) {
            items[count].slot = i;
            items[count++].serial = o->serial;
        }
    }
    leave();
    for (unsigned i = 0; i < count; ++i) {
        enter();
        const Owner *o = owners + items[i].slot;
        u32 h = o->serial == items[i].serial ? o->h : 0;
        leave();
        if (h && !callback(h, data))
            return 0;
    }
    return !tid || count;
}
int WIN(EnumChildWindows, 12) EnumChildWindows(u32 parent, EnumChildProc callback, intptr_t data) {
    return enumerate_windows(parent, 0, callback, data);
}
int WIN(EnumWindows, 8) EnumWindows(EnumChildProc callback, intptr_t data) {
    return enumerate_windows(0, 0, callback, data);
}
int WIN(EnumThreadWindows, 12) EnumThreadWindows(u32 tid, EnumChildProc callback, intptr_t data) {
    return enumerate_windows(0, tid ? tid : me(), callback, data);
}
#include "keynames32.h"
#include "ime32.h"
#include "clipboard64.h"
#endif

// Take one snapshot under the message queue lock. GA_PARENT excludes
// owners, GA_ROOT walks only WS_CHILD parents, GA_ROOTOWNER also follows
// owners of top-level windows. No callback or anyUI IPC while locked.
uintptr_t WIN(GetAncestor, 8) GetAncestor(uintptr_t hwnd, u32 kind) {
    if (kind < 1 || kind > 3)
        return fail(87);
    if (hwnd == DESKTOP_WINDOW) return kind == 1 ? 0 : hwnd;
    uintptr_t result = 0;
#ifdef _M_X64
    PeerInfo peer;
    sync_container(hwnd);
    enter();
    int local = hwnd && raw_owner(hwnd);
    leave();
    for (unsigned depth = 0; !local && depth < WINDOWS && peer_info(hwnd, &peer); ++depth) {
        if (kind == 1) return peer.child ? peer.parent : 1;
        if (!peer.child && (kind == 2 || !peer.parent)) return hwnd;
        hwnd = peer.parent;
    }
#endif
    enter();
    for (unsigned depth = 0; hwnd && depth < WINDOWS; ++depth) {
#ifdef _M_IX86
        const Owner *window = find_window(hwnd);
        if (!window) break;
        uintptr_t parent = window->info.parent;
        u32 style = window->info.style;
#else
        const Window64 *window = binding(hwnd);
        if (!window) {
            // A top-level window of a system class has no record here.
            if (raw_owner(hwnd)) result = kind == 1 ? DESKTOP_WINDOW : hwnd;
            break;
        }
        uintptr_t parent = window->parent;
        u32 style = window->style | (window->child_of ? 0x40000000u : 0);
#endif
        int child = (style & 0x40000000u) != 0;
        int message_only = parent == UINTPTR_MAX - 2;
        if (kind == 1) {
            // WXE exposes the desktop through the pseudo-handle 1.
            result = child || message_only ? parent : 1;
            break;
        }
        if (!parent || parent == 1 || message_only || (!child && kind == 2)) {
            result = hwnd;
            break;
        }
        hwnd = parent;
    }
    leave();
    return result ? result : fail(1400);
}

// DragAcceptFiles changes the WS_EX_ACCEPTFILES subscription on an
// existing process window. Native file drops still need shell transport.
void WIN(DragAcceptFiles, 8) DragAcceptFiles(uintptr_t hwnd, int accept) {
    enter();
#ifdef _M_IX86
    Owner *window = find_window(hwnd);
    u32 *style = window ? &window->info.extended : NULL;
#else
    Window64 *window = binding(hwnd);
    u32 *style = window ? &window->extended : NULL;
#endif
    if (style) {
        if (accept) *style |= 0x10;
        else *style &= ~0x10u;
    }
    leave();
    if (!style) SetLastError(1400);
}

// A process may confine its virtual pointer. The compositor's shared
// desktop pointer and other processes' input are never moved or captured.
DISPATCH_IMPORT int __stdcall GetSystemMetrics(int);
#ifndef _M_IX86
DISPATCH_IMPORT int WxeNativeCursorPos(int *);
#endif
static int cursor_limited, cursor_area[4];

// A program that hides, clips and recenters its pointer steers with it and
// must be able to turn without end. The native pointer then reports relative
// motion, which moves this virtual one inside the clip.
int wxe_capture_pointer(int);
uintptr_t WIN(GetFocus, 0) GetFocus(void);
static int pointer_relative, pointer_exclusive, pointer_virtual[2];

static int cursor_bounds(int *rect) {
    enter();
    int limited = cursor_limited;
    if (limited)
        for (unsigned i = 0; i < 4; ++i) rect[i] = cursor_area[i];
    leave();
    return limited;
}

int WIN(GetClipCursor, 4) GetClipCursor(int *rect) {
    if (!rect) return fail(87);
    int area[4];
    if (!cursor_bounds(area)) {
        area[0] = area[1] = 0;
        area[2] = GetSystemMetrics(0);
        area[3] = GetSystemMetrics(1);
        if (area[2] <= 0 || area[3] <= 0) return fail(5);
    }
    for (unsigned i = 0; i < 4; ++i) rect[i] = area[i];
    return 1;
}

int WIN(ClipCursor, 4) ClipCursor(const int *rect) {
    int area[4];
    if (rect) {
        int w = GetSystemMetrics(0), h = GetSystemMetrics(1);
        if (w <= 0 || h <= 0) return fail(5);
        area[0] = rect[0] < 0 ? 0 : rect[0];
        area[1] = rect[1] < 0 ? 0 : rect[1];
        area[2] = rect[2] > w ? w : rect[2];
        area[3] = rect[3] > h ? h : rect[3];
        if (area[0] >= area[2] || area[1] >= area[3]) return fail(87);
    }
    enter();
    int exclusive = pointer_exclusive;
    leave();
    if (!rect && !exclusive) wxe_capture_pointer(0);
    enter();
    cursor_limited = rect != NULL;
    if (!rect && !exclusive) pointer_relative = 0;
#ifndef _M_IX86
    cursor_offset[0] = cursor_offset[1] = 0;
#endif
    if (rect)
        for (unsigned i = 0; i < 4; ++i) cursor_area[i] = area[i];
    leave();
    return 1;
}

static void confine_point(int *point, const int *area) {
    for (unsigned i = 0; i < 2; ++i) {
        if (point[i] < area[i]) point[i] = area[i];
        if (point[i] >= area[i + 2]) point[i] = area[i + 2] - 1;
    }
}

#ifdef _M_IX86
int WIN(GetCursorPos, 4) GetCursorPos(int *pt) {
#else
DISPATCH_IMPORT int GetCursorPos(int *);
int WIN(WxeCursorPos, 4) WxeCursorPos(int *pt) {
#endif
    if (!pt) return fail(87);
    int area[4];
    int limited = cursor_bounds(area);
    enter();
    int relative = (limited || pointer_exclusive) && pointer_relative;
    if (relative) {
        pt[0] = pointer_virtual[0];
        pt[1] = pointer_virtual[1];
    }
    leave();
    if (relative) return 1;
#ifdef _M_IX86
    int available = wxe_call(0x13c, U(pt), 0, 0, 0);
#else
    int available = WxeNativeCursorPos(pt);
#endif
    // A one-pixel clip fixes the position even before the first event.
    if (!available) {
        if (!limited || area[2] - area[0] != 1 || area[3] - area[1] != 1) return 0;
        pt[0] = area[0]; pt[1] = area[1];
    }
#ifndef _M_IX86
    if (available && limited) {
        enter();
        Window64 *b = capture_window ? binding(capture_window) : NULL;
        if (b && b->tid == me()) {
            pt[0] += cursor_offset[0];
            pt[1] += cursor_offset[1];
        }
        leave();
    }
#endif
    if (limited) confine_point(pt, area);
    return 1;
}

int WIN(SetCursorPos, 8) SetCursorPos(int x, int y) {
    int pos[2], target[] = {x, y}, area[4];
    if (cursor_bounds(area)) {
        confine_point(target, area);
        enter();
        int relative = pointer_relative;
        leave();
        if (relative || (GetFocus() && wxe_capture_pointer(1))) {
            enter();
            pointer_relative = cursor_limited || pointer_exclusive;
            pointer_virtual[0] = target[0];
            pointer_virtual[1] = target[1];
            leave();
            return 1;
        }
    }
#ifndef _M_IX86
    // Recenter only this thread's captured, clipped pointer. Keep the
    // physical pointer intact so subsequent motion produces a fresh delta.
    if (WxeNativeCursorPos(pos)) {
        enter();
        Window64 *b = capture_window ? binding(capture_window) : NULL;
        if (cursor_limited && b && b->tid == me()) {
            confine_point(target, cursor_area);
            cursor_offset[0] = target[0] - pos[0];
            cursor_offset[1] = target[1] - pos[1];
            leave();
            return 1;
        }
        leave();
    }
#endif
    if (GetCursorPos(pos) && pos[0] == target[0] && pos[1] == target[1]) return 1;
    return fail(5);
}

#ifdef _M_IX86
// DirectInput acquired the mouse for itself, or gave it back. Its programs
// want motion without an end at the edge of the screen. Returns whether the
// pointer is captured. Only the thread of the window can change that, so
// DirectInput asks again with the next event.
u32 __stdcall GetForegroundWindow(void);
int wxe_exclusive_pointer(int on) {
    int pos[2] = {0, 0};
    enter();
    int owned = pointer_exclusive, limited = cursor_limited;
    leave();
    if (!on == !owned) return owned;
    if (on) {
        GetCursorPos(pos);
        if (!GetForegroundWindow() || !wxe_capture_pointer(2)) return 0;
    } else if (!wxe_capture_pointer(limited))
        return 1;
    enter();
    pointer_exclusive = on;
    pointer_relative = on || limited;
    if (on) {
        pointer_virtual[0] = pos[0];
        pointer_virtual[1] = pos[1];
    }
    leave();
    return on;
}
#endif

// Native mouse coordinates are client relative except for wheel messages.
// Apply the screen-space clip before capture and child hit testing.
static void confine_mouse(uint64_t *event) {
    int area[4];
    if (event[1] < 0x200 || event[1] > 0x20e || !cursor_bounds(area)) return;
    int wheel = event[1] == 0x20a || event[1] == 0x20e;
    int point[] = {(int16_t)event[3], (int16_t)(event[3] >> 16)};
    if (!wheel) MapWindowPoints(event[0], 0, (u32 *)point, 1);
    confine_point(point, area);
    if (!wheel) MapWindowPoints(0, event[0], (u32 *)point, 1);
    event[3] = ((u32)point[0] & 0xffff) | ((u32)point[1] << 16);
}

// Turn relative motion into the position that the program expects. Returns
// whether the event belongs to a captured pointer.
static int relative_mouse(uint64_t *event, int *motion) {
    if (event[1] < 0x200 || event[1] > 0x209) return 0;
    enter();
    if (event[1] == 0x200) {
        u32 packed = (u32)event[2] >> 16;
        event[2] &= 0xffff;
        pointer_relative = packed && (cursor_limited || pointer_exclusive);
        motion[0] = (signed char)packed;
        motion[1] = (signed char)(packed >> 8);
        // The cursor rests while DirectInput owns the mouse.
        if (pointer_relative && !pointer_exclusive) {
            pointer_virtual[0] += motion[0];
            pointer_virtual[1] += motion[1];
            confine_point(pointer_virtual, cursor_area);
        }
    }
    int relative = pointer_relative, point[] = {pointer_virtual[0], pointer_virtual[1]};
    leave();
    if (relative) {
        MapWindowPoints(0, event[0], (u32 *)point, 1);
        event[3] = ((u32)point[0] & 0xffff) | ((u32)point[1] << 16);
    }
    return relative;
}

#include "user_timers.h"
#ifdef _M_X64
int WIN(PostMessageW,16) PostMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
#else
int __stdcall PostMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
u32 __stdcall GetWindowThreadProcessId(uintptr_t, u32 *);
int __stdcall GetClientRect(uintptr_t, void *);
#endif
#include "mouse_tracking.h"
static void discard(u32 tid, uintptr_t h) {
    discard_tracking(tid,h);
    discard_user_timers(tid, h);
    u32 keep = 0;
    for (u32 i = 0; i < count; i++)
        if (queue[i].tid != tid || (h && queue[i].data.h != h))
            queue[keep++] = queue[i];
    count = keep;
}
#ifdef _M_IX86
static void power_release_window(uintptr_t);
static void release_owner(Owner *owner) {
    power_release_window(owner->h);
    raw_destroy(owner->h);
    if (owner->resource_bitmap)
        wxe_delete_bitmap(owner->resource_bitmap);
    if (owner->system_menu)
        DestroyMenu(owner->system_menu);
    free_properties(owner->properties);
    wxe_acc_destroy(owner->annotations);
    wxe_release_window_dc(owner->h);
    if (owner->extra)
        free(owner->extra);
    *owner = (Owner){0};
}
void unbind_window(u32 h) {
    enter();
    for (unsigned i = 0; i < WINDOWS; i++)
        if (owners[i].tid == me() && (owners[i].root == h || owners[i].h == h ||
                                      ((owners[i].info.style & 0x40000000) && owners[i].info.parent == h))) {
            discard(me(), owners[i].h);
            release_owner(&owners[i]);
        }
    leave();
}
void release_queue(void) {
    u32 tid = me();
    enter();
    release_sends(tid);
    for (unsigned i = 0; i < WINDOWS; i++)
        if (owners[i].tid == tid)
            release_owner(&owners[i]);
#else
static void release_queue(void *token) {
    u32 tid = (u32)(uintptr_t)token;
    enter();
    release_sends(tid);
    raw_release_thread(tid);
    release_positions(tid);
    release_message_hooks(tid);
    if (clipboard_thread == tid) {
        clipboard_thread = 0;
        clipboard_window = 0;
    }
    for (unsigned i = 0; i < WINDOWS; ++i)
        if (bindings[i].tid == tid)
            release_binding(&bindings[i]);
#endif
    for (unsigned i = 0; i < THREADS; i++)
        if (threads[i] == tid) {
            for (unsigned j = 0; j < THREADS; ++j)
                attached[i][j] = attached[j][i] = 0;
            threads[i] = 0;
        }
    for (unsigned i = 0; i < 64; ++i)
        if (hooks[i].owner == tid)
            hooks[i] = (EventHook){0};
    discard(tid, 0);
    leave();
#ifdef _M_IX86
    enter();
    release_message_hooks(tid);
    leave();
    extern void wxe_release_thread_dcs(void);
    wxe_release_thread_dcs();
#endif
}
u32 WIN(GetWindowThreadProcessId, 8) GetWindowThreadProcessId(uintptr_t h, u32 *pid) {
    if (!h)
        return fail(1400);
    if (h == DESKTOP_WINDOW) {
        if (pid) *pid = DESKTOP_PROCESS;
        return DESKTOP_THREAD;
    }
#ifdef _M_IX86
    enter();
    Owner *owner = find_window(h);
    u32 tid = owner ? owner->tid : 0;
    leave();
#else
    enter();
    u32 tid = raw_owner(h);
    leave();
    PeerInfo peer;
    if (!tid && peer_info(h, &peer)) {
        if (pid) *pid = peer.pid;
        return peer.tid;
    }
#endif
    if (!tid)
        return fail(1400);
    if (pid)
#ifdef _M_IX86
        *pid = DWORD(teb() + 0x20);
#else
        *pid = GetCurrentProcessId();
#endif
    return tid;
}
// WXE publishes the foreground top-level window for this process.
// Return it only on the owning input thread.
#ifdef _M_IX86
u32 __stdcall GetForegroundWindow(void);
#else
DISPATCH_IMPORT uintptr_t GetForegroundWindow(void);
#endif
static unsigned queue_slot(u32 tid) {
    for (unsigned i = 0; tid && i < THREADS; ++i)
        if (threads[i] == tid) return i;
    return THREADS;
}

static int shared_input(u32 a, u32 b);
int WIN(AttachThreadInput, 12) AttachThreadInput(u32 a, u32 b, int attach) {
    if (!a || !b || a == b) return fail(87);
    enter();
    unsigned x = queue_slot(a), y = queue_slot(b);
    if (x == THREADS || y == THREADS || (!attach && !attached[x][y])) {
        leave();
        return fail(87);
    }
#ifdef _M_X64
    // Reset both input groups before the link is changed.
    for (unsigned i = 0; i < THREADS; ++i)
        if (threads[i] && (shared_input(a, threads[i]) || shared_input(b, threads[i])))
            __builtin_memset(queue_keys[i], 0, 256);
#endif
    attached[x][y] = attached[y][x] = !!attach;
    leave();
    return 1;
}

// The native compositor still delivers events to each surface's owner.
// Attached WXE threads share the active window and staged input status,
// but never consume another thread's posted commands or sent callbacks.
static int shared_input(u32 a, u32 b) {
    if (a == b) return 1;
    unsigned x = queue_slot(a), y = queue_slot(b);
    if (x == THREADS || y == THREADS) return 0;
    unsigned char visited[THREADS] = {0}, work[THREADS];
    unsigned count = 1;
    visited[x] = 1;
    work[0] = x;
    for (unsigned i = 0; i < count; ++i)
        for (unsigned j = 0; j < THREADS; ++j)
            if (attached[work[i]][j] && !visited[j]) {
                if (j == y) return 1;
                visited[j] = 1;
                work[count++] = j;
            }
    return 0;
}
#ifdef _M_X64
// The anyOS compositor provides the desktop, but no Windows shell has
// registered a background window. The desktop pseudo-handle is distinct.
uintptr_t WIN(GetShellWindow, 0) GetShellWindow(void) { return 0; }
#endif

uintptr_t WIN(GetActiveWindow, 0) GetActiveWindow(void) {
    uintptr_t h = GetForegroundWindow();
    if (!h) return 0;
    u32 owner = GetWindowThreadProcessId(h, NULL);
    enter();
    int shared = shared_input(owner, me());
    leave();
    return shared ? h : 0;
}

#ifdef _M_IX86
int __stdcall SetForegroundWindow(u32);
#endif
uintptr_t WIN(SetActiveWindow, 4) SetActiveWindow(uintptr_t h) {
    // WXE activation is owned by a top-level host on this thread. Route
    // transitions through the same desktop focus checks as native raises.
    if (!h || GetWindowThreadProcessId(h, NULL) != me() || GetAncestor(h, 2) != h)
        return fail(1400);
    uintptr_t previous = GetActiveWindow();
    if (previous != h && !SetForegroundWindow(h))
        return 0;
    return previous;
}

static int enqueue(u32 tid, uintptr_t h, u32 msg, uintptr_t w, uintptr_t l, u32 category) {
    u32 ticks = GetTickCount();
    enter();
    unsigned i = 0;
    while (i < THREADS && threads[i] != tid)
        i++;
    if (i == THREADS || !tid) {
        leave();
        return fail(1444);
    }
    if (!queue_room(1) || (count >= POSTED && queue_length(tid) >= POSTED)) {
        leave();
        return fail(1816);
    }
    queue[count++] = (Message){.tid = tid, .category = category, .internal_paint = category == 32,
                               .data = {.h = h, .msg = msg, .w = w, .l = l, .ticks = ticks}};
    leave();
    return 1;
}
int WIN(PostMessageW, 16) PostMessageW(uintptr_t h, u32 msg, uintptr_t w, uintptr_t l) {
    // A thread that only posts needs no queue of its own.
    if (!h && !ensure_queue())
        return 0;
    u32 tid = h ? GetWindowThreadProcessId(h, NULL) : me();
#ifdef _M_X64
    enter();
    int local = !tid || !h || raw_owner(h);
    leave();
    if (!local) {
        if (points_into_sender(msg) || msg == 0x4a || msg == 0x0c || msg == 0x0d)
            return fail(1159); // ERROR_MESSAGE_SYNC_ONLY
        if (!ensure_queue())
            return 0;
        return peer_send((WinMessage){.h = h, .msg = msg, .w = w, .l = l}, 1, PEER_POSTED, 0, NULL) != 0;
    }
#endif
    return tid && enqueue(tid, h, msg, w, l, 0x108);
}
int WIN(PostMessageA, 16) PostMessageA(uintptr_t h, u32 msg, uintptr_t w, uintptr_t l) { return PostMessageW(h, msg, w, l); }
int WIN(PostThreadMessageW, 16) PostThreadMessageW(u32 tid, u32 msg, uintptr_t w, uintptr_t l) {
    return enqueue(tid, 0, msg, w, l, 0x108);
}
int WIN(PostThreadMessageA, 16) PostThreadMessageA(u32 tid, u32 msg, uintptr_t w, uintptr_t l) {
    return PostThreadMessageW(tid, msg, w, l);
}
void WIN(PostQuitMessage, 4) PostQuitMessage(int code) {
    if (ensure_queue() && enqueue(me(), 0, 0x12, code, 0, 0x108)) {
#ifndef _M_IX86
        WxePostQuit(code); // Preserve native surface shutdown.
#endif
    }
}

// Stage one native event. Peek without removal and filtered waits must
// preserve the event until it matches an actual dequeue.
#ifdef _M_X64
// The guest has no Windows sound scheme. Use the default beep fallback:
// a short 750 Hz triangle with a soft attack and decay. The native mixer
// copies PCM before returning and continues playback asynchronously.
DISPATCH_IMPORT u32 WxePlayback(u32, const void *, u32);
int WIN(MessageBeep, 4) MessageBeep(u32 type) {
    (void)type;
    enum { FRAMES = 3072 };
    static u8 playing;
    static int16_t pcm[FRAMES * 2];
    if (WxePlayback(4, NULL, 0) != 1) {
        SetLastError(1167);
        return 0;
    }
    // Do not block or interrupt PCM already queued by the application.
    if (WxePlayback(5, NULL, 0) || __atomic_test_and_set(&playing, __ATOMIC_ACQUIRE)) {
        SetLastError(170);
        return 0;
    }
    for (int i = 0; i < FRAMES; ++i) {
        int phase = i % 64;
        int sample = phase < 32 ? phase - 16 : 48 - phase;
        int envelope = i < 192 ? i : (FRAMES - i) / 15;
        pcm[i * 2] = pcm[i * 2 + 1] = (int16_t)(sample * envelope);
    }
    u32 accepted = WxePlayback(1, pcm, sizeof pcm);
    if (accepted != sizeof pcm) SetLastError(29);
    __atomic_clear(&playing, __ATOMIC_RELEASE);
    return accepted == sizeof pcm;
}

int wxe_draw_caret(uintptr_t, int, int, int, int, int);
const u32 *wxe_bitmap_pixels(uintptr_t, int *, int *, int *);
static int render_caret(Caret c) {
    return wxe_draw_caret(c.h, c.x, c.y, c.hidden || c.blank ? 0 : c.width, c.height, c.gray);
}
static Caret *current_caret(void) {
    unsigned i = queue_slot(me());
    return i < THREADS && carets[i].h ? &carets[i] : NULL;
}
int WIN(DestroyCaret, 0) DestroyCaret(void) {
    enter();
    Caret *c = current_caret();
    Caret old = c ? *c : (Caret){0};
    if (c) *c = (Caret){0};
    leave();
    if (!old.h) return 0;
    if (!old.hidden) wxe_draw_caret(old.h, 0, 0, 0, 0, 0);
    return 1;
}
int WIN(CreateCaret, 16) CreateCaret(uintptr_t h, uintptr_t bitmap, int width, int height) {
    // A bitmap brings its own size. The caret inverts what its set pixels
    // cover, so that a black bitmap stays invisible, and programs use one to
    // report a position only. Other patterns are drawn as a solid block.
    int blank = 0;
    if (bitmap > 1) {
        int pitch;
        const u32 *pixels = wxe_bitmap_pixels(bitmap, &width, &height, &pitch);
        if (!pixels) return fail(6);
        blank = 1;
        for (int y = 0; blank && y < height; ++y)
            for (int x = 0; blank && x < width; ++x)
                blank = !(pixels[y * pitch + x] & 0xffffff);
    }
    if (width < 0 || height < 0) return fail(87);
    enter();
    Window64 *b = h ? binding(h) : NULL;
    unsigned q = queue_slot(me());
    if (!b || b->tid != me() || q == THREADS) {
        leave();
        return fail(1400);
    }
    Caret old = carets[q];
    carets[q] = (Caret){.h = h, .width = width ? width : 1, .height = height ? height : 1,
                        .gray = bitmap == 1, .blank = blank, .hidden = 1};
    leave();
    if (old.h && !old.hidden) wxe_draw_caret(old.h, 0, 0, 0, 0, 0);
    return 1;
}
int WIN(GetCaretPos, 4) GetCaretPos(int *point) {
    if (!point) return fail(87);
    enter();
    Caret *c = current_caret();
    int x = c ? c->x : 0, y = c ? c->y : 0;
    leave();
    point[0] = x;
    point[1] = y;
    return c != NULL;
}
int WIN(SetCaretPos, 8) SetCaretPos(int x, int y) {
    enter();
    Caret *c = current_caret();
    if (!c) {
        leave();
        return 0;
    }
    c->x = x;
    c->y = y;
    Caret copy = *c;
    leave();
    return copy.hidden || render_caret(copy);
}
static int show_caret(uintptr_t h, int show) {
    enter();
    Caret *c = current_caret();
    if (!c || (h && h != c->h)) {
        leave();
        return 0;
    }
    u32 before = c->hidden;
    if (show && before) --c->hidden;
    if (!show && before != UINT32_MAX) ++c->hidden;
    Caret copy = *c;
    leave();
    return !!before == !!copy.hidden || render_caret(copy);
}
int WIN(ShowCaret, 4) ShowCaret(uintptr_t h) { return show_caret(h, 1); }
int WIN(HideCaret, 4) HideCaret(uintptr_t h) { return show_caret(h, 0); }

uintptr_t WIN(GetCapture, 0) GetCapture(void) {
    enter();
    Window64 *b = capture_window ? binding(capture_window) : NULL;
    uintptr_t h = b && b->tid == me() ? capture_window : 0;
    leave();
    return h;
}

uintptr_t WIN(SetCapture, 4) SetCapture(uintptr_t h) {
    enter();
    Window64 *next = h ? binding(h) : NULL;
    if (!next || next->tid != me()) {
        leave();
        return fail(1400);
    }
    uintptr_t previous = capture_window;
    if (previous != h) cursor_offset[0] = cursor_offset[1] = 0;
    capture_window = h;
    leave();
    if (previous && previous != h)
        SendNotifyMessageW(previous, 0x215, 0, h); // WM_CAPTURECHANGED
    return previous;
}

int WIN(ReleaseCapture, 0) ReleaseCapture(void) {
    enter();
    Window64 *b = capture_window ? binding(capture_window) : NULL;
    uintptr_t h = b && b->tid == me() ? capture_window : 0;
    if (h) {
        capture_window = 0;
        cursor_offset[0] = cursor_offset[1] = 0;
    }
    leave();
    if (h) SendMessageW(h, 0x215, 0, 0);
    return 1;
}

// Managed child windows are composited onto the host canvas. Snapshot
// their handles before consulting native geometry outside the queue lock.
static uintptr_t hit_window(uintptr_t parent, const u32 pos[2], u32 flags, u32 tid) {
    int bounds[4];
    uintptr_t handles[WINDOWS];
    u32 serial[WINDOWS];
    unsigned char ranks[WINDOWS];
    unsigned n = 0;
    uintptr_t active = parent ? 0 : GetForegroundWindow();
    enter();
    for (unsigned i = 0; i < WINDOWS; ++i) {
        Window64 *b = bindings + i;
        if (b->h && (!tid || b->tid == tid) && child_parent(b) == parent &&
            !((flags & 4) && (b->extended & 0x20))) {
            handles[n] = b->h;
            // Topmost windows come first, then the active one below its popups.
            ranks[n] = parent ? 0 : b->extended & 8 ? 2 : active && (b->h == active || b->parent == active);
            serial[n++] = b->serial;
        }
    }
    leave();
    if (!n) return parent;
    uintptr_t hit = parent;
    u32 newest = 0, highest = 0;
    for (unsigned i = 0; i < n; ++i) {
        uintptr_t h = handles[i];
        if (ranks[i] < highest || (ranks[i] == highest && serial[i] <= newest) || !GetWindowRect(h, bounds) ||
            (int)pos[0] < bounds[0] || (int)pos[1] < bounds[1] ||
            (int)pos[0] >= bounds[2] || (int)pos[1] >= bounds[3] ||
            ((flags & 1) && !IsWindowVisible(h)) || ((flags & 2) && !IsWindowEnabled(h)))
            continue;
        hit = h;
        highest = ranks[i];
        newest = serial[i];
    }
    return hit;
}

uintptr_t WIN(ChildWindowFromPointEx, 16)
    ChildWindowFromPointEx(uintptr_t parent, uint64_t point, u32 flags) {
    u32 pos[2] = {(u32)point, (u32)(point >> 32)};
    int bounds[4];
    if (!parent || !GetClientRect(parent, bounds) ||
        (int)pos[0] < bounds[0] || (int)pos[1] < bounds[1] ||
        (int)pos[0] >= bounds[2] || (int)pos[1] >= bounds[3]) return 0;
    MapWindowPoints(parent, 0, pos, 1);
    return hit_window(parent, pos, flags, me());
}

// The compositor owns other applications. Search the managed window
// tree only, keeping the point in screen coordinates through each level.
uintptr_t WIN(WindowFromPoint, 8) WindowFromPoint(uint64_t point) {
    const u32 pos[2] = {(u32)point, (u32)(point >> 32)};
    uintptr_t h = 0;
    for (unsigned depth = 0; depth < WINDOWS; ++depth) {
        uintptr_t next = hit_window(h, pos, 7, 0);
        if (next == h) return h;
        h = next;
    }
    return 0;
}

uintptr_t WIN(ChildWindowFromPoint, 12) ChildWindowFromPoint(uintptr_t h, uint64_t point) {
    return ChildWindowFromPointEx(h, point, 0);
}

// The native host of a hidden window can show one of its children inside a
// window of another process. Its client area then lies over the containing
// one, and its mouse input belongs to that child.
static void lent_mouse(uint64_t *event) {
    if (event[1] < 0x200 || event[1] > 0x20e) return;
    uintptr_t parent = 0;
    enter();
    for (unsigned i = 0; i < WINDOWS && !parent; ++i) {
        Window64 *b = bindings + i;
        if (b->h >= 0x40000000 && b->tid == me() && b->child_of && !raw_owner(b->child_of)) parent = b->child_of;
    }
    leave();
    uintptr_t child = parent ? WxePeers(PEER_LENT, event[0], 0, 0) : 0;
    if (!child) return;
    enter();
    Window64 *b = binding(child);
    parent = b && b->tid == me() ? b->child_of : 0;
    leave();
    if (!parent) return;
    if (event[1] != 0x20a && event[1] != 0x20e) {
        u32 point[] = {(int16_t)event[3], (int16_t)(event[3] >> 16)};
        MapWindowPoints(parent, child, point, 1);
        event[3] = (point[0] & 0xffff) | (point[1] << 16);
    }
    event[0] = child;
}

// The window under the pointer answers WM_NCHITTEST first. Its parent is
// asked only when it calls itself transparent at this place.
static uintptr_t frame_window(uintptr_t root, const u32 *at, u32 pos, int *hit) {
    uintptr_t path[17] = {root};
    u32 point[2] = {at[0], at[1]};
    unsigned n = 1;
    while (n < 17) {
        uintptr_t h = path[n - 1];
        uintptr_t child = ChildWindowFromPointEx(h, point[0] | ((uint64_t)point[1] << 32), 7);
        if (!child || child == h) break;
        MapWindowPoints(h, child, point, 1);
        path[n++] = child;
    }
    while (n--) {
        *hit = (int)SendMessageW(path[n], 0x84, 0, pos);
        if (*hit != -1) return path[n]; // HTTRANSPARENT
    }
    return 0;
}

// Redirect native events delivered to this thread. Wheel coordinates are
// already in screen space. Posted messages deliberately bypass capture.
static void capture_mouse(uint64_t *event) {
    if (event[1] < 0x200 || event[1] > 0x20e) return;
    uintptr_t h = GetCapture();
    if (event[1] == 0x20a || event[1] == 0x20e) {
        if (h) event[0] = h;
        return;
    }
    u32 point[] = {(int16_t)event[3], (int16_t)(event[3] >> 16)};
    if (h) {
        MapWindowPoints(event[0], h, point, 1);
    } else {
        h = event[0];
        if (event[1] == 0x201 || event[1] == 0x202) {
            int down = event[1] == 0x201;
            enter();
            Window64 *window = h ? binding(h) : NULL;
            u32 serial = window && window->caption && point[1] < window->caption ? window->serial : 0;
            leave();
            int screen[2] = {(int)point[0],(int)point[1]};
            if (serial && ClientToScreen(h,screen)) {
                u32 pos = (u16)screen[0] | ((u32)screen[1] << 16);
                int hit = 0;
                uintptr_t target = frame_window(h, point, pos, &hit);
                if (target && hit > 1) { // not HTNOWHERE or HTCLIENT
                    u32 now = GetTickCount();
                    enter();
                    window = binding(h);
                    int twice = 0;
                    if (down && window && window->serial == serial) {
                        u32 last = window->caption_point;
                        twice = window->caption_press && now - window->caption_press <= 500 &&
                            (u32)screen[0] - (int16_t)last + 2 < 4 &&
                            (u32)screen[1] - (int16_t)(last>>16) + 2 < 4;
                        window->caption_press = twice ? 0 : now;
                        window->caption_point = pos;
                    }
                    leave();
                    event[0] = target;
                    event[1] = twice ? 0xa3 : down ? 0xa1 : 0xa2;
                    event[2] = (u32)hit;
                    event[3] = pos;
                    return;
                }
            }
        }
        for (unsigned depth = 0; depth < WINDOWS; ++depth) {
            uint64_t pos = point[0] | ((uint64_t)point[1] << 32);
            uintptr_t child = ChildWindowFromPointEx(h, pos, 7);
            if (!child || child == h) break;
            MapWindowPoints(h, child, point, 1);
            h = child;
        }
    }
    event[3] = (point[0] & 0xffff) | (point[1] << 16);
    event[0] = h;
}
#endif

#ifdef _M_X64
// Takes over the state that a native size message reports. The program
// hears of a change before the new size, as after ShowWindow on Windows.
static int root_zoom(uintptr_t h, int zoomed) {
    int r[4], known = GetWindowRect(h, r);
    enter();
    Window64 *b = h ? binding(h) : NULL;
    // A maximized borderless popup keeps its own state, see ShowWindow.
    if (!b || child_parent(b) || (b->style & 0x80c00000u) == 0x80000000u) {
        leave();
        return 0;
    }
    int changed = b->zoomed != zoomed, resized = 0;
    for (int i = 0; known && i < 4; ++i) {
        resized |= b->told[i] != r[i];
        b->told[i] = r[i];
    }
    u32 serial = b->serial;
    b->zoomed = zoomed;
    if (b->zoom_request == (zoomed ? 2u : 1u)) b->zoom_request = 0;
    if (b->zoom_request) zoomed = b->zoom_request == 2;
    b->style = (b->style & ~0x01000000u) | (zoomed ? 0x01000000u : 0);
    leave();
    if (known && (changed || resized)) {
        // SWP_NOZORDER | SWP_NOACTIVATE, SWP_FRAMECHANGED | SWP_STATECHANGED
        WindowPos64 p = {h, 0, r[0], r[1], r[2] - r[0], r[3] - r[1], changed ? 0x8034 : 0x14};
        call_bound(h, serial, 0x47, 0, (uintptr_t)&p);
    }
    return changed;
}
#endif

enum { POLL_ERROR = -1, POLL_IDLE, POLL_STAGED, POLL_PAINT };
static int poll_native(uintptr_t painting) {
    enter();
    if (poll_tracking()) {
        leave();
        return POLL_STAGED;
    }
    if (!queue_room(1)) {
        leave();
        return POLL_ERROR;
    }
    // Reserve capacity across the native dequeue. A simultaneous post
    // must not displace a key or button event already removed from anyUI.
    ++reserved;
    leave();
    uint64_t event[6];
    int relative = 0, motion[2] = {0, 0};
#ifdef _M_IX86
    int status = wxe_call(0x14c, U(event), 0, 0, 0);
    if (status == 1 && event[1] == 0x111 && event[3]) {
        // The desktop reports a control through its top-level window. The
        // notification belongs to the direct parent, e.g. a page.
        enter();
        Owner *control = find_window((u32)event[3]);
        if (control && control->info.style & 0x40000000 && find_window(control->info.parent))
            event[0] = control->info.parent;
        leave();
    }
    if (status == 1) {
        relative = relative_mouse(event, motion);
        confine_mouse(event);
    }
#else
    int status = WxeTryMessage(event);
    if (status == 1) {
        u32 message = event[1];
        if (message == 0x2a3) {
            enter();
            unsigned i = queue_slot(me());
            MouseTrack *t = i < THREADS ? &tracking[i] : NULL;
            // A clipped pointer cannot leave its window. The native one gets
            // out for the moment that the desktop needs to capture it.
            if (!t || !t->tid || (t->request.flags & M_NC) || cursor_limited) {
                --reserved;
                leave();
                return POLL_STAGED;
            }
            MouseRequest request = t->request;
            clear_tracking(t);
            if (!(request.flags & M_LEAVE)) {
                --reserved;
                leave();
                return POLL_STAGED;
            }
            event[0] = request.h;
            leave();
        }
        if (message == 0x111 && event[3]) {
            // The desktop reports a control through its top-level window.
            // The notification belongs to the direct parent, e.g. a page.
            enter();
            Window64 *control = binding(event[3]);
            uintptr_t parent = control ? child_parent(control) : 0;
            if (parent && binding(parent)) event[0] = parent;
            leave();
        }
        if ((message >= 0x100 && message <= 0x109) ||
            (message >= 0x200 && message <= 0x20e) ||
            message == 0x111 || message == 0x4e || message == 0x10) {
            enter();
            if (disabled_target(event[0])) {
                --reserved;
                leave();
                return POLL_STAGED;
            }
            leave();
        }
        lent_mouse(event);
        relative = relative_mouse(event, motion);
        confine_mouse(event);
        capture_mouse(event);
    }
#endif
    if (status == 1 && event[1] == 0x4e) {
        extern void wxe_link_click(uintptr_t, uintptr_t, u32);
        enter();
        --reserved;
        leave();
        wxe_link_click((uintptr_t)event[0], (uintptr_t)event[3], (u32)event[2]);
        return POLL_STAGED;
    }
    // Mouse lParam is client relative, but MSG.pt and GetMessagePos use
    // screen coordinates. Convert before taking the queue lock.
    int point[2] = {0, 0};
    int mouse = status == 1 && event[1] >= 0x200 && event[1] <= 0x20e;
    if (mouse) {
        point[0] = (int16_t)event[3];
        point[1] = (int16_t)(event[3] >> 16);
        if (event[1] != 0x20a && event[1] != 0x20e)
            mouse = ClientToScreen(event[0], point);
    }
#ifdef _M_X64
    int zoom_changed = status == 1 && event[1] == 5 && root_zoom((uintptr_t)event[0], event[2] == 2);
#endif
    enter();
    --reserved;
    if (status < 0 || status == 2) {
        leave();
        return status < 0 ? POLL_ERROR : POLL_IDLE;
    }
    u32 msg = event[1];
#ifdef _M_X64
    if (msg == 5 && event[0]) {
        Window64 *window = binding(event[0]);
        if (window && window->initial_size && !zoom_changed) {
            // ShowWindow delivered this native size synchronously. A
            // different size is a real resize and must still be queued.
            u32 delivered = window->initial_size;
            window->initial_size = 0;
            if (delivered == (u32)event[3]) {
                leave();
                return POLL_STAGED;
            }
        }
    }
#endif
    if (trackers && msg >= 0x200 && msg <= 0x209) {
        unsigned i = queue_slot(me());
        if (i < THREADS && tracking[i].tid) tracking[i].buttons = (u16)event[2];
    }
    if (msg == 0x024d && !permits_touch_test((uintptr_t)event[0])) {
        leave();
        return POLL_STAGED;
    }
    if (painting && event[0] == painting && msg == 15) {
        leave();
        return POLL_PAINT;
    }
    unsigned slot = queue_slot(me());
    if (slot < THREADS) {
        if (mouse)
            native_position[slot] = (u16)point[0] | ((u32)point[1] << 16);
        else {
            point[0] = (int16_t)native_position[slot];
            point[1] = (int16_t)(native_position[slot] >> 16);
        }
    }
    u32 start = count;
#ifdef _M_X64
    // The frame changes before the window does. Programs that paint their
    // own caption take its colors from this message.
    if (msg == 6 && queue_room(2))
        queue[count++] = (Message){.tid = me(), .category = 0x108,
                                   .data = {.h = event[0], .msg = 0x86, .w = (u16)event[2] != 0,
                                            .ticks = GetTickCount()}};
#endif
    raw_event(event[0], msg, event[2], event[3], relative ? motion : NULL);
    u32 category = msg == 15                      ? 32
                   : msg == 0x113                 ? 16
                   : msg >= 0x100 && msg <= 0x109 ? 1
                   : msg == 0x200                 ? 2
                   : msg > 0x200 && msg <= 0x20e  ? 4
                                                  : 0x108;
    queue[count++] = (Message){.tid = me(), .category = category,
                               .data = {.h = event[0], .msg = msg, .w = event[2], .l = event[3],
                                        .ticks = GetTickCount()}};
#ifdef _M_X64
    if (category < 8) last_input_ticks = queue[count - 1].data.ticks;
#endif
    // WM_INPUT and the matching legacy event describe the same sample.
    for (u32 i = start; i < count; ++i) {
        queue[i].data.x = point[0];
        queue[i].data.y = point[1];
    }
    leave();
#ifdef _M_IX86
    extern void wxe_input_event(u32, u32, u32, int, int, const int *);
    wxe_input_event(msg, event[2], event[3], point[0], point[1], relative ? motion : NULL);
#endif
    return msg == 0x12 ? POLL_IDLE : POLL_STAGED;
}

#ifdef _M_IX86
// DirectInput polling must see new events behind unread messages. Leave
// half of the queue to applications that never remove window messages.
void wxe_stage_input(void) {
    while (__atomic_load_n(&count, __ATOMIC_RELAXED) < LIMIT / 2 && poll_native(0) == POLL_STAGED) {}
}
#endif

static void remove_event(u32 i) {
    queue_remove(i);
}

#ifdef _M_IX86
#include "button.h"
int __stdcall ReleaseDC(u32, u32);
void wxe_owner_draw(u32 h, u32 type) {
    enter();
    Owner *o = find_window(h);
    if (o && o->tid == me())
        o->draw_type = type;
    leave();
}

// Never hold the queue lock over a host command or application callback.
// A callback may repaint the parent or destroy and replace a child HWND.
void wxe_draw_controls(u32 parent, u32 only) {
    for (unsigned i = 0; i < WINDOWS; ++i) {
        enter();
        Owner *child = &owners[i];
        if (!child->draw_type || child->info.parent != parent || child->tid != me() ||
            child->drawing || (only && child->h != only)) {
            leave();
            continue;
        }
        Owner *root = find_window(parent);
        int (__stdcall *proc)(u32,u32,u32,u32) = root ? PTR(root->info.proc) : NULL;
        DrawItem item = {.type = child->draw_type, .id = child->info.id, .action = 1, .hwnd = child->h};
        u32 serial = child->serial;
        child->drawing = 1;
        leave();

        u32 *pixels = NULL;
        if (proc && wxe_call(0x11d, item.hwnd, U(item.rect), 0, 0)) {
            u32 w = item.rect[2], h = item.rect[3];
            if (w && h && w <= 4096 && h <= 4096 && w * h <= 1024 * 1024)
                pixels = calloc(w * h, sizeof(u32));
            if (pixels && (item.dc = wxe_button_dc(parent, pixels, w, h))) {
                if (item.type == 4) {
                    u32 state = wxe_call(0x12a, item.hwnd, 0xf2, 0, 0);
                    if (state & 4) item.state |= 1;    // ODS_SELECTED
                    if (state & 8) item.state |= 16;   // ODS_FOCUS
                }
                if (!wxe_call(0x148, item.hwnd, 0, 0, 0)) item.state |= 4;
                int handled = proc(parent, 0x2b, item.id, U(&item));
                ReleaseDC(parent, item.dc);
                enter();
                int alive = child->serial == serial;
                leave();
                if (alive && handled)
                    wxe_call(0x160, item.hwnd, w, h, U(pixels));
            }
        }
        if (pixels)
            free(pixels);
        enter();
        if (child->serial == serial)
            child->drawing = 0;
        leave();
    }
}

#else
DISPATCH_IMPORT int WxeUpdateRegion(uintptr_t, void *, unsigned);
DISPATCH_IMPORT int WxeValidateRect(uintptr_t, const int *);
#endif

// Only consume native QS_PAINT events. A posted WM_PAINT, a pending
// WM_QUIT and all input must remain available to the message loop.
enum { REMOVE_INTERNAL_PAINT = 2 };
static int native_paint(uintptr_t h, int remove) {
    u32 tid = me();
    enter();
    for (u32 i = 0; i < count; ++i) {
        Message *m = queue + i;
        if (m->tid == tid && m->data.h == h && m->category == 32 && m->data.msg == 15) {
            if (remove == REMOVE_INTERNAL_PAINT && !m->internal_paint) continue;
            if (remove)
                remove_event(i);
            leave();
            return 1;
        }
    }
    leave();
    return 0;
}

#ifdef _M_X64
int WIN(ValidateRect, 8) ValidateRect(uintptr_t h, const int *rect) {
    int status = WxeValidateRect(h, rect);
    if (status == 1)
        native_paint(h, 1);
    return status != 0;
}
extern const void *wxe_region_parts(uintptr_t, unsigned *);
uintptr_t __stdcall GetParent(uintptr_t);
// A child is on the screen only while all windows around it are.
static int on_screen(uintptr_t h) {
    for (unsigned i = 0; h && i < WINDOWS; ++i) {
        if (!IsWindowVisible(h)) return 0;
        if (!((u32)GetWindowLongW(h, -16) & 0x40000000u)) return 1; // not WS_CHILD
        h = GetParent(h);
    }
    return 1;
}
int WIN(RedrawWindow, 16) RedrawWindow(uintptr_t h, const int *rect, uintptr_t region, u32 flags) {
    enum { INVALIDATE = 1, INTERNALPAINT = 2, ERASE = 4, VALIDATE = 8,
           NOINTERNALPAINT = 16, NOERASE = 32, ALLCHILDREN = 128, UPDATENOW = 256 };
    if (flags & ~0xfffu) return fail(87);
    if (!h || GetWindowThreadProcessId(h, NULL) != me()) return fail(1400);
    unsigned n = 1;
    if (region) {
        rect = wxe_region_parts(region, &n);
        if (!rect) return fail(6);
    }
    int erase = (flags & ERASE) && !(flags & NOERASE);
    for (unsigned i = 0; i < n; ++i) {
        const int *area = rect ? rect + i * 4 : NULL;
        if ((flags & INVALIDATE) && !InvalidateRect(h, area, erase)) return 0;
        if ((flags & VALIDATE) && !ValidateRect(h, area)) return 0;
    }
    // Query without marking the region delivered. One means empty.
    int status = WxeUpdateRegion(h, &n, 0);
    if (!status) return 0;
    int internal = (flags & INTERNALPAINT) && !(flags & NOINTERNALPAINT);
    if (status == 1 && (flags & NOINTERNALPAINT)) native_paint(h, 1);
    if ((flags & UPDATENOW) && !on_screen(h)) {
        // Nothing is painted before the window is shown. The region stays.
    } else if (flags & UPDATENOW) {
        if (native_paint(h, 1) || status > 1 || internal) {
            WxeUpdateRegion(h, NULL, 0);
            SendMessageW(h, 15, 0, 0);
        }
    } else if (internal && status == 1 && !native_paint(h, 0)) {
        if (!ensure_queue() || !enqueue(me(), h, 15, 0, 0, 32)) return 0;
    }
    // Registered child classes have independent update regions. Native
    // controls paint as part of the parent surface.
    if ((flags & ALLCHILDREN) && !rect && !region) {
        for (unsigned i = 0; i < WINDOWS; ++i) {
            enter();
            Window64 *b = &bindings[i];
            uintptr_t child = b->proc && b->child_of == h && b->tid == me() ? b->h : 0;
            leave();
            if (child) RedrawWindow(child, NULL, 0, flags);
        }
    }
    return 1;
}
#else
// A foreign thread can mark a surface dirty without waiting. UpdateWindow
// must wait for the owner to drain native events and finish WM_PAINT.
static u32 foreign_surface(u32 h) {
    enter();
    Owner *o = find_window(h);
    u32 serial = o && o->tid != me() ? o->serial : 0;
    leave();
    return serial;
}

int WIN(InvalidateRect, 12) InvalidateRect(u32 h, const int *rect, int erase) {
    u32 serial = foreign_surface(h);
    if (serial)
        return queue_operation((WinMessage){.h = h, .w = erase, .l = U(rect)}, 0, serial, 1, SEND_INVALIDATE);
    if (!h || GetWindowThreadProcessId(h, NULL) != me())
        return fail(1400);
    // The WXE canvas currently repaints the whole surface. Avoid waking
    // the UI for empty rectangles or updates outside the client area.
    if (rect) {
        int bounds[4];
        if (!wxe_call(0x11d, h, U(bounds), 0, 0))
            return fail(1400);
        if (rect[0] >= rect[2] || rect[1] >= rect[3] || rect[2] <= 0 || rect[3] <= 0 ||
            rect[0] >= bounds[2] || rect[1] >= bounds[3])
            return 1;
    }
    return native_paint(h, 0) || wxe_call(0x13a, h, U(rect), erase, 0);
}

int WIN(UpdateWindow, 4) UpdateWindow(u32 h) {
    u32 serial = foreign_surface(h);
    if (serial)
        return queue_operation((WinMessage){.h = h}, 0, serial, 0, SEND_UPDATE);
    if (!h || GetWindowThreadProcessId(h, NULL) != me())
        return fail(1400);
    typedef int(__stdcall * WindowProc)(u32, u32, u32, u32);
    enter();
    Owner *surface = find_window(h);
    u32 generation = surface ? surface->serial : 0;
    u32 local = surface ? surface->info.proc : 0;
    leave();
    u32 fallback = local ? 0 : wxe_call(0x12d, h, 0, 0, 0);
    if (!local && !fallback)
        return fail(50); // native child controls paint in the anyUI host
    if (!wxe_call(0x14f, h, 0, 0, 0))
        return 1; // message-only window, no surface
    // Stage earlier native events in order. Bound the work even under
    // continuous mouse motion and never call client code with the lock held.
    if (!native_paint(h, 1)) {
        int status = POLL_STAGED;
        for (unsigned i = 0; i < LIMIT && status == POLL_STAGED; ++i)
            status = poll_native(h);
        if (status != POLL_PAINT)
            return status == POLL_IDLE ? 1 : fail(1816);
    }
    // Polling can re-enter application code. Recheck both the HWND
    // generation and the active subclass after staging native events.
    enter();
    surface = find_window(h);
    int valid = surface && surface->serial == generation && surface->tid == me();
    WindowProc proc = valid && surface->info.proc ? PTR(surface->info.proc) : PTR(fallback);
    leave();
    if (!valid || !proc) return fail(1400);
    proc(h, 15, 0, 0);
    wxe_draw_controls(h, 0);
    return 1;
}

int WIN(ValidateRect, 8) ValidateRect(u32 h, const int *rect) {
    if (!h || GetWindowThreadProcessId(h, NULL) != me()) return fail(1400);
    int status = wxe_call(0x16c, h, U(rect), 0, 0);
    if (status == 1) native_paint(h, 1);
    return status != 0;
}

int WIN(RedrawWindow, 16) RedrawWindow(u32 h, const int *rect, u32 region, u32 flags) {
    enum { INVALIDATE = 1, INTERNALPAINT = 2, ERASE = 4, VALIDATE = 8,
           NOINTERNALPAINT = 16, NOERASE = 32, UPDATENOW = 256 };
    if (flags & ~0xfffu) return fail(87);
    if (!h || GetWindowThreadProcessId(h, NULL) != me()) return fail(1400);
    if (region) return fail(50); // No PE32 GDI region decomposition yet.
    // Native controls share the PE32 top-level surface. UpdateWindow
    // stages unrelated input and calls the window procedure without locks.
    int erase = (flags & ERASE) && !(flags & NOERASE);
    if (flags & INVALIDATE) {
        native_paint(h, REMOVE_INTERNAL_PAINT);
        if (!InvalidateRect(h, rect, erase)) return 0;
    }
    if ((flags & VALIDATE) && !ValidateRect(h, rect)) return 0;
    if (flags & NOINTERNALPAINT) native_paint(h, REMOVE_INTERNAL_PAINT);
    else if ((flags & INTERNALPAINT) && !native_paint(h, 0)) {
        u32 unused;
        int status = wxe_call(0x16e, h, U(&unused), 0, 0);
        if (!status) return 0;
        if (status == 1 && (!ensure_queue() || !enqueue(me(), h, 15, 0, 0, 32))) return 0;
    }
    return !(flags & UPDATENOW) || UpdateWindow(h);
}

#endif

u32 WIN(GetMessagePos, 0) GetMessagePos(void) {
    u32 tid = me(), point = 0;
    enter();
    for (int i = 0; i < THREADS; ++i)
        if (threads[i] == tid) {
            point = last_position[i];
            break;
        }
    leave();
    return point;
}
// Queue inspection and sent messages do not advance the last removal time.
int WIN(GetMessageTime, 0) GetMessageTime(void) {
    u32 tid = me(), ticks = 0;
    enter();
    for (int i = 0; i < THREADS; ++i)
        if (threads[i] == tid) {
            ticks = last_message_time[i];
            break;
        }
    leave();
    return (int)ticks;
}
// The low word only reports newly arrived categories requested by
// this query. The high word describes what is still available to read.
static u32 queue_status(u32 mask, int observe) {
    if (!mask || !ensure_queue()) return 0;
    for (unsigned i = 0; i < LIMIT && poll_native(0) == POLL_STAGED; ++i) {}
    if (mask & QS_TIMER) stage_user_timer(0, 0, 0, mask);
    u32 tid = me(), pending = 0, fresh = 0;
    enter();
    for (unsigned i = 0; i < count; ++i) {
        Message *m = queue + i;
        if (m->tid != tid && (!(m->category & mask & 0x407) || !shared_input(tid, m->tid)))
            continue;
        pending |= m->category & mask;
        fresh |= m->category & mask & ~m->seen;
        if (observe) m->seen |= m->category & mask;
    }
    if (mask & 0x40) {
        for (unsigned i = 0; i < THREADS; ++i) {
            Sent *s = sends + i;
            if (s->state != SENT_WAITING || s->target != tid) continue;
            pending |= 0x40;
            if (!s->reported) fresh |= 0x40;
            if (observe) s->reported = 1;
        }
    }
    leave();
    return (pending << 16) | fresh;
}
u32 WIN(GetQueueStatus, 4) GetQueueStatus(u32 mask) {
    if (mask & ~0x1dffu) return fail(87);
    return queue_status(mask, 1);
}
int WIN(GetInputState, 0) GetInputState(void) {
    return queue_status(1 | 4, 0) != 0; // QS_KEY | QS_MOUSEBUTTON
}

static u32 buttons_after(u32 msg, u32 w, u32 before) {
    if (msg >= 0x200 && msg <= 0x20e) return (w & 0x73) | BUTTONS_KNOWN;
    static const u32 buttons[] = {1, 2, 0x10};
    // WM_NCLBUTTONDOWN to WM_NCMBUTTONDBLCLK: down, up, double click.
    if (msg < 0xa1 || msg > 0xa9) return before;
    u32 bit = buttons[(msg - 0xa1) / 3];
    return ((msg - 0xa1) % 3 == 1 ? before & ~bit : before | bit) | BUTTONS_KNOWN;
}
// A program that handles a press late must still see the button down, even if
// the user has released it since. Returns -1 before the first mouse message.
static int queue_button(int vk) {
    static const unsigned char mask[] = {0, 1, 2, 0, 0x10, 0x20, 0x40};
    enter();
    unsigned slot = queue_slot(me());
    u32 state = slot < THREADS ? queue_buttons[slot] : 0;
    leave();
    return state ? (state & mask[vk]) != 0 : -1;
}

// COM modal waits can leave input for the outer attached queue while
// reaching a posted command behind it. Ordinary peeks always pass zero.
static int find(WinMessage *out, uintptr_t h, u32 low, u32 high, u32 flags, u32 mask,
                int waiting, u32 modal) {
    u32 tid = me();
    enter();
    if (modal) {
        unsigned slot = queue_slot(tid), other = 0;
        if (slot < THREADS)
            while (other < THREADS && !attached[slot][other]) other++;
        if (slot == THREADS || other == THREADS) modal = 0;
    }
    // A filtered peek observes QS_POSTMESSAGE but leaves the independent
    // QS_ALLPOSTMESSAGE bit set until an unfiltered peek.
    if (!waiting)
        for (unsigned i = 0; i < count; ++i)
            if (queue[i].tid == tid)
                queue[i].seen |= queue[i].category & (low || high ? 8u : 0x108u);
    u32 remaining = count;
    for (u32 i = 0; i < count && remaining; --remaining) {
        Message *m = queue + i++;
        if (m->tid != tid)
            continue;
        if (waiting) {
            if (!(mask & m->category & ((flags & 4) ? ~0u : ~m->seen)))
                continue;
            m->seen |= mask & m->category;
            leave();
            return 1;
        }
        if (m->hook) {
            Message event = *m;
            remove_event(i - 1);
            deliver_event(event);
            enter();
            i = 0;
            continue;
        }
        if ((modal & 4) && (m->category & 0x407)) continue;
        if ((modal & 0x80) && m->data.msg >= 0x241 && m->data.msg <= 0x24f) continue;
        if (m->data.msg != 0x12) {
            if (h && m->data.h != (h == UINTPTR_MAX ? 0 : h))
                continue;
            if ((low || high) && (m->data.msg < low || m->data.msg > high))
                continue;
            if (mask && !(m->category & mask))
                continue;
        }
        *out = m->data;
#ifdef _M_X64
        int consume_paint = (flags & 1) && m->category == 32 && m->data.msg == 15;
#endif
        m->seen |= m->category & (low || high ? ~0x100u : ~0u);
        if (flags & 1) {
#ifdef _M_X64
            // Only native input changes the synchronous keyboard state.
            // Posted WM_KEYDOWN and non-removing peeks leave it unchanged.
            if (m->category == 1 && out->w < 256 &&
                (out->msg == 0x100 || out->msg == 0x101 ||
                 out->msg == 0x104 || out->msg == 0x105)) {
                for (unsigned j = 0; j < THREADS; ++j)
                    if (threads[j] && shared_input(tid, threads[j])) {
                        unsigned char down = (out->msg & 1) ? 0 : 0x80;
                        queue_keys[j][out->w] = down;
                        if (out->w >= 0x10 && out->w <= 0x12) { // the side is in the scan code
                            unsigned scan = (u32)out->l >> 16 & 0x1ff;
                            unsigned right = out->w == 0x10 ? (scan & 0xff) == 0x36 : scan >> 8;
                            queue_keys[j][0xa0 + (out->w - 0x10) * 2 + right] = down;
                        }
                    }
            }
#endif
            if (m->category == 2 || m->category == 4) {
                for (unsigned j = 0; j < THREADS; ++j)
                    if (threads[j] && shared_input(tid, threads[j]))
                        queue_buttons[j] = buttons_after(out->msg, (u32)out->w, queue_buttons[j]);
            }
            for (int j = 0; j < THREADS; ++j)
                if (threads[j] == tid) {
                    last_message_time[j] = out->ticks;
                    last_position[j] = (u16)out->x | ((u32)out->y << 16);
                    // Posted messages, including posted key codes, are
                    // not evidence of an input device.
                    last_device[j] = m->category == 1 ? 1 :
                                     m->category == 2 || m->category == 4 ? 2 : 0;
                    break;
                }
            if (m->category == 0x400)
                raw_removed(m->data.l);
            remove_event(i - 1);
        }
        leave();
#ifdef _M_X64
        if (consume_paint)
            WxeUpdateRegion(out->h, NULL, 0);
#endif
        return 1;
    }
    leave();
    return 0;
}
extern u32 wxe_view_observers;
void wxe_view_poll(u32 thread, u32 ticks);
#ifdef _M_X64
#include "menubar64.h"
#endif
static int peek_filtered(WinMessage *out, uintptr_t h, u32 low, u32 high, u32 flags, u32 modal) {
    if (!out)
        return fail(87);
    if (!ensure_queue())
        return 0;
#ifdef _M_X64
    device_poll();
#endif
    if (__atomic_load_n(&wxe_view_observers, __ATOMIC_ACQUIRE))
        wxe_view_poll(me(), GetTickCount());
    for (;;) {
        while (dispatch_sent()) {}
        if (!find(out, h, low, high, flags, flags >> 16, 0, modal)) {
            poll_native(0);
            if (!find(out, h, low, high, flags, flags >> 16, 0, modal) &&
                !(stage_user_timer(h, low, high, flags >> 16) &&
                  find(out, h, low, high, flags, flags >> 16, 0, modal))) {
#ifdef _M_X64
                refresh_menus();
#endif
                return 0;
            }
        }
#ifdef _M_X64
        menu_input(out->msg);
#endif
        if (input_refused(out, flags & 1)) {
            if (flags & 1)
                continue;
            return 0;
        }
        run_hook(GET_HOOK, 0, flags & 1, (uintptr_t)out);
        return 1;
    }
}
int WIN(PeekMessageW, 20) PeekMessageW(WinMessage *out, uintptr_t h, u32 low, u32 high, u32 flags) {
    wxe_pump_activation();
#ifdef _M_X64
    refresh_list_labels();
#endif
    return peek_filtered(out, h, low, high, flags, 0);
}
#ifdef _M_X64
DISPATCH_IMPORT int WxeShowWindow(uintptr_t, int);
int wxe_startup_show(u32 style, int mode);
static void first_show(uintptr_t h, int created) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    u32 serial = b && b->tid == me() && !child_parent(b) && b->proc &&
        !(b->style & 0x10000000) == !created && !b->shown ? b->serial : 0;
    if (serial)
        b->shown = 1;
    leave();
    if (serial) {
        // A top-level window receives its client geometry on first show,
        // or right after WM_CREATE when it is created visible. Do not enter
        // the message pump or consume application posts.
        int bounds[4], origin[2] = {0, 0};
        if (GetClientRect(h, bounds)) {
            u32 size = (u16)bounds[2] | ((u32)(u16)bounds[3] << 16);
            enter();
            b = binding(h);
            if (b && b->serial == serial)
                b->initial_size = size;
            leave();
            call_bound(h, serial, 5, 0, size);
        }
        if (ClientToScreen(h, origin))
            call_bound(h, serial, 3, 0, (u16)origin[0] | ((u32)(u16)origin[1] << 16));
    }
}
int WIN(ShowWindow, 8) ShowWindow(uintptr_t h, int mode) {
    int done;
    if (by_owner(h, SHOW_WINDOW, (uintptr_t)(unsigned)mode, NULL, &done)) return done;
    if (mode == 1 || mode == 5 || mode == 10) mode = wxe_startup_show((u32)GetWindowLongPtrW(h, -16), mode);
    mdi_show(h, mode);
    // A borderless top-level popup covers its whole monitor when maximized.
    // Reuse SetWindowPos so the kernel validates the monitor and surface size.
    if (mode == 3 || mode == 9) {
        int rect[4];
        enter();
        Window64 *window = h ? binding(h) : NULL;
        u32 token = window && window->tid == me() && !child_parent(window) &&
            (window->style & 0x80c00000u) == 0x80000000u ? window->serial : 0;
        int saved = token && window->popup_restore[2] > window->popup_restore[0];
        if (saved) __builtin_memcpy(rect, window->popup_restore, sizeof rect);
        leave();
        if (token && mode == 3 && saved) {
            mode = 5;
        } else if (token && ((mode == 3 && GetWindowRect(h, rect)) || (mode == 9 && saved))) {
            int maximize = mode == 3;
            int x = maximize ? 0 : rect[0], y = maximize ? 0 : rect[1];
            int w = maximize ? GetSystemMetrics(0) : rect[2] - x;
            int height = maximize ? GetSystemMetrics(1) : rect[3] - y;
            if (SetWindowPos(h, 0, x, y, w, height, 0x14)) {
                enter();
                window = binding(h);
                if (window && window->serial == token) {
                    if (maximize) {
                        window->style |= 0x01000000u;
                        __builtin_memcpy(window->popup_restore, rect, sizeof rect);
                    } else {
                        window->style &= ~0x01000000u;
                        __builtin_memset(window->popup_restore, 0, sizeof rect);
                    }
                }
                leave();
                mode = 5;
            }
        }
    }
    if (mode == 3) keep_normal(h);
    if (mode == 3 || mode == 9) zoom_now(h, mode == 3);
    if (mode) apply_style(h);
    int was_visible = WxeShowWindow(h, mode);
    if (!mode || was_visible)
        return was_visible;
    first_show(h, 0);
    return was_visible;
}
#endif
int WIN(PeekMessageA, 20) PeekMessageA(WinMessage *out, uintptr_t h, u32 low, u32 high, u32 flags) {
    return PeekMessageW(out, h, low, high, flags);
}
// A windowless GUI process can block in its message loop without ever
// reaching a native surface poll. Latch readiness once per process.
static void report_input_idle(void) {
    static u32 reported;
    if (__atomic_load_n(&reported, __ATOMIC_RELAXED)) return;
#ifdef _M_IX86
    u32 state = wxe_call(0x2db, 0, 0, 0, 0);
#else
    u32 state = WxePollIdle(0, NULL);
#endif
    if (state == 3) __atomic_store_n(&reported, 1, __ATOMIC_RELAXED);
}
int WIN(GetMessageW, 16) GetMessageW(WinMessage *out, uintptr_t h, u32 low, u32 high) {
    if (!out || (h && h != UINTPTR_MAX && GetWindowThreadProcessId(h, NULL) != me())) {
        SetLastError(!out ? 87 : 1400);
        return -1;
    }
    if (!ensure_queue())
        return -1;
    while (!PeekMessageW(out, h, low, high, 1)) {
        report_input_idle();
        Sleep(1);
    }
    return out->msg != 0x12;
}
extern u32 __stdcall WaitForMultipleObjectsEx(u32, const uintptr_t *, int, u32, int);
u32 WIN(MsgWaitForMultipleObjectsEx, 20)
    MsgWaitForMultipleObjectsEx(u32 n, const uintptr_t *handles, u32 ms, u32 mask, u32 flags) {
    if (n >= 64 || (n && !handles) || (flags & ~7u)) {
        fail(87);
        return UINT32_MAX;
    }
    extern int wxe_run_apcs(void);
    if (n && (flags & 1)) {
        fail(50);
        return UINT32_MAX;
    }
    if (!ensure_queue())
        return UINT32_MAX;
    u32 start = GetTickCount();
    for (;;) {
        if ((flags & 2) && wxe_run_apcs()) return 0xc0;
        if (n) {
            u32 status = WaitForMultipleObjectsEx(n, handles, 0, 0, flags & 2);
            if (status != 258)
                return status;
        }
#ifdef _M_X64
        if ((mask & 0x40) && device_poll()) return n;
#endif
        if ((mask & 0x40) && wxe_pump_activation()) return n;
        if ((mask & 0x40) && dispatch_sent()) // QS_SENDMESSAGE
            return n;
        if (mask) {
            poll_native(0);
            if (find(NULL, 0, 0, 0, flags, mask, 1, 0) ||
                ((mask & QS_TIMER) && stage_user_timer(0, 0, 0, mask) &&
                 find(NULL, 0, 0, 0, flags, mask, 1, 0)))
                return n;
        }
        if (ms != UINT32_MAX && GetTickCount() - start >= ms)
            return 258;
        if (mask) report_input_idle();
        Sleep(1);
    }
}
u32 WIN(MsgWaitForMultipleObjects, 20)
    MsgWaitForMultipleObjects(u32 n, const uintptr_t *handles, int all, u32 ms, u32 mask) {
    return MsgWaitForMultipleObjectsEx(n, handles, ms, mask, !!all);
}
int WIN(WaitMessage, 0) WaitMessage(void) {
    return MsgWaitForMultipleObjectsEx(0, NULL, UINT32_MAX, 0x4ff, 0) != UINT32_MAX; // QS_ALLINPUT
}
int __stdcall ShowWindow(uintptr_t, int);
int WIN(CloseWindow, 4) CloseWindow(uintptr_t h) { return IsWindow(h) ? (ShowWindow(h, 6), 1) : fail(1400); }
#ifdef _M_IX86
#include "open_file32.h"
int WIN(GetUpdateRect, 12) GetUpdateRect(u32 h, int *rect, int erase) {
    (void)erase; // The background is cleared with the next paint anyway.
    enum { PARTS = 128 }; // Below one stack page. More parts mean the whole client area.
    int parts[PARTS][4], box[4] = {0};
    int count = (int)wxe_call(0x16e, h, U(parts), PARTS, 0) - 1;
    if (count < 0) return 0;
    if (count > PARTS) {
        if (!GetClientRect(h, box)) return 0;
    } else if (count) {
        __builtin_memcpy(box, parts[0], sizeof box);
        for (int i = 1; i < count; ++i)
            for (int k = 0; k < 4; ++k)
                if (k < 2 ? parts[i][k] < box[k] : parts[i][k] > box[k]) box[k] = parts[i][k];
    }
    if (rect) __builtin_memcpy(rect, box, sizeof box);
    return count > 0;
}
#endif

#ifdef _M_X64
u32 wxe_menu_count(void);
u32 wxe_icon_count(void);
u32 wxe_gdi_count(void);
u32 WIN(GetGuiResources, 8) GetGuiResources(uintptr_t process, u32 flags) {
    if (!process) return fail(6);
    if (process != UINTPTR_MAX) {
        u32 pid = GetProcessId(process);
        if (!pid) return 0;
        if (pid != GetCurrentProcessId()) return fail(5);
    }
    // Current-process snapshots only. No session-wide or peak accounting.
    if (flags == 2 || flags == 4) return fail(50);
    if (flags > 1) return fail(87);
    u32 live = 0;
    if (!flags) live = wxe_gdi_count();
    else {
        enter();
        for (unsigned i = 0; i < WINDOWS; ++i) live += bindings[i].h != 0;
        for (unsigned i = 0; i < ACCEL_SLOTS; ++i) live += accelerators[i] != NULL;
        live += __atomic_load_n(&hook_count, __ATOMIC_ACQUIRE);
        leave();
        live += wxe_menu_count() + wxe_icon_count();
    }
    SetLastError(0);
    return live;
}
#endif

#include "co_wait.h"
#ifdef _M_X64
#include "focus64.h"
#include "window_info64.h"
#include "user_helpers64.h"
#include "mdi64.h"
#include "property_sheet64.h"
#else
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
#include "oem_text.h"
#include "keyboard32.h"
// No WXE token holds SeShutdownPrivilege: programs cannot end the session.
int WIN(ExitWindowsEx, 8) ExitWindowsEx(u32 flags, u32 reason) {
    (void)flags; (void)reason;
    return fail(1314);
}
#include "window_misc32.h"
#endif
