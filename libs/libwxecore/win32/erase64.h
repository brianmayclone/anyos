// SPDX-License-Identifier: MIT
// Window backgrounds of PE32+ programs. A window owes WM_ERASEBKGND before
// its first paint, after a change of size and after InvalidateRect with
// erase. BeginPaint sends it.
DISPATCH_IMPORT int WxeInvalidateRect(uintptr_t, const void *, int);
uintptr_t wxe_class_background(uintptr_t);
uintptr_t GetSysColorBrush(int);
int FillRect(uintptr_t, const void *, uintptr_t);
uintptr_t BeginPaint(uintptr_t, void *);
int EndPaint(uintptr_t, const void *);

static void set_erased(uintptr_t h, int erased) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    if (b) b->erased = erased;
    leave();
}
DISPATCH_IMPORT int GetWindowRect(uintptr_t, void *);
DISPATCH_IMPORT int ScreenToClient(uintptr_t, void *);
// A button that the program draws is painted together with its parent.
static int invalidate_own_button(uintptr_t h) {
    enter();
    const Window64 *b = h ? binding(h) : NULL;
    const uintptr_t parent = b && b->owner_button && b->front && !b->drawing ? b->parent : 0;
    leave();
    int r[4];
    return parent && GetWindowRect(h, r) && ScreenToClient(parent, r) && ScreenToClient(parent, r + 2) &&
           WxeInvalidateRect(parent, r, 0);
}
int WIN(InvalidateRect, 12) InvalidateRect(uintptr_t h, const void *rect, int erase) {
    if (erase) set_erased(h, 0);
    const int own = invalidate_own_button(h);
    return WxeInvalidateRect(h, rect, erase) || own;
}
// The pixels are lost, or graphics drawn past GDI are the content now.
void wxe_window_erased(uintptr_t h, int erased) { set_erased(h, erased); }
int wxe_take_erase(uintptr_t h) {
    enter();
    Window64 *b = binding(h);
    int due = b && !b->erased;
    if (due) b->erased = 1;
    leave();
    return due;
}
static uintptr_t fill_background(uintptr_t h, uintptr_t dc, uintptr_t brush) {
    int client[4];
    if (!brush || !dc || !GetClientRect(h, client)) return 0;
    if (brush <= 31) brush = GetSysColorBrush((int)brush - 1); // COLOR_ index plus one
    return FillRect(dc, client, brush) != 0;
}
static uintptr_t default_erase(uintptr_t h, uintptr_t dc) {
    return fill_background(h, dc, wxe_class_background(h));
}
static void default_paint(uintptr_t h) {
    uintptr_t paint[9]; // PAINTSTRUCT
    if (BeginPaint(h, paint)) EndPaint(h, paint);
}
