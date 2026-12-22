// SPDX-License-Identifier: MIT
// Keyboard focus of the PE32+ surface. The UI host knows which HWND receives
// keys. The synchronous WM_KILLFOCUS and WM_SETFOCUS pair belongs to the
// caller and is sent here, outside the queue lock.
DISPATCH_IMPORT uintptr_t WxeSetFocus(uintptr_t);
DISPATCH_IMPORT uintptr_t WxeGetFocus(void);
typedef struct {
    u32 tid;
    int none;       // SetFocus(NULL) while the host kept `host`
    uintptr_t told; // last window that was sent WM_SETFOCUS
    uintptr_t host;
} FocusState;
static FocusState focus_states[THREADS];

// Called with the queue lock held.
static FocusState *focus_state(void) {
    unsigned i = queue_slot(me());
    if (i == THREADS) return NULL;
    if (focus_states[i].tid != me()) focus_states[i] = (FocusState){.tid = me()};
    return &focus_states[i];
}
uintptr_t WIN(GetFocus, 0) GetFocus(void) {
    uintptr_t host = WxeGetFocus();
    enter();
    FocusState *f = focus_state();
    int none = f && f->none && f->host == host;
    leave();
    return none ? 0 : host;
}
static int focus_refused(uintptr_t h) {
    for (unsigned depth = 0; h && depth < WINDOWS; ++depth) {
        if (!IsWindowEnabled(h)) return 1;
        if (!(GetWindowLongW(h, -16) & 0x40000000)) break; // up to the top-level window
        h = GetParent(h);
    }
    return 0;
}
uintptr_t WIN(SetFocus, 4) SetFocus(uintptr_t h) {
    if (h && !IsWindow(h)) return fail(1400);
    if (!ensure_queue()) return 0;
    if (h && GetWindowThreadProcessId(h, NULL) != me()) return WxeSetFocus(h); // attached input
    if (h && focus_refused(h)) return fail(87);
    uintptr_t old = GetFocus();
    enter();
    FocusState *f = focus_state();
    uintptr_t told = f ? f->told : 0;
    if (f) f->told = h;
    leave();
    if (h == old && told == h) return old;
    if (told && told != h && IsWindow(told)) SendMessageW(told, 8, h, 0);
    // The handler may have moved the focus or destroyed the new window.
    enter();
    f = focus_state();
    int current = f && f->told == h;
    leave();
    if (!current) return old;
    if (h && !IsWindow(h)) return fail(1400);
    if (h) WxeSetFocus(h);
    uintptr_t host = WxeGetFocus();
    enter();
    if ((f = focus_state())) f->none = !h, f->host = host;
    leave();
    if (h) SendMessageW(h, 7, old == h ? 0 : old, 0);
    return old;
}

// DefWindowProc for WM_ACTIVATE. A window gets the focus on activation, and
// the focus window is told when its top-level window goes to the background.
static void focus_activation(uintptr_t h, uintptr_t w) {
    if ((u16)w) {
        if (w >> 16) return; // minimized
        uintptr_t host = WxeGetFocus();
        SetFocus(host && (host == h || IsChild(h, host)) ? host : h);
        return;
    }
    enter();
    FocusState *f = focus_state();
    uintptr_t told = f ? f->told : 0;
    if (f) f->told = 0;
    leave();
    if (told && IsWindow(told)) SendMessageW(told, 8, 0, 0);
}
