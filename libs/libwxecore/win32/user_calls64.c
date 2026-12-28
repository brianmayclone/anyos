// SPDX-License-Identifier: MIT
// PE32+: smaller USER32, DWMAPI, UXTHEME and USERENV functions that programs
// load on demand. What the desktop does not offer fails as documented.
#include "calls64.h"
enum { DENIED = 5, UNSUPPORTED = 50, BAD_ARG = 87, NO_WINDOW = 1400, NO_MENU = 1401, NO_COMPOSITION = 0x80263001u };
typedef struct { u32 size, mask, style, max_height; void *background; u32 help; uintptr_t data; } MenuInfo;
typedef int GrayPainter(Handle, intptr_t, int);
int IsMenu(Handle);
Handle GetSysColorBrush(int);
int FillRect(Handle, const Rect *, Handle);
int DrawTextW(Handle, const u16 *, int, Rect *, u32);
int GetWindowTextW(Handle, u16 *, int);
u32 SetTextColor(Handle, u32);
int SetBkMode(Handle, int);
int SetViewportOrgEx(Handle, int, int, Point *);
int TextOutW(Handle, int, int, const u16 *, int);
int TextOutA(Handle, int, int, const char *, int);
Handle ChildWindowFromPoint(Handle, Point);
Handle GetWindow(Handle, u32);
int GetWindowRect(Handle, Rect *);
int IsWindowVisible(Handle);
intptr_t GetWindowLongPtrW(Handle, int);
intptr_t SendMessageW(Handle, u32, uintptr_t, intptr_t);
DISPATCH_IMPORT int ClientToScreen(Handle, Point *);

// ---- captions and grey text ----
EXPORT int DrawCaption(Handle window, Handle dc, const Rect *r, u32 flags) {
    enum { ACTIVE = 1, TEXT = 8, BUTTON = 0x10, GRADIENT = 0x20, ICON = 4, SMALL = 2 };
    if (!r || flags & ~(u32)(ACTIVE | TEXT | BUTTON | GRADIENT | ICON | SMALL)) return fail_with(BAD_ARG);
    if (!IsWindow(window)) return fail_with(NO_WINDOW);
    if (!FillRect(dc, r, GetSysColorBrush(flags & BUTTON ? 15 : flags & ACTIVE ? 2 : 3))) return 0;
    u16 title[256];
    int n = flags & TEXT ? GetWindowTextW(window, title, 256) : 0;
    if (!n) return 1;
    Rect at = {r->left + 4, r->top, r->right - 4, r->bottom};
    u32 color = SetTextColor(dc, GetSysColor(flags & BUTTON ? 18 : flags & ACTIVE ? 9 : 19));
    int mode = SetBkMode(dc, 1);
    DrawTextW(dc, title, n, &at, 0x8824); // one line, centred in height, no prefix, cut with dots
    SetBkMode(dc, mode);
    SetTextColor(dc, color);
    return 1;
}
static int gray(Handle dc, GrayPainter *paint, intptr_t data, int n, int x, int y, int wide) {
    u32 color = SetTextColor(dc, GetSysColor(17)); // COLOR_GRAYTEXT
    int ok;
    if (paint) {
        Point old;
        ok = SetViewportOrgEx(dc, x, y, &old);
        if (ok) ok = paint(dc, data, n), SetViewportOrgEx(dc, old.x, old.y, NULL);
    } else {
        ok = wide ? TextOutW(dc, x, y, (const u16 *)data, n) : TextOutA(dc, x, y, (const char *)data, n);
    }
    SetTextColor(dc, color);
    return ok;
}
EXPORT int GrayStringW(Handle dc, Handle brush, GrayPainter *paint, intptr_t data, int n, int x, int y, int w, int h) {
    (void)brush, (void)w, (void)h;
    if (!data && !paint) return fail_with(BAD_ARG);
    if (!n && data) while (((const u16 *)data)[n]) ++n;
    return gray(dc, paint, data, n, x, y, 1);
}
EXPORT int GrayStringA(Handle dc, Handle brush, GrayPainter *paint, intptr_t data, int n, int x, int y, int w, int h) {
    (void)brush, (void)w, (void)h;
    if (!data && !paint) return fail_with(BAD_ARG);
    if (!n && data) while (((const char *)data)[n]) ++n;
    return gray(dc, paint, data, n, x, y, 0);
}

