// Turns characters into placed glyphs with the OpenType tables of a font.
#pragma once
#include "../graphics/cg.h"

typedef struct {
  CGGlyph g; uint32_t c, at; // the character, and its place in the text
  uint32_t mask;             // forms of joined letters that this glyph takes
  int advance, dx, dy;       // in units of the font
  int attach;                // distance to the glyph that a mark sits on, or 0
  uint8_t parts, part;       // of a ligature; the part that a mark belongs to
} Glyph;
typedef struct { Glyph *v; size_t n, room; } Glyphs;
typedef struct { uint32_t tag, value; } Feature;
#define FTAG(a, b, c, d) ((uint32_t)(a) << 24 | (uint32_t)(b) << 16 | (uint32_t)(c) << 8 | (uint32_t)(d))
PRIVATE void glyphs_insert(Glyphs *b, size_t at, size_t n);
// The glyphs stay in the order of the text. `extra` adds features or turns
// them off, later ones win.
PRIVATE void shape(CGFontRef f, Glyphs *b, uint32_t script, const Feature *extra, size_t extras);
