// SPDX-License-Identifier: MIT
// Fonts whose characters all have the same width. They are drawn with the
// console font of anyOS, as every other name is with the system font. Shared
// by gdi.c of both widths, which have uint16_t.
enum { TEXT_FIXED = 0x08000000 }; // for DRAW_TEXT, next to the flags of DrawText
static int fixed_font(const uint16_t *face, unsigned pitch) {
    static const char *const names[] = {"courier", "consolas", "lucida console", "cascadia mono", "cascadia code", "fixedsys",
                                        "terminal", "jetbrains mono", "lucida sans typewriter", "ocr a extended"};
    for (unsigned i = 0; face && face[0] && i < sizeof names / sizeof *names; ++i)
        for (unsigned j = 0;; ++j) {
            const char want = names[i][j];
            if (!want) {
                if (!face[j] || face[j] == ' ') return 1; // Courier New as well as Courier
                break;
            }
            const unsigned have = face[j] >= 'A' && face[j] <= 'Z' ? face[j] + 32u : face[j];
            if (have != (unsigned char)want) break;
        }
    // Without a name, or with one of a font that is not here, the family
    // decides: FIXED_PITCH, or FF_MODERN unless VARIABLE_PITCH is asked for.
    return (pitch & 3) == 1 || ((pitch & 0xf0) == 0x30 && (pitch & 3) != 2);
}
// The console font in thousandths of its size. HEIGHT is as in LOGFONT: of the
// characters if negative, of the whole line otherwise, 0 for the usual one.
typedef struct { int size, width, ascent, descent; } FixedFont;
static FixedFont fixed_metrics(int height) {
    enum { WIDTH = 600, ASCENT = 1020, DESCENT = 300 };
    int size = height < 0 ? -height : ((height ? height : 16) * 1000 + (ASCENT + DESCENT) / 2) / (ASCENT + DESCENT);
    if (size < 1) size = 1;
    return (FixedFont){size, (size * WIDTH + 500) / 1000, (size * ASCENT + 500) / 1000, (size * DESCENT + 500) / 1000};
}
