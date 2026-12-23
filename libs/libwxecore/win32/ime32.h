// SPDX-License-Identifier: MIT
// No input method editor is installed: contexts exist, compositions do not.
u32 WIN(ImmGetDefaultIMEWnd, 4) ImmGetDefaultIMEWnd(u32 hwnd) { return (void)hwnd, 0; }
int WIN(ImmNotifyIME, 16) ImmNotifyIME(u32 h, u32 action, u32 index, u32 value) {
    (void)action; (void)index; (void)value;
    return h == thread_imc(me()) ? 0 : fail(6);
}
int WIN(ImmSetConversionStatus, 12) ImmSetConversionStatus(u32 h, u32 conversion, u32 sentence) {
    if (h != thread_imc(me())) return fail(6);
    return !conversion && !sentence;
}
u32 WIN(ImmGetCompositionStringW, 16) ImmGetCompositionStringW(u32 h, u32 kind, void *out, u32 bytes) {
    (void)h; (void)kind; (void)out; (void)bytes;
    return 0;
}
u32 WIN(ImmGetCompositionStringA, 16) ImmGetCompositionStringA(u32 h, u32 kind, void *out, u32 bytes) {
    return ImmGetCompositionStringW(h, kind, out, bytes);
}
u32 WIN(ImmGetCandidateListW, 16) ImmGetCandidateListW(u32 h, u32 index, void *out, u32 bytes) {
    (void)h; (void)index; (void)out; (void)bytes;
    return 0;
}
u32 WIN(ImmGetCandidateListA, 16) ImmGetCandidateListA(u32 h, u32 index, void *out, u32 bytes) {
    return ImmGetCandidateListW(h, index, out, bytes);
}
u32 WIN(ImmGetIMEFileNameA, 12) ImmGetIMEFileNameA(u32 layout, char *out, u32 cap) {
    (void)layout;
    if (out && cap) *out = 0;
    return 0;
}
u32 WIN(ImmGetVirtualKey, 4) ImmGetVirtualKey(u32 hwnd) { return (void)hwnd, 0xe5; } // VK_PROCESSKEY
int WIN(ImmDisableTextFrameService, 4) ImmDisableTextFrameService(u32 thread) { return (void)thread, 1; }

// One window receives all mouse messages of a thread's surface, so capture
// only needs its owner and the change notification.
static u32 capture_window, capture_thread;
u32 WIN(GetCapture, 0) GetCapture(void) {
    enter();
    u32 h = capture_thread == me() && find_window(capture_window) ? capture_window : 0;
    leave();
    return h;
}
u32 WIN(SetCapture, 4) SetCapture(u32 h) {
    enter();
    Owner *next = find_window(h);
    if (!next || next->tid != me()) {
        leave();
        return fail(1400);
    }
    u32 previous = find_window(capture_window) ? capture_window : 0;
    capture_window = h;
    capture_thread = me();
    leave();
    if (previous && previous != h) SendMessageW(previous, 0x215, 0, h); // WM_CAPTURECHANGED
    return previous;
}
int WIN(ReleaseCapture, 0) ReleaseCapture(void) {
    enter();
    u32 h = capture_thread == me() && find_window(capture_window) ? capture_window : 0;
    if (h) capture_window = capture_thread = 0;
    leave();
    if (h) SendMessageW(h, 0x215, 0, 0);
    return 1;
}
u32 WIN(GetCaretBlinkTime, 0) GetCaretBlinkTime(void) { return 530; }
// The guest has no sound scheme, which Windows also reports as success.
int WIN(MessageBeep, 4) MessageBeep(u32 type) { return (void)type, 1; }
// A top-level window remembers its menu. WXE does not draw a menu bar yet.
int IsMenu(uintptr_t);
u32 GetParent(u32);
u32 WIN(GetMenu, 4) GetMenu(u32 hwnd) {
    enter();
    Owner *o = find_window(hwnd);
    u32 menu = o ? o->menu : 0;
    leave();
    if (!o) return fail(1400);
    return IsMenu(menu) ? menu : 0;
}
int WIN(SetMenu, 8) SetMenu(u32 hwnd, uintptr_t menu) {
    if (menu && !IsMenu(menu)) return fail(1401);
    int child = !!(GetWindowLongA(hwnd, -16) & 0x40000000);
    enter();
    Owner *o = find_window(hwnd);
    if (o && !child) o->menu = menu;
    leave();
    return o ? child ? fail(1436) : 1 : fail(1400); // ERROR_CHILD_WINDOW_MENU
}
