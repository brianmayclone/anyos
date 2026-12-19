// SPDX-License-Identifier: MIT
// Application-posted messages stay in process. WXE's single-reader
// surface queue is drained only by its owner. No user pointer crosses
// the kernel boundary when another thread posts a message.
#include "dispatcher.h"

enum { THREADS = 128, WINDOWS = 256, LIMIT = 512 };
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
    WinMessage data;
} Message;
static u32 threads[THREADS], count, lock, reserved;
static Message queue[LIMIT];
static u32 last_message_time[THREADS];
#ifdef _M_IX86
#include "accprop.h"
extern void *calloc(size_t, size_t);
extern void free(void *);
typedef struct {
    u32 h, tid, root, user, dialog_user, dialog_result;
    WindowInfo info;
    int owner_button, drawing;
    u8 *extra;
    u32 serial;
    struct WindowProperty *properties;
    u32 touch_policy;
    Annotation *annotations;
} Owner;
static u32 generation;
static Owner owners[WINDOWS];
static u32 me(void) { return DWORD(teb() + 0x24); }
#else
DISPATCH_IMPORT u32 WxeWindowOwner(uintptr_t);
DISPATCH_IMPORT int WxeTryMessage(uint64_t *);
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
        last_message_time[free_slot] = 0;
    }
    leave();
    return free_slot >= 0 ? 1 : fail(8);
}
#ifdef _M_IX86
int WIN(ClientToScreen, 8) ClientToScreen(u32 h, void *point) {
    return wxe_call(0x165, h, U(point), 0, 0);
}
int WIN(ScreenToClient, 8) ScreenToClient(u32 h, void *point) {
    return wxe_call(0x13d, h, U(point), 0, 0);
}
static Owner *find_window(u32 h) {
    for (unsigned i = 0; h && i < WINDOWS; ++i)
        if (owners[i].h == h)
            return &owners[i];
    return NULL;
}

