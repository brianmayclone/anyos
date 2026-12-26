// Finished pictures of the letters of a font. Text shows the same few letters over
// and over, and working out an outline takes far longer than painting it.
#pragma once
#include "cg.h"

typedef struct Letters Letters;
typedef struct { double a, b, c, d; CGGlyph glyph; uint8_t x, y; } LetterKey; // x, y: quarters of a pixel
typedef struct Letter { LetterKey key; Box box; uint8_t cover[]; } Letter;    // box: from the whole pixel of its origin

// The letters of a font, valid until they are given back.
PRIVATE Letters *letters_take(CGFontRef f);
PRIVATE void letters_give(Letters *l);
// NULL if the letter is too large to keep.
PRIVATE const Letter *letters_find(Letters *l, CGFontRef f, const LetterKey *k);