// ---- windows ----
// The pixels of a window belong to its own thread, which draws them on request.
EXPORT int PrintWindow(Handle window, Handle dc, u32 flags) {
    enum { WM_PRINT = 0x317, WM_PRINTCLIENT = 0x318, EVERYTHING = 2 | 4 | 8 | 0x10 };
    if (!IsWindow(window)) return fail_with(NO_WINDOW);
    if (!dc || flags & ~3u) return fail_with(BAD_ARG);
    if (flags & 1) SendMessageW(window, WM_PRINTCLIENT, dc, 4 | 8 | 0x10);
    else SendMessageW(window, WM_PRINT, dc, EVERYTHING);
    return 1;
}
// Unlike ChildWindowFromPoint this looks through group boxes.
EXPORT Handle RealChildWindowFromPoint(Handle parent, Point at) {
    Point screen = at;
    if (!IsWindow(parent) || !ClientToScreen(parent, &screen)) return (Handle)fail_with(NO_WINDOW);
    Handle box = 0;
    for (Handle child = GetWindow(parent, 5); child; child = GetWindow(child, 2)) { // GW_CHILD, GW_HWNDNEXT
        Rect r;
        if (!IsWindowVisible(child) || !GetWindowRect(child, &r) || screen.x < r.left || screen.x >= r.right ||
            screen.y < r.top || screen.y >= r.bottom) continue;
        enum { GETDLGCODE = 0x87, STATIC = 0x100, GROUP_BOX = 7 };
        int group = (SendMessageW(child, GETDLGCODE, 0, 0) & STATIC) && (GetWindowLongPtrW(child, -16) & 15) == GROUP_BOX;
        if (!group) return child;
        if (!box) box = child;
    }
    return box ? box : ChildWindowFromPoint(parent, at);
}
EXPORT int GetMenuInfo(Handle menu, MenuInfo *info) {
    if (!IsMenu(menu)) return fail_with(NO_MENU);
    if (!info || info->size != sizeof *info) return fail_with(BAD_ARG);
    if (info->mask & 0x18) return fail_with(UNSUPPORTED); // style and data are not kept, see SetMenuInfo
    if (info->mask & 1) info->max_height = 0;
    if (info->mask & 2) info->background = NULL;
    if (info->mask & 4) info->help = 0;
    return 1;
}
EXPORT int EnableNonClientDpiScaling(Handle window) { return IsWindow(window) || fail_with(NO_WINDOW); }
EXPORT int InheritWindowMonitor(Handle window, Handle from) {
    return fail_with(IsWindow(window) && (!from || IsWindow(from)) ? UNSUPPORTED : NO_WINDOW);
}
EXPORT int PaintDesktop(Handle dc) { return (void)dc, fail_with(UNSUPPORTED); }
EXPORT int UserHandleGrantAccess(Handle object, Handle job, int grant) {
    return (void)object, (void)job, (void)grant, fail_with(UNSUPPORTED);
}
EXPORT int SetDisplayConfig(u32 paths, const void *path, u32 modes, const void *mode, u32 flags) {
    return (void)paths, (void)path, (void)modes, (void)mode, (void)flags, DENIED; // the display belongs to the desktop
}
EXPORT int BroadcastSystemMessageW(u32 flags, u32 *who, u32 message, uintptr_t w, intptr_t l) {
    return (void)flags, (void)who, (void)message, (void)w, (void)l, SetLastError(DENIED), -1;
}
EXPORT int BroadcastSystemMessageA(u32 flags, u32 *who, u32 message, uintptr_t w, intptr_t l) {
    return BroadcastSystemMessageW(flags, who, message, w, l);
}
// Programs do not type into the desktop, see SendInput.
EXPORT void keybd_event(uint8_t key, uint8_t scan, u32 flags, uintptr_t extra) { (void)key, (void)scan, (void)flags, (void)extra; }

// ---- there are no DDE conversations ----
EXPORT u32 DdeInitializeW(u32 *instance, void *callback, u32 flags, u32 reserved) {
    (void)callback, (void)flags;
    if (instance) *instance = 0;
    return !instance || reserved ? 0x4006 : 0x400f; // DMLERR_INVALIDPARAMETER, DMLERR_SYS_ERROR
}
EXPORT void *DdeAccessData(Handle data, u32 *bytes) {
    (void)data;
    if (bytes) *bytes = 0;
    return NULL;
}
EXPORT int DdeUnaccessData(Handle data) { return (void)data, 0; }
EXPORT int DdeFreeDataHandle(Handle data) { return (void)data, 0; }

// ---- live previews and themes ----
EXPORT u32 DwmRegisterThumbnail(Handle to, Handle from, Handle *out) {
    (void)to, (void)from;
    if (out) *out = 0;
    return out ? NO_COMPOSITION : 0x80070057u;
}
EXPORT u32 DwmUnregisterThumbnail(Handle preview) { return (void)preview, 0x80070057u; }
EXPORT u32 DwmUpdateThumbnailProperties(Handle preview, const void *what) { return (void)preview, (void)what, 0x80070057u; }
EXPORT u32 DwmQueryThumbnailSourceSize(Handle preview, void *out) { return (void)preview, (void)out, 0x80070057u; }
EXPORT u32 DwmSetIconicLivePreviewBitmap(Handle window, Handle bitmap, const Point *at, u32 flags) {
    return (void)window, (void)bitmap, (void)at, (void)flags, NO_COMPOSITION;
}
EXPORT u32 SetWindowThemeAttribute(Handle window, u32 kind, const void *value, u32 bytes) {
    if (!IsWindow(window)) return 0x80070006u;
    return kind != 1 || !value || bytes != 8 ? 0x80070057u : 0; // WTA_NONCLIENT: frames are drawn by the desktop
}
EXPORT int BeginPanningFeedback(Handle window) { return (void)window, 0; }
EXPORT int UpdatePanningFeedback(Handle window, int x, int y, int inertia) {
    return (void)window, (void)x, (void)y, (void)inertia, 0;
}
EXPORT int EndPanningFeedback(Handle window, int animate) { return (void)window, (void)animate, 0; }

// ---- app containers ----
// WXE has no containers, so a program has to run without one.
EXPORT u32 CreateAppContainerProfile(const u16 *name, const u16 *display, const u16 *text, const void *rights, u32 count,
                                     void **sid) {
    (void)name, (void)display, (void)text, (void)rights, (void)count;
    if (sid) *sid = NULL;
    return 0x80004001u;
}
EXPORT u32 DeleteAppContainerProfile(const u16 *name) { return name ? 0 : 0x80070057u; } // also for one that does not exist
