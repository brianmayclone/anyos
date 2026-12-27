// SPDX-License-Identifier: MIT
// The picture that OBM_CHECKBOXES names: four states of check boxes, radio
// buttons and boxes with three states, 13 pixels each. Used by both widths.
#pragma once
#include <stdint.h>
enum { CHECK_SHEET_W = 52, CHECK_SHEET_H = 39 };

static uint32_t check_sheet_pixel(int i, int j) {
    int x = i % 13, state = i / 13, y = j % 13, kind = j / 13;
    int dx = x - 6, dy = y - 6, r2 = dx * dx + dy * dy;
    uint32_t fill = state & 2 ? 0xc0c0c0 : 0xffffff, ink = kind == 2 ? 0x808080 : 0;
    if (kind == 1) return r2 > 36 ? 0xc0c0c0 : r2 >= 25 ? 0x404040 : (state & 1) && r2 <= 6 ? ink : fill;
    int stroke = x < 6 ? x + 3 : 13 - x, check = x >= 3 && x <= 9 && y >= stroke && y <= stroke + 1;
    return !x || !y || x == 12 || y == 12 ? 0x404040 : (state & 1) && check ? ink : fill;
}
