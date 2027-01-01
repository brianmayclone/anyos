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
DISPATCH_IMPORT uintptr_t GetForegroundWindow(void);
DISPATCH_IMPORT int GetClientRect(uintptr_t, int *);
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
// A hidden pointer can also be repositioned without a clip. Keep this
// translation local to the foreground window and its input thread.
static uintptr_t hidden_window;
static u32 hidden_session;
static int hidden_offset[2], hidden_anchor[2];
// Only the window lock can change the request. The cursor lock reads
// it again before calling the host, without nesting the two locks.
static uintptr_t raw_request;
static int centered;
uintptr_t wxe_raw_request(void) {
    return __atomic_load_n(&raw_request, __ATOMIC_ACQUIRE);
}
void wxe_reset_raw_request(void) {
    centered = 0;
    __atomic_store_n(&raw_request, 0, __ATOMIC_RELEASE);
}
void wxe_pointer_blur(uintptr_t window) {
    if (hidden_window == window) {
        hidden_window = 0;
        wxe_reset_raw_request();
    }
}
void wxe_pointer_recenter(void) {
    wxe_reset_raw_request();
    hidden_window = 0;
    cursor_offset[0] = cursor_offset[1] = 0;
}

void wxe_translate_hidden(uintptr_t target, int *point) {
    wxe_window_lock();
    uintptr_t h = hidden_window;
    int own = h && (!target || target == h) && wxe_window_thread(h) == GetCurrentThreadId();
    wxe_window_unlock();
    if (!own) return;
    u32 epoch = wxe_hidden_epoch();
    int active = epoch && GetForegroundWindow() == h && GetFocus() == h;
    wxe_window_lock();
    if (hidden_window == h && active && hidden_session == epoch) {
        point[0] += hidden_offset[0];
        point[1] += hidden_offset[1];
    }
    wxe_window_unlock();
}
#endif

static int native_point(int *pt) {
#ifdef _M_IX86
    int available = wxe_call(0x13c, U(pt), 0, 0, 0);
#else
    int available = WxeNativeCursorPos(pt);
#endif
    if (!available) {
        pt[0] = GetSystemMetrics(0) / 2;
        pt[1] = GetSystemMetrics(1) / 2;
    }
    return available;
}

#ifdef _M_X64
static int position_hidden(int *target) {
    u32 epoch = wxe_hidden_epoch();
    if (!epoch) return 0;
    uintptr_t h = GetFocus();
    int rect[4], local[2] = {target[0], target[1]}, pos[2];
    if (!h || GetForegroundWindow() != h || !GetClientRect(h, rect)) return 0;
    MapWindowPoints(0, h, (u32 *)local, 1);
    if (local[0] < 0 || local[1] < 0 || local[0] >= rect[2] || local[1] >= rect[3]) return 0;
    native_point(pos);
    wxe_window_lock();
    int own = !cursor_limited && !wxe_window_captured() && wxe_window_thread(h) == GetCurrentThreadId();
    // A single warp, or one after each absolute move, keeps the physical
    // pointer free. Repeated idle warps to the client center while reading
    // raw input need deltas beyond the native window edges.
    int center = own && wxe_raw_mouse_for(h) && local[0] == rect[2] / 2 && local[1] == rect[3] / 2;
    if (own) {
        if (!center || hidden_window != h || hidden_session != epoch)
            wxe_reset_raw_request();
        if (center && centered && hidden_offset[0] == target[0] - pos[0] &&
            hidden_offset[1] == target[1] - pos[1])
            __atomic_store_n(&raw_request, h, __ATOMIC_RELEASE);
        centered = center;
        hidden_window = h;
        hidden_session = epoch;
        hidden_offset[0] = target[0] - pos[0];
        hidden_offset[1] = target[1] - pos[1];
        hidden_anchor[0] = local[0] - hidden_offset[0];
        hidden_anchor[1] = local[1] - hidden_offset[1];
    }
    wxe_window_unlock();
    if (own) wxe_sync_hidden(h, epoch);
    return own;
}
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

