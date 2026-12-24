// SPDX-License-Identifier: MIT
// Project the current WXE desktop palette and metrics into WinRT.
// GetSysColor refreshes its per-process palette on a native theme change.
#ifndef _M_IX86
__declspec(dllimport) u32 GetSysColor(int);
__declspec(dllimport) int GetSystemMetrics(int);
#else
u32 __stdcall GetSysColor(int);
int __stdcall GetSystemMetrics(int);
#endif

static u32 __stdcall ui_hand(Object *o, u32 *out) {
    (void)o;
    if (!out) return POINTER;
    *out = !GetSystemMetrics(23); // SM_SWAPBUTTON
    return 0;
}
static u32 ui_size(float *out, int width, int height) {
    if (!out) return POINTER;
    out[0] = (float)GetSystemMetrics(width);
    out[1] = (float)GetSystemMetrics(height);
    return 0;
}
static u32 __stdcall ui_cursor(Object *o, float *out) { (void)o; return ui_size(out, 13, 14); }
static u32 __stdcall ui_scroll(Object *o, float *out) { (void)o; return ui_size(out, 2, 3); }
static u32 __stdcall ui_arrow(Object *o, float *out) { (void)o; return ui_size(out, 21, 20); }
static u32 __stdcall ui_thumb(Object *o, float *out) { (void)o; return ui_size(out, 10, 9); }

static u32 __stdcall ui_element(Object *o, u32 type, u32 *out) {
    // UIElementType and the corresponding USER32 COLOR_* indexes.
    static const u8 index[] = {2, 1, 15, 18, 9, 17, 13, 14, 26, 3, 19, 5, 8};
    (void)o;
    if (!out) return POINTER;
    if (type >= sizeof index) return BAD_ARG;
    *out = (GetSysColor(index[type]) << 8) | 255; // COLORREF -> {A,R,G,B}
    return 0;
}
static u32 __stdcall ui_color(Object *o, u32 type, u32 *out) {
    if (!out) return POINTER;
    if (type < 2) return ui_element(o, 11 + type, out);
    if (type > 9) return BAD_ARG;
    // anyUI supplies one accent. Derive three lighter and darker steps
    // by blending each channel toward white or black in quarter steps.
    u32 rgb = GetSysColor(13);
    if (type == 9) rgb ^= 0xffffff;
    else if (type != 5) {
        u32 steps = type < 5 ? 5 - type : type - 5;
        u32 edge = type < 5 ? 0 : 255;
        u32 mixed = 0;
        for (u32 shift = 0; shift < 24; shift += 8) {
            u32 channel = (rgb >> shift) & 255;
            mixed |= ((channel * (4 - steps) + edge * steps + 2) / 4) << shift;
        }
        rgb = mixed;
    }
    *out = (rgb << 8) | 255;
    return 0;
}
static u32 __stdcall ui_unsupported(Object *o, void *out) {
    (void)o;
    return out ? NOT_IMPL : POINTER;
}
long __stdcall RegGetValueW(uintptr_t, const u16 *, const u16 *, u32, u32 *, void *, u32 *);
// The accessibility slider applies to text only, independently of monitor
// DPI. Re-read it on each call so a retained interface sees user changes.
static u32 __stdcall ui_text_scale(Object *o, double *out) {
    (void)o;
    if (!out) return POINTER;
    u32 value = 0, bytes = sizeof value;
    long err = RegGetValueW(0x80000001u, L"Software\\Microsoft\\Accessibility",
                            L"TextScaleFactor", 0x10, NULL, &value, &bytes);
    if (err || bytes != sizeof value || value < 100 || value > 225)
        value = 100;
    *out = value / 100.0;
    return 0;
}

// The desktop has no materials that sample what lies behind a window.
static __attribute__((unused)) u32 __stdcall ui_effects(Object *o, u8 *out) {
    (void)o;
    if (!out) return POINTER;
    *out = 0;
    return 0;
}

static __attribute__((unused)) u32 __stdcall capabilities_view(Object *o, void **out) {
    (void)o;
    return make(COMPOSITION_CAPS, NULL, NULL, out);
}

