// SPDX-License-Identifier: MIT
// uxtheme.dll without visual styles, shared by PE32 and PE32+: values of a
// theme, which nobody has a handle for, and the system values that the same
// functions return without a handle. The calls for windows are in uxtheme.h.
#include "dispatcher.h"
#ifdef _M_IX86
#define API __stdcall
#else
#define API
#endif
typedef uintptr_t Handle;
typedef struct { int left, top, right, bottom; } Rect;
typedef struct { int x, y; } Point;

DISPATCH_IMPORT u32 __stdcall GetSysColor(int);
Handle API CreateSolidBrush(u32);
int API GetSystemMetrics(int);
int API SystemParametersInfoW(u32, u32, u32 *, u32);
int API IsWindow(Handle);
uintptr_t API GetParent(uintptr_t);
int API MapWindowPoints(uintptr_t, uintptr_t, u32 *, u32);
intptr_t API SendMessageW(uintptr_t, u32, uintptr_t, intptr_t);
int API SaveDC(Handle);
int API RestoreDC(Handle, int);
int API OffsetViewportOrgEx(Handle, int, int, Point *);
int API IntersectClipRect(Handle, int, int, int, int);

enum { BAD_HANDLE = 0x80070006u, BAD_POINTER = 0x80004003u, BAD_ARGUMENT = 0x80070057u, NOT_DONE = 0x80004001u };

#define PART Handle theme, int part, int state
#define UNUSED_PART (void)theme, (void)part, (void)state
static u32 no_theme(const void *out) { return out ? BAD_HANDLE : BAD_POINTER; }

// ---- One value of a part: the property comes after the state
#define VALUE(name, type)                                                              \
    u32 WIN(name, 20) name(PART, int property, type *out) {                            \
        UNUSED_PART, (void)property;                                                   \
        return no_theme(out);                                                          \
    }
VALUE(GetThemeBool, int)
VALUE(GetThemeInt, int)
VALUE(GetThemeEnumValue, int)
VALUE(GetThemePosition, Point)
VALUE(GetThemeRect, Rect)
VALUE(GetThemeIntList, void)
VALUE(GetThemePropertyOrigin, int)
u32 WIN(GetThemeMetric, 24) GetThemeMetric(Handle theme, Handle dc, int part, int state, int property, int *out) {
    UNUSED_PART, (void)dc, (void)property;
    return no_theme(out);
}
u32 WIN(GetThemeFont, 24) GetThemeFont(Handle theme, Handle dc, int part, int state, int property, void *out) {
    UNUSED_PART, (void)dc, (void)property;
    return no_theme(out);
}
u32 WIN(GetThemeMargins, 28)
GetThemeMargins(Handle theme, Handle dc, int part, int state, int property, const Rect *box, void *out) {
    UNUSED_PART, (void)dc, (void)property, (void)box;
    return no_theme(out);
}
u32 WIN(GetThemeString, 24) GetThemeString(PART, int property, u16 *out, int size) {
    UNUSED_PART, (void)property, (void)size;
    return no_theme(out);
}
u32 WIN(GetThemeFilename, 24) GetThemeFilename(PART, int property, u16 *out, int size) {
    UNUSED_PART, (void)property, (void)size;
    return no_theme(out);
}
u32 WIN(GetThemeDocumentationProperty, 16)
GetThemeDocumentationProperty(const u16 *file, const u16 *name, u16 *out, int size) {
    if (!file || !name || !out) return BAD_POINTER;
    if (size > 0) *out = 0;
    return 0x80070002; // no such file
}

// ---- Measuring and drawing of a part
u32 WIN(GetThemeBackgroundContentRect, 24)
GetThemeBackgroundContentRect(Handle theme, Handle dc, int part, int state, const Rect *box, Rect *out) {
    UNUSED_PART, (void)dc;
    return no_theme(box ? out : NULL);
}
u32 WIN(GetThemeBackgroundExtent, 24)
GetThemeBackgroundExtent(Handle theme, Handle dc, int part, int state, const Rect *content, Rect *out) {
    UNUSED_PART, (void)dc;
    return no_theme(content ? out : NULL);
}
u32 WIN(GetThemeBackgroundRegion, 24)
GetThemeBackgroundRegion(Handle theme, Handle dc, int part, int state, const Rect *box, Handle *out) {
    UNUSED_PART, (void)dc;
    return no_theme(box ? out : NULL);
}
u32 WIN(GetThemeTextMetrics, 20) GetThemeTextMetrics(Handle theme, Handle dc, int part, int state, void *out) {
    UNUSED_PART, (void)dc;
    return no_theme(out);
}
u32 WIN(GetThemeTextExtent, 36)
GetThemeTextExtent(Handle theme, Handle dc, int part, int state, const u16 *text, int n, u32 flags,
                   const Rect *box, Rect *out) {
    UNUSED_PART, (void)dc, (void)n, (void)flags, (void)box;
    return no_theme(text ? out : NULL);
}
u32 WIN(HitTestThemeBackground, 40)
HitTestThemeBackground(Handle theme, Handle dc, int part, int state, u32 options, const Rect *box,
                       Handle region, uint64_t point, u16 *out) { // a POINT by value
    UNUSED_PART, (void)dc, (void)options, (void)region, (void)point;
    return no_theme(box ? out : NULL);
}
u32 WIN(DrawThemeText, 36)
DrawThemeText(Handle theme, Handle dc, int part, int state, const u16 *text, int n, u32 flags, u32 more,
              const Rect *box) {
    UNUSED_PART, (void)dc, (void)n, (void)flags, (void)more;
    return no_theme(text ? box : NULL);
}
u32 WIN(DrawThemeTextEx, 36)
DrawThemeTextEx(Handle theme, Handle dc, int part, int state, const u16 *text, int n, u32 flags, Rect *box,
                const void *options) {
    UNUSED_PART, (void)dc, (void)n, (void)flags, (void)options;
    return no_theme(text ? box : NULL);
}
u32 WIN(DrawThemeEdge, 32)
DrawThemeEdge(Handle theme, Handle dc, int part, int state, const Rect *box, u32 edge, u32 flags, Rect *content) {
    UNUSED_PART, (void)dc, (void)edge, (void)flags, (void)content;
    return no_theme(box);
}
u32 WIN(DrawThemeIcon, 28)
DrawThemeIcon(Handle theme, Handle dc, int part, int state, const Rect *box, Handle list, int index) {
    UNUSED_PART, (void)dc, (void)list, (void)index;
    return no_theme(box);
}