static u32 raw_owner(uintptr_t h) {
    Owner *o = find_window(h);
    return o ? o->tid : 0;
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
#include "window64.h"
#include "dialog64.h"
#include "controls64.h"
#include "accelerator64.h"
#include "modeless64.h"
#include "toolbar64.h"
#endif

#ifdef _M_IX86

typedef Owner SendBinding;
static SendBinding *send_binding(uintptr_t h) { return find_window(h); }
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
    return wxe_local_send(h, m, w, l, wide);
}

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
static u32 window_long(u32 h, int index, int write, u32 value) {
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
        if (info->proc)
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
    if (!field || (write && index != GWL_USERDATA && index != DWL_MSGRESULT && index != DWL_USER)) {
        leave();
        return fail(field ? 50 : 1413); // unsupported mutation or invalid index
    }
    u32 old = *field;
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
u32 WIN(GetWindowLongW, 8) GetWindowLongW(u32 h, int index) { return window_long(h, index, 0, 0); }
u32 WIN(GetWindowLongA, 8) GetWindowLongA(u32 h, int index) { return window_long(h, index, 0, 0); }
u32 WIN(SetWindowLongW, 12) SetWindowLongW(u32 h, int index, u32 value) {
    return window_long(h, index, 1, value);
}
u32 WIN(SetWindowLongA, 12) SetWindowLongA(u32 h, int index, u32 value) {
    return window_long(h, index, 1, value);
}
#endif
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
int WIN(IsChild, 8) IsChild(uintptr_t parent, uintptr_t hwnd) {
    if (!parent || !hwnd || parent == hwnd)
        return 0;
    int found = 0;
    enter();
    for (unsigned depth = 0; hwnd && depth < WINDOWS; ++depth) {
#ifdef _M_IX86
        const Owner *window = find_window(hwnd);
        if (!window) break;
        uintptr_t next = window->info.style & 0x40000000u ? window->info.parent : 0;
#else
        const Window64 *window = binding(hwnd);
        if (!window) break;
        uintptr_t next = window->child_of;
#endif
        if (hwnd == parent) {
            found = 1;
            break;
        }
        hwnd = next;
    }
    leave();
    return found;
}

// Take one snapshot under the message queue lock. GA_PARENT excludes
// owners, GA_ROOT walks only WS_CHILD parents, GA_ROOTOWNER also follows
// owners of top-level windows. No callback or anyUI IPC while locked.
uintptr_t WIN(GetAncestor, 8) GetAncestor(uintptr_t hwnd, u32 kind) {
    if (kind < 1 || kind > 3)
        return fail(87);
    uintptr_t result = 0;
    enter();
    for (unsigned depth = 0; hwnd && depth < WINDOWS; ++depth) {
#ifdef _M_IX86
        const Owner *window = find_window(hwnd);
        if (!window) break;
        uintptr_t parent = window->info.parent;
        u32 style = window->info.style;
#else
        const Window64 *window = binding(hwnd);
        if (!window) break;
        uintptr_t parent = window->parent;
        u32 style = window->style;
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

#include "user_timers.h"
static void discard(u32 tid, uintptr_t h) {
    discard_user_timers(tid, h);
    u32 keep = 0;
    for (u32 i = 0; i < count; i++)
        if (queue[i].tid != tid || (h && queue[i].data.h != h))
            queue[keep++] = queue[i];
    count = keep;
}
#ifdef _M_IX86
static void release_owner(Owner *owner) {
    raw_destroy(owner->h);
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
    for (unsigned i = 0; i < WINDOWS; ++i)
        if (bindings[i].tid == tid)
            release_binding(&bindings[i]);
#endif
    for (unsigned i = 0; i < THREADS; i++)
        if (threads[i] == tid)
            threads[i] = 0;
    for (unsigned i = 0; i < 64; ++i)
        if (hooks[i].owner == tid)
            hooks[i] = (EventHook){0};
    discard(tid, 0);
    leave();
}
u32 WIN(GetWindowThreadProcessId, 8) GetWindowThreadProcessId(uintptr_t h, u32 *pid) {
    if (!h)
        return fail(1400);
#ifdef _M_IX86
    enter();
    Owner *owner = find_window(h);
    u32 tid = owner ? owner->tid : 0;
    leave();
#else
    enter();
    u32 tid = raw_owner(h);
    leave();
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
uintptr_t WIN(GetActiveWindow, 0) GetActiveWindow(void) {
    uintptr_t h = GetForegroundWindow();
    return h && GetWindowThreadProcessId(h, NULL) == me() ? h : 0;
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
    if (count + reserved == LIMIT) {
        leave();
        return fail(1816);
    }
    queue[count++] = (Message){.tid = tid, .category = category,
                               .data = {.h = h, .msg = msg, .w = w, .l = l, .ticks = ticks}};
    leave();
    return 1;
}
int WIN(PostMessageW, 16) PostMessageW(uintptr_t h, u32 msg, uintptr_t w, uintptr_t l) {
    if (!ensure_queue())
        return 0;
    u32 tid = h ? GetWindowThreadProcessId(h, NULL) : me();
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
enum { POLL_ERROR = -1, POLL_IDLE, POLL_STAGED, POLL_PAINT };
static int poll_native(uintptr_t painting) {
    enter();
    if (count + reserved == LIMIT) {
        leave();
        return POLL_ERROR;
    }
    // Reserve capacity across the native dequeue. A simultaneous post
    // must not displace a key or button event already removed from anyUI.
    ++reserved;
    leave();
    uint64_t event[6];
#ifdef _M_IX86
    int status = wxe_call(0x14c, U(event), 0, 0, 0);
#else
    int status = WxeTryMessage(event);
#endif
    if (status == 1 && event[1] == 0x4e) {
        extern void wxe_link_click(uintptr_t, uintptr_t, u32);
        enter();
        --reserved;
        leave();
        wxe_link_click((uintptr_t)event[0], (uintptr_t)event[3], (u32)event[2]);
        return POLL_STAGED;
    }
    enter();
    --reserved;
    if (status < 0 || status == 2) {
        leave();
        return status < 0 ? POLL_ERROR : POLL_IDLE;
    }
    u32 msg = event[1];
    if (msg == 0x024d && !permits_touch_test((uintptr_t)event[0])) {
        leave();
        return POLL_STAGED;
    }
    if (painting && event[0] == painting && msg == 15) {
        leave();
        return POLL_PAINT;
    }
    raw_event(event[0], msg, event[2], event[3]);
    u32 category = msg == 15                      ? 32
                   : msg == 0x113                 ? 16
                   : msg >= 0x100 && msg <= 0x109 ? 1
                   : msg == 0x200                 ? 2
                   : msg > 0x200 && msg <= 0x20e  ? 4
                                                  : 0x108;
    queue[count++] = (Message){.tid = me(), .category = category,
                               .data = {.h = event[0], .msg = msg, .w = event[2], .l = event[3],
                                        .ticks = GetTickCount()}};
    leave();
    return msg == 0x12 ? POLL_IDLE : POLL_STAGED;
}

static void remove_event(u32 i) {
    --count;
    for (u32 j = i; j < count; ++j)
        queue[j] = queue[j + 1];
}

#ifdef _M_IX86
#include "button.h"
int __stdcall ReleaseDC(u32, u32);
void wxe_owner_button(u32 h) {
    enter();
    Owner *o = find_window(h);
    if (o && o->tid == me())
        o->owner_button = 1;
    leave();
}

// Never hold the queue lock over a host command or application callback.
// A callback may repaint the parent or destroy and replace a child HWND.
void wxe_draw_buttons(u32 parent, u32 only) {
    for (unsigned i = 0; i < WINDOWS; ++i) {
        enter();
        Owner *child = &owners[i];
        if (!child->owner_button || child->info.parent != parent || child->tid != me() ||
            child->drawing || (only && child->h != only)) {
            leave();
            continue;
        }
        Owner *root = find_window(parent);
        int (__stdcall *proc)(u32,u32,u32,u32) = root ? PTR(root->info.proc) : NULL;
        DrawItem item = {.type = 4, .id = child->info.id, .action = 1, .hwnd = child->h};
        u32 serial = child->serial;
        child->drawing = 1;
        leave();

        u32 *pixels = NULL;
        if (proc && wxe_call(0x11d, item.hwnd, U(item.rect), 0, 0)) {
            u32 w = item.rect[2], h = item.rect[3];
            if (w && h && w <= 4096 && h <= 4096 && w * h <= 1024 * 1024)
                pixels = calloc(w * h, sizeof(u32));
            if (pixels && (item.dc = wxe_button_dc(parent, pixels, w, h))) {
                u32 state = wxe_call(0x12a, item.hwnd, 0xf2, 0, 0);
                if (state & 4) item.state |= 1;    // ODS_SELECTED
                if (state & 8) item.state |= 16;   // ODS_FOCUS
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
static int native_paint(uintptr_t h, int remove) {
    u32 tid = me();
    enter();
    for (u32 i = 0; i < count; ++i) {
        Message *m = queue + i;
        if (m->tid == tid && m->data.h == h && m->category == 32 && m->data.msg == 15) {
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
#else
int WIN(InvalidateRect, 12) InvalidateRect(u32 h, const int *rect, int erase) {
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
    if (!h || GetWindowThreadProcessId(h, NULL) != me())
        return fail(1400);
    typedef int(__stdcall * WindowProc)(u32, u32, u32, u32);
    WindowProc proc = PTR(wxe_call(0x12d, h, 0, 0, 0));
    if (!proc)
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
    proc(h, 15, 0, 0);
    wxe_draw_buttons(h, 0);
    return 1;
}
#endif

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
static int find(WinMessage *out, uintptr_t h, u32 low, u32 high, u32 flags, u32 mask, int waiting) {
    u32 tid = me();
    enter();
    u32 remaining = count;
    for (u32 i = 0; i < count && remaining; --remaining) {
        Message *m = queue + i++;
        if (m->tid != tid)
            continue;
        if (waiting) {
            if (!(mask & m->category) || (m->seen && !(flags & 4)))
                continue;
            m->seen = 1;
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
        m->seen = 1;
        if (flags & 1) {
            for (int j = 0; j < THREADS; ++j)
                if (threads[j] == tid) {
                    last_message_time[j] = out->ticks;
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
int WIN(PeekMessageW, 20) PeekMessageW(WinMessage *out, uintptr_t h, u32 low, u32 high, u32 flags) {
    if (!out)
        return fail(87);
    if (!ensure_queue())
        return 0;
    for (;;) {
        while (dispatch_sent()) {}
        if (!find(out, h, low, high, flags, flags >> 16, 0)) {
            poll_native(0);
            if (!find(out, h, low, high, flags, flags >> 16, 0) &&
                !(stage_user_timer(h, low, high, flags >> 16) &&
                  find(out, h, low, high, flags, flags >> 16, 0)))
                return 0;
        }
#ifdef _M_X64
        if ((out->msg == 0x100 || out->msg == 0x101 || out->msg == 0x104 || out->msg == 0x105)
            && run_hook(KEY_HOOK, flags & 1 ? 0 : 3, out->w, out->l)) {
            if (flags & 1)
                continue;
            return 0;
        }
        run_hook(GET_HOOK, 0, flags & 1, (uintptr_t)out);
#endif
        return 1;
    }
}
int WIN(PeekMessageA, 20) PeekMessageA(WinMessage *out, uintptr_t h, u32 low, u32 high, u32 flags) {
    return PeekMessageW(out, h, low, high, flags);
}
int WIN(GetMessageW, 16) GetMessageW(WinMessage *out, uintptr_t h, u32 low, u32 high) {
    if (!out || (h && h != UINTPTR_MAX && GetWindowThreadProcessId(h, NULL) != me())) {
        SetLastError(!out ? 87 : 1400);
        return -1;
    }
    if (!ensure_queue())
        return -1;
    while (!PeekMessageW(out, h, low, high, 1))
        Sleep(1);
    return out->msg != 0x12;
}
extern u32 __stdcall WaitForMultipleObjectsEx(u32, const uintptr_t *, int, u32, int);
u32 WIN(MsgWaitForMultipleObjectsEx, 20)
    MsgWaitForMultipleObjectsEx(u32 n, const uintptr_t *handles, u32 ms, u32 mask, u32 flags) {
    if (n >= 64 || (n && !handles) || (flags & ~7u)) {
        fail(87);
        return UINT32_MAX;
    }
    if ((n && (flags & 1)) || (flags & 2)) {
        fail(50);
        return UINT32_MAX;
    }
    if (!ensure_queue())
        return UINT32_MAX;
    u32 start = GetTickCount();
    for (;;) {
        if (n) {
            u32 status = WaitForMultipleObjectsEx(n, handles, 0, 0, flags & 2);
            if (status != 258)
                return status;
        }
        if ((mask & 0x40) && dispatch_sent()) // QS_SENDMESSAGE
            return n;
        if (mask) {
            poll_native(0);
            if (find(NULL, 0, 0, 0, flags, mask, 1) ||
                ((mask & QS_TIMER) && stage_user_timer(0, 0, 0, mask) &&
                 find(NULL, 0, 0, 0, flags, mask, 1)))
                return n;
        }
        if (ms != UINT32_MAX && GetTickCount() - start >= ms)
            return 258;
        Sleep(1);
    }
}
u32 WIN(MsgWaitForMultipleObjects, 20)
    MsgWaitForMultipleObjects(u32 n, const uintptr_t *handles, int all, u32 ms, u32 mask) {
    return MsgWaitForMultipleObjectsEx(n, handles, ms, mask, !!all);
}
