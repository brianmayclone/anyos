// SPDX-License-Identifier: MIT
// anyUI owns the widgets. The PE process keeps pointer-sized control IDs
// and accessibility properties for the lifetime of the corresponding HWND.
#include "link_notify.h"
#include "button.h"
DISPATCH_IMPORT int WxeControlPixels(uintptr_t, u32, u32, const u32 *);
DISPATCH_IMPORT int InvalidateRect(uintptr_t, const void *, int);
DISPATCH_IMPORT int GetClientRect(uintptr_t, void *);
uintptr_t CreateCompatibleDC(uintptr_t);
uintptr_t CreateCompatibleBitmap(uintptr_t, int, int);
uintptr_t SelectObject(uintptr_t, uintptr_t);
int DeleteDC(uintptr_t);
int DeleteObject(uintptr_t);
u32 *wxe_dc_pixels(uintptr_t, int *, int *, int *);

// Keep drawing in the requesting PE. Only a completed button bitmap crosses
// the native control boundary. The owner may destroy or replace controls.
static void draw_buttons(uintptr_t parent, u32 serial) {
    for (unsigned i = 0; i < WINDOWS; ++i) {
        enter();
        Window64 *b = bindings + i;
        if (!b->owner_button || b->drawing || b->parent != parent || b->tid != me()) {
            leave();
            continue;
        }
        DrawItem item = {.type = 4, .id = (u32)b->id, .action = 1, .hwnd = b->h};
        u32 generation = b->serial;
        b->drawing = 1;
        leave();

        if (GetClientRect(item.hwnd, item.rect)) {
            u32 w = item.rect[2], h = item.rect[3];
            if (w && h && w <= 4096 && h <= 4096 && w * h <= 1024 * 1024)
                item.dc = CreateCompatibleDC(0);
            uintptr_t bitmap = item.dc ? CreateCompatibleBitmap(item.dc, w, h) : 0;
            uintptr_t old = bitmap ? SelectObject(item.dc, bitmap) : 0;
            if (old) {
                u32 state = SendMessageW(item.hwnd, 0xf2, 0, 0);
                if (state & 4) item.state |= 1;
                if (state & 8) item.state |= 16;
                if (!IsWindowEnabled(item.hwnd)) item.state |= 4;
                int handled = call_bound(parent, serial, 0x2b, item.id, (uintptr_t)&item) != 0;
                enter();
                int alive = b->serial == generation;
                leave();
                int width, height, pitch;
                u32 *pixels = wxe_dc_pixels(item.dc, &width, &height, &pitch);
                if (alive && handled && pixels && (u32)width == w && (u32)height == h && pitch == width)
                    WxeControlPixels(item.hwnd, w, h, pixels);
                SelectObject(item.dc, old);
            }
            if (item.dc) DeleteDC(item.dc);
            if (bitmap) DeleteObject(bitmap);
        }
        enter();
        if (b->serial == generation)
            b->drawing = 0;
        leave();
    }
}


DISPATCH_IMPORT int WxeRaiseWindow(uintptr_t);
int WIN(BringWindowToTop, 4) BringWindowToTop(uintptr_t h) {
    if (!h || GetWindowThreadProcessId(h, NULL) != me() || !WxeRaiseWindow(h))
        return fail(1400);
    return 1;
}
int WIN(SetForegroundWindow, 4) SetForegroundWindow(uintptr_t h) {
    if (!h || WxeWindowOwner(h) != me())
        return fail(1400);
    return BringWindowToTop(h);
}

// Called with the queue lock held. Native controls have no PE window proc.
static u32 raw_owner(uintptr_t h) {
    Window64 *b = h ? binding(h) : NULL;
    return b && !b->proc ? b->tid : WxeWindowOwner(h);
}

static void release_children(uintptr_t h) {
    // The host currently supports one level of controls inside a rebar.
    // A native root or rebar can destroy the whole subtree in one call.
    for (unsigned pass = 0; pass < 2; ++pass) {
        for (unsigned i = 0; i < WINDOWS; ++i) {
            Window64 *b = &bindings[i];
            if (!b->h || b->proc || b->tid != me())
                continue;
            Window64 *parent = binding(b->parent);
            int grandchild = parent && !parent->proc && parent->parent == h;
            if (pass ? b->h != h && b->parent != h : !grandchild)
                continue;
            discard(b->tid, b->h);
            raw_destroy(b->h);
            release_binding(b);
        }
    }
}

static uintptr_t remember_control(uintptr_t h, uintptr_t parent, uintptr_t id,
                                  uintptr_t module, u32 style, u32 extended, int owner_button) {
    if (!h || !(style & 0x40000000))
        return h;
    enter();
    // Registered classes were already bound before WM_NCCREATE.
    if (binding(h)) {
        leave();
        return h;
    }
    Window64 *b = binding(0);
    if (b) {
        if (!++next_serial)
            ++next_serial;
        *b = (Window64){.h = h, .parent = parent, .id = id, .instance = module,
                        .style = style, .extended = extended, .tid = me(), .serial = next_serial,
                        .owner_button = owner_button};
    }
    leave();
    if (b) {
        if (owner_button)
            InvalidateRect(parent, NULL, 0);
        return h;
    }
    WxeDestroyWindow(h);
    return fail(8);
}