// Register on the UISettings owner, since successive queries return new
// interface wrappers. Keep delegates alive across reentrant revocation.
// A weak sender link avoids a cycle. Final release detaches all observers.
#ifndef _M_IX86
__declspec(dllimport)
#endif
u32 __stdcall GetCurrentThreadId(void);
typedef u32 (__stdcall *ViewRef)(void *);
typedef u32 (__stdcall *NetworkInvoke)(void *, void *);
typedef u32 (__stdcall *ViewInvoke)(void *, Object *, void *);
enum { VIEW_VALUES = 4 }; // as many as wxe_network_state writes
typedef struct ViewObserver {
    struct ViewObserver *next;
    Object *sender;
    void *handler;
    int64_t token;
    u32 kind, thread, refs, last, polling;
    u32 value[VIEW_VALUES];
} ViewObserver;
static ViewObserver *view_head;
static u32 view_lock;
static int64_t view_serial;
u32 wxe_view_observers;
static void view_enter(void) {
    while (__atomic_exchange_n(&view_lock, 1, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void view_leave(void) { __atomic_store_n(&view_lock, 0, __ATOMIC_RELEASE); }
// A weak reference has its own IUnknown and never uses the strong
// snapshot field. The owner pins its control block until final release.
typedef struct { Object base; Object *target; } ViewWeak;
typedef struct { Object base; ViewWeak *weak; } ViewSettings;

// Called under view_lock, shared with owner expiry and observer removal.
// A final release may have started before it acquired that lock.
static int view_pin(Object *sender) {
    u32 refs = __atomic_load_n(&sender->refs, __ATOMIC_RELAXED);
    while (refs && !__atomic_compare_exchange_n(&sender->refs, &refs, refs + 1, 0,
                                                 __ATOMIC_ACQUIRE, __ATOMIC_RELAXED)) {}
    return refs != 0;
}
static void view_expire(ViewSettings *settings) {
    view_enter();
    ViewWeak *weak = settings->weak;
    if (weak) weak->target = NULL;
    view_leave();
    if (weak) release(&weak->base);
}
static u32 __stdcall view_get_weak(Object *source, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    ViewSettings *settings = (ViewSettings *)source->snapshot;
    ViewWeak *fresh = malloc(sizeof *fresh);
    if (!fresh) return NOMEM;
    *fresh = (ViewWeak){{methods(UI_WEAK), 1, UI_WEAK, NULL, NULL}, source->snapshot};
    view_enter();
    if (!settings->weak) {
        settings->weak = fresh;
        fresh = NULL;
    }
    retain(&settings->weak->base);
    *out = settings->weak;
    view_leave();
    if (fresh) free(fresh);
    return 0;
}
static u32 __stdcall view_resolve(ViewWeak *weak, const void *which, void **out) {
    if (!which || !out) return POINTER;
    *out = NULL;
    view_enter();
    Object *sender = weak->target;
    int live = sender && view_pin(sender);
    view_leave();
    if (!live) return 0;
    u32 result = query(sender, which, out);
    release(sender);
    return result;
}
static void view_drop(ViewObserver *v) {
    if (!__atomic_sub_fetch(&v->refs, 1, __ATOMIC_ACQ_REL)) {
        (*(ViewRef **)v->handler)[2](v->handler);
        free(v);
    }
}
static void view_value(u32 kind, u32 values[VIEW_VALUES]) {
    values[3] = 0;
    if (kind == UI_EFFECTS || kind == COMPOSITION_CAPS) {
        values[0] = values[1] = values[2] = 0;
    } else if (kind == NETWORK_INFO) {
        wxe_network_state(values, NULL);
    } else if (kind == UI_SCALING) {
        double scale;
        ui_text_scale(NULL, &scale);
        values[0] = (u32)(scale * 100 + 0.5);
        values[1] = values[2] = 0;
    } else {
        values[0] = GetSysColor(5);
        values[1] = GetSysColor(8);
        values[2] = GetSysColor(13);
    }
}
static u32 __stdcall ui_subscribe(Object *o, void *handler, int64_t *token) {
    if (!handler || !token) return POINTER;
    *token = 0;
    ViewObserver *v = malloc(sizeof *v);
    if (!v) return NOMEM;
    *v = (ViewObserver){.sender=o->snapshot, .handler=handler, .kind=o->kind,
                        .thread=GetCurrentThreadId(), .refs=1};
    (*(ViewRef **)handler)[1](handler);
    view_value(v->kind, v->value);
    view_enter();
    *token = v->token = ++view_serial;
    v->next = view_head;
    view_head = v;
    __atomic_add_fetch(&wxe_view_observers, 1, __ATOMIC_RELEASE);
    view_leave();
    return 0;
}
static void ui_disconnect(Object *sender, u32 kind, int64_t token) {
    ViewObserver *removed = NULL;
    view_enter();
    for (ViewObserver **p = &view_head; *p;) {
        ViewObserver *v = *p;
        if (v->sender != sender || (kind && (kind != v->kind || token != v->token))) {
            p = &v->next;
            continue;
        }
        *p = v->next;
        v->next = removed;
        removed = v;
        __atomic_sub_fetch(&wxe_view_observers, 1, __ATOMIC_RELEASE);
    }
    view_leave();
    while (removed) {
        ViewObserver *next = removed->next;
        view_drop(removed);
        removed = next;
    }
}
static u32 __stdcall ui_unsubscribe(Object *o, int64_t token) {
    ui_disconnect(o->snapshot, o->kind, token);
    return 0;
}

// WXE has no desktop-wide settings broadcast. Refresh at most four times
// per second per subscription, only while the registering thread pumps.
// Do not hold the list lock across registry, host or delegate calls.
void wxe_view_poll(u32 thread, u32 ticks) {
    view_enter();
    for (ViewObserver *v = view_head; v; v = v->next) {
        if (v->thread != thread || v->polling || ticks - v->last < 250) continue;
        Object *sender = v->sender;
        // Static NetworkInformation subscriptions outlive factory wrappers.
        if (sender && !view_pin(sender)) continue;
        __atomic_add_fetch(&v->refs, 1, __ATOMIC_RELAXED);
        v->last = ticks;
        v->polling = 1;
        view_leave();
        u32 values[VIEW_VALUES];
        view_value(v->kind, values);
        int changed = 0;
        for (u32 i = 0; i < VIEW_VALUES; i++) {
            changed |= v->value[i] != values[i];
            v->value[i] = values[i];
        }
        if (changed && v->kind == NETWORK_INFO)
            (*(NetworkInvoke **)v->handler)[3](v->handler, NULL);
        else if (changed)
            (*(ViewInvoke **)v->handler)[3](v->handler, sender, NULL);
        view_enter();
        v->polling = 0;
        view_leave();
        view_drop(v);
        if (sender) release(sender);
        return;
    }
    view_leave();
}
