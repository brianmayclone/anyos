// SPDX-License-Identifier: MIT
// SetDIBits for PE32. The rows are first decoded into a bitmap of their own.
#include "runtime.h"
#include "dib_mirror.h"

int __stdcall GetMapMode(u32);

u32 wxe_create_dibitmap(const uint8_t *header, u32 init, const uint8_t *bits, const uint8_t *info, u32 usage);
int wxe_delete_bitmap(u32);
const u32 *wxe_pixels_of(u32 bitmap, int *width, int *height);
DibMirror *wxe_bitmap_mirror(u32);

int WIN(SetDIBits, 28)
SetDIBits(u32 dc, u32 bitmap, u32 start, u32 count, const uint8_t *bits, const uint8_t *info, u32 usage) {
    enum { HEAD = 40, TABLE = 256 * 4 };
    uint8_t head[HEAD + TABLE];
    int w, h, from_w, from_h;
    const u32 *before = GetMapMode(dc) ? wxe_pixels_of(bitmap, &w, &h) : NULL;
    if (!before || !bits || !info || usage || *(const u32 *)(const void *)info != HEAD) {
        SetLastError(87);
        return 0;
    }
    int height = ((const int *)(const void *)info)[2], rows = height < 0 ? -height : height;
    if (start >= (u32)rows || !count) return 0;
    if (count > (u32)rows - start) count = (u32)rows - start;
    // The same description for only these rows, with the colors behind it.
    u32 depth = info[14] | info[15] << 8, packing = info[16], used = *(const u32 *)(const void *)(info + 32);
    u32 colors = depth <= 8 ? (used ? used : 1u << depth) : packing == 3 ? 3 : 0;
    if (colors > 256) return 0;
    __builtin_memcpy(head, info, HEAD + colors * 4);
    *(int *)(void *)(head + 8) = height < 0 ? -(int)count : (int)count;
    *(u32 *)(void *)(head + 20) = 0;
    u32 decoded = wxe_create_dibitmap(head, 4, bits, head, 0);
    const u32 *source = decoded ? wxe_pixels_of(decoded, &from_w, &from_h) : NULL;
    u32 *pixels = (u32 *)before;
    for (u32 row = 0; source && row < count; ++row) {
        // Rows count from the bottom, unless the first one is the top.
        int to = height < 0 ? (int)(start + row) : h - (int)(start + count) + (int)row;
        if (to < 0 || to >= h) continue;
        for (int x = 0; x < w && x < from_w; ++x)
            pixels[(u32)to * (u32)w + (u32)x] = source[row * (u32)from_w + (u32)x] | 0xff000000u;
    }
    if (source) wxe_dib_store(wxe_bitmap_mirror(bitmap));
    if (decoded) wxe_delete_bitmap(decoded);
    return source ? (int)count : 0;
}
