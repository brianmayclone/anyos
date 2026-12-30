// SPDX-License-Identifier: MIT
// PE32 and PE32+ share one text caret per thread's message queue.
// The GDI backend draws the visible caret after releasing the USER32 lock.
#include "caret64.h"
#include "window_table.h"

int wxe_draw_caret(uintptr_t, int, int, int, int, int);
const u32 *wxe_bitmap_pixels(uintptr_t, int *, int *, int *);

typedef struct {
    uintptr_t h;
    int x, y, width, height, gray, blank;
    u32 hidden;
} Caret;
static Caret carets[THREADS];

static int fail(u32 e) {
    SetLastError(e);
    return 0;
}
void wxe_caret_release(unsigned slot, uintptr_t h) {
    if (slot < THREADS && carets[slot].h == h) carets[slot] = (Caret){0};
}
static int render_caret(Caret c) {
    return wxe_draw_caret(c.h, c.x, c.y, c.hidden || c.blank ? 0 : c.width, c.height, c.gray);
}
static Caret *current_caret(void) {
    unsigned i = wxe_queue_slot(GetCurrentThreadId());
    return i < THREADS && carets[i].h ? &carets[i] : NULL;
}
int WIN(DestroyCaret, 0) DestroyCaret(void) {
    wxe_window_lock();
    Caret *c = current_caret();
    Caret old = c ? *c : (Caret){0};
    if (c) *c = (Caret){0};
    wxe_window_unlock();
    if (!old.h) return 0;
    if (!old.hidden) wxe_draw_caret(old.h, 0, 0, 0, 0, 0);
    return 1;
}
int WIN(CreateCaret, 16) CreateCaret(uintptr_t h, uintptr_t bitmap, int width, int height) {
    // A bitmap brings its own size. The caret inverts what its set pixels
    // cover, so that a black bitmap stays invisible, and programs use one to
    // report a position only. Other patterns are drawn as a solid block.
    int blank = 0;
    if (bitmap > 1) {
        int pitch;
        const u32 *pixels = wxe_bitmap_pixels(bitmap, &width, &height, &pitch);
        if (!pixels) return fail(6);
        blank = 1;
        for (int y = 0; blank && y < height; ++y)
            for (int x = 0; blank && x < width; ++x)
                blank = !(pixels[y * pitch + x] & 0xffffff);
    }
    if (width < 0 || height < 0) return fail(87);
    wxe_window_lock();
    unsigned q = wxe_queue_slot(GetCurrentThreadId());
    if (wxe_window_thread(h) != GetCurrentThreadId() || q == THREADS) {
        wxe_window_unlock();
        return fail(1400);
    }
    Caret old = carets[q];
    carets[q] = (Caret){.h = h, .width = width ? width : 1, .height = height ? height : 1,
                        .gray = bitmap == 1, .blank = blank, .hidden = 1};
    wxe_window_unlock();
    if (old.h && !old.hidden) wxe_draw_caret(old.h, 0, 0, 0, 0, 0);
    return 1;
}
int WIN(GetCaretPos, 4) GetCaretPos(int *point) {
    if (!point) return fail(87);
    wxe_window_lock();
    Caret *c = current_caret();
    int x = c ? c->x : 0, y = c ? c->y : 0;
    wxe_window_unlock();
    point[0] = x;
    point[1] = y;
    return c != NULL;
}
int WIN(SetCaretPos, 8) SetCaretPos(int x, int y) {
    wxe_window_lock();
    Caret *c = current_caret();
    if (!c) {
        wxe_window_unlock();
        return 0;
    }
    c->x = x;
    c->y = y;
    Caret copy = *c;
    wxe_window_unlock();
    return copy.hidden || render_caret(copy);
}
static int show_caret(uintptr_t h, int show) {
    wxe_window_lock();
    Caret *c = current_caret();
    if (!c || (h && h != c->h)) {
        wxe_window_unlock();
        return 0;
    }
    u32 before = c->hidden;
    if (show && before) --c->hidden;
    if (!show && before != UINT32_MAX) ++c->hidden;
    Caret copy = *c;
    wxe_window_unlock();
    return !!before == !!copy.hidden || render_caret(copy);
}
int WIN(ShowCaret, 4) ShowCaret(uintptr_t h) { return show_caret(h, 1); }
int WIN(HideCaret, 4) HideCaret(uintptr_t h) { return show_caret(h, 0); }
