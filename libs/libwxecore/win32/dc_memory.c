// SPDX-License-Identifier: MIT
// A memory DC on pixels of the caller: Direct3D surfaces lend theirs to GDI.
#include "runtime.h"
extern u32 wxe_borrow_bitmap(u32 *pixels, u32 w, u32 h);
extern u32 __stdcall CreateCompatibleDC(u32);
extern int __stdcall DeleteDC(u32);
extern u32 __stdcall SelectObject(u32, u32);
extern int __stdcall DeleteObject(u32);
enum { INVALID_PARAMETER = 0xc000000du, NO_MEMORY = 0xc0000017u, NOT_SUPPORTED = 0xc00000bbu,
       A8R8G8B8 = 21, X8R8G8B8 = 22 };
typedef struct {
    void *pixels;
    u32 format, w, h, pitch, device_dc;
    const void *colors;
    u32 dc, bitmap;
} Create;
typedef struct { u32 dc, bitmap; } Destroy;

// GDI stores 32 bits per pixel. Callers convert the other formats themselves.
u32 WIN(D3DKMTCreateDCFromMemory, 4) D3DKMTCreateDCFromMemory(Create *c) {
    if (!c || !c->pixels || !c->w || !c->h || c->w > 8192 || c->h > 8192 || c->pitch / 4 < c->w)
        return INVALID_PARAMETER;
    if ((c->format != A8R8G8B8 && c->format != X8R8G8B8) || c->pitch % 4 || c->pitch / 4 > 8192 || U(c->pixels) % 4)
        return NOT_SUPPORTED;
    u32 dc = CreateCompatibleDC(c->device_dc);
    u32 bitmap = dc ? wxe_borrow_bitmap(c->pixels, c->pitch / 4, c->h) : 0;
    if (!bitmap || !SelectObject(dc, bitmap)) {
        if (bitmap) DeleteObject(bitmap);
        if (dc) DeleteDC(dc);
        return NO_MEMORY;
    }
    c->dc = dc;
    c->bitmap = bitmap;
    return 0;
}
u32 WIN(D3DKMTDestroyDCFromMemory, 4) D3DKMTDestroyDCFromMemory(const Destroy *d) {
    if (!d || !DeleteDC(d->dc)) return INVALID_PARAMETER;
    return DeleteObject(d->bitmap) ? 0 : INVALID_PARAMETER;
}
