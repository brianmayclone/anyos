// SPDX-License-Identifier: MIT
#pragma once

enum { DRAW_MEASURE = 0x20 | 0x400 | 0x800 };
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
