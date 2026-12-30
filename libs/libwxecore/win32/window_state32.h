// SPDX-License-Identifier: MIT
// Mouse capture and the menu of a window. PE32 only, included by messages.c.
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
u32 __stdcall GetParent(u32);
u32 WIN(GetMenu, 4) GetMenu(u32 hwnd) {
    enter();
    Owner *o = find_window(hwnd);
    u32 menu = o ? o->menu : 0;
    leave();
    if (!o) return fail(1400);
    return IsMenu(menu) ? menu : 0;
}
void wxe_set_menu32(uintptr_t, uintptr_t);
int WIN(SetMenu, 8) SetMenu(u32 hwnd, uintptr_t menu) {
    if (menu && !IsMenu(menu)) return fail(1401);
    int child = !!(GetWindowLongA(hwnd, -16) & 0x40000000);
    enter();
    Owner *o = find_window(hwnd);
    if (o && !child) o->menu = menu;
    leave();
    if (o && !child) wxe_set_menu32(hwnd, menu);
    return o ? child ? fail(1436) : 1 : fail(1400); // ERROR_CHILD_WINDOW_MENU
}
