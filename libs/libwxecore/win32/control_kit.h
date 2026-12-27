// SPDX-License-Identifier: MIT
// What the controls drawn in the process share, for PE32 and PE32+: imports,
// memory, texts of either character set, drawing and notifications.
#pragma once
#include "dispatcher.h"

DISPATCH_IMPORT uintptr_t __stdcall GetProcessHeap(void);
DISPATCH_IMPORT void *__stdcall HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int __stdcall HeapFree(uintptr_t, u32, void *);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT u32 __stdcall GetSysColor(int);
int __stdcall GetClientRect(uintptr_t, int *);
int __stdcall InvalidateRect(uintptr_t, const int *, int);
uintptr_t __stdcall SendMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
uintptr_t __stdcall DefWindowProcW(uintptr_t, u32, uintptr_t, uintptr_t);
uintptr_t __stdcall CreateWindowExW(u32, const u16 *, const u16 *, u32, int, int, int, int, uintptr_t, uintptr_t, uintptr_t, void *);
int __stdcall DestroyWindow(uintptr_t);
int __stdcall SetWindowPos(uintptr_t, uintptr_t, int, int, int, int, u32);
int __stdcall ShowWindow(uintptr_t, int);
uintptr_t __stdcall GetFocus(void);
uintptr_t __stdcall SetFocus(uintptr_t);
uintptr_t __stdcall SetCapture(uintptr_t);
uintptr_t __stdcall GetCapture(void);
int __stdcall ReleaseCapture(void);
short __stdcall GetKeyState(int);
uintptr_t __stdcall BeginPaint(uintptr_t, void *);
int __stdcall EndPaint(uintptr_t, const void *);
uintptr_t __stdcall CreateCompatibleDC(uintptr_t);
uintptr_t __stdcall CreateCompatibleBitmap(uintptr_t, int, int);
uintptr_t __stdcall SelectObject(uintptr_t, uintptr_t);
uintptr_t __stdcall GetStockObject(int);
int __stdcall DeleteDC(uintptr_t);
int __stdcall DeleteObject(uintptr_t);
int __stdcall BitBlt(uintptr_t, int, int, int, int, uintptr_t, int, int, u32);
int __stdcall SetBkMode(uintptr_t, int);
u32 __stdcall SetBkColor(uintptr_t, u32);
u32 __stdcall SetTextColor(uintptr_t, u32);
int __stdcall DrawTextW(uintptr_t, const u16 *, int, int *, u32);
int __stdcall ExtTextOutW(uintptr_t, int, int, u32, const int *, const u16 *, u32, const int *);
int __stdcall ImageList_Draw(uintptr_t, int, uintptr_t, int, int, u32);
int __stdcall ImageList_GetIconSize(uintptr_t, int *, int *);
#ifdef _M_X64
uintptr_t GetWindowLongPtrW(uintptr_t, int);
uintptr_t SetWindowLongPtrW(uintptr_t, int, uintptr_t);
#else
u32 __stdcall GetWindowLongW(u32, int);
u32 __stdcall SetWindowLongW(u32, int, u32);
#define GetWindowLongPtrW GetWindowLongW
#define SetWindowLongPtrW SetWindowLongW
#endif

enum { TEXT_LIMIT = 1024, TEXT_MARGIN = 4 };
enum { NM_CLICK = -2, NM_DBLCLK = -3, NM_RETURN = -4, NM_RCLICK = -5, NM_SETFOCUS = -7, NM_KILLFOCUS = -8,
       NM_CUSTOMDRAW = -12, NM_RELEASEDCAPTURE = -16 };
enum { COLOR_WINDOW = 5, COLOR_TEXT = 8, COLOR_LIT = 13, COLOR_LIT_TEXT = 14, COLOR_FACE = 15, COLOR_LINE = 16 };
// DrawText: one line, centred vertically, no prefix, dots at the end.
enum { DRAW_LINE = 0x20 | 4 | 0x800 | 0x8000, DRAW_MEASURE = 0x20 | 0x400 | 0x800 };
typedef struct { uintptr_t hwnd, id; int code; } NoticeHeader; // NMHDR

static inline u32 style_of(uintptr_t h) { return (u32)GetWindowLongPtrW(h, -16); }
static inline void *allocate(size_t bytes) { return HeapAlloc(GetProcessHeap(), 8, bytes); }
static inline void release(void *p) { if (p) HeapFree(GetProcessHeap(), 0, p); }
static inline int is_callback(const void *text) { return (uintptr_t)text == UINTPTR_MAX; } // LPSTR_TEXTCALLBACK

