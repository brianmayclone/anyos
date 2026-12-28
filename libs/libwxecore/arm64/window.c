// SPDX-License-Identifier: MIT
// Native ARM64 USER32. Use the same class store, subclass chain and paint
// policy as PE32+. All callbacks run in EL0 on the window's owning thread.
#include "../win32/dispatcher.h"
typedef uintptr_t H;
typedef H (*WindowProc64)(H, u32, H, H);
#define API __declspec(dllexport)
#define IMPORT __declspec(dllimport)
IMPORT u32 GetCurrentThreadId(void);
IMPORT u32 GetCurrentProcessId(void);
IMPORT void AcquireSRWLockExclusive(H *);
IMPORT void ReleaseSRWLockExclusive(H *);
IMPORT void *malloc(size_t);
IMPORT void free(void *);
IMPORT H WxeCreateWindowExW(u32,H,H,u32,int,int,int,int,H,H,H,H);
IMPORT H WxeCreateWindowExA(u32,H,H,u32,int,int,int,int,H,H,H,H);
IMPORT H WxeCreateProc(H, H *);
IMPORT H WxeDestroyWindow(H);
IMPORT H WxeWindowProc(H);
IMPORT u32 WxeWindowOwner(H);
IMPORT H WxeSendW(H,u32,H,H);
IMPORT H WxeSendA(H,u32,H,H);
IMPORT int WxeGetClientRect(H, void *);
IMPORT int WxeShowWindow(H,int);
IMPORT int WxeValidateRect(H,const void *);
IMPORT H WxeUpdateRegion(H,void *,H);
IMPORT void wxe_gdi_destroy(H);
IMPORT void wxe_gdi_hooks(H (*)(H), void (*)(H,int), int (*)(H));
H GetDC(H);
int ReleaseDC(H,H);
H wxe_class_info(H, u32 *, H *);
int wxe_queue_init(void);
void wxe_queue_destroy(H);
void wxe_queue_validate(H);
int wxe_queue_paint(H);
H SendMessageW(H,u32,H,H);

typedef struct {
    H h, proc, front, user, instance, parent, id;
    u32 serial, tid, style, ex, bytes, atom;
    int erased, destroying, wide, list_ansi;
    u32 framed, framed_ex, caption, size_known, size_state, size_sent;
    int told[4];
    H modal_result, dialog_font, font, image;
    int dialog_unit, modal_state, image_owned;
    const u16 *class_name;
    unsigned char *extra;
    struct Subclass64 *subclasses;
    H subclass_order, subclass_cursor;
} Window64;
enum { WINDOWS = 256 };
static Window64 windows[WINDOWS];
static H guard;
static u32 generation;
static void enter(void) { AcquireSRWLockExclusive(&guard); }
static void leave(void) { ReleaseSRWLockExclusive(&guard); }
static u32 me(void) { return GetCurrentThreadId(); }
static Window64 *binding(H h) {
    for (u32 i = 0; i < WINDOWS; ++i)
        if (windows[i].h == h) return windows + i;
    return NULL;
}
static int fail(u32 error) { SetLastError(error); return 0; }

API int GetClientRect(H h, void *rect) { return WxeGetClientRect(h, rect); }
#include "../win32/subclass64.h"
API H BeginPaint(H, void *);
API int EndPaint(H, const void *);
#include "../win32/erase64.h"

u32 wxe_owner(H h) {
    if (!h) return 0;
    u32 tid = WxeWindowOwner(h);
    if (!tid) {
        // Built-in child controls are owned by the desktop and have no
        // registered procedure in the kernel window table.
        enter();
        Window64 *b = binding(h);
        if (b && b->class_name) tid = b->tid;
        leave();
    }
    return tid;
}
API u32 GetWindowThreadProcessId(H h, u32 *pid) {
    u32 tid = wxe_owner(h);
    if (pid) *pid = tid ? GetCurrentProcessId() : 0;
    return tid;
}
API int IsWindow(H h) { return h == 1 || wxe_owner(h) != 0; }
API int IsWindowUnicode(H h) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    int wide = b && b->wide;
    leave();
    return wide;
}
API H CallWindowProcW(WindowProc64 p, H h, u32 msg, H w, H l) {
    return p ? p(h, msg, w, l) : 0;
}
API H CallWindowProcA(WindowProc64 p, H h, u32 msg, H w, H l) {
    return CallWindowProcW(p,h,msg,w,l);
}

