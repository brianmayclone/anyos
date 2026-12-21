// SPDX-License-Identifier: MIT
// Build with MinGW x64, -ffreestanding -nostdlib -Wl,-e,mainCRTStartup -lgdi32 -lkernel32.
#include <windows.h>

void mainCRTStartup(void) {
    HDC dc = CreateCompatibleDC(NULL);
    HFONT font = CreateFontW(-20, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET,
                             0, 0, DEFAULT_QUALITY, 0, L"SF Pro");
    if (!dc || !font || !SelectObject(dc, font)) ExitProcess(1);
    MAT2 matrix = {{0,1},{0,0},{0,0},{0,1}};
    GLYPHMETRICS gm;
    DWORD flags = GGO_GLYPH_INDEX | GGO_GRAY8_BITMAP;
    DWORD size = GetGlyphOutlineW(dc, 0, flags, &gm, 0, NULL, &matrix);
    static BYTE pixels[4096];
    if (!size || size >= sizeof pixels || !gm.gmCellIncX ||
        size != ((gm.gmBlackBoxX + 3u) & ~3u) * gm.gmBlackBoxY) ExitProcess(2);
    pixels[size] = 87;
    if (GetGlyphOutlineW(dc, 0, flags, &gm, size-1, pixels, &matrix) != GDI_ERROR ||
        GetGlyphOutlineW(dc, 0, flags, &gm, size, pixels, &matrix) != size ||
        pixels[size] != 87) ExitProcess(3);
    unsigned ink = 0;
    for (DWORD i = 0; i < size; ++i) {
        if (pixels[i] > 64) ExitProcess(4);
        ink += pixels[i];
    }
    if (!ink || GetGlyphOutlineW(dc, 0xffff, flags, &gm, 0, NULL, &matrix) != GDI_ERROR)
        ExitProcess(5);
    DWORD a = GetGlyphOutlineW(dc, 'A', GGO_GRAY8_BITMAP, &gm, sizeof pixels, pixels, &matrix);
    if (!a || a >= sizeof pixels || !gm.gmCellIncX) ExitProcess(6);
    DeleteDC(dc);
    DeleteObject(font);
    ExitProcess(0);
}
