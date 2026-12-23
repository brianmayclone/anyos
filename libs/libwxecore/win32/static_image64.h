// SPDX-License-Identifier: MIT
// Images of native static controls (SS_ICON and SS_BITMAP).
extern int wxe_present_icon(uintptr_t child, uintptr_t handle, int *width, int *height);
extern const u32 *wxe_bitmap_pixels(uintptr_t, int *, int *, int *);
uintptr_t LoadIconW(uintptr_t, const u16 *);
uintptr_t LoadBitmapW(uintptr_t, const u16 *);
int WIN(SetWindowPos, 28) SetWindowPos(uintptr_t, uintptr_t, int, int, int, int, u32);

static int present_static_bitmap(uintptr_t h, uintptr_t bitmap, int *width, int *height) {
    int stride = 0, ok = 0;
    const u32 *bits = wxe_bitmap_pixels(bitmap, width, height, &stride);
    size_t count = bits ? (size_t)*width * (size_t)*height : 0;
    u32 *copy = count && count <= 1024 * 1024 ? malloc(count * 4) : NULL;
    if (copy) {
        // Most bitmaps carry no transparency and leave the fourth byte empty.
        u32 alpha = 0;
        for (int y = 0; y < *height; ++y)
            for (int x = 0; x < *width; ++x)
                alpha |= copy[(size_t)y * *width + x] = bits[(intptr_t)y * stride + x];
        if (!(alpha >> 24))
            for (size_t i = 0; i < count; ++i) copy[i] |= 0xff000000u;
        ok = WxeControlPixels(h, *width, *height, copy);
        free(copy);
    }
    return ok;
}

// The caller keeps its image. Only bitmaps from a template belong to the control.
static int set_static_image(uintptr_t h, uintptr_t image, int owned) {
    enter();
    Window64 *b = binding(h);
    u32 style = b ? b->style : 0, serial = b ? b->serial : 0;
    leave();
    if (!b) return 0;
    static const u32 blank;
    int width = 0, height = 0;
    if (!(!image ? WxeControlPixels(h, 1, 1, &blank)
          : (style & 31) == 3 ? wxe_present_icon(h, image, &width, &height)
                              : present_static_bitmap(h, image, &width, &height))) return 0;
    uintptr_t previous = 0;
    enter();
    b = binding(h);
    int ok = b && b->serial == serial;
    if (ok) {
        if (b->image_owned && b->image != image) previous = b->image;
        b->image = image;
        b->image_owned = owned && image;
    }
    leave();
    if (previous) DeleteObject(previous);
    // The control takes the size of the image unless SS_CENTERIMAGE or SS_REALSIZECONTROL is set.
    if (ok && image && !(style & 0x240)) SetWindowPos(h, 0, 0, 0, width, height, 0x16);
    return ok;
}

static void load_static_image(uintptr_t h, uintptr_t instance, const u16 *name, int icon) {
    uintptr_t image = icon ? LoadIconW(instance, name) : LoadBitmapW(instance, name);
    if (image && !set_static_image(h, image, !icon) && !icon) DeleteObject(image);
}
