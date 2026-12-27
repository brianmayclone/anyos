// SPDX-License-Identifier: MIT
// PE32+: drawing of shaped text, and glyph functions of GDI built on others.
#include "calls64.h"

enum { BAD_ARGUMENT = (int)0x80070057, FAILED = (int)0x80004005, GLYPHS = 16, LEFT = 0, CURRENT = 1 };
typedef struct { int du, dv; } Offset;
typedef struct { int a; u32 b; int c; } Widths;
int ExtTextOutW(Handle, int, int, u32, const Rect *, const u16 *, u32, const int *);
// TEXTMETRICW: height, ascent and what follows
typedef struct { int height, ascent, rest[13]; } TextMetrics;
_Static_assert(sizeof(TextMetrics) == 60, "TEXTMETRICW");
int GetTextMetricsW(Handle, TextMetrics *);
int GetCharABCWidthsI(Handle, u32, u32, const u16 *, Widths *);
u32 GetGlyphOutlineW(Handle, u32, u32, void *, u32, void *, const void *);
Handle GetCurrentObject(Handle, u32);

// Glyphs are in the order in which they appear. Runs on one line go out at
// once. A glyph above or below it, such as an accent, starts a run of its own.
EXPORT int ScriptTextOut(Handle dc, void **cache, int x, int y, u32 options, const Rect *box, const void *analysis, const u16 *reserved,
                         int none, const u16 *glyphs, int count, const int *advances, const int *justified, const Offset *offsets) {
    if (!dc || !cache || !analysis || reserved || none || !glyphs || !advances || count < 0) return BAD_ARGUMENT;
    options &= 6; // Office sets bits that no header names.
    if (options && !box) return BAD_ARGUMENT;
    const int *widths = justified ? justified : advances;
    int steps[256];
    if (!count) return ExtTextOutW(dc, x, y, options, box, 0, 0, 0) ? 0 : FAILED;
    for (int i = 0; i < count;) {
        int du = offsets ? offsets[i].du : 0, dv = offsets ? offsets[i].dv : 0, start = x + du, n = 0;
        do {
            int next = i + n + 1 < count && offsets ? offsets[i + n + 1].du : 0;
            steps[n] = widths[i + n] + next - (offsets ? offsets[i + n].du : 0);
            x += widths[i + n];
            ++n;
        } while (i + n < count && n < 256 && (offsets ? offsets[i + n].dv : 0) == dv);
        if (!ExtTextOutW(dc, start, y - dv, options | GLYPHS, box, glyphs + i, (u32)n, steps)) return FAILED;
        options &= ~2u; // The background is there now.
        i += n;
    }
    return 0;
}
// Fonts are used without their alternates, so every glyph stays what it is.
EXPORT int ScriptSubstituteSingleGlyph(Handle dc, void **cache, const void *analysis, u32 script, u32 language, u32 feature, int value,
                                       u16 glyph, u16 *out) {
    (void)dc, (void)script, (void)language, (void)feature, (void)value;
    if (!cache || !analysis || !out) return BAD_ARGUMENT;
    *out = glyph;
    return 0;
}

// Analysis of a whole string. VLC asks for it in a metafile to learn which font
// has a character. Fonts are not linked here, so there is no such answer.
EXPORT int ScriptStringAnalyse(Handle dc, const void *text, int count, int glyphs, int charset, u32 flags, int width, void *control,
                               void *state, const int *steps, void *tabs, const u8 *classes, void **out) {
    (void)dc, (void)glyphs, (void)charset, (void)flags, (void)width, (void)control, (void)state, (void)steps, (void)tabs, (void)classes;
    if (!text || count < 1 || !out) return BAD_ARGUMENT;
    *out = 0;
    return (int)0x80004001u; // E_NOTIMPL
}
EXPORT int ScriptStringOut(void *analysis, int x, int y, u32 options, const int *box, int first, int last, int disabled) {
    (void)analysis, (void)x, (void)y, (void)options, (void)box, (void)first, (void)last, (void)disabled;
    return BAD_ARGUMENT;
}
EXPORT int ScriptStringFree(void **analysis) {
    if (!analysis) return BAD_ARGUMENT;
    *analysis = 0;
    return 0;
}

// Text is set without kerning, so there are no pairs to tell of.
EXPORT u32 GetKerningPairsW(Handle dc, u32 count, void *out) {
    (void)count, (void)out;
    return GetCurrentObject(dc, 6) ? 0 : (u32)fail_with(6);
}
EXPORT u32 GetKerningPairsA(Handle dc, u32 count, void *out) { return GetKerningPairsW(dc, count, out); }
EXPORT int GetCharWidthI(Handle dc, u32 first, u32 count, const u16 *glyphs, int *out) {
    if (!out) return fail_with(87);
    for (u32 i = 0; i < count; ++i) {
        Widths w;
        if (!GetCharABCWidthsI(dc, glyphs ? glyphs[i] : first + i, 1, 0, &w)) return 0;
        out[i] = w.a + (int)w.b + w.c;
    }
    return 1;
}
// Extents run up to and with each glyph. `fit` counts those within `most`.
EXPORT int GetTextExtentExPointI(Handle dc, const u16 *glyphs, int count, int most, int *fit, int *extents, Point *size) {
    TextMetrics m;
    int x = 0, inside = 0;
    if (!glyphs || count < 0 || !size) return fail_with(87);
    if (!GetTextMetricsW(dc, &m)) return 0;
    for (int i = 0; i < count; ++i) {
        int step;
        if (!GetCharWidthI(dc, glyphs[i], 1, 0, &step)) return 0;
        x += step;
        if (extents && (!fit || x <= most)) extents[i] = x;
        if (x <= most && inside == i) ++inside;
    }
    if (fit) *fit = inside;
    *size = (Point){x, m.height};
    return 1;
}
EXPORT int GetTextExtentPointI(Handle dc, const u16 *glyphs, int count, Point *size) {
    return GetTextExtentExPointI(dc, glyphs, count, 0, 0, 0, size);
}
EXPORT u32 GetGlyphOutlineA(Handle dc, u32 ch, u32 format, void *metrics, u32 bytes, void *out, const void *matrix) {
    u16 wide = (u16)ch;
    if (!(format & 0x80)) { // not a glyph number
        char text[2] = {(char)(ch > 255 ? ch >> 8 : ch), (char)ch};
        if (!MultiByteToWideChar(0, 0, text, ch > 255 ? 2 : 1, &wide, 1)) return 0xffffffffu;
    }
    return GetGlyphOutlineW(dc, wide, format, metrics, bytes, out, matrix);
}
