// SPDX-License-Identifier: MIT
// PE32 GDI keeps the caret with its thread's retained window canvas.
// A visible caret requires compositing even on full-size DIB writes.
#pragma once

static int canvas_has_caret(u32 window) {
    const Canvas *c = find_canvas(window);
    return c && c->caret.width;
}

int wxe_draw_caret(uintptr_t window, int x, int y, int width, int height, int gray) {
    if (!width && !canvas_has_caret(window)) return 1;
    u32 dc = GetDC(window);
    if (!dc) return 0;
    int w, h;
    u32 *pixels = wxe_dc_pixels(dc, &w, &h);
    Canvas *c = find_canvas(window);
    int ok = pixels && c && c->pixels == pixels;
    if (ok) {
        c->caret = (CaretPixels){x, y, width, height, gray};
        c->dirty = 1;
    }
    return ReleaseDC(window, dc) && ok;
}