static H window_long(H h, int index, H value, int set, int pointer) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    if (!b) { leave(); return fail(1400); }
    H previous = 0;
    size_t size = pointer ? sizeof(H) : 4;
    if (index >= 0 && (size_t)index + size <= b->bytes) {
        __builtin_memcpy(&previous, b->extra + index, size);
        if (set) __builtin_memcpy(b->extra + index, &value, size);
    } else if (index == -16 || index == -20) {
        u32 *slot = index == -16 ? &b->style : &b->ex;
        previous = *slot;
        if (set) *slot = (u32)value;
    } else {
        H *slot = index == -21 ? &b->user : index == -4 ? &b->proc :
                  index == -6 ? &b->instance : index == -8 ? &b->parent : index == -12 ? &b->id : NULL;
        if (!slot || (!pointer && (index == -4 || index == -6 || index == -8)) ||
            (index == -4 && set && !value)) { leave(); return fail(1413); }
        previous = *slot;
        if (set) *slot = value;
    }
    leave();
    return previous;
}
#define LONG_API(suffix) \
API H GetWindowLongPtr##suffix(H h,int i) { return window_long(h,i,0,0,1); } \
API H SetWindowLongPtr##suffix(H h,int i,H p) { return window_long(h,i,p,1,1); } \
API int GetWindowLong##suffix(H h,int i) { return (int)window_long(h,i,0,0,0); } \
API int SetWindowLong##suffix(H h,int i,int p) { return (int)window_long(h,i,p,1,0); }
LONG_API(A)
LONG_API(W)

#include "../win32/desktop_window.h"
#define MESSAGE_ONLY (UINTPTR_MAX - 2)
IMPORT u32 WxeWindowClassAtom(H, int);
IMPORT int WxeIsWindowEnabled(H);
API H GetDesktopWindow(void) { return DESKTOP_WINDOW; }
static H child_parent(const Window64 *b) {
    return (b->style & 0x40000000u) ? b->parent : 0;
}
// GetAncestor already holds the table lock for its local lookup.
static u32 raw_owner(H h) { return WxeWindowOwner(h); }

// Kernel removal precedes WM_DESTROY and WM_NCDESTROY. The class name
// remains available until the final callback returns.
u32 wxe_departing_atom(H h) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    u32 atom = b && b->destroying ? b->atom : 0;
    leave();
    return atom;
}
#include "window_queries.h"
#include "../win32/sibling_order.h"
IMPORT int WxeSetWindowPos(H,H,int,int,int,int,u32);
IMPORT int WxeWindowStyle(H,uint64_t);
IMPORT int WxeClientFrame(H,int,uint64_t,u32);
int GetWindowRect(H,void *);
int ClientToScreen(H,void *);
int GetSystemMetrics(int);
#define call_bound dispatch_subclass
#include "window_position.h"
#undef call_bound

void wxe_release_positions(u32 tid) {
    enter();
    release_positions(tid);
    leave();
}

int wxe_size_reported(H h, u32 state, u32 size) {
    return size_reported(h, state, size);
}

static int attach(H h, const H *cs, int wide) {
    u32 bytes;
    H icon;
    H proc = wxe_class_info(h, &bytes, &icon);
    u32 atom = WxeWindowClassAtom(h, 1);
    if (!proc || bytes > 65535) return fail(1400);
    unsigned char *extra = bytes ? malloc(bytes) : NULL;
    if (bytes && !extra) return fail(8);
    if (extra) __builtin_memset(extra, 0, bytes);
    enter();
    Window64 *b = binding(0);
    if (!b) { leave(); free(extra); return fail(1158); }
    if (!++generation) ++generation;
    *b = (Window64){.h=h, .proc=proc, .serial=generation, .atom=atom, .tid=me(), .wide=wide,
        .extra=extra, .bytes=bytes, .instance=cs[1], .id=cs[2], .parent=cs[3],
        .style=(u32)cs[6], .ex=(u32)cs[9], .framed=(u32)cs[6], .framed_ex=(u32)cs[9]};
    leave();
    return 1;
}
IMPORT int DeleteObject(H);
IMPORT int WxeControlPixels(H, u32, u32, const u32 *);
#include "../win32/static_image64.h"

