// SPDX-License-Identifier: MIT
// The mouse pointer of a program: its position, its clip rectangle and the
// relative motion of a pointer that belongs to one window.
#include "pointer.h"
#include "window_table.h"

DISPATCH_IMPORT int __stdcall GetSystemMetrics(int);
DISPATCH_IMPORT uintptr_t __stdcall GetFocus(void);
DISPATCH_IMPORT int __stdcall MapWindowPoints(uintptr_t, uintptr_t, u32 *, u32);
#ifdef _M_IX86
u32 __stdcall GetForegroundWindow(void);
#else
DISPATCH_IMPORT int WxeNativeCursorPos(int *);
DISPATCH_IMPORT int GetCursorPos(int *);
#endif
int wxe_capture_pointer(int);

static int fail(u32 e) {
    SetLastError(e);
    return 0;
}

// A process may confine its virtual pointer. The compositor's shared
// desktop pointer and other processes' input are never moved or captured.
static int cursor_limited, cursor_area[4];

// A program that hides, clips and recenters its pointer steers with it and
// must be able to turn without end. The native pointer then reports relative
// motion, which moves this virtual one inside the clip.
static int pointer_relative, pointer_exclusive, pointer_virtual[2];
#ifdef _M_X64
// From the physical to the virtual position while a window has the capture.
static int cursor_offset[2];
void wxe_pointer_recenter(void) { cursor_offset[0] = cursor_offset[1] = 0; }
#endif
int wxe_pointer_limited(void) { return cursor_limited; }

static int cursor_bounds(int *rect) {
    wxe_window_lock();
    int limited = cursor_limited;
    if (limited)
        for (unsigned i = 0; i < 4; ++i) rect[i] = cursor_area[i];
    wxe_window_unlock();
    return limited;
}

int WIN(GetClipCursor, 4) GetClipCursor(int *rect) {
    if (!rect) return fail(87);
    int area[4];
    if (!cursor_bounds(area)) {
        area[0] = area[1] = 0;
        area[2] = GetSystemMetrics(0);
        area[3] = GetSystemMetrics(1);
        if (area[2] <= 0 || area[3] <= 0) return fail(5);
    }
    for (unsigned i = 0; i < 4; ++i) rect[i] = area[i];
    return 1;
}

int WIN(ClipCursor, 4) ClipCursor(const int *rect) {
    int area[4];
    if (rect) {
        int w = GetSystemMetrics(0), h = GetSystemMetrics(1);
        if (w <= 0 || h <= 0) return fail(5);
        area[0] = rect[0] < 0 ? 0 : rect[0];
        area[1] = rect[1] < 0 ? 0 : rect[1];
        area[2] = rect[2] > w ? w : rect[2];
        area[3] = rect[3] > h ? h : rect[3];
        if (area[0] >= area[2] || area[1] >= area[3]) return fail(87);
    }
    wxe_window_lock();
    int exclusive = pointer_exclusive;
    wxe_window_unlock();
    if (!rect && !exclusive) wxe_capture_pointer(0);
    wxe_window_lock();
    cursor_limited = rect != NULL;
    if (!rect && !exclusive) pointer_relative = 0;
#ifndef _M_IX86
    wxe_pointer_recenter();
#endif
    if (rect)
        for (unsigned i = 0; i < 4; ++i) cursor_area[i] = area[i];
    wxe_window_unlock();
    return 1;
}

static void confine_point(int *point, const int *area) {
    for (unsigned i = 0; i < 2; ++i) {
        if (point[i] < area[i]) point[i] = area[i];
        if (point[i] >= area[i + 2]) point[i] = area[i + 2] - 1;
    }
}