// ---- System values. Without a theme they are the ones of the system.
u32 WIN(GetThemeSysColor, 8) GetThemeSysColor(Handle theme, int color) { return (void)theme, GetSysColor(color); }
Handle WIN(GetThemeSysColorBrush, 8) GetThemeSysColorBrush(Handle theme, int color) {
    return CreateSolidBrush(GetThemeSysColor(theme, color)); // The caller deletes it.
}
int WIN(GetThemeSysSize, 8) GetThemeSysSize(Handle theme, int metric) { return (void)theme, GetSystemMetrics(metric); }
int WIN(GetThemeSysBool, 8) GetThemeSysBool(Handle theme, int id) {
    u32 on = 0;
    (void)theme;
    // TMT_FLATMENUS is the only one, SPI_GETFLATMENU its system value.
    return id == 1001 && SystemParametersInfoW(0x1022, 0, &on, 0) && on;
}
u32 WIN(GetThemeSysInt, 12) GetThemeSysInt(Handle theme, int id, int *out) {
    (void)theme, (void)id;
    return no_theme(out);
}
u32 WIN(GetThemeSysString, 16) GetThemeSysString(Handle theme, int id, u16 *out, int size) {
    (void)theme, (void)id, (void)size;
    return no_theme(out);
}
u32 WIN(GetThemeSysFont, 12) GetThemeSysFont(Handle theme, int id, u32 *out) {
    enum { FONT = 23, METRICS = 126 }; // LOGFONTW and NONCLIENTMETRICSW in units of four bytes
    static const uint8_t place[] = {6, 31, 56, 79, 102}; // caption, small caption, menu, status, message
    (void)theme;
    if (!out) return BAD_POINTER;
    if (id == 806) return SystemParametersInfoW(0x1f, FONT * 4, out, 0) ? 0 : 0x80004005; // icon titles
    if (id < 801 || id > 805) return BAD_ARGUMENT;
    u32 metrics[METRICS];
    metrics[0] = sizeof metrics;
    if (!SystemParametersInfoW(0x29, sizeof metrics, metrics, 0)) return 0x80004005;
    for (u32 i = 0; i < FONT; ++i) out[i] = metrics[place[id - 801] + i];
    return 0;
}

// ---- Windows and the process
// Styles that do not exist cannot be allowed or turned on.
void WIN(SetThemeAppProperties, 4) SetThemeAppProperties(u32 flags) { (void)flags; }
u32 WIN(EnableTheming, 4) EnableTheming(int enable) { return (void)enable, 0; } // Without effect since Windows 8.
u32 WIN(EnableThemeDialogTexture, 8) EnableThemeDialogTexture(Handle window, u32 flags) {
    (void)flags;
    return IsWindow(window) ? NOT_DONE : BAD_HANDLE;
}
int WIN(IsThemeDialogTextureEnabled, 4) IsThemeDialogTextureEnabled(Handle window) { return (void)window, 0; }

// The parent paints its background and content where the child lies.
u32 WIN(DrawThemeParentBackground, 12) DrawThemeParentBackground(Handle window, Handle dc, const Rect *area) {
    if (!IsWindow(window)) return BAD_HANDLE;
    Handle parent = GetParent(window);
    int saved = parent ? SaveDC(dc) : 0;
    if (!saved) return parent ? BAD_HANDLE : 0x80004005;
    u32 origin[2] = {0, 0};
    MapWindowPoints(window, parent, origin, 1);
    if (area) IntersectClipRect(dc, area->left, area->top, area->right, area->bottom);
    OffsetViewportOrgEx(dc, -(int)origin[0], -(int)origin[1], NULL);
    SendMessageW(parent, 0x14, dc, 0);   // WM_ERASEBKGND
    SendMessageW(parent, 0x318, dc, 4);  // WM_PRINTCLIENT with PRF_CLIENT
    RestoreDC(dc, saved);
    return 0;
}
