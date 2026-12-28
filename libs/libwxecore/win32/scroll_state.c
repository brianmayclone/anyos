// SPDX-License-Identifier: MIT
// Range, page and position of the scroll bars of a window.
#include "window_table.h"
#include "scroll_control.h"
DISPATCH_IMPORT int __stdcall InvalidateRect(uintptr_t, const int *, int);

static int fail(u32 e) {
    SetLastError(e);
    return 0;
}
// Scroll state is owned by the HWND. Keep updates atomic across range,
// page and position changes, then invalidate outside the window lock.
typedef struct {
    u32 size, mask;
    int min, max;
    u32 page;
    int pos, track;
} ScrollInfo;
enum { SC_RANGE = 1, SC_PAGE = 2, SC_POS = 4, SC_TRACK = 16 };

static int scroll_info(uintptr_t h, u32 bar, ScrollInfo *info, int set, int redraw, int *old) {
    if (bar > 2 || !info || (info->size != sizeof(*info) && info->size != 24) ||
        (info->mask & ~31u) || (info->size == 24 && (info->mask & SC_TRACK)))
        return fail(87);
    u32 mask = info->mask;
    if (set && (mask & SC_RANGE) &&
        (info->min > info->max || (int64_t)info->max - info->min > INT32_MAX))
        return fail(87);
    wxe_window_lock();
    ScrollState *s = wxe_window_scroll(h, bar);
    if (!s) {
        wxe_window_unlock();
        return fail(1400);
    }
    if (old) *old = s->pos;
    if (set) {
        if (mask & SC_RANGE) {
            s->min = info->min;
            s->max = info->max;
        }
        if (mask & SC_PAGE) s->page = info->page;
        if (mask & SC_POS) s->pos = info->pos;
        u32 count = (u32)(s->max - s->min) + 1;
        if (s->page > count) s->page = count;
        int last = s->max - (s->page ? (int)(s->page - 1) : 0);
        if (s->pos < s->min) s->pos = s->min;
        if (s->pos > last) s->pos = last;
    } else {
        if (mask & SC_RANGE) {
            info->min = s->min;
            info->max = s->max;
        }
        if (mask & SC_PAGE) info->page = s->page;
        if (mask & SC_TRACK) info->track = s->dragged ? s->track : s->pos;
    }
    if (set || (mask & SC_POS)) info->pos = s->pos;
    wxe_window_unlock();
    if (set && redraw) InvalidateRect(h, NULL, 0);
    return 1;
}
void wxe_scroll_track(uintptr_t h, u32 bar, int dragged, int position) {
    wxe_window_lock();
    ScrollState *s = wxe_window_scroll(h, bar);
    if (s) s->dragged = dragged, s->track = position;
    wxe_window_unlock();
}
int WIN(GetScrollInfo, 12) GetScrollInfo(uintptr_t h, u32 bar, ScrollInfo *info) {
    return scroll_info(h, bar, info, 0, 0, NULL);
}
int WIN(SetScrollInfo, 16) SetScrollInfo(uintptr_t h, u32 bar, const ScrollInfo *info, int redraw) {
    if (!info || (info->size != 24 && info->size != sizeof(*info))) return fail(87);
    ScrollInfo copy = {.size = info->size, .mask = info->mask, .min = info->min,
                       .max = info->max, .page = info->page, .pos = info->pos};
    return scroll_info(h, bar, &copy, 1, redraw, NULL) ? copy.pos : 0;
}
int WIN(GetScrollRange, 16) GetScrollRange(uintptr_t h, u32 bar, int *min, int *max) {
    ScrollInfo info = {.size = sizeof(info), .mask = SC_RANGE};
    if (!min || !max) return fail(87);
    if (!GetScrollInfo(h, bar, &info)) return 0;
    *min = info.min;
    *max = info.max;
    return 1;
}
int WIN(SetScrollRange, 20) SetScrollRange(uintptr_t h, u32 bar, int min, int max, int redraw) {
    ScrollInfo info = {.size = sizeof(info), .mask = SC_RANGE, .min = min, .max = max};
    return scroll_info(h, bar, &info, 1, redraw, NULL);
}
int WIN(GetScrollPos, 8) GetScrollPos(uintptr_t h, u32 bar) {
    ScrollInfo info = {.size = sizeof(info), .mask = SC_POS};
    return GetScrollInfo(h, bar, &info) ? info.pos : 0;
}
int WIN(SetScrollPos, 16) SetScrollPos(uintptr_t h, u32 bar, int pos, int redraw) {
    ScrollInfo info = {.size = sizeof(info), .mask = SC_POS, .pos = pos};
    int old;
    return scroll_info(h, bar, &info, 1, redraw, &old) ? old : 0;
}
