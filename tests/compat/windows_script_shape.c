// SPDX-License-Identifier: MIT
// Build with MinGW x64, -ffreestanding -nostdlib -Wl,-e,mainCRTStartup -lusp10 -lgdi32 -lkernel32.
#include <windows.h>
#include <usp10.h>
void mainCRTStartup(void) {
    HDC dc = CreateCompatibleDC(NULL);
    HFONT font = CreateFontW(-20, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET,
                             0, 0, DEFAULT_QUALITY, 0, L"SF Pro");
    if (!dc || !font || !SelectObject(dc, font)) ExitProcess(1);
    SCRIPT_CACHE cache = NULL;
    SCRIPT_ANALYSIS a = {0};
    static const WCHAR text[] = L"A\x0301 B";
    WORD glyphs[4], clusters[4];
    struct { SCRIPT_VISATTR attrs[4]; DWORD fence; } v = {0};
    v.fence = 0x23abcdefu;
    int count = 0;
    if (ScriptShape(dc, &cache, text, 4, 3, &a, glyphs, clusters, v.attrs, &count)
        != E_OUTOFMEMORY || count) ExitProcess(2);
    if (ScriptShape(dc, &cache, text, 4, 4, &a, glyphs, clusters, v.attrs, &count) ||
        count != 4 || !glyphs[0] || !glyphs[3] || clusters[1] != 0 ||
        clusters[2] != 2 || !v.attrs[1].fZeroWidth || v.fence != 0x23abcdefu) ExitProcess(3);
    int advance[4], logical[4];
    GOFFSET offsets[4];
    ABC abc;
    if (ScriptPlace(dc, &cache, glyphs, count, v.attrs, &a, advance, offsets, &abc) ||
        advance[0] <= 0 || advance[1] || !advance[2] || !advance[3]) ExitProcess(4);
    if (ScriptGetLogicalWidths(&a, 4, count, advance, clusters, v.attrs, logical) ||
        logical[0]+logical[1] != advance[0] || logical[2] != advance[2] ||
        logical[3] != advance[3]) ExitProcess(5);
    clusters[2] = 5;
    if (ScriptGetLogicalWidths(&a, 4, count, advance, clusters, v.attrs, logical)
        != E_INVALIDARG) ExitProcess(6);
    int expected = advance[0];
    DeleteDC(dc);
    DeleteObject(font);
    advance[0] = 0;
    if (ScriptPlace(NULL, &cache, glyphs, count, v.attrs, &a, advance, offsets, &abc) ||
        advance[0] != expected) ExitProcess(7);
    if (ScriptFreeCache(&cache) || cache ||
        ScriptPlace(NULL, &cache, glyphs, count, v.attrs, &a, advance, offsets, &abc)
        != E_PENDING) ExitProcess(8);
    ExitProcess(0);
}