#ifdef _M_IX86
int WIN(GetCursorPos, 4) GetCursorPos(int *pt) {
#else
int WIN(WxeCursorPos, 4) WxeCursorPos(int *pt) {
#endif
    if (!pt) return fail(87);
    int area[4];
    int limited = cursor_bounds(area);
    wxe_window_lock();
    int relative = (limited || pointer_exclusive) && pointer_relative;
    if (relative) {
        pt[0] = pointer_virtual[0];
        pt[1] = pointer_virtual[1];
    }
    wxe_window_unlock();
    if (relative) return 1;
#ifdef _M_IX86
    int available = wxe_call(0x13c, U(pt), 0, 0, 0);
#else
    int available = WxeNativeCursorPos(pt);
#endif
    // A one-pixel clip fixes the position even before the first event.
    if (!available) {
        const int one = limited && area[2] - area[0] == 1 && area[3] - area[1] == 1;
        // The pointer always has a position on Windows. A program that has not
        // had it over one of its windows is told the middle of the screen.
        pt[0] = one ? area[0] : GetSystemMetrics(0) / 2;
        pt[1] = one ? area[1] : GetSystemMetrics(1) / 2;
    }
#ifndef _M_IX86
    if (available && limited) {
        wxe_window_lock();
        if (wxe_window_captured()) {
            pt[0] += cursor_offset[0];
            pt[1] += cursor_offset[1];
        }
        wxe_window_unlock();
    }
#endif
    if (limited) confine_point(pt, area);
    return 1;
}

int WIN(SetCursorPos, 8) SetCursorPos(int x, int y) {
    int pos[2], target[] = {x, y}, area[4];
    if (cursor_bounds(area)) {
        confine_point(target, area);
        wxe_window_lock();
        int relative = pointer_relative;
        wxe_window_unlock();
        if (relative || (GetFocus() && wxe_capture_pointer(1))) {
            wxe_window_lock();
            pointer_relative = cursor_limited || pointer_exclusive;
            pointer_virtual[0] = target[0];
            pointer_virtual[1] = target[1];
            wxe_window_unlock();
            return 1;
        }
    }
#ifndef _M_IX86
    // Recenter only this thread's captured, clipped pointer. Keep the
    // physical pointer intact so subsequent motion produces a fresh delta.
    if (WxeNativeCursorPos(pos)) {
        wxe_window_lock();
        if (cursor_limited && wxe_window_captured()) {
            confine_point(target, cursor_area);
            cursor_offset[0] = target[0] - pos[0];
            cursor_offset[1] = target[1] - pos[1];
            wxe_window_unlock();
            return 1;
        }
        wxe_window_unlock();
    }
#endif
    if (GetCursorPos(pos) && pos[0] == target[0] && pos[1] == target[1]) return 1;
    return fail(5);
}

#ifdef _M_IX86
// DirectInput acquired the mouse for itself, or gave it back. Its programs
// want motion without an end at the edge of the screen. Returns whether the
// pointer is captured. Only the thread of the window can change that, so
// DirectInput asks again with the next event.
int wxe_exclusive_pointer(int on) {
    int pos[2] = {0, 0};
    wxe_window_lock();
    int owned = pointer_exclusive, limited = cursor_limited;
    wxe_window_unlock();
    if (!on == !owned) return owned;
    if (on) {
        GetCursorPos(pos);
        if (!GetForegroundWindow() || !wxe_capture_pointer(2)) return 0;
    } else if (!wxe_capture_pointer(limited))
        return 1;
    wxe_window_lock();
    pointer_exclusive = on;
    pointer_relative = on || limited;
    if (on) {
        pointer_virtual[0] = pos[0];
        pointer_virtual[1] = pos[1];
    }
    wxe_window_unlock();
    return on;
}
#endif

// Native mouse coordinates are client relative except for wheel messages.
// Apply the screen-space clip before capture and child hit testing.
void wxe_confine_mouse(uint64_t *event) {
    int area[4];
    if (event[1] < 0x200 || event[1] > 0x20e || !cursor_bounds(area)) return;
    int wheel = event[1] == 0x20a || event[1] == 0x20e;
    int point[] = {(int16_t)event[3], (int16_t)(event[3] >> 16)};
    if (!wheel) MapWindowPoints(event[0], 0, (u32 *)point, 1);
    confine_point(point, area);
    if (!wheel) MapWindowPoints(0, event[0], (u32 *)point, 1);
    event[3] = ((u32)point[0] & 0xffff) | ((u32)point[1] << 16);
}

// Turn relative motion into the position that the program expects. Returns
// whether the event belongs to a captured pointer.
int wxe_relative_mouse(uint64_t *event, int *motion) {
    if (event[1] < 0x200 || event[1] > 0x209) return 0;
    wxe_window_lock();
    if (event[1] == 0x200) {
        u32 packed = (u32)event[2] >> 16;
        event[2] &= 0xffff;
        pointer_relative = packed && (cursor_limited || pointer_exclusive);
        motion[0] = (signed char)packed;
        motion[1] = (signed char)(packed >> 8);
        // The cursor rests while DirectInput owns the mouse.
        if (pointer_relative && !pointer_exclusive) {
            pointer_virtual[0] += motion[0];
            pointer_virtual[1] += motion[1];
            confine_point(pointer_virtual, cursor_area);
        }
    }
    int relative = pointer_relative, point[] = {pointer_virtual[0], pointer_virtual[1]};
    wxe_window_unlock();
    if (relative) {
        MapWindowPoints(0, event[0], (u32 *)point, 1);
        event[3] = ((u32)point[0] & 0xffff) | ((u32)point[1] << 16);
    }
    return relative;
}