static void detach(H h) {
    H owned[WINDOWS];
    unsigned count = 0;
    H font = 0;
    wxe_queue_destroy(h);
    wxe_gdi_destroy(h);
    enter();
    // The host removes native descendants with their parent. Resolve all
    // links before clearing any slots, including nested controls.
    unsigned char removed[WINDOWS] = {0};
    for (unsigned i = 0; i < WINDOWS; ++i) {
        Window64 *child = windows + i;
        if (!child->class_name || child->h == h) continue;
        // A tooltip follows its native owner on destruction even though
        // WS_POPUP excludes it from IsChild and ordinary child traversal.
        int popup = child->class_name == control_names[13];
        H target = popup ? child->parent : child->h;
        if (target == h || child_locked(h, target)) removed[i] = 1;
    }
    for (unsigned i = 0; i < WINDOWS; ++i)
        if (removed[i]) {
            while (windows[i].subclasses) unlink_subclass(&windows[i].subclasses);
            if (windows[i].image_owned) owned[count++] = windows[i].image;
            windows[i] = (Window64){0};
        }
    Window64 *b = binding(h);
    if (b) {
        while (b->subclasses) unlink_subclass(&b->subclasses);
        if (b->image_owned) owned[count++] = b->image;
        font = b->dialog_font;
        free(b->extra);
        *b = (Window64){0};
    }
    leave();
    while (count) DeleteObject(owned[--count]);
    if (font) DeleteObject(font);
}

H wxe_class_proc(H h, u32 m, H w, H l) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    u32 serial = b && b->tid == me() ? b->serial : 0;
    leave();
    return serial ? dispatch_subclass(h, serial, m, w, l) : 0;
}
// A standalone STATIC has no registered host procedure. Keep its
// replaceable procedure and non-owning image handle in the local binding.
API H DefWindowProcA(H, u32, H, H);
API H DefWindowProcW(H, u32, H, H);
static H static_receiver(H h, u32 msg, H w, H l) {
    if (msg >= 0x170 && msg <= 0x173) {
        enter();
        Window64 *b = binding(h);
        H old = b ? b->image : 0;
        if (b && !(msg & 1)) b->image = msg == 0x170 ? w : l;
        leave();
        return old;
    }
    return IsWindowUnicode(h) ? DefWindowProcW(h, msg, w, l) : DefWindowProcA(h, msg, w, l);
}
static int standalone_static(H h) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    int yes = b && b->class_name == control_names[2] && !(b->style & 0x40000000u);
    leave();
    return yes;
}
#include "../win32/edit_lines.h"
extern void wxe_register_list_box(void);
extern H wxe_list_proc(void);
int wxe_list_is_ansi(H h) {
    enter();
    Window64 *b = binding(h);
    int ansi = b && b->list_ansi;
    leave();
    return ansi;
}
H wxe_dispatch(H h, u32 msg, H w, H l, int ansi) {
    if (!h || wxe_owner(h) != me()) return 0;
    WindowProc64 proc = (WindowProc64)WxeWindowProc(h);
    if (proc && msg >= 0x180 && msg <= 0x1a9) {
        // Keep the caller's encoding until DefSubclassProc reaches the list.
        // Nested sends can switch encoding or destroy and replace the window.
        enter();
        Window64 *b = binding(h);
        u32 serial = b && b->proc == wxe_list_proc() ? b->serial : 0;
        int saved = serial ? b->list_ansi : 0;
        if (serial) b->list_ansi = ansi;
        leave();
        if (serial) {
            H result = proc(h, msg, w, l);
            enter();
            if (b->serial == serial) b->list_ansi = saved;
            leave();
            return result;
        }
    }
    if (proc) return proc(h, msg, w, l);
    if (standalone_static(h)) return wxe_class_proc(h, msg, w, l);
    if (msg == 0xba || msg == 0xc1 || msg == 0xc4) {
        enter();
        Window64 *b = binding(h);
        int edit = b && b->class_name == control_names[1];
        leave();
        // Text retrieval can reenter the window procedure.
        H result;
        if (edit && wxe_edit_line_message(h, msg, w, l, !ansi, &result)) return result;
    }
    if (msg >= 0x170 && msg <= 0x173) {
        u32 m = msg;
        enter();
        Window64 *b = binding(h);
#include "static_image_message.h"
        leave();
    }
    if (msg == 0x31) { // WM_GETFONT on native dialog controls
        enter();
        Window64 *b = binding(h);
        H font = b ? b->font : 0;
        leave();
        if (font) return font;
    }
    return ansi ? WxeSendA(h, msg, w, l) : WxeSendW(h, msg, w, l);
}

