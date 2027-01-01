// SPDX-License-Identifier: MIT
// Shared by PE32 and PE32+. Store both dialog base units in eighths:
// the horizontal unit is a quarter of the average character width.
#pragma once
u32 __stdcall GetDpiForWindow(uintptr_t);
uintptr_t __stdcall CreateFontW(int, int, int, int, int, u32, u32, u32, u32, u32, u32, u32, u32, const u16 *);
uintptr_t __stdcall CreateCompatibleDC(uintptr_t);
uintptr_t __stdcall SelectObject(uintptr_t, uintptr_t);
int __stdcall GetTextExtentPoint32W(uintptr_t, const u16 *, int, int *);
int __stdcall DeleteDC(uintptr_t);

static int dialog_dpi(uintptr_t parent) {
    u32 dpi = parent ? GetDpiForWindow(parent) : 0;
    if (!dpi) dpi = GetDpiForSystem();
    return dpi ? (int)dpi : 96;
}

static int dialog_face_is(const u16 *face, const u16 *lower) {
    while (*lower && (*face | 32) == *lower) { ++face; ++lower; }
    return !*face && !*lower;
}

// Construct the font once, before creating the window. Keep the two
// traditional 8 pt raster layouts even when GDI substitutes an outline.
static uintptr_t dialog_units(const Template *t, uintptr_t parent, int *ux, int *uy) {
    int dpi = dialog_dpi(parent);
    *ux = *uy = ((int)t->font * 2 * dpi + 48) / 96;
    if (!(t->frame.style & 0x40)) return 0;
    const u16 *face = t->face && *t->face ? t->face : L"MS Shell Dlg";
    int height = ((int)t->font * dpi + 36) / 72;
    uintptr_t font = CreateFontW(-height, 0, 0, 0, t->weight, t->italic, 0, 0,
                                 t->charset, 0, 0, 0, 0, face);
    if (!font) return 0;
    if (t->font == 8 && dialog_face_is(face, L"ms sans serif")) {
        *ux = 2 * ((6 * dpi + 48) / 96);
        *uy = (13 * dpi + 48) / 96;
    } else if (t->font != 8 || !dialog_face_is(face, L"ms shell dlg")) {
        static const u16 alphabet[] = L"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
        uintptr_t dc = CreateCompatibleDC(0);
        if (dc) {
            uintptr_t old = SelectObject(dc, font);
            int size[2];
            if (old && GetTextExtentPoint32W(dc, alphabet, 52, size) && size[0] >= 26 && size[1] > 0) {
                *ux = 2 * ((size[0] / 26 + 1) / 2);
                *uy = size[1];
            }
            if (old) SelectObject(dc, old);
            DeleteDC(dc);
        }
    }
    return font;
}
