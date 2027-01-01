// SPDX-License-Identifier: MIT
// A memory DC on pixels of the caller: Direct3D surfaces lend theirs to GDI.
#include "runtime.h"
extern u32 wxe_borrow_bitmap(u32 *pixels, u32 w, u32 h);
extern u32 __stdcall CreateCompatibleDC(u32);
extern int __stdcall DeleteDC(u32);
extern u32 __stdcall SelectObject(u32, u32);
extern int __stdcall DeleteObject(u32);
void __stdcall Sleep(u32);
void *malloc(size_t);
void free(void *);
enum { INVALID_PARAMETER = 0xc000000du, NO_MEMORY = 0xc0000017u, NOT_SUPPORTED = 0xc00000bbu,
       R8G8B8 = 20, A8R8G8B8 = 21, X8R8G8B8 = 22, R5G6B5 = 23, X1R5G5B5 = 24, A1R5G5B5 = 25 };
typedef struct {
    void *pixels;
    u32 format, w, h, pitch, device_dc;
    const void *colors;
    u32 dc, bitmap;
} Create;
typedef struct { u32 dc, bitmap; } Destroy;

// GDI stores 32 bits per pixel. Surfaces in other formats are lent as a copy,
// and the pixels that GDI touched go back when the DC is destroyed.
typedef struct Copy {
    struct Copy *next;
    Create of;
    u32 *before, now[];
} Copy;
static Copy *copies;
static u32 copies_busy;
static void lock_copies(void) {
    while (__atomic_exchange_n(&copies_busy, 1, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void unlock_copies(void) { __atomic_store_n(&copies_busy, 0, __ATOMIC_RELEASE); }

static u32 pixel_size(u32 format) { return format == R8G8B8 ? 3 : format >= R5G6B5 && format <= A1R5G5B5 ? 2 : 0; }
static u32 widen(u32 value) { return value << 3 | value >> 2; }
static u32 load_pixel(const u8 *p, u32 format) {
    u32 v = p[0] | p[1] << 8;
    if (format == R8G8B8) return v | (u32)p[2] << 16;
    if (format == R5G6B5) return widen(v >> 11) << 16 | ((v >> 3 & 0xfc) | (v >> 9 & 3)) << 8 | widen(v & 31);
    return widen(v >> 10 & 31) << 16 | widen(v >> 5 & 31) << 8 | widen(v & 31);
}
static void store_pixel(u8 *p, u32 format, u32 color) {
    u32 r = color >> 16 & 255, g = color >> 8 & 255, b = color & 255;
    u32 v = format == R8G8B8   ? color
            : format == R5G6B5 ? r >> 3 << 11 | g >> 2 << 5 | b >> 3
                               : r >> 3 << 10 | g >> 3 << 5 | b >> 3;
    p[0] = (u8)v, p[1] = (u8)(v >> 8);
    if (format == R8G8B8) p[2] = (u8)r;
}
static Copy *copy_pixels(const Create *c) {
    u32 size = pixel_size(c->format), count = c->w * c->h;
    if (c->pitch < c->w * size) return NULL;
    Copy *copy = malloc(sizeof *copy + count * 8);
    if (!copy) return NULL;
    copy->of = *c;
    copy->before = copy->now + count;
    for (u32 y = 0; y < c->h; ++y)
        for (u32 x = 0; x < c->w; ++x)
            copy->now[y * c->w + x] = copy->before[y * c->w + x] =
                load_pixel((const u8 *)c->pixels + y * c->pitch + x * size, c->format);
    return copy;
}
static void return_pixels(const Copy *copy) {
    const Create *c = &copy->of;
    for (u32 y = 0; y < c->h; ++y)
        for (u32 x = 0; x < c->w; ++x) {
            u32 i = y * c->w + x;
            if (copy->now[i] != copy->before[i])
                store_pixel((u8 *)c->pixels + y * c->pitch + x * pixel_size(c->format), c->format, copy->now[i]);
        }
}
u32 WIN(D3DKMTCreateDCFromMemory, 4) D3DKMTCreateDCFromMemory(Create *c) {
    if (!c || !c->pixels || !c->w || !c->h || c->w > 8192 || c->h > 8192)
        return INVALID_PARAMETER;
    Copy *copy = NULL;
    if (pixel_size(c->format)) {
        if (!(copy = copy_pixels(c))) return NO_MEMORY;
    } else if (c->pitch / 4 < c->w)
        return INVALID_PARAMETER;
    else if ((c->format != A8R8G8B8 && c->format != X8R8G8B8) || c->pitch % 4 || c->pitch / 4 > 8192 || U(c->pixels) % 4)
        return NOT_SUPPORTED;
    u32 dc = CreateCompatibleDC(c->device_dc);
    u32 bitmap = !dc ? 0 : copy ? wxe_borrow_bitmap(copy->now, c->w, c->h) : wxe_borrow_bitmap(c->pixels, c->pitch / 4, c->h);
    if (!bitmap || !SelectObject(dc, bitmap)) {
        if (bitmap) DeleteObject(bitmap);
        if (dc) DeleteDC(dc);
        free(copy);
        return NO_MEMORY;
    }
    c->dc = dc;
    c->bitmap = bitmap;
    if (copy) {
        copy->of.dc = dc;
        lock_copies();
        copy->next = copies;
        copies = copy;
        unlock_copies();
    }
    return 0;
}
u32 WIN(D3DKMTDestroyDCFromMemory, 4) D3DKMTDestroyDCFromMemory(const Destroy *d) {
    if (!d || !DeleteDC(d->dc)) return INVALID_PARAMETER;
    u32 status = DeleteObject(d->bitmap) ? 0 : INVALID_PARAMETER;
    lock_copies();
    Copy **at = &copies, *copy;
    while (*at && (*at)->of.dc != d->dc) at = &(*at)->next;
    if ((copy = *at)) *at = copy->next;
    unlock_copies();
    if (copy) return_pixels(copy);
    free(copy);
    return status;
}