#define CREATE_CONTROL(S) \
    DISPATCH_IMPORT uintptr_t WxeCreateWindowEx##S(u32, uintptr_t, const void *, u32, int, int, \
                                                   int, int, uintptr_t, uintptr_t, uintptr_t, void *); \
    __declspec(dllexport) uintptr_t CreateWindowEx##S(u32 ex, uintptr_t cls, const void *title, \
            u32 style, int x, int y, int w, int height, uintptr_t parent, uintptr_t id, \
            uintptr_t module, void *parameter) { \
        uintptr_t h = WxeCreateWindowEx##S(ex, cls, title, style, x, y, w, height, parent, \
                                           id, module, parameter); \
        return remember_control(h, parent, id, module, style, ex, \
            h && (style & 0x4000000f) == 0x4000000b && is_button(cls, #S[0] == 'W')); \
    }
CREATE_CONTROL(A)
CREATE_CONTROL(W)
#undef CREATE_CONTROL

DISPATCH_IMPORT uintptr_t WxeSendMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
DISPATCH_IMPORT uintptr_t WxeSendMessageA(uintptr_t, u32, uintptr_t, uintptr_t);
DISPATCH_IMPORT int WxeControlFont(uintptr_t, int);
int wxe_font_height(uintptr_t);

// SendMessage between threads is synchronous and is not a posted MSG.
// Keep pointer-sized parameters in the PE address space. A slot survives
// nested calls and is reclaimed by the sender or its queue destructor.
enum { SENT_FREE, SENT_WAITING, SENT_RUNNING, SENT_DONE };
typedef struct {
    WinMessage message;
    uint64_t ticket;
    uintptr_t result;
    u32 sender, target, serial, state;
    int wide;
} Sent;
static Sent sends[THREADS];
static uint64_t next_ticket;
static u32 pending_sends;
static uintptr_t control_message(uintptr_t, u32, uintptr_t, uintptr_t, int);

// Called with the queue lock held, including during thread teardown.
static void finish_send(Sent *s, uintptr_t result, u32 state) {
    if (s->state == SENT_WAITING)
        __atomic_sub_fetch(&pending_sends, 1, __ATOMIC_RELAXED);
    s->state = state;
    s->result = result;
}
static void release_sends(u32 tid) {
    for (unsigned i = 0; i < THREADS; ++i) {
        Sent *s = sends + i;
        if (s->sender == tid)
            finish_send(s, 0, SENT_FREE);
        else if (s->target == tid && (s->state == SENT_WAITING || s->state == SENT_RUNNING))
            finish_send(s, 0, SENT_DONE);
    }
}

// Dispatch in FIFO order before a filtered peek. A blocked sender pumps
// incoming calls too, so callbacks may synchronously reply to another HWND.
static int dispatch_sent(void) {
    if (!__atomic_load_n(&pending_sends, __ATOMIC_ACQUIRE))
        return 0;
    u32 tid = me();
    enter();
    Sent *s = NULL;
    for (unsigned i = 0; i < THREADS; ++i) {
        Sent *candidate = sends + i;
        if (candidate->state == SENT_WAITING && candidate->target == tid &&
            (!s || candidate->ticket < s->ticket))
            s = candidate;
    }
    if (!s) {
        leave();
        return 0;
    }
    Sent call = *s;
    Window64 *b = binding(call.message.h);
    int valid = b && b->serial == call.serial && b->tid == tid;
    finish_send(s, 0, SENT_RUNNING);
    leave();
    WinMessage m = call.message;
    uintptr_t result = valid ? control_message(m.h, m.msg, m.w, m.l, call.wide) : 0;
    enter();
    if (s->ticket == call.ticket && s->state == SENT_RUNNING)
        finish_send(s, result, SENT_DONE);
    leave();
    return 1;
}

static uintptr_t send_to_owner(WinMessage message, int wide, u32 serial) {
    if (!ensure_queue())
        return 0;
    u32 tid = me();
    enter();
    Window64 *b = binding(message.h);
    if (!b || b->serial != serial) {
        leave();
        return fail(1400);
    }
    Sent *s = NULL;
    for (unsigned i = 0; i < THREADS; ++i)
        if (sends[i].state == SENT_FREE) {
            s = sends + i;
            break;
        }
    if (!s) {
        leave();
        return fail(1816);
    }
    *s = (Sent){.message = message, .ticket = ++next_ticket, .sender = tid,
                .target = b->tid, .serial = serial, .state = SENT_WAITING, .wide = wide};
    __atomic_add_fetch(&pending_sends, 1, __ATOMIC_RELEASE);
    for (;;) {
        if (s->state == SENT_DONE || (s->state == SENT_WAITING && b->serial != serial)) {
            uintptr_t result = s->result;
            finish_send(s, 0, SENT_FREE);
            leave();
            return result;
        }
        leave();
        if (!dispatch_sent())
            Sleep(1);
        enter();
    }
}

// HFONT is local to the PE. Keep its full value for WM_GETFONT and send
// only its resolved logical height to the native host. Registered window
// procedures and the edit-stream callback retain their usual dispatch.
static uintptr_t control_message(uintptr_t h, u32 m, uintptr_t w, uintptr_t l, int wide) {
    if (h) {
        enter();
        Window64 *b = binding(h);
        if (b && b->tid != me()) {
            u32 serial = b->serial;
            leave();
            return send_to_owner((WinMessage){.h = h, .msg = m, .w = w, .l = l}, wide, serial);
        }
        if (b && !b->proc && (m == 0x30 || m == 0x31)) {
            uintptr_t font = b->font;
            u32 serial = b->serial;
            leave();
            if (m == 0x31)
                return font;
            int height = wxe_font_height(w);
            if (height && WxeControlFont(h, height)) {
                enter();
                if (b->serial == serial)
                    b->font = w;
                leave();
            }
            return 0;
        }
        leave();
    }
    return wide ? WxeSendMessageW(h, m, w, l) : WxeSendMessageA(h, m, w, l);
}
uintptr_t WIN(SendMessageW, 16) SendMessageW(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    return control_message(h, m, w, l, 1);
}
uintptr_t WIN(SendMessageA, 16) SendMessageA(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    return control_message(h, m, w, l, 0);
}
