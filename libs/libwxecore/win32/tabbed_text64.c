// SPDX-License-Identifier: MIT
// PE32 and PE32+: text with tab stops, and keys by their ANSI character.
#include "dispatcher.h"
typedef uintptr_t Handle;
typedef struct { int x, y; } Point;

DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int __stdcall TextOutW(Handle, int, int, const u16 *, int);
int __stdcall GetTextExtentPoint32W(Handle, const void *, int, Point *);
int __stdcall GetTextMetricsW(Handle, void *);
short __stdcall VkKeyScanW(u16);
short __stdcall VkKeyScanExW(u16, Handle);
void *malloc(size_t);
void free(void *);

typedef struct { int height, ascent, descent, internal, external, average, more[9]; u16 rest[8]; } Metrics;
typedef struct { const int *stops; int count, spacing, origin; } Tabs;

// One distance repeats. Of several, those behind the last are the default.
static int tabs(Handle dc, int count, const int *stops, int origin, Tabs *t) {
    Metrics m;
    if (count < 0 || (count && !stops) || !GetTextMetricsW(dc, &m)) return 0;
    *t = (Tabs){stops, count, 8 * m.average, origin};
    if (count == 1 && stops[0] > 0) t->spacing = stops[0], t->count = 0;
    if (t->spacing < 1) t->spacing = 1;
    return 1;
}

// The stop behind x. A negative one is a right edge for the text up to the next tab.
static int next_stop(const Tabs *t, int x, int *right) {
    *right = 0;
    for (int i = 0; i < t->count; ++i) {
        int stop = t->stops[i] < 0 ? -t->stops[i] : t->stops[i];
        if (t->origin + stop <= x) continue;
        *right = t->stops[i] < 0;
        return t->origin + stop;
    }
    int done = x - t->origin;
    return t->origin + (done < 0 ? 0 : done / t->spacing + 1) * t->spacing;
}

// Width and height as in a DWORD of two words, 0 after an error.
static u32 tabbed(Handle dc, int x, int y, const u16 *text, int n, const Tabs *t, int draw) {
    int at = x, height = 0, begin = 0, stop = 0, right = 0;
    if (!text || n < 0) return 0;
    for (int i = 0; i <= n; ++i) {
        if (i < n && text[i] != '\t') continue;
        Point size = {0};
        // An empty part still has the height of a line.
        if (!GetTextExtentPoint32W(dc, i > begin ? text + begin : L" ", i > begin ? i - begin : 1, &size)) return 0;
        if (i == begin) size.x = 0;
        if (right && stop - size.x > at) at = stop - size.x;
        else if (stop && !right) at = stop;
        if (size.y > height) height = size.y;
        if (draw && i > begin && !TextOutW(dc, at, y, text + begin, i - begin)) return 0;
        at += size.x;
        begin = i + 1;
        if (i < n) {
            stop = next_stop(t, at, &right);
            if (i + 1 == n && !right) at = stop;
        }
    }
    return (u16)(at - x) | (u32)(u16)height << 16;
}

int WIN(TabbedTextOutW, 32) TabbedTextOutW(Handle dc, int x, int y, const u16 *text, int n, int count, const int *stops, int origin) {
    Tabs t;
    return tabs(dc, count, stops, origin, &t) ? (int)tabbed(dc, x, y, text, n, &t, 1) : 0;
}
u32 WIN(GetTabbedTextExtentW, 20) GetTabbedTextExtentW(Handle dc, const u16 *text, int n, int count, const int *stops) {
    Tabs t;
    return tabs(dc, count, stops, 0, &t) ? tabbed(dc, 0, 0, text, n, &t, 0) : 0;
}

static u16 *widen(const char *text, int *n) {
    u16 *wide = text && *n > 0 ? malloc((size_t)*n * 2) : NULL;
    if (wide) *n = MultiByteToWideChar(0, 0, text, *n, wide, *n);
    return wide;
}
int WIN(TabbedTextOutA, 32) TabbedTextOutA(Handle dc, int x, int y, const char *text, int n, int count, const int *stops, int origin) {
    u16 *wide = widen(text, &n);
    int result = wide ? TabbedTextOutW(dc, x, y, wide, n, count, stops, origin) : 0;
    free(wide);
    return result;
}
u32 WIN(GetTabbedTextExtentA, 20) GetTabbedTextExtentA(Handle dc, const char *text, int n, int count, const int *stops) {
    u16 *wide = widen(text, &n);
    u32 result = wide ? GetTabbedTextExtentW(dc, wide, n, count, stops) : 0;
    free(wide);
    return result;
}


#ifdef _M_X64
__declspec(dllexport) short VkKeyScanA(char c) {
    u16 wide = 0;
    return MultiByteToWideChar(0, 0, &c, 1, &wide, 1) == 1 ? VkKeyScanW(wide) : -1;
}
__declspec(dllexport) short VkKeyScanExA(char c, Handle layout) {
    u16 wide = 0;
    return MultiByteToWideChar(0, 0, &c, 1, &wide, 1) == 1 ? VkKeyScanExW(wide, layout) : -1;
}
#endif

#ifdef _M_IX86
#include "gray_text32.h"
#endif
