// SPDX-License-Identifier: MIT
// SysListView32, SysHeader32 and ToolbarWindow32 use the same message font.
// WXE fixes the window DPI at creation. Only built-in dimensions are in
// 96-DPI units. WM_SETFONT, image lists and explicit sizes already use pixels.
#pragma once
#include "control_kit.h"

u32 __stdcall GetDpiForWindow(uintptr_t);
uintptr_t __stdcall CreateFontW(int, int, int, int, int, u32, u32, u32, u32, u32, u32, u32, u32, const u16 *);

typedef struct { int dpi; uintptr_t own_font, *deferred; } ControlScale;

static inline int control_px(ControlScale scale, int value) {
    return (value * scale.dpi + 48) / 96;
}
static inline ControlScale control_scale(uintptr_t h) {
    const int dpi = (int)GetDpiForWindow(h);
    ControlScale scale = {.dpi = dpi > 96 ? dpi : 96};
    // Keep the stock font at the desktop's default scale.
    if (dpi > 96)
        scale.own_font = CreateFontW(-control_px(scale, 13), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, L"Segoe UI");
    return scale;
}
static inline uintptr_t control_font(ControlScale scale, uintptr_t supplied) {
    return supplied ? supplied : scale.own_font;
}
static inline int header_height(ControlScale scale, int line) {
    return line + control_px(scale, 8);
}

// NM_CUSTOMDRAW may synchronously destroy the control. Let the outer paint
// release the font once every nested sheet has deselected it.
static inline int begin_control_paint(ControlScale *scale, uintptr_t *pending) {
    if (!scale->own_font || scale->deferred) return 0;
    scale->deferred = pending;
    return 1;
}
static inline void dispose_control_font(ControlScale scale) {
    if (scale.deferred) *scale.deferred = scale.own_font;
    else if (scale.own_font) DeleteObject(scale.own_font);
}
static inline void finish_control_paint(ControlScale *scale, uintptr_t pending) {
    if (pending) DeleteObject(pending);
    else scale->deferred = NULL;
}