static inline u16 *copy_text(const void *source, int ansi) {
    static const u16 empty[] = {0};
    if (!source || is_callback(source)) source = empty, ansi = 0;
    const u16 *s = source;
    int n = 0;
    if (ansi) n = MultiByteToWideChar(0, 0, source, -1, NULL, 0);
    else while (s[n++]) {}
    u16 *text = n > 0 ? allocate(n * sizeof *text) : NULL;
    if (!text) return NULL;
    if (ansi) MultiByteToWideChar(0, 0, source, -1, text, n);
    else for (int i = 0; i < n; ++i) text[i] = s[i];
    return text;
}
// Hand a text to a buffer of the program. Returns its length there.
static inline int give_text(const u16 *text, void *buffer, int capacity, int ansi) {
    int n = 0;
    if (!buffer || capacity <= 0) return 0;
    if (!ansi) {
        u16 *to = buffer;
        for (; text && text[n] && n + 1 < capacity; ++n) to[n] = text[n];
        to[n] = 0;
        return n;
    }
    char bytes[TEXT_LIMIT], *to = buffer;
    int units = 0;
    while (text && text[units] && units < TEXT_LIMIT / 3) ++units;
    if (units) n = WideCharToMultiByte(0, 0, text, units, bytes, sizeof bytes, NULL, NULL);
    if (n >= capacity) n = capacity - 1;
    for (int i = 0; i < n; ++i) to[i] = bytes[i];
    to[n] = 0;
    return n;
}
static inline int same_letter(u16 a, u16 b) {
    if (a >= 'A' && a <= 'Z') a += 32;
    if (b >= 'A' && b <= 'Z') b += 32;
    return a == b;
}

// Without WM_SETFONT these controls use the font of the interface.
static inline uintptr_t font_or_default(uintptr_t font) { return font ? font : GetStockObject(17); }
static inline int text_width(uintptr_t font, const u16 *text, int *height) {
    uintptr_t dc = CreateCompatibleDC(0), old = dc ? SelectObject(dc, font_or_default(font)) : 0;
    int r[4] = {0};
    if (dc && text) DrawTextW(dc, text, -1, r, DRAW_MEASURE);
    if (old) SelectObject(dc, old);
    if (dc) DeleteDC(dc);
    if (height) *height = r[3];
    return r[2];
}
static inline void box(uintptr_t dc, int x, int y, int w, int h, u32 color) {
    int r[] = {x, y, x + w, y + h};
    if (w <= 0 || h <= 0) return;
    SetBkColor(dc, color);
    ExtTextOutW(dc, 0, 0, 2, r, NULL, 0, NULL);
}

// A picture of the control that appears at once.
typedef struct { uintptr_t target, dc, bitmap, before, font; int width, height; } Sheet;
static inline int open_sheet(Sheet *s, uintptr_t h, uintptr_t target, uintptr_t font) {
    int r[4] = {0};
    GetClientRect(h, r);
    *s = (Sheet){.target = target, .width = r[2], .height = r[3]};
    if (r[2] <= 0 || r[3] <= 0 || r[2] > 8192 || r[3] > 8192 || !(s->dc = CreateCompatibleDC(target))) return 0;
    s->bitmap = CreateCompatibleBitmap(target, r[2], r[3]);
    if (s->bitmap) s->before = SelectObject(s->dc, s->bitmap);
    if (s->before) {
        s->font = SelectObject(s->dc, font_or_default(font));
        SetBkMode(s->dc, 1);
        return 1;
    }
    if (s->bitmap) DeleteObject(s->bitmap);
    DeleteDC(s->dc);
    return 0;
}
static inline void close_sheet(Sheet *s) {
    BitBlt(s->target, 0, 0, s->width, s->height, s->dc, 0, 0, 0xcc0020);
    if (s->font) SelectObject(s->dc, s->font);
    SelectObject(s->dc, s->before);
    DeleteObject(s->bitmap);
    DeleteDC(s->dc);
}

static inline uintptr_t tell(uintptr_t h, int code, void *notice) {
    NoticeHeader *header = notice;
    *header = (NoticeHeader){h, GetWindowLongPtrW(h, -12), code};
    return SendMessageW(GetWindowLongPtrW(h, -8), 0x4e, header->id, (uintptr_t)notice);
}
static inline uintptr_t tell_plain(uintptr_t h, int code) {
    NoticeHeader header;
    return tell(h, code, &header);
}
