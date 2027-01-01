// SPDX-License-Identifier: MIT
// Text formats of the GDI+ flat API, shared by its source files.
#ifndef WXE_GDIPLUS_TEXT_H
#define WXE_GDIPLUS_TEXT_H
#include "gdiplus_types.h"
enum { NO_WRAP = 0x1000, RIGHT_TO_LEFT = 1, NEAR = 0, CENTER, FAR };
enum { MOST_RANGES = 32 };
typedef struct { int first, length; } CharacterRange;
typedef struct {
    int flags, align, line_align, hotkey, trimming;
    int tight; // GenericTypographic: without the space at both ends
    u16 language, digits_language;
    int digits;
    int range_count; // GdipMeasureCharacterRanges
    CharacterRange ranges[MOST_RANGES];
} StringFormat;
extern const StringFormat gdip_default_format;
#endif