static void confine_point(int *point, const int *area) {
    for (unsigned i = 0; i < 2; ++i) {
        if (point[i] < area[i]) point[i] = area[i];
        if (point[i] >= area[i + 2]) point[i] = area[i + 2] - 1;
    }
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
    if (rect) {
        for (unsigned i = 0; i < 4; ++i) cursor_area[i] = area[i];
        // Relative input keeps its own position between native events.
        if (pointer_relative) confine_point(pointer_virtual, cursor_area);
    }
    wxe_window_unlock();
#ifdef _M_X64
    wxe_sync_hidden(0, 0);
#endif
    return 1;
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
    int available = native_point(pt);
    if (!available && limited && area[2] - area[0] == 1 && area[3] - area[1] == 1) {
        pt[0] = area[0];
        pt[1] = area[1];
    }
#ifndef _M_IX86
    if (!limited) wxe_translate_hidden(0, pt);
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
    if (position_hidden(target)) return 1;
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
u32 wxe_confine_mouse(uint64_t *event) {
    int area[4];
    if (event[1] < 0x200 || event[1] > 0x20e || !cursor_bounds(area)) return 0;
    const u32 before = (u32)event[3];
    int wheel = event[1] == 0x20a || event[1] == 0x20e;
    int point[] = {(int16_t)before, (int16_t)(before >> 16)};
    if (!wheel) MapWindowPoints(event[0], 0, (u32 *)point, 1);
    confine_point(point, area);
    if (!wheel) MapWindowPoints(0, event[0], (u32 *)point, 1);
    event[3] = ((u32)point[0] & 0xffff) | ((u32)point[1] << 16);
    const u32 after = (u32)event[3];
    return ((before - after) & 0xffff) | (((before >> 16) - (after >> 16)) << 16);
}

// A program may hide and clip its pointer and read raw input without ever
// setting a position, as SDL does. Its motion must not end at the edge of the
// screen either. The pointer then stays where the clip holds it.
void wxe_capture_clipped(const uint64_t *event) {
    int pos[2];
    if (event[1] != 0x200) return;
    wxe_window_lock();
    int wanted = cursor_limited && !pointer_relative && !pointer_exclusive && wxe_raw_mouse();
    wxe_window_unlock();
    if (!wanted || GetForegroundWindow() != event[0]) return;
    GetCursorPos(pos);
    if (!wxe_capture_pointer(1)) return;
    wxe_window_lock();
    if (cursor_limited) {
        pointer_relative = 1;
        pointer_virtual[0] = pos[0];
        pointer_virtual[1] = pos[1];
        confine_point(pointer_virtual, cursor_area);
    }
    wxe_window_unlock();
}

// Turn relative motion into the position that the program expects. Returns
// whether the event belongs to a captured pointer.
int wxe_relative_mouse(uint64_t *event, int *motion) {
    if (event[1] < 0x200 || event[1] > 0x209) return 0;
#ifdef _M_X64
    u32 epoch = event[1] == 0x200 && (event[2] >> 16) ? wxe_hidden_epoch() : 0;
#endif
    wxe_window_lock();
    if (event[1] == 0x200) {
        u32 packed = (u32)event[2] >> 16;
        event[2] &= 0xffff;
        pointer_relative = packed && (cursor_limited || pointer_exclusive);
        motion[0] = (signed char)packed;
        motion[1] = (signed char)(packed >> 8);
#ifdef _M_X64
        // The first relative packet can replace the desktop fallback with
        // a parked client point. GetCursorPos now uses that same point.
        // Preserve the virtual position across this change of origin.
        if (packed && epoch && hidden_window == event[0] && hidden_session == epoch &&
            wxe_raw_request() == hidden_window) {
            int parked[] = {(int16_t)event[3], (int16_t)(event[3] >> 16)};
            for (unsigned i = 0; i < 2; ++i) {
                hidden_offset[i] += hidden_anchor[i] - parked[i] + motion[i];
                hidden_anchor[i] = parked[i];
            }
            wxe_window_unlock();
            return 1;
        }
#endif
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