static H create(int wide, u32 ex, H cls, H title, u32 style, int x, int y,
                int width, int height, H parent, H menu, H instance, H param) {
    if (!wxe_queue_init()) return 0;
    if (control_class(cls, wide) == control_names[3]) {
        wxe_register_list_box();
        if (cls == 0x83) cls = (H)wxe_control_name(3, wide);
    }
    wxe_gdi_hooks(wxe_class_background, wxe_window_erased, IsWindow);
    H h = (wide ? WxeCreateWindowExW : WxeCreateWindowExA)
        (ex, cls, title, style, x, y, width, height, parent, menu, instance, param);
    if (!h) return 0;
    H cs[10];
    WindowProc64 proc = (WindowProc64)WxeCreateProc(h, cs);
    if (!proc) {
        const u16 *name = control_class(cls, wide);
        int receiver = name == control_names[2] && !(style & 0x40000000u);
        // The desktop hosts tooltips as controls even with WS_POPUP.
        // Keep a local thread binding so TTM_* reaches that native host.
        int tooltip = name == control_names[13];
        if (!name || (!receiver && !tooltip && !(style & 0x40000000u))) return h;
        enter();
        Window64 *b = binding(0);
        if (!++generation) ++generation;
        if (b) *b = (Window64){.h=h, .serial=generation, .tid=me(), .wide=wide, .class_name=name,
            .proc=receiver ? (H)static_receiver : 0,
            .parent=parent, .style=style, .ex=ex, .id=menu, .instance=instance};
        leave();
        if (!b) { WxeDestroyWindow(h); return fail(1158); }
        return h;
    }
    if (!attach(h, cs, wide)) { WxeDestroyWindow(h); return 0; }
    int accepted = !!proc(h, 0x81, 0, (H)cs); // WM_NCCREATE
    if (!accepted || (u32)proc(h, 1, 0, (H)cs) == UINT32_MAX) {
        enter();
        Window64 *b = binding(h);
        if (b) b->destroying = 1;
        leave();
        if (WxeDestroyWindow(h)) {
            if (accepted) proc(h, 2, 0, 0);
            proc(h, 0x82, 0, 0);
            detach(h);
        }
        return 0;
    }
    if (!wxe_owner(h)) return 0;
    if (style & 0x10000000) InvalidateRect(h, 0, 1);
    return h;
}
#define CREATE_API(suffix, wide) \
API H CreateWindowEx##suffix(u32 ex,H cls,H title,u32 style,int x,int y,int cx,int cy,H parent,H menu,H instance,H param) { \
    return create(wide,ex,cls,title,style,x,y,cx,cy,parent,menu,instance,param); }
CREATE_API(W,1)
CREATE_API(A,0)

API int DestroyWindow(H h) {
    if (!h || wxe_owner(h) != me()) return fail(1400);
    enter();
    Window64 *b = binding(h);
    if (b && b->destroying) { leave(); return 1; }
    if (b) b->destroying = 1;
    leave();
    H proc = WxeDestroyWindow(h);
    if (!proc) {
        enter();
        if (b && b->h == h) b->destroying = 0;
        leave();
        return 0;
    }
    if (proc == 1 && standalone_static(h)) proc = (H)wxe_class_proc;
    if (proc > 1) {
        ((WindowProc64)proc)(h, 2, 0, 0);
        ((WindowProc64)proc)(h, 0x82, 0, 0);
    }
    detach(h);
    return 1;
}
API int ShowWindow(H h, int cmd) {
    int was = WxeShowWindow(h, cmd);
    if (wxe_owner(h) == me()) {
        wxe_dispatch(h, 0x18, !!cmd, 0, 0);
        if (cmd) InvalidateRect(h, NULL, 1);
    }
    return was;
}
extern void wxe_focus_activation(H, H);
API H DefWindowProcW(H h, u32 msg, H w, H l) {
    switch (msg) {
    case 0x06: wxe_focus_activation(h, w); break; // WM_ACTIVATE
    case 0x47: window_placed(h, l); break;
    case 0x81: return 1;
    case 0x84: return 1; // HTCLIENT
    case 0x10: DestroyWindow(h); break;
    case 0x0f: default_paint(h); break;
    case 0x14: return default_erase(h, w);
    case 0x0c: case 0x0d: case 0x0e: return WxeSendW(h,msg,w,l);
    }
    return 0;
}
API H DefWindowProcA(H h, u32 msg, H w, H l) {
    if (msg >= 0x0c && msg <= 0x0e) return WxeSendA(h,msg,w,l);
    return DefWindowProcW(h,msg,w,l);
}

