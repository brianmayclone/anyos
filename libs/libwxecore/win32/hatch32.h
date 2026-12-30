// SPDX-License-Identifier: MIT
// Build an eight-pixel repeating mask for the PE32 brush renderer.
// The background mode and colour belong to the target DC and are resolved at fill time.
#pragma once

u32 WIN(CreateHatchBrush, 8) CreateHatchBrush(int style, u32 color) {
    if ((u32)style > 5) { SetLastError(87); return 0; }
    Brush value = {.color = color, .hatch = style + 1, .tile = {malloc(64 * sizeof(u32)), 8, 8, 0}};
    if (!value.tile.bits) { SetLastError(8); return 0; }
    for (int y = 0; y < 8; ++y) {
        for (int x = 0; x < 8; ++x) {
            int mark;
            switch (style) {
            case 0: mark = y == 4; break;
            case 1: mark = x == 4; break;
            case 2: mark = x == y; break;
            case 3: mark = x + y == 7; break;
            case 4: mark = x == 4 || y == 4; break;
            default: mark = x == y || x + y == 7; break;
            }
            value.tile.bits[8 * y + x] = mark;
        }
    }
    return create_brush(value);
}
