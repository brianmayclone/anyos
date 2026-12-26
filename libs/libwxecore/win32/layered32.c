// SPDX-License-Identifier: MIT
// PE32 windows whose picture carries its own opacity.
#include "runtime.h"
#include "../layer_pixels.h"
int __stdcall GetClientRect(u32, int *);
int __stdcall SetWindowPos(u32, u32, int, int, int, int, u32);
u32 __stdcall GetWindowLongW(u32, int);
void *malloc(size_t);
void free(void *);
const u32 *wxe_source_pixels(u32, int *, int *);
void wxe_repaint_layer(u32 window);
int wxe_layer_attributes(u32 window, int set, u32 *value);
enum { CHILD_LAYER = 0x184, LAYER_PIXELS = 0x18a, FIRST_CHILD = 0x40000000, EXTENT = 4096 };

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
static int layered(u32 window) { return (GetWindowLongW(window, -20) & 0x80000) != 0; }

// The program supplies the whole picture.
static int update(u32 window, const int *place, const int *extent, u32 source, const int *origin, u32 key,
                  const u8 *blend, u32 flags, int fixed) {
    if (!layered(window) || window >= FIRST_CHILD || flags > 4 || !extent != !source ||
        ((flags & 2) && (!blend || blend[0] || blend[3] > 1)))
        return fail(87);
    int now[4];
    if (fixed && extent && GetClientRect(window, now) && (now[2] != extent[0] || now[3] != extent[1]))
        return fail(31); // ERROR_GEN_FAILURE
    if (place && !SetWindowPos(window, 0, place[0], place[1], 0, 0, 0x15)) return 0;
    if (!source) return 1;
    if (extent[0] <= 0 || extent[1] <= 0 || extent[0] > EXTENT || extent[1] > EXTENT || !GetClientRect(window, now))
        return fail(87);
    if ((now[2] != extent[0] || now[3] != extent[1]) && !SetWindowPos(window, 0, 0, 0, extent[0], extent[1], 0x16))
        return 0;
    int width, height, w = extent[0], h = extent[1];
    const u32 *from = wxe_source_pixels(source, &width, &height);
    if (!from) return fail(6);
    u32 *out = malloc((size_t)w * h * 4);
    if (!out) return fail(8);
    LayerMix mix = {layer_key(key), flags & 1, (flags & 2) && blend[3] == 1, flags & 2 ? blend[2] : 255};
    for (int y = 0; y < h; ++y) {
        int sy = y + (origin ? origin[1] : 0);
        for (int x = 0; x < w; ++x) {
            int sx = x + (origin ? origin[0] : 0);
            out[y * w + x] = layer_pixel(sx < 0 || sy < 0 || sx >= width || sy >= height ? 0 : from[sy * width + sx], mix);
        }
    }
    u32 info[10] = {40, (u32)w, 0u - (u32)h, 0x00200001};
    int ok = wxe_call12(LAYER_PIXELS, window, 0, 0, w, h, 0, 0, 0, h, U(out), U(info), 0) == (u32)h;
    free(out);
    return ok ? 1 : fail(31);
}
int WIN(UpdateLayeredWindow, 36) UpdateLayeredWindow(u32 window, u32 screen, const int *place, const int *extent, u32 source,
                                                     const int *origin, u32 key, const u8 *blend, u32 flags) {
    (void)screen;
    return update(window, place, extent, source, origin, key, blend, flags, 0);
}
typedef struct {
    u32 size, screen;
    const int *place, *extent;
    u32 source;
    const int *origin;
    u32 key;
    const u8 *blend;
    u32 flags;
    const int *dirty;
} LayerUpdate;
_Static_assert(sizeof(LayerUpdate) == 40, "UPDATELAYEREDWINDOWINFO");
// The changed part is a hint. The whole picture is always at hand.
// ULW_EX_NORESIZE (8) forbids a picture of another size than the window.
int WIN(UpdateLayeredWindowIndirect, 8) UpdateLayeredWindowIndirect(u32 window, const LayerUpdate *u) {
    if (!u || u->size != sizeof *u) return fail(87);
    return update(window, u->place, u->extent, u->source, u->origin, u->key, u->blend, u->flags & ~8u, (u->flags & 8) != 0);
}

// One opacity or a transparent color for a child window
int WIN(SetLayeredWindowAttributes, 16) SetLayeredWindowAttributes(u32 window, u32 key, u32 alpha, u32 flags) {
    u32 value[2] = {key, (alpha & 255) | flags << 8}, old[2];
    if (!wxe_layer_attributes(window, 0, old)) return fail(1400);
    if (!layered(window) || !flags || flags > 3) return fail(87);
    if (window < FIRST_CHILD || !wxe_call(CHILD_LAYER, window, flags, key, alpha & 255)) return fail(50);
    if (!wxe_layer_attributes(window, 1, value)) return fail(1400);
    wxe_repaint_layer(window);
    return 1;
}
int WIN(GetLayeredWindowAttributes, 16) GetLayeredWindowAttributes(u32 window, u32 *key, u8 *alpha, u32 *flags) {
    u32 value[2];
    if (!wxe_layer_attributes(window, 0, value)) return fail(1400);
    if (!(value[1] >> 8)) return fail(87);
    if (key) *key = value[0];
    if (alpha) *alpha = (u8)value[1];
    if (flags) *flags = value[1] >> 8;
    return 1;
}
