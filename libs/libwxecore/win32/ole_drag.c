// SPDX-License-Identifier: MIT
// OLE dragging between PE32 windows of the caller's STA. The registration
// list lives in apartment.c. No interface pointer crosses a thread boundary.
#include "runtime.h"

typedef struct { int x, y; } Point;
typedef struct { u32 window, id, w, l, time; Point pt; } Message;
typedef struct {
    void *query;
    u32 (__stdcall *add)(void *);
    u32 (__stdcall *release)(void *);
    u32 (__stdcall *continue_drag)(void *, int, u32);
    u32 (__stdcall *feedback)(void *, u32);
} SourceMethods;
typedef struct {
    void *query;
    u32 (__stdcall *add)(void *);
    u32 (__stdcall *release)(void *);
    u32 (__stdcall *enter)(void *, void *, u32, Point, u32 *);
    u32 (__stdcall *over)(void *, u32, Point, u32 *);
    u32 (__stdcall *leave)(void *);
    u32 (__stdcall *drop)(void *, void *, u32, Point, u32 *);
} TargetMethods;
typedef struct { const SourceMethods *methods; } Source;
typedef struct { const TargetMethods *methods; } Target;
_Static_assert(sizeof(Message) == 28 && sizeof(Point) == 8, "PE32 MSG and POINTL");

void *wxe_drop_target(uintptr_t);
u32 __stdcall WindowFromPoint(int, int);
u32 __stdcall GetAncestor(u32, u32);
int __stdcall GetCursorPos(Point *);
short __stdcall GetKeyState(int);
u32 __stdcall GetCapture(void);
u32 __stdcall SetCapture(u32);
u32 __stdcall GetFocus(void);
int __stdcall ReleaseCapture(void);
u32 __stdcall GetCursor(void);
u32 __stdcall SetCursor(u32);
u32 __stdcall LoadCursorW(u32, const u16 *);
int __stdcall PeekMessageW(Message *, u32, u32, u32, u32);
int __stdcall TranslateMessage(const Message *);
int __stdcall DispatchMessageW(const Message *);
void __stdcall PostQuitMessage(int);
u32 __stdcall MsgWaitForMultipleObjectsEx(u32, const u32 *, u32, u32, u32);

enum { DROP = 0x40100, CANCEL = 0x40101, DEFAULT_CURSORS = 0x40102 };

static u32 modifiers(void) {
    // MK_LBUTTON, MK_RBUTTON, MK_SHIFT, MK_CONTROL, MK_MBUTTON and MK_ALT.
    static const int keys[] = {1, 2, 16, 17, 4, 18};
    u32 result = 0;
    for (u32 i = 0; i < sizeof keys / sizeof *keys; ++i)
        if (GetKeyState(keys[i]) < 0) result |= 1u << i;
    return result;
}

static Target *at_point(Point p, u32 *window) {
    u32 h = WindowFromPoint(p.x, p.y);
    for (unsigned depth = 0; h && depth < 256; ++depth) {
        Target *target = wxe_drop_target(h);
        if (target) {
            *window = h;
            return target;
        }
        h = GetAncestor(h, 1); // GA_PARENT does not follow popup owners
    }
    *window = 0;
    return NULL;
}

// Consume movement and key changes here. Other messages, including paints
// and timers, still reach the window procedure while the mouse is held.
static int next_input(int *escape) {
    Message m;
    for (;;) {
        if (!PeekMessageW(&m, 0, 0, 0, 1)) {
            u32 status = MsgWaitForMultipleObjectsEx(0, NULL, 40, 0x4ff, 4);
            if (status == UINT32_MAX) return 0;
            if (status == 258) return 1; // periodic DragOver, even at rest
            continue;
        }
        if (m.id == 0x12) {
            PostQuitMessage((int)m.w);
            return 0;
        }
        if (m.id >= 0x200 && m.id <= 0x20e) return 1;
        if (m.id == 0x100 || m.id == 0x104 || m.id == 0x101 || m.id == 0x105) {
            if (!(m.id & 1) && m.w == 27) *escape = 1;
            return 1;
        }
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
}

u32 WIN(DoDragDrop, 16) DoDragDrop(void *data, Source *source, u32 allowed, u32 *effect) {
    if (!data || !source || !effect) return 0x80070057;
    *effect = 0;
    u32 saved_cursor = GetCursor(), capture = GetCapture(), owner = 0;
    if (!capture) {
        owner = GetFocus();
        if (owner) SetCapture(owner);
    }
    Target *active = NULL;
    u32 window = 0, result = CANCEL;
    int escape = 0;
    do {
        Point p;
        if (!GetCursorPos(&p)) break;
        u32 keys = modifiers();
        escape |= GetKeyState(27) < 0;
        u32 action = source->methods->continue_drag(source, escape, keys);
        if (action && action != DROP) {
            result = action;
            break;
        }
        u32 hit, proposed = allowed;
        Target *next = at_point(p, &hit);
        if (next != active || hit != window) {
            if (active) {
                active->methods->leave(active);
                active->methods->release(active);
            }
            window = hit;
            active = next;
            if (active && (int)active->methods->enter(active, data, keys, p, &proposed) < 0) {
                active->methods->release(active);
                active = NULL;
            }
        } else if (active) {
            next->methods->release(next);
            if ((int)active->methods->over(active, keys, p, &proposed) < 0) proposed = 0;
        }
        proposed = active ? proposed & allowed : 0;
        if (action == DROP) {
            if (active && (proposed & 7)) {
                u32 final = allowed;
                u32 hr = active->methods->drop(active, data, keys, p, &final);
                result = (int)hr < 0 ? hr : DROP;
                if (result == DROP) *effect = final & allowed;
                active->methods->release(active);
                active = NULL; // Drop ends the interaction without DragLeave.
            }
            break;
        }
        u32 feedback = source->methods->feedback(source, proposed);
        if (feedback == DEFAULT_CURSORS)
            SetCursor(LoadCursorW(0, PTR((proposed & 7) ? 32512 : 32648))); // arrow or no
        else if ((int)feedback < 0) {
            result = feedback;
            break;
        }
    } while (next_input(&escape));
    if (active) {
        active->methods->leave(active);
        active->methods->release(active);
    }
    if (owner && GetCapture() == owner) ReleaseCapture();
    SetCursor(saved_cursor);
    return result;
}
