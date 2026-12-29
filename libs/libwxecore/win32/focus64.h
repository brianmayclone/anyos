// SPDX-License-Identifier: MIT
// Keyboard focus of the PE32+ surface. The UI host knows which HWND receives
// keys. The synchronous WM_KILLFOCUS and WM_SETFOCUS pair belongs to the
// caller and is sent here, outside the queue lock.
DISPATCH_IMPORT uintptr_t WxeSetFocus(uintptr_t);
// The focus in the top-level window of the given window. 0 stands for the
// thread's foreground surface, or its only visible one during activation.
// Otherwise prefer the last focus request, then the newest live surface.
DISPATCH_IMPORT uintptr_t WxeGetFocus(uintptr_t);
typedef struct {
    u32 tid;
    int kept;       // the host still names `host`, but the focus is on `told`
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
    enter();
    FocusState *f = focus_state();
    uintptr_t told = f ? f->told : 0;
    leave();
    uintptr_t host = WxeGetFocus(told);
    enter();
    f = focus_state();
    int kept = f && f->kept && f->host == host && f->told == told;
    leave();
    // The host counts controls only. Without one, or after SetFocus of a
    // top-level window or NULL, the focus is on the window that was told so.
    return host && !kept ? host : IsWindow(told) ? told : 0;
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
    if (h != old && run_hook(CBT_HOOK, CBT_FOCUS, h, old)) return 0;
    enter();
    FocusState *f = focus_state();
    uintptr_t told = f ? f->told : 0;
    if (old != h) wxe_pointer_blur(old);
    if (f) f->told = h;
    leave();
    if (old && old != h) wxe_sync_hidden(0, 0);
    if (h == old && told == h) return old;
    if (told && told != h && IsWindow(told)) SendMessageW(told, 8, h, 0);
    // The handler may have moved the focus or destroyed the new window.
    enter();
    f = focus_state();
    int current = f && f->told == h;
    leave();
    if (!current) return old;
    if (h && !IsWindow(h)) return fail(1400);
    // NULL selects the same surface as an unaddressed query. Release native
    // focus only if that surface still reports the control we just left.
    if (h || (old && WxeGetFocus(0) == old)) WxeSetFocus(h);
    uintptr_t host = WxeGetFocus(h);
    enter();
    if ((f = focus_state())) f->kept = host != h, f->host = host;
    leave();
    if (h) SendMessageW(h, 7, old == h ? 0 : old, 0);
    return old;
}

// The user chose a control of the desktop. The program may have moved the
// focus since then, and that counts.
void wxe_focus_follow(uintptr_t h) {
    if (h && WxeGetFocus(h) == h) SetFocus(h);
}

// DefWindowProc for WM_ACTIVATE. A window gets the focus on activation, and
// the focus window is told when its top-level window goes to the background.
static void focus_activation(uintptr_t h, uintptr_t w) {
    if ((u16)w) {
        if (w >> 16) return; // minimized
        uintptr_t host = WxeGetFocus(h);
        SetFocus(host && (host == h || IsChild(h, host)) ? host : h);
        return;
    }
    enter();
    FocusState *f = focus_state();
    uintptr_t told = f ? f->told : 0;
    if (f) f->told = 0, f->kept = 0;
    leave();
    if (told && IsWindow(told)) SendMessageW(told, 8, 0, 0);
}
