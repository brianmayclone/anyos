// SPDX-License-Identifier: MIT
// Logical palettes remain selectable on a true-color display.
#include <stdint.h>
typedef uint32_t H;
typedef struct { uint8_t red, green, blue, flags; } Entry;
typedef struct { uint16_t version, count; Entry entries[3]; } Palette;
_Static_assert(sizeof(Palette) == 16, "LOGPALETTE layout");
enum { DEFAULT_PALETTE = 15, OBJ_PAL = 5, PC_NOCOLLAPSE = 4 };
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(H);
API H CreateCompatibleDC(H);
API int DeleteDC(H);
API int DeleteObject(H);
API H CreatePalette(const Palette *);
API unsigned GetPaletteEntries(H, unsigned, unsigned, Entry *);
API H SelectPalette(H, H, int);
API unsigned RealizePalette(H);
API H GetStockObject(unsigned);
API H GetCurrentObject(H, unsigned);
API int SaveDC(H);
API int RestoreDC(H, int);

static int same(Entry a, Entry b) {
    return a.red == b.red && a.green == b.green && a.blue == b.blue && a.flags == b.flags;
}

void mainCRTStartup(void) {
    static Palette source = {0x300, 3, {{3, 5, 7, 0}, {11, 13, 17, PC_NOCOLLAPSE}, {19, 23, 29, 0}}};
    H dc = CreateCompatibleDC(0), stock = GetStockObject(DEFAULT_PALETTE);
    if (!dc || !stock || GetCurrentObject(dc, OBJ_PAL) != stock) ExitProcess(1);
    H first = CreatePalette(&source);
    source.entries[0].red = 99;
    H second = CreatePalette(&source);
    if (!first || !second || first == second || first == stock || second == stock) ExitProcess(2);
    Entry entries[3];
    if (GetPaletteEntries(first, 0, 3, entries) != 3 ||
        !same(entries[0], (Entry){3, 5, 7, 0}) || !same(entries[1], source.entries[1]) ||
        !same(entries[2], source.entries[2])) ExitProcess(3);
    // A clipped read must leave the unused output slot untouched.
    entries[2] = (Entry){1, 2, 3, 4};
    if (GetPaletteEntries(second, 1, 3, entries) != 2 ||
        !same(entries[0], source.entries[1]) || !same(entries[1], source.entries[2]) ||
        !same(entries[2], (Entry){1, 2, 3, 4}) || GetPaletteEntries(second, 3, 1, entries))
        ExitProcess(4);
    if (SelectPalette(dc, first, 0) != stock || GetCurrentObject(dc, OBJ_PAL) != first ||
        RealizePalette(dc) != 0 || DeleteObject(first)) ExitProcess(5);
    int level = SaveDC(dc);
    if (!level || SelectPalette(dc, second, 1) != first || GetCurrentObject(dc, OBJ_PAL) != second ||
        RealizePalette(dc) != 0 || DeleteObject(first) || DeleteObject(second)) ExitProcess(6);
    if (!RestoreDC(dc, level) || GetCurrentObject(dc, OBJ_PAL) != first ||
        DeleteObject(first) || !DeleteObject(second)) ExitProcess(7);
    if (SelectPalette(dc, second, 0) || GetCurrentObject(dc, OBJ_PAL) != first) ExitProcess(8);
    if (SelectPalette(dc, stock, 0) != first || GetCurrentObject(dc, OBJ_PAL) != stock ||
        !DeleteObject(first) || !DeleteDC(dc)) ExitProcess(9);
    ExitProcess(0);
}