typedef struct { int left, top, right, bottom; } Rect;
typedef struct { H dc; int erase; Rect rect; u32 restore, update; unsigned char reserved[32]; } Paint;
_Static_assert(sizeof(Paint) == 72, "PAINTSTRUCT");
API int GetUpdateRect(H h, Rect *out, int erase) {
    Rect box = {0}, rects[32];
    H n = WxeUpdateRegion(h,rects,32);
    if (n > 33) GetClientRect(h,&box);
    else if (n > 1) {
        box = rects[0];
        for (H i=1; i<n-1; ++i) {
            if (rects[i].left < box.left) box.left = rects[i].left;
            if (rects[i].top < box.top) box.top = rects[i].top;
            if (rects[i].right > box.right) box.right = rects[i].right;
            if (rects[i].bottom > box.bottom) box.bottom = rects[i].bottom;
        }
    }
    if (out) *out = box;
    if (n > 1 && erase && wxe_take_erase(h)) {
        H dc = GetDC(h);
        if (dc) {
            if (!SendMessageW(h,0x14,dc,0)) set_erased(h,0);
            ReleaseDC(h,dc);
        }
    }
    return n > 1;
}
API int ValidateRect(H h, const void *rect) {
    int status = WxeValidateRect(h, rect);
    if (status == 1) wxe_queue_validate(h);
    return status != 0;
}
API H BeginPaint(H h, void *data) {
    Paint *ps = data;
    if (!ps || wxe_owner(h) != me()) return fail(87);
    *ps = (Paint){.dc = GetDC(h)};
    if (!ps->dc) return 0;
    if (!GetUpdateRect(h,&ps->rect,0)) GetClientRect(h,&ps->rect);
    ValidateRect(h,NULL);
    if (wxe_take_erase(h)) ps->erase = !wxe_dispatch(h,0x14,ps->dc,0,0);
    return ps->dc;
}
API int EndPaint(H h, const void *data) {
    const Paint *ps = data;
    if (!ps || !ps->dc) return fail(87);
    return ReleaseDC(h,ps->dc);
}
int IsWindowVisible(H);
H GetParent(H);
// A visible child can still be hidden by any of its ancestors.
static int paint_visible(H h) {
    for (unsigned i = 0; h && i < WINDOWS; ++i) {
        if (!IsWindowVisible(h)) return 0;
        if (!((u32)GetWindowLongW(h, -16) & 0x40000000u)) return 1;
        h = GetParent(h);
    }
    return 0;
}
API int UpdateWindow(H h) {
    if (!wxe_owner(h)) return fail(1400);
    if (paint_visible(h) && GetUpdateRect(h,NULL,0)) SendMessageW(h,15,0,0);
    return 1;
}

API int RedrawWindow(H h, const Rect *rect, H region, u32 flags) {
    enum { INVALIDATE = 1, INTERNALPAINT = 2, ERASE = 4, VALIDATE = 8,
           NOINTERNALPAINT = 16, NOERASE = 32, UPDATENOW = 256 };
    if (flags & ~0xfffu) return fail(87);
    if (!wxe_owner(h)) return fail(1400);
    // Region handles and recursive or non-client redraw need separate handling.
    if (region || (flags & ~(0x3fu | 64u | UPDATENOW))) return fail(120);
    int erase = (flags & ERASE) && !(flags & NOERASE);
    if ((flags & INVALIDATE) && !InvalidateRect(h, rect, erase)) return 0;
    if ((flags & VALIDATE) && !ValidateRect(h, rect)) return 0;
    int pending = GetUpdateRect(h, NULL, 0);
    int internal = (flags & INTERNALPAINT) && !(flags & NOINTERNALPAINT);
    if (!pending && (flags & NOINTERNALPAINT)) wxe_queue_validate(h);
    if ((flags & UPDATENOW) && paint_visible(h)) {
        if (pending || internal) {
            wxe_queue_validate(h);
            WxeUpdateRegion(h, NULL, 0);
            SendMessageW(h, 15, 0, 0);
        }
    } else if (internal && !pending && paint_visible(h)) {
        return wxe_queue_paint(h);
    }
    return 1;
}

#include "dialog.h"
