// SPDX-License-Identifier: MIT
// PE32+ ARM64 bindings for the shared software GDI. A surface identifier
// is the HWND returned by libwxeui GET_DC. No host pixel pointer is stored.
// The renderer submits its completed frame directly to BLIT. Application
// SetDIBitsToDevice calls instead update the selected DC's pixels.
#define FillRect WxeFillRect
#define SetDIBitsToDevice WxeSetDIBitsToDevice
#define CreateDCW ScreenCreateDCW
#define GetDeviceCaps ScreenGetDeviceCaps
#define DeleteDC ReleaseGdiDC
#include "../gdi.c"
#undef SetDIBitsToDevice
#undef FillRect
#undef CreateDCW
#undef GetDeviceCaps
#undef DeleteDC
#include "print.h"

typedef Handle (*Background)(Handle);
typedef void (*Erased)(Handle, int);
typedef int (*WindowCheck)(Handle);
static Background background;
static Erased erased;
static WindowCheck window_check;

extern int WxeGetClientRect(Handle, void *);
extern Color WxeGetSysColor(int);
extern void *WxeMapViewOfFile(Handle, unsigned, unsigned, unsigned, size_t);
extern int WxeUnmapViewOfFile(const void *);
// User32 installs the callbacks before the first WM_NCCREATE. A process
// using only memory DCs need not load user32 or start a window host.
void wxe_gdi_hooks(Background brush, Erased erase, WindowCheck check) {
    __atomic_store_n(&background, brush, __ATOMIC_RELEASE);
    __atomic_store_n(&erased, erase, __ATOMIC_RELEASE);
    __atomic_store_n(&window_check, check, __ATOMIC_RELEASE);
}
Handle wxe_class_background(Handle window) {
    Background brush = __atomic_load_n(&background, __ATOMIC_ACQUIRE);
    return brush ? brush(window) : 0;
}
void wxe_window_erased(Handle window, int value) {
    Erased erase = __atomic_load_n(&erased, __ATOMIC_ACQUIRE);
    if (erase) erase(window, value);
}
int IsWindow(Handle window) {
    WindowCheck check = __atomic_load_n(&window_check, __ATOMIC_ACQUIRE);
    int rect[4];
    return check ? check(window) : window && WxeGetClientRect(window, rect);
}

int GetClientRect(Handle window, Rect *rect) { return WxeGetClientRect(window, rect); }
Color GetSysColor(int index) { return WxeGetSysColor(index); }
int FillRect(Handle dc, const Rect *rect, Handle brush) {
    if (brush && brush <= 31) brush = GetSysColorBrush((int)brush - 1);
    return WxeFillRect(dc, rect, brush);
}

void *MapViewOfFile(Handle section, unsigned access, unsigned hi, unsigned lo, size_t bytes) {
    return WxeMapViewOfFile(section, access, hi, lo, bytes);
}
int UnmapViewOfFile(const void *p) { return WxeUnmapViewOfFile(p); }

// The caller may supply just a band, starting at scan line first. Limit
// the DIB decoder to those rows, including when expanding indexed colors.
int SetDIBitsToDevice(Handle dc, int x, int y, unsigned w, unsigned h, int sx, int sy,
                      unsigned first, unsigned rows, const void *bits, const Header *info, unsigned usage) {
    if (!bits || usage || (!valid_dib(info) && !indexed(info)) || !w || !h ||
        sx < 0 || sy < 0 || sx >= info->width || w > (unsigned)(info->width - sx)) return 0;
    unsigned height = (unsigned)(info->height < 0 ? -info->height : info->height);
    if ((unsigned)sy >= height || h > height - (unsigned)sy || first >= height) return 0;
    if (rows > height - first) rows = height - first;
    unsigned start = first > (unsigned)sy ? first : (unsigned)sy;
    unsigned end = first + rows < (unsigned)sy + h ? first + rows : (unsigned)sy + h;
    if (end <= start) return 0;
    unsigned skip = info->height < 0 ? start - (unsigned)sy : (unsigned)sy + h - end;
    if ((int64_t)y + skip > INT32_MAX) return 0;
    struct { Header header; Color colors[256]; } band = {.header = *info};
    if (indexed(info))
        __builtin_memcpy(band.colors, (const uint8_t *)info + info->size, table_size(info) * 4);
    band.header.size = sizeof(Header);
    band.header.height = info->height < 0 ? -(int)rows : (int)rows;
    band.header.bytes = 0;
    return StretchDIBits(dc, x, y + (int)skip, (int)w, (int)(end - start), sx, (int)(start - first),
                         (int)w, (int)(end - start), bits, &band.header, 0, SRCCOPY);
}

void *malloc(size_t size) { return HeapAlloc(GetProcessHeap(), 0, size); }
void free(void *p) { if (p) HeapFree(GetProcessHeap(), 0, p); }
int fail_with(unsigned code) { SetLastError(code); return 0; }

// The libwxeui text-mask protocol accepts up to 256 pixels per em.
// Larger fonts require the optional DirectWrite outline renderer.
int wxe_large_text(const uint16_t *text, int n, void *request) {
    (void)text;
    (void)n;
    (void)request;
    return fail_with(50);
}

// EMF text records can contain DirectWrite glyph indices instead of UTF-16.
// Without the face table, report no mapping rather than drawing a code point.
unsigned wxe_glyph_text(unsigned id, uint16_t *out) {
    (void)id;
    (void)out;
    return 0;
}
